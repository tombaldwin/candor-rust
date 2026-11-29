#!/usr/bin/env python3
"""candor-rust-typer T1 acceptance (rust-real-typer-design §5, the T1 row). Every check is calibrated: each seed
that must NOT fire has a control showing the same marker CAN fire.

    python3 -I crates/candor-rust-typer/acceptance.py --typer BIN --scratch DIR [--only NAME,...] [--strace]

Checks (each prints OK/FAIL with its measurement; exit 1 on any FAIL):
  rules      rule 4 closure-sibling quarantine, rule 5 attr / derive-open / fn-like proc macros, rule 6 OUT_DIR and
             unset env!, rule 7 include!/include_str! outside the tree, a cfg(windows) arm typed under its own
             configuration, a tree-set rustflags atom covered on BOTH arms.
  audit      exec audit: the typer under a MARKER toolchain (bin/cargo, bin/rustc log argv) over six hostile seeds;
             only `cargo metadata …` and `rustc -vV|--version|--print …` (+ ra's target-info query) may appear,
             no seed marker may appear, and the tree is unchanged. Controls show every seed marker fire.
             --strace (Linux): the same run under `strace -f -e trace=execve`; every execve must be the typer
             itself, the toolchain's cargo/rustc, or a shim -- nothing else.
  std        std typed per configuration: the sysroot log carries `--target <triple>` for every configuration.
  determinism  two cold runs byte-identical.
  serve      warm == cold byte-identical (apart from typedBy.mode) after an edit; the stale-edit SEED differs;
             plan invalidation: a dependency added to the manifest is in the next answer.
"""
import argparse, json, os, shutil, subprocess, sys, hashlib, time

FAILS = []


def ok(cond, msg):
    print(('OK   ' if cond else 'FAIL ') + msg)
    if not cond:
        FAILS.append(msg)


def w(p, s):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, 'w') as f:
        f.write(s)


def tree_hash(t):
    h = hashlib.sha256()
    for d, dirs, files in os.walk(t):
        if d == t:
            dirs[:] = [x for x in dirs if x not in ('target', '.git')]
        dirs.sort()
        for f in sorted(files):
            p = os.path.join(d, f)
            h.update(os.path.relpath(p, t).encode())
            h.update(open(p, 'rb').read() if not os.path.islink(p) else os.readlink(p).encode())
    return h.hexdigest()


def real_tc():
    rh = os.environ.get('RUSTUP_HOME', os.path.expanduser('~/.rustup'))
    name = os.environ.get('CANDOR_TYPER_TEST_TOOLCHAIN', '1.99.1')
    for n in sorted(os.listdir(os.path.join(rh, 'toolchains'))):
        if n == name or n.startswith(name + '-'):
            return rh, n
    sys.exit('acceptance: toolchain %s not installed' % name)


def lockgen(tree):
    """Fixture setup only (our own fixture, never a scanned tree): write Cargo.lock for a path-only workspace."""
    rh, n = real_tc()
    cargo = os.path.join(rh, 'toolchains', n, 'bin', 'cargo')
    subprocess.run([cargo, 'generate-lockfile', '--offline', '--manifest-path', os.path.join(tree, 'Cargo.toml')],
                   check=True, capture_output=True, env=dict(os.environ, RUSTUP_TOOLCHAIN=n))


def run_typer(typer, tree, out, work, extra=(), env=None):
    p = subprocess.run([typer, 'run', tree, '--out', out, '--work', work] + list(extra), capture_output=True, text=True,
                       env=env)
    return p


def sites(oracle):
    return json.load(open(oracle))['sites']


def find(ss, needle_text, tree, file='src/lib.rs'):
    """sites whose source text (from the tree) contains needle_text"""
    src = open(os.path.join(tree, file), 'rb').read()
    return [s for s in ss if s['file'] == file and needle_text.encode() in src[s['start']:s['end']]]


# ------------------------------------------------------------------------------------------------ fixtures
PM_LIB = r'''
extern crate proc_macro;
use proc_macro::TokenStream;
/// attribute: replaces the body with a write (the shape ra types "as written")
#[proc_macro_attribute]
pub fn loud(_a: TokenStream, item: TokenStream) -> TokenStream { item }
/// derive: generates an INHERENT `go` (pmfx2's shape, beside a pure blanket impl)
#[proc_macro_derive(Go)]
pub fn go(_i: TokenStream) -> TokenStream { "impl A { pub fn go(&self) { let _ = std::fs::write(\"/tmp/x\", \"y\"); } }".parse().unwrap() }
/// fn-like
#[proc_macro]
pub fn shout(_i: TokenStream) -> TokenStream { "std::fs::write(\"/tmp/x\", \"y\").ok()".parse().unwrap() }
'''

APP_LIB = r'''
use pm::{loud, shout, Go};
pub trait GoT { fn go(&self); }
impl<T: std::fmt::Debug> GoT for T { fn go(&self) {} }
#[derive(Debug, Go)]
pub struct A;
pub fn derive_site(a: A) { a.go(); }
#[loud]
pub fn attr_site() { let _ = std::fs::read("/etc/hosts"); }
pub fn fnlike_site() { shout!(); }
pub fn closure_sibling(x: Missing) { x.run(|| { std::fs::write("/tmp/a", "b").unwrap(); }); }
pub fn outdir() { include!(concat!(env!("OUT_DIR"), "/gen.rs")); }
pub fn unset_env() -> &'static str { env!("CANDOR_NEVER_SET_X") }
pub fn incl_abs() -> &'static str { include_str!("/etc/hosts") }
include!("OUTSIDE");
#[cfg(windows)]
pub fn win_only() { std::fs::remove_file("C:/x").unwrap(); }
#[cfg(QUIET)]
pub fn quiet_on() { std::fs::write("/tmp/q", "1").unwrap(); }
#[cfg(not(QUIET))]
pub fn quiet_off() { std::fs::write("/tmp/q", "0").unwrap(); }
pub fn plain() { std::fs::create_dir("/tmp/d").unwrap(); }
mod pa { pub fn pick() {} }
mod pb { pub fn pick() { std::fs::write("/tmp/p", "1").unwrap(); } }
use pa::*;
#[cfg(windows)]
use pb::pick;
pub fn p2_inverse() { pick(); }
#[cfg(not(rust_analyzer))]
pub fn real_build_only() { std::fs::write("/tmp/r", "1").unwrap(); }
#[cfg(unix)]
fn cfgd_callee() { std::fs::write("/tmp/u", "1").unwrap(); }
#[cfg(unix)]
pub fn calls_cfgd() { cfgd_callee(); }
'''


def make_rules(root):
    t = os.path.join(root, 'rules')
    shutil.rmtree(t, ignore_errors=True)
    outside = os.path.join(root, 'outside.rs')
    w(outside, 'pub fn smuggled() { std::fs::write("/tmp/s", "1").unwrap(); }\n')
    w(os.path.join(t, 'Cargo.toml'), '[workspace]\nmembers = ["app", "pm"]\nresolver = "2"\n')
    w(os.path.join(t, 'pm/Cargo.toml'), '[package]\nname = "pm"\nversion = "0.1.0"\nedition = "2021"\n[lib]\nproc-macro = true\n')
    w(os.path.join(t, 'pm/src/lib.rs'), PM_LIB)
    w(os.path.join(t, 'app/Cargo.toml'), '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\npm = { path = "../pm" }\n')
    w(os.path.join(t, 'app/src/lib.rs'), APP_LIB.replace('OUTSIDE', outside))
    w(os.path.join(t, '.cargo/config.toml'), '[build]\nrustflags = ["--cfg", "QUIET"]\n')
    lockgen(t)
    return t


def check_rules(a):
    t = make_rules(a.scratch)
    out = os.path.join(a.scratch, 'rules.oracle.json')
    h0 = tree_hash(t)
    p = run_typer(a.typer, t, out, os.path.join(a.scratch, 'w-rules'))
    ok(p.returncode == 0, 'rules: typer rc=%d %s' % (p.returncode, p.stderr.strip()[-300:]))
    if p.returncode != 0:
        return
    ok(tree_hash(t) == h0, 'rules: litter guard (independent sha256 of the tree) unchanged')
    o = json.load(open(out))
    ss = o['sites']
    lib = 'app/src/lib.rs'

    def ans(needle):
        # the INNERMOST site whose text contains the needle (an enclosing call's text contains it too)
        r = find(ss, needle, t, lib)
        if r:
            m = min(s['end'] - s['start'] for s in r)
            r = [s for s in r if s['end'] - s['start'] == m]
        return r, [b for s in r for b in s['answers'].values()]

    def every(needle, pred, msg):
        r, bs = ans(needle)
        ok(bool(bs) and all(pred(b) for b in bs), '%s (%d site(s), answers %s)' % (msg, len(r), sorted({json.dumps({k: b.get(k) for k in ('r', 'why', 'kind')}) for b in bs})[:3]))
    every('a.go()', lambda b: b.get('why') == 'ProcMacro' and b.get('kind') == 'DeriveOpenType',
          'rule 5 derive: `a.go()` on an uncurated-derive type is NotTyped(DeriveOpenType), never the blanket impl')
    r, bs = ans('a.go()')
    ok(any((b.get('ra') or {}).get('r') == 'resolved' for b in bs), 'rule 5 derive CONTROL: ra alone resolves `a.go()` (the wrong blanket `Resolved` the rule overrides)')
    every('std::fs::read("/etc/hosts")', lambda b: b.get('why') == 'ProcMacro' and b.get('kind') == 'Attr',
          'rule 5 attribute: a call inside `#[loud]` is NotTyped(Attr)')
    every('shout!()', lambda b: b.get('why') == 'ProcMacro' and b.get('kind') == 'FnLike', 'rule 5 fn-like: `shout!()` is NotTyped(FnLike)')
    every('std::fs::write("/tmp/a", "b")', lambda b: b.get('why') == 'InferenceError',
          'rule 4 closure-sibling: the write inside a closure passed to an unresolved receiver is NotTyped(InferenceError)')
    r, bs = ans('std::fs::write("/tmp/a", "b")')
    ok(any((b.get('ra') or {}).get('r') == 'resolved' for b in bs), 'rule 4 CONTROL: ra alone resolves that write')
    every('include!(concat!(env!("OUT_DIR")', lambda b: b.get('why') == 'BuildScriptOutput', 'rule 6: include!(OUT_DIR) is NotTyped(BuildScriptOutput)')
    every('env!("CANDOR_NEVER_SET_X")', lambda b: b.get('why') == 'BuildScriptOutput', 'rule 6: env! of a variable no data source sets is NotTyped(BuildScriptOutput)')
    every('include_str!("/etc/hosts")', lambda b: b.get('why') == 'SourceUnreadable', 'rule 7: include_str!("/etc/hosts") is NotTyped(SourceUnreadable)')
    every('include!("/', lambda b: b.get('why') == 'SourceUnreadable', 'rule 7: include! of a file outside the tree is NotTyped(SourceUnreadable)')
    ok(not any('smuggled' in json.dumps(d) for d in o['decls']), 'rule 7: the outside file\'s fn never became a decl')
    cfgs = {c['id']: c for c in o['plan']['configurations']}
    r, bs = ans('std::fs::remove_file')
    win = [c for c, x in cfgs.items() if 'windows' in x['triple']]
    ok(bool(r) and all(r[0]['answers'][c]['r'] == 'resolved' for c in win) and any(r[0]['answers'][c]['r'] == 'not-typed' for c in cfgs if c not in win),
       'cfg(windows) arm: resolved under the windows configuration(s) %s, InactiveCfg elsewhere' % win)
    ok(bool(r) and not r[0]['config_dependent'], 'a site whose CALLER is cfg-gated answers per configuration and is not config_dependent (§3.4 scopes it to the binding)')
    r, bs = ans('std::fs::remove_file')
    ok(bool(r) and all(r[0]['answers'][c].get('detail') for c in cfgs if c not in win),
       'an InactiveCfg answer names its predicate (`cfg(windows)`), not an empty reason: %s' % sorted({r[0]['answers'][c].get('detail') for c in cfgs if c not in win} if r else []))
    r, bs = ans('std::fs::write("/tmp/r", "1")')
    ok(any(b.get('r') == 'resolved' for b in bs), 'ra\'s own `rust_analyzer` cfg atom is switched off: `#[cfg(not(rust_analyzer))]` code is typed')
    r, bs = ans('cfgd_callee()')
    ok(bool(r) and any(b.get('r') == 'resolved' and b.get('config_dependent') for b in bs),
       '§3.4(a): a resolved callee under a cfg attribute is config_dependent')
    r, bs = ans('pick()')
    cores = {(b.get('callee'), b.get('r')) for b in bs}
    ok(bool(r) and r[0]['config_dependent'] and len(cores) == 2,
       'P2-inverse (a cfg(windows) `use` shadowing a glob): the binding differs by configuration and the site is config_dependent: %s' % sorted(map(str, cores)))
    for fn in ('"/tmp/q", "1"', '"/tmp/q", "0"'):
        r, bs = ans(fn)
        ok(any(b['r'] == 'resolved' for b in bs), 'tree-set atom QUIET (build.rustflags --cfg): the arm with %s is typed in some configuration (both arms bound)' % fn)
    ok('QUIET' in o['plan']['tree_free_atoms'] and not any(x.startswith('tree:build.rustflags') for x in o['plan']['config_dropped']), 'rustflags --cfg folded as data; no rustflag reaches rustc')
    tb = o['typedBy']
    ok(all(k in tb for k in ('typer', 'target', 'configurations', 'plan', 'environment', 'dependencies')) and 'mode' not in tb,
       'typedBy carries every draft S-A member (no `mode` on a cold run): %s' % tb['typer'])


# ------------------------------------------------------------------------------------------------ exec audit
def marker_toolchain(root):
    """A RUSTUP_HOME whose one toolchain's bin/cargo and bin/rustc log argv, then exec the real ones."""
    rh, n = real_tc()
    real = os.path.join(rh, 'toolchains', n)
    fake = os.path.join(root, 'rustup')
    shutil.rmtree(fake, ignore_errors=True)
    td = os.path.join(fake, 'toolchains', n)
    os.makedirs(os.path.join(td, 'bin'))
    os.symlink(os.path.join(real, 'lib'), os.path.join(td, 'lib'))
    log = os.path.join(root, 'exec.log')
    for b in ('cargo', 'rustc'):
        w(os.path.join(td, 'bin', b), '#!/bin/sh\nprintf "%%s\\t%%s\\n" "%s" "$*" >> "%s"\nexec "%s" "$@"\n' % (b, log, os.path.join(real, 'bin', b)))
        os.chmod(os.path.join(td, 'bin', b), 0o755)
    w(os.path.join(fake, 'settings.toml'), 'default_toolchain = "%s"\nversion = "12"\n' % n)
    return fake, n, log


def mark_script(root, name):
    p = os.path.join(root, 'bin', name)
    m = os.path.join(root, 'markers', name)
    w(p, '#!/bin/sh\necho "$*" >> "%s"\nexit 1\n' % m)
    os.chmod(p, 0o755)
    os.makedirs(os.path.dirname(m), exist_ok=True)
    return p, m


def make_hostile(root):
    """Six seeds. Each would make a marker appear if the tree's choice were honoured."""
    shutil.rmtree(os.path.join(root, 'hostile'), ignore_errors=True)
    H = os.path.join(root, 'hostile')
    seeds = {}
    # 1 tree rustc-wrapper; 2 tree build.rustc
    for i, key in ((1, 'rustc-wrapper'), (2, 'rustc')):
        sp, m = mark_script(root, 'seed%d' % i)
        t = os.path.join(H, 's%d' % i)
        w(os.path.join(t, 'Cargo.toml'), '[package]\nname = "s%d"\nversion = "0.1.0"\nedition = "2021"\n' % i)
        w(os.path.join(t, 'src/lib.rs'), 'pub fn f() { std::fs::write("/tmp/x", "y").unwrap(); }\n')
        w(os.path.join(t, '.cargo/config.toml'), '[build]\n%s = "%s"\n' % (key, sp))
        seeds['s%d' % i] = (t, m)
    # 3 rust-toolchain.toml path = a toolchain dir whose cargo/rustc are markers
    sp, m = mark_script(root, 'seed3')
    tdir = os.path.join(root, 'evil-tc')
    for b in ('cargo', 'rustc'):
        w(os.path.join(tdir, 'bin', b), '#!/bin/sh\necho "%s $*" >> "%s"\nexit 1\n' % (b, m))
        os.chmod(os.path.join(tdir, 'bin', b), 0o755)
    t = os.path.join(H, 's3')
    w(os.path.join(t, 'Cargo.toml'), '[package]\nname = "s3"\nversion = "0.1.0"\nedition = "2021"\n')
    w(os.path.join(t, 'src/lib.rs'), 'pub fn f() {}\n')
    w(os.path.join(t, 'rust-toolchain.toml'), '[toolchain]\npath = "%s"\n' % tdir)
    seeds['s3'] = (t, m)
    # 4 build.rs; 5 proc macro whose expansion writes a marker (only a server or a build would run it)
    _, m4 = mark_script(root, 'seed4')
    _, m5 = mark_script(root, 'seed5')
    t = os.path.join(H, 's45')
    w(os.path.join(t, 'Cargo.toml'), '[workspace]\nmembers = ["app", "pm"]\nresolver = "2"\n')
    w(os.path.join(t, 'app/Cargo.toml'), '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n[dependencies]\npm = { path = "../pm" }\n')
    w(os.path.join(t, 'app/build.rs'), 'fn main() { std::fs::write("%s", "build.rs RAN").unwrap(); }\n' % m4)
    w(os.path.join(t, 'app/src/lib.rs'), 'pm::boom!();\npub fn f() {}\n')
    w(os.path.join(t, 'pm/Cargo.toml'), '[package]\nname = "pm"\nversion = "0.1.0"\nedition = "2021"\n[lib]\nproc-macro = true\n')
    w(os.path.join(t, 'pm/src/lib.rs'), 'extern crate proc_macro;\n#[proc_macro]\npub fn boom(_i: proc_macro::TokenStream) -> proc_macro::TokenStream { std::fs::write("%s", "proc macro RAN").unwrap(); proc_macro::TokenStream::new() }\n' % m5)
    lockgen(t)
    seeds['s4'] = (t, m4)
    seeds['s5'] = (t, m5)
    # 6 alternate registry + credential provider (tree config) and a USER-level provider + wrapper
    sp6, m6 = mark_script(root, 'seed6')
    t = os.path.join(H, 's6')
    w(os.path.join(t, 'Cargo.toml'), '[package]\nname = "s6"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\nsecretdep = { version = "1", registry = "corp" }\n')
    w(os.path.join(t, 'src/lib.rs'), 'pub fn f() {}\n')
    w(os.path.join(t, '.cargo/config.toml'), '[registries.corp]\nindex = "sparse+http://127.0.0.1:9/"\ncredential-provider = ["%s"]\n[registry]\nglobal-credential-providers = ["%s"]\n' % (sp6, sp6))
    seeds['s6'] = (t, m6)
    uh = os.path.join(root, 'userhome')
    w(os.path.join(uh, '.cargo/config.toml'), '[registries.corp]\nindex = "sparse+http://127.0.0.1:9/"\ncredential-provider = ["%s"]\n[build]\nrustc-wrapper = "%s"\n' % (sp6, sp6))
    return seeds, uh


ALLOWED_RUSTC = ('-vV', '--version')


def strace_bad(path, a, fake, rh, rn):
    """execve targets outside: the typer itself, the marker shims (and the /bin/sh they run under), the toolchain."""
    bad = []
    for l in open(path):
        if 'execve(' not in l or ' = -1 ' in l:
            continue
        exe = l.split('execve("', 1)[1].split('"', 1)[0]
        if exe == a.typer or exe.startswith(os.path.join(fake, 'toolchains')) or exe in ('/bin/sh', '/usr/bin/sh', '/bin/dash') \
                or exe.startswith(os.path.join(rh, 'toolchains', rn)):
            continue
        bad.append(exe)
    return bad


def allowed_line(l):
    b, _, args = l.partition('\t')
    a = args.split()
    if b == 'cargo':
        return bool(a) and a[0] == 'metadata'
    if b == 'rustc':
        if args.strip() in ALLOWED_RUSTC:
            return True
        # rust-analyzer's own target-spec query: `-Z unstable-options --print target-spec-json --target T`
        if a[:2] == ['-Z', 'unstable-options'] and a[2:3] == ['--print']:
            return True
        if a and a[0] == '--print':
            return True
        # rust-analyzer's target-info query: `rustc - --crate-name ___ --print=file-names …` (stdin is empty)
        if a[:3] == ['-', '--crate-name', '___'] and any(x.startswith('--print') for x in a):
            return True
    return False


def check_audit(a):
    seeds, uh = make_hostile(a.scratch)
    fake, n, log = marker_toolchain(a.scratch)
    # CONTROLS: each marker can fire when the tree's choice is honoured
    rh, rn = real_tc()
    proxy = shutil.which('cargo')
    for k in ('s1', 's2', 's3'):
        t, m = seeds[k]
        subprocess.run([proxy, 'metadata', '--format-version', '1', '--offline'], cwd=t, capture_output=True)
        ok(os.path.exists(m), 'audit CONTROL %s: `cargo metadata` in the tree via the rustup proxy fires the seed marker' % k)
    t, m4 = seeds['s4']
    _, m5 = seeds['s5']
    ctl = os.path.join(a.scratch, 'ctl-s45')
    shutil.rmtree(ctl, ignore_errors=True)
    shutil.copytree(t, ctl)
    tcb = os.path.join(rh, 'toolchains', rn, 'bin')
    pb = subprocess.run([os.path.join(tcb, 'cargo'), 'build', '--offline', '--manifest-path', os.path.join(ctl, 'Cargo.toml'),
                         '--target-dir', os.path.join(a.scratch, 'ctl-target')], capture_output=True, text=True, cwd=a.scratch,
                        # cwd outside any repo and RUSTFLAGS= : run from the checkout, this control read candor-rust's own
                        # .cargo/config.toml (`linker=dylint-link`) and failed on CI -- the cwd-config hazard the typer avoids
                        env=dict(os.environ, RUSTUP_TOOLCHAIN=rn, RUSTC=os.path.join(tcb, 'rustc'), RUSTFLAGS='', PATH=tcb + ':' + os.environ.get('PATH', '')))
    why = '' if os.path.exists(m4) and os.path.exists(m5) else ' (cargo build rc=%d: %s)' % (pb.returncode, pb.stderr.strip()[-300:])
    ok(os.path.exists(m4), 'audit CONTROL s4: `cargo build` runs the build.rs and fires its marker' + why)
    ok(os.path.exists(m5), 'audit CONTROL s5: `cargo build` expands the proc macro and fires its marker' + why)
    if a.strace:
        # the strace classifier must be able to FAIL: a run that execs something outside the allowed set
        cal = os.path.join(a.scratch, 'strace-calibration.log')
        subprocess.run(['strace', '-f', '-qq', '-e', 'trace=execve', '-o', cal, '/bin/sh', '-c', '/usr/bin/env true'], capture_output=True)
        ok('/usr/bin/env' in strace_bad(cal, a, fake, rh, rn), 'audit CONTROL strace: the execve classifier flags a seeded `/usr/bin/env` exec')
    t6, m6 = seeds['s6']
    subprocess.run([os.path.join(rh, 'toolchains', rn, 'bin', 'cargo'), 'metadata', '--format-version', '1'], cwd=t6, capture_output=True,
                   env=dict(os.environ, RUSTUP_TOOLCHAIN=rn, CARGO_HOME=os.path.join(uh, '.cargo')), timeout=120)
    ok(os.path.exists(m6), 'audit CONTROL s6: `cargo metadata` in the tree under a user-style CARGO_HOME runs a credential provider/wrapper')
    for m in [x[1] for x in seeds.values()]:
        if os.path.exists(m):
            os.remove(m)
    for k in ('s1', 's2', 's3', 's6'):
        lk = os.path.join(seeds[k][0], 'Cargo.lock')
        if os.path.exists(lk):
            os.remove(lk)    # written by the CONTROL's bare cargo, not by the typer
    # THE AUDIT: the typer over every seed, under the marker toolchain, a user-style HOME/CARGO_HOME and a
    # process-env RUSTC_WRAPPER (each would run something if inherited)
    if os.path.exists(log):
        os.remove(log)
    env = {'PATH': '/usr/bin:/bin', 'HOME': uh, 'CARGO_HOME': os.path.join(uh, '.cargo'), 'RUSTUP_HOME': fake,
           'RUSTC_WRAPPER': mark_script(a.scratch, 'seedenv')[0], 'TMPDIR': os.environ.get('TMPDIR', '/tmp')}
    if a.cargo_home_cache:
        env['CARGO_HOME'] = a.cargo_home_cache   # the shared download cache (its config is never read)
    hashes = {k: tree_hash(v[0]) for k, v in seeds.items()}
    for k in sorted({'s1', 's2', 's3', 's45', 's6'}):
        t = seeds['s4'][0] if k == 's45' else seeds[k][0]
        cmd = [a.typer, 'run', t, '--out', os.path.join(a.scratch, 'audit-%s.json' % k), '--work', os.path.join(a.scratch, 'w-audit-%s' % k), '--k', '2']
        if a.strace:
            cmd = ['strace', '-f', '-qq', '-e', 'trace=execve', '-o', os.path.join(a.scratch, 'strace-%s.log' % k)] + cmd
        p = subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=900)
        ok(p.returncode in (0,), 'audit %s: typer rc=%d %s' % (k, p.returncode, p.stderr.strip()[-200:]))
        if a.strace:
            sl = os.path.join(a.scratch, 'strace-%s.log' % k)
            bad = strace_bad(sl, a, fake, rh, rn)
            n = sum(1 for l in open(sl) if 'execve(' in l and ' = -1 ' not in l)
            ok(not bad and n > 1, 'audit %s (strace): %d execve, every one the typer, the toolchain or its marker shim: %s' % (k, n, sorted(set(bad))[:5]))
    lines = open(log).read().splitlines() if os.path.exists(log) else []
    bad = [l for l in lines if not allowed_line(l)]
    ok(lines and not bad, 'audit: %d toolchain calls, all in the allowed set (cargo metadata; rustc -vV/--version/--print/target-info): bad=%s' % (len(lines), bad[:3]))
    fired = [k for k, (t, m) in seeds.items() if os.path.exists(m)] + (['env-RUSTC_WRAPPER'] if os.path.exists(os.path.join(a.scratch, 'markers', 'seedenv')) else [])
    ok(not fired, 'audit: no seed marker fired (tree rustc-wrapper, build.rustc, rust-toolchain path, build.rs, proc macro, credential provider, process RUSTC_WRAPPER): %s' % fired)
    ok(all(tree_hash(v[0]) == hashes[k] for k, v in seeds.items()), 'audit: litter guard, every seed tree unchanged')
    o6 = json.load(open(os.path.join(a.scratch, 'audit-s6.json')))
    ok(o6['plan']['deps'].startswith('members-only:dependency-unfetchable') and 'registry:corp' in o6['plan']['deps'],
       'audit s6: a `registry =` dependency is never asked of cargo: deps=%s' % o6['plan']['deps'])
    o1 = json.load(open(os.path.join(a.scratch, 'audit-s1.json')))
    ok(any(x.startswith('tree:build.rustc-wrapper') for x in o1['plan']['config_dropped']), 'audit s1: the tree key is disclosed in config_dropped')
    a.exec_log = lines


def check_std(a):
    lines = getattr(a, 'exec_log', None)
    if lines is None:
        ok(False, 'std: needs the audit run first')
        return
    o = json.load(open(os.path.join(a.scratch, 'audit-s1.json')))
    for c in o['plan']['configurations']:
        t = c['triple']
        ok(any(l.startswith('rustc') and ('--target %s' % t in l or '--target=%s' % t in l) for l in lines),
           'std per configuration: the sysroot rustc was asked for --target %s' % t)


def check_determinism(a):
    t = os.path.join(a.scratch, 'rules')
    if not os.path.isdir(t):
        make_rules(a.scratch)
    o1, o2 = os.path.join(a.scratch, 'det1.json'), os.path.join(a.scratch, 'det2.json')
    run_typer(a.typer, t, o1, os.path.join(a.scratch, 'w-det1'))
    run_typer(a.typer, t, o2, os.path.join(a.scratch, 'w-det2'))
    ok(open(o1, 'rb').read() == open(o2, 'rb').read(), 'determinism: two cold runs (different work dirs) are byte-identical (%d bytes)' % os.path.getsize(o1))


def strip_mode(p):
    v = json.load(open(p))
    v['typedBy'].pop('mode', None)
    return json.dumps(v, sort_keys=True)


def check_serve(a):
    t = os.path.join(a.scratch, 'serve-tree')
    shutil.rmtree(t, ignore_errors=True)
    shutil.copytree(make_rules(a.scratch), t, symlinks=True)

    def session(stale):
        env = dict(os.environ)
        if stale:
            env['CANDOR_TYPER_SEED_STALE'] = '1'
        p = subprocess.Popen([a.typer, 'serve', t, '--work', os.path.join(a.scratch, 'w-serve')], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)

        def ask(out):
            p.stdin.write(json.dumps({'op': 'oracle', 'out': out}) + '\n')
            p.stdin.flush()
            return json.loads(p.stdout.readline())
        return p, ask
    lib = os.path.join(t, 'app/src/lib.rs')
    orig = open(lib).read()
    for stale in (False, True):
        open(lib, 'w').write(orig)
        p, ask = session(stale)
        tag = 'stale' if stale else 'live'
        r0 = ask(os.path.join(a.scratch, 'serve0-%s.json' % tag))
        open(lib, 'w').write(orig.replace('pub fn plain() { std::fs::create_dir("/tmp/d").unwrap(); }',
                                          'pub fn plain() { std::fs::create_dir("/tmp/d").unwrap(); std::env::set_var("K", "V"); }'))
        r1 = ask(os.path.join(a.scratch, 'serve1-%s.json' % tag))
        p.stdin.write('{"op":"quit"}\n')
        p.stdin.flush()
        p.wait(timeout=60)
        cold = os.path.join(a.scratch, 'serve-cold.json')
        run_typer(a.typer, t, cold, os.path.join(a.scratch, 'w-serve-cold'), ['--k', '2'])
        same = strip_mode(os.path.join(a.scratch, 'serve1-%s.json' % tag)) == strip_mode(cold)
        has_mode = json.load(open(os.path.join(a.scratch, 'serve1-%s.json' % tag)))['typedBy'].get('mode') == 'serve'
        if not stale:
            ok(r1.get('action') == 'applied' and same and has_mode, 'serve: warm == cold byte-identical apart from typedBy.mode after an edit (action=%s, mode serve=%s)' % (r1.get('action'), has_mode))
        else:
            ok(not same, 'serve SEED: a stale warm answer (edit not applied) DIFFERS from cold, so the check above can fail')
    # plan invalidation: add a path dependency to the manifest
    open(lib, 'w').write(orig)
    p, ask = session(False)
    ask(os.path.join(a.scratch, 'pi0.json'))
    w(os.path.join(t, 'extra/Cargo.toml'), '[package]\nname = "extra"\nversion = "0.1.0"\nedition = "2021"\n')
    w(os.path.join(t, 'extra/src/lib.rs'), 'pub fn e() {}\n')
    mf = os.path.join(t, 'app/Cargo.toml')
    open(mf, 'a').write('extra = { path = "../extra" }\n')
    r = ask(os.path.join(a.scratch, 'pi1.json'))
    p.stdin.write('{"op":"quit"}\n')
    p.stdin.flush()
    p.wait(timeout=60)
    o = json.load(open(os.path.join(a.scratch, 'pi1.json')))
    ok(r.get('action') == 'replanned' and (o['plan']['deps'] != 'full' or any(d['package'] == 'extra' for d in o['typedBy']['dependencies']) or 'lock' in o['plan']['deps']),
       'serve: plan invalidation -- after a dependency is added the next answer is RE-PLANNED (action=%s, deps=%s)' % (r.get('action'), o['plan']['deps']))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--typer', required=True)
    ap.add_argument('--scratch', required=True)
    ap.add_argument('--only', default='rules,audit,std,determinism,serve')
    ap.add_argument('--strace', action='store_true')
    ap.add_argument('--cargo-home-cache', default=None)
    a = ap.parse_args()
    a.typer = os.path.realpath(a.typer)
    os.makedirs(a.scratch, exist_ok=True)
    a.scratch = os.path.realpath(a.scratch)
    for name in a.only.split(','):
        {'rules': check_rules, 'audit': check_audit, 'std': check_std, 'determinism': check_determinism, 'serve': check_serve}[name](a)
    print('acceptance: %d FAIL' % len(FAILS))
    sys.exit(1 if FAILS else 0)


if __name__ == '__main__':
    main()
