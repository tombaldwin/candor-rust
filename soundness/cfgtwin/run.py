#!/usr/bin/env python3
"""run.py — re-render the cfg-twin matrix's readings for ONE candor-scan binary and diff them against expect.tsv.

    python3 soundness/cfgtwin/run.py <candor-scan>                    # a fix lane's per-round check (column: cand)
    python3 soundness/cfgtwin/run.py <candor-scan> --col pub --record # record this binary as the `pub` column
    python3 soundness/cfgtwin/run.py --exec                           # rebuild every fixture, run every probe, compare/record exec
    python3 soundness/cfgtwin/run.py --selftest                       # the reader's calibration: a `[]` row must not read `-`
    python3 soundness/cfgtwin/run.py <bin> --cells 'd3*' --gates      # a subset, with gate exit codes
    python3 soundness/cfgtwin/run.py <bin> --typer <candor-rust-typer> --cells 't2p_*' --gates   # T2p: the TYPED column as well

What is held constant across arms (MATRIX.md section 0): the fixture bytes (read-only here), a FRESH CANDOR_CACHE_DIR per
(arm, cell), default flags, `--out <scratch>/r` so nothing lands in the fixture tree.

Readings are the probe's row in functions[]: `-` ABSENT or no effect and no Unknown; `E` a concrete effect; `U` Unknown;
`E+U` both. Gate column: `U<rc>F<rc>` = exit code of `deny Unknown <probe>` / `deny Fs <probe>` (SPEC 3.3 prefix scope).

Chained cells add probe rows named `<probe>@chained` (kind `twohop`: consumer over the producer's report scanned over the dependency's, and the dependency's) (and, for the cache cell, `@rescan` / `@rescan-incr`); the join is proven LIVE
by the chained row (or the consumer's coverage) differing from the unchained scan, never assumed.

expect.tsv columns: cell probe exec pub main cand gate_pub gate_main gate_cand typed gate_typed. An EMPTY cell means "not recorded". The runner exits
1 when a recorded cell differs from the measured one, 0 when every recorded cell matches. It never edits expect.tsv without --record.
T2p (the proc-macro / build-script matrix, soundness/t2p/): `--typer BIN` runs `BIN run <cell> --out h.json --offline` first (the opt-in typed route:
`candor-rust-typer` -> `candor-scan --typer-oracle h.json`) and records the typed arm in the `typed` / `gate_typed` columns, beside the default arm in
`--col`. A probe whose cell.json entry carries `req` / `req_typed` (the matrix's REQUIRED reading, tokens P U E K I joined by `|`) is judged against
it: a reading that does not satisfy it is printed `XFAIL(req ..)` (known wrong on that arm; it does not fail the run, a fix flips it). `--strict`
turns every XFAIL into a failure (what a fix lane's acceptance runs), and `--dump FILE` writes the measured rows with their `unknownWhy` reasons.
Scratch goes under $CFGTWIN_SCRATCH (default: a mkdtemp under $TMPDIR), removed at exit unless --keep.
"""
import argparse
import concurrent.futures as cf
import fnmatch
import hashlib
import threading
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
FX = os.path.join(HERE, 'fx')
EXPECT = os.path.join(HERE, 'expect.tsv')
COLS = ['cell', 'probe', 'exec', 'pub', 'main', 'cand', 'gate_pub', 'gate_main', 'gate_cand', 'typed', 'gate_typed']
SIDE = ('.callgraph.json', '.hierarchy.json', '.locs.json')


def cells(pattern):
    out = []
    for d in sorted(os.listdir(FX)):
        if not os.path.isfile(os.path.join(FX, d, 'cell.json')):
            continue
        if pattern and not any(fnmatch.fnmatch(d, p) for p in pattern.split(',')):
            continue
        out.append(json.load(open(os.path.join(FX, d, 'cell.json'))))
    return out


def reading(row, detail=False):
    """The cell's reading of one probe row: `-` ABSENT, or a row carrying nothing at all; `E` a concrete effect; `U` Unknown; `E+U` both;
    `[]` a row with EMPTY `inferred` that carries an `invisible` and/or `dispatchesOn` disclosure. That last one is NOT a `-`: the row
    is the disclosure (a gate-visible `invisible`, a join key a consumer chains on), and folding it into `-` is the instrument error
    behind R1933 (a `-` reads as 'no row, nothing to lose').

    `detail=True` (a cell whose cell.json says `"detail": true`) appends the disclosure itself, in the recorded token, with no spaces
    (the reading is the first whitespace-separated token): `{inv=a,b;key=x,y}`, in the row's own order. Cells recorded before the
    reader fix keep the bare token, so their recorded verdicts do not move except where a `-` was really a `[]`."""
    if row is None:
        return '-'
    inf = [e for e in (row.get('inferred') or row.get('effects') or [])]
    unk = 'Unknown' in inf
    conc = [e for e in inf if e != 'Unknown']
    inv, key = row.get('invisible') or [], row.get('dispatchesOn') or []
    if conc and unk:
        r = 'E+U'
    elif conc:
        r = 'E'
    elif unk:
        r = 'U'
    else:
        r = '[]' if (inv or key) else '-'
    if detail and (inv or key):
        r += '{' + ';'.join(([('inv=' + ','.join(inv))] if inv else []) + ([('key=' + ','.join(key))] if key else [])) + '}'
    return r


_reading_core = reading     # macropath rebinds `reading` (it adds `I`); the selftest pins THIS function


ANSI = re.compile(r'\x1b\[[0-9;?]*[ -/]*[@-~]')


def nocompile_answer(stderr):
    """The recorded answer of a must-not-compile cell: `NOCOMPILE(Exxxx)`, or for an error with no code (a lint, an unresolved
    attribute) the text of the first `error:` line, cut at 60. ANSI colour is stripped first: under `CARGO_TERM_COLOR=always` (set
    by CI's toolchain action) every line starts with an escape and the plain-text match found nothing, so a Linux CI run read
    `NOCOMPILE(?)` where macOS read the message. `?` only when stderr names no error at all, so a different cause still differs."""
    t = ANSI.sub('', stderr or '')
    m = re.search(r'error\[(E\d+)\]', t)
    if m:
        return 'NOCOMPILE(%s)' % m.group(1)
    m = re.search(r'^error: (.*)$', t, re.M)
    return 'NOCOMPILE(%s)' % (m.group(1)[:60] if m else '?')


def selftest():
    """The reader's calibration: it must be able to FAIL. Each row below is the shape that was once folded into `-` (R1933) or is the control that must stay `-`.
    Reverting `reading()` to the old fold turns the `[]` rows red."""
    cases = [
        (None, False, '-'),                                                      # no row at all
        ({'fn': 'f', 'inferred': []}, False, '-'),                               # a row with nothing: the control that must stay `-`
        ({'fn': 'f', 'inferred': [], 'invisible': ['dep']}, False, '[]'),        # R1933: an `invisible` row is NOT `-`
        ({'fn': 'f', 'inferred': [], 'dispatchesOn': ['d#T::m']}, False, '[]'),  # a join key alone is NOT `-`
        ({'fn': 'f', 'inferred': [], 'invisible': ['dep'], 'dispatchesOn': ['d#T::m']}, True, '[]{inv=dep;key=d#T::m}'),
        ({'fn': 'f', 'inferred': ['Fs'], 'dispatchesOn': ['d#T::m']}, False, 'E'),
        ({'fn': 'f', 'inferred': ['Fs'], 'dispatchesOn': ['d#T::m']}, True, 'E{key=d#T::m}'),
        ({'fn': 'f', 'inferred': ['Unknown']}, False, 'U'),
        ({'fn': 'f', 'inferred': ['Fs', 'Unknown'], 'invisible': ['a', 'b']}, True, 'E+U{inv=a,b}'),
        ({'fn': 'f', 'inferred': []}, True, '-'),                                # detail never invents a disclosure
    ]
    bad = 0
    for row, detail, want in cases:
        got = _reading_core(row, detail)
        if got != want:
            print('SELFTEST FAIL: %r detail=%s -> %r, want %r' % (row, detail, got, want))
            bad += 1
    # the NOCOMPILE reader: plain and coloured stderr read the SAME, and a different cause reads DIFFERENTLY
    plain = 'error: cannot find attribute `pm_helper` in this scope\n --> src/main.rs:3:3\n'
    color = '\x1b[0m\x1b[1m\x1b[38;5;9merror\x1b[0m\x1b[0m\x1b[1m: cannot find attribute `pm_helper` in this scope\x1b[0m\n'
    other = '\x1b[0m\x1b[1m\x1b[38;5;9merror\x1b[0m\x1b[1m: cannot find attribute `pm_other` in this scope\x1b[0m\n'
    coded = '\x1b[1m\x1b[38;5;9merror[E0425]\x1b[0m: cannot find value\n'
    nc = [
        (plain, 'NOCOMPILE(cannot find attribute `pm_helper` in this scope)'),
        (color, 'NOCOMPILE(cannot find attribute `pm_helper` in this scope)'),
        (other, 'NOCOMPILE(cannot find attribute `pm_other` in this scope)'),
        (coded, 'NOCOMPILE(E0425)'),
        ('', 'NOCOMPILE(?)'),
    ]
    for err, want in nc:
        got = nocompile_answer(err)
        if got != want:
            print('SELFTEST FAIL: nocompile %r -> %r, want %r' % (err, got, want))
            bad += 1
    print('cfgtwin selftest: %d case(s), %d failed' % (len(cases) + len(nc), bad))
    return 1 if bad else 0


def rows_of(prefix):
    fs = [f for f in glob.glob(prefix + '.*.json') if not f.endswith(SIDE)]
    if not fs:
        return None
    rows = {}
    for f in fs:
        for r in json.load(open(f)).get('functions', []):
            rows.setdefault(r.get('fn') or r.get('name'), r)
    return rows


_HLOCK = threading.Lock()
_HDONE = {}
_HGEN = set()


def handoff(typer, target, scratch):
    """The typed route's hand-off for ONE tree: `candor-rust-typer run <tree> --out h.json --offline`, once per tree (the scans of one cell's
    gate probes all read the same file). Returns the path, or None when the typer produced none (the typed arm then reads NOHANDOFF)."""
    key = os.path.realpath(target)
    with _HLOCK:
        lk = _HDONE.setdefault((typer, key, scratch), threading.Lock())
    with lk:
        h = os.path.join(scratch, 'h', hashlib.sha1(key.encode()).hexdigest()[:14] + '.json')
        if (typer, key, scratch) not in _HGEN:     # one hand-off per tree PER PROCESS: a file left by an earlier run (a kept scratch) describes an older tree
            _HGEN.add((typer, key, scratch))
            if os.path.exists(h):
                os.remove(h)
            os.makedirs(os.path.dirname(h), exist_ok=True)
            work = h[:-5] + '.work'
            shutil.rmtree(work, ignore_errors=True)
            subprocess.run([typer, 'run', target, '--out', h, '--work', work, '--offline'], capture_output=True, text=True)
        return h if os.path.exists(h) else None


def scan(binp, target, scratch, tag, env_extra=None, policy=None, flags=(), typer=None):
    if typer:
        h = handoff(typer, target, scratch)
        if h is None:
            return 99, None
        flags = list(flags) + ['--typer-oracle', h]
    out = os.path.join(scratch, tag)
    os.makedirs(out, exist_ok=True)
    env = dict(os.environ, CANDOR_CACHE_DIR=os.path.join(scratch, tag + '.cache'))
    env.pop('CANDOR_DEPS', None)
    env.update(env_extra or {})
    cmd = [binp, target, '--out', os.path.join(out, 'r')] + list(flags)
    if policy:
        cmd += ['--policy', policy]
    p = subprocess.run(cmd, capture_output=True, text=True, env=env)
    return p.returncode, rows_of(os.path.join(out, 'r'))


def gate_codes(binp, target, scratch, tag, probe, env_extra=None, typer=None):
    res = ''
    for letter, eff in (('U', 'Unknown'), ('F', 'Fs')):
        pol = os.path.join(scratch, '%s.%s.pol' % (tag, letter))
        open(pol, 'w').write('deny %s %s\n' % (eff, probe))
        rc, _ = scan(binp, target, scratch, '%s.g%s' % (tag, letter), env_extra, policy=pol, typer=typer)
        res += '%s%d' % (letter, rc)
    return res


def find(rows, probe):
    if rows is None:
        return None
    for k, v in rows.items():
        if k == probe or (k and k.endswith('::' + probe)):
            return v
    return None


DUMP = {}


def rowinfo(row):
    """what the dump keeps of a probe's row: the effects, the Unknown reasons, the disclosure fields"""
    if row is None:
        return None
    return {k: row[k] for k in ('inferred', 'direct', 'unknownWhy', 'invisible', 'dispatchesOn', 'incomplete') if k in row}


def satisfies(rd, req):
    """does reading `rd` meet the matrix's REQUIRED reading `req` (tokens joined by `|`)?  P pure (`-`); U Unknown or a concrete effect (a
    gate can see it: `U` is the matrix's floor, a charged row is stronger); E a concrete effect; K `[]` carrying a dispatchesOn key; I `[]`
    carrying an invisible ledger; N no concrete effect (a pure twin: `-`, a bare Unknown over-hedge or a `[]` disclosure are all fine, `E` is a fabrication)."""
    if not req:
        return True
    base, _, rest = rd.partition('{')
    for t in req.split('|'):
        if (t == 'P' and base == '-') or (t == 'N' and base in ('-', 'U', '[]')) or (t == 'U' and base in ('U', 'E', 'E+U')) or (t == 'E' and base in ('E', 'E+U')) \
                or (t == 'K' and base == '[]' and 'key=' in rest) or (t == 'I' and base == '[]' and 'inv=' in rest):
            return True
    return False


def stage(c, scratch, tag):
    """A cell with an `outside` file (an include! that escapes the scanned root) is scanned from a COPY with the file placed beside it."""
    d = os.path.join(FX, c['id'])
    if c.get('outside'):
        d = os.path.join(scratch, tag + '.stage')
        shutil.rmtree(d, ignore_errors=True)
        shutil.copytree(os.path.join(FX, c['id']), d, ignore=shutil.ignore_patterns('target'))
        open(os.path.join(scratch, c['outside']['name']), 'w').write(c['outside']['text'])
    return d


def measure_cell(binp, c, scratch, want_gates, typer=None):
    """-> list of (probe, reading, gate)"""
    cid = c['id']
    ctag = cid + ('.T' if typer else '')
    d = stage(c, scratch, ctag) if c.get('outside') else os.path.join(FX, c['id'])
    ch = c.get('chain')
    out = []
    detail = bool(c.get('detail'))

    def R(row, name, arm):
        DUMP[(ctag, name, arm)] = rowinfo(row)
        return reading(row, detail)

    edit_dir = os.path.join(d, 'edit')
    if ch and ch['kind'] == 'cache-edit':
        # `edit/` holds the state-B replacement the runner copies in by hand. Inside the scanned directory it is a file no `mod`
        # places, which the scanner still ANALYSES as an orphan module, so its text would be state A's text (R1853's member
        # evidence is keyed on the owner's leaf). Scan a copy without it; `edit_dir` still names the fixture's own.
        d = os.path.join(scratch, ctag + '.src')
        shutil.rmtree(d, ignore_errors=True)
        shutil.copytree(os.path.join(FX, cid), d, ignore=shutil.ignore_patterns('target', 'edit'))
    rc, rows = scan(binp, d, scratch, ctag, typer=typer)
    if rows is None:
        return [(p['name'], 'NOREPORT(rc=%d)' % rc, '') for p in c['probes']]
    for p in c['probes']:
        g = gate_codes(binp, d, scratch, ctag + '.' + p['name'], p['name'], typer=typer) if want_gates else ''
        out.append((p['name'], R(find(rows, p['name']), p['name'], 'rows'), g))
    if ch and ch['kind'] == 'dep':
        dep = os.path.join(d, ch['dep_dir'])
        rc2, drows = scan(binp, dep, scratch, ctag + '.dep', typer=typer)
        reps = [f for f in glob.glob(os.path.join(scratch, ctag + '.dep', 'r.*.scan.json'))]
        env = {'CANDOR_DEPS': os.pathsep.join(reps)}
        rc3, crows = scan(binp, d, scratch, ctag + '.chained', env, typer=typer)
        for p in c['probes']:
            g = gate_codes(binp, d, scratch, ctag + '.' + p['name'] + '.ch', p['name'], env, typer=typer) if want_gates else ''
            r = R(find(crows, p['name']), p['name'], 'crows') if crows is not None else 'NOREPORT'
            # whether the join is live is shown by the e13c control (chained != unchained there), not by this cell
            live = '' if crows is None else ('' if json.dumps(crows, sort_keys=True) != json.dumps(rows, sort_keys=True) else ' (chained rows == unchained rows)')
            out.append((p['name'] + '@chained', r + live, g))
    elif ch and ch['kind'] == 'twohop':
        # consumer (the cell) -> producer `mid_dir` -> dependency `dep_dir` (W-g5). The producer is scanned CHAINED over the dependency's report, the consumer over BOTH:
        # a key the producer minted has to join the consumer's implementor across two hops. The join is proven live per row, as for `dep`.
        dep = os.path.join(d, ch['dep_dir'])
        mid = os.path.join(d, ch['mid_dir'])
        scan(binp, dep, scratch, ctag + '.dep', typer=typer)
        dreps = glob.glob(os.path.join(scratch, ctag + '.dep', 'r.*.scan.json'))
        scan(binp, mid, scratch, ctag + '.mid', {'CANDOR_DEPS': os.pathsep.join(dreps)}, typer=typer)
        mreps = glob.glob(os.path.join(scratch, ctag + '.mid', 'r.*.scan.json'))
        env = {'CANDOR_DEPS': os.pathsep.join(dreps + mreps)}
        rc3, crows = scan(binp, d, scratch, ctag + '.chained', env, typer=typer)
        for p in c['probes']:
            g = gate_codes(binp, d, scratch, ctag + '.' + p['name'] + '.ch', p['name'], env, typer=typer) if want_gates else ''
            r = R(find(crows, p['name']), p['name'], 'crows') if crows is not None else 'NOREPORT'
            live = '' if crows is None else ('' if json.dumps(crows, sort_keys=True) != json.dumps(rows, sort_keys=True) else ' (chained rows == unchained rows)')
            out.append((p['name'] + '@chained', r + live, g))
    elif ch and ch['kind'] == 'consumer':
        reps = glob.glob(os.path.join(scratch, ctag, 'r.*.scan.json'))
        cons = os.path.join(d, 'cons')
        env = {'CANDOR_DEPS': os.pathsep.join(reps)}
        rcu, urows = scan(binp, cons, scratch, ctag + '.consU', typer=typer)           # consumer, UNCHAINED
        rcc, crows = scan(binp, cons, scratch, ctag + '.consC', env, typer=typer)      # consumer, chained against this arm's producer report
        cp = ch['consumer_probe']
        r = R(find(crows, cp), cp, 'crows') if crows is not None else 'NOREPORT'
        ru = R(find(urows, cp), cp, 'urows') if urows is not None else 'NOREPORT'
        g = gate_codes(binp, cons, scratch, ctag + '.' + cp, cp, env, typer=typer) if want_gates else ''
        live = '' if (crows is not None and json.dumps(crows, sort_keys=True) != json.dumps(urows, sort_keys=True)) else ' (chained rows == unchained rows)'
        out.append((cp + '@chained', r + live + (' [unchained %s]' % ru), g))
    elif ch and ch['kind'] == 'cache-edit':
        # state A scan above used the cache dir <scratch>/<cid>.cache; swap in the edit and rescan with the SAME cache dir
        w = os.path.join(scratch, ctag + '.work')
        shutil.copytree(d, w, ignore=shutil.ignore_patterns('target', 'edit'))
        for tag, flags in (('rescan', ()), ('rescan-incr', ('--incremental',))):
            w2 = w + '.' + tag
            shutil.copytree(w, w2)
            cache = os.path.join(scratch, ctag + '.' + tag + '.cache')
            env = dict(os.environ, CANDOR_CACHE_DIR=cache)
            o1 = os.path.join(scratch, ctag + '.' + tag + '.A')
            subprocess.run([binp, w2, '--out', os.path.join(o1, 'r')] + list(flags), capture_output=True, text=True, env=env)
            shutil.copy(os.path.join(edit_dir, ch['edit_file']), os.path.join(w2, 'src', ch['edit_file']))
            o2 = os.path.join(scratch, ctag + '.' + tag + '.B')
            subprocess.run([binp, w2, '--out', os.path.join(o2, 'r')] + list(flags), capture_output=True, text=True, env=env)
            rows2 = rows_of(os.path.join(o2, 'r'))
            rowsA = rows_of(os.path.join(o1, 'r'))
            out.append((c['probes'][0]['name'] + '@' + tag, R(find(rows2, c['probes'][0]['name']), c['probes'][0]['name'], 'rows2') if rows2 is not None else 'NOREPORT',
                        '' if not want_gates else ''))
            out.append((c['probes'][0]['name'] + '@' + tag + '.stateA', R(find(rowsA, c['probes'][0]['name']), c['probes'][0]['name'], 'rowsA') if rowsA is not None else 'NOREPORT', ''))
    return out


# ------------------------------------------------------------------------------------------------ exec ground truth
EXEC_ONLINE = False  # `--online`: also execute the cells whose dependencies are registry crates (cell.json `online`)


def exec_truth(cs, scratch):
    """Build every fixture (stable toolchain, ONE shared target dir, distinct package names) and run each probe with MARK set."""
    tgt = os.path.join(scratch, 'target')
    env0 = dict(os.environ, CARGO_TARGET_DIR=tgt, RUSTFLAGS='', CARGO_TERM_COLOR='never')  # plain stderr: `nocompile_answer`
    env0['RUSTUP_TOOLCHAIN'] = os.environ.get('CANDOR_GEN_TOOLCHAIN', 'stable')
    res = {}
    shutil.rmtree(os.path.join(scratch, 'work'), ignore_errors=True)
    shutil.rmtree(os.path.join(scratch, 'marks'), ignore_errors=True)
    for c in cs:
        cid = c['id']
        w = os.path.join(scratch, 'work', cid)
        if c.get('no_exec'):
            for p_ in c['probes']:
                res[(cid, p_['name'])] = 'n/a'
            continue
        if c.get('online') and not EXEC_ONLINE:
            # its dependencies are REGISTRY crates (the curated model's positive controls): built `--offline` only where the cargo
            # cache holds them. Not executed here; the recorded `exec` stands (re-measure with `--exec --online`)
            sys.stderr.write('ONLINE-ONLY %s: not executed (registry crates; pass --online)\n' % cid)
            continue
        shutil.copytree(os.path.join(FX, cid), w)
        if c.get('outside'):
            open(os.path.join(os.path.dirname(w), c['outside']['name']), 'w').write(c['outside']['text'])
        env = dict(env0)
        for k_, v_ in (c.get('exec_env') or {}).items():
            m_ = re.match(r'\{mark:(.+)\}$', v_)
            env[k_] = os.path.join(scratch, 'marks', '%s.%s' % (cid, m_.group(1))) if m_ else v_

        def build(dirp, name, extra=()):
            p = subprocess.run(['cargo', 'build', '--offline', '-q'] + list(extra), cwd=dirp, capture_output=True, text=True, env=env)
            return p

        def failure(p):
            """`NOCOMPILE(Exxxx)` for a cell whose meta says a rustc error is a RECORDED answer (macropath's must-not-compile cells), else
            BUILD-FAIL (a broken fixture). A lint error has no code: the first `error:` line stands in."""
            if not c.get('nocompile_ok'):
                return 'BUILD-FAIL'
            return nocompile_answer(p.stderr)

        runs = []   # (probe-name, binary-dir-name, bin crate name, argv probe)
        targets = [(w, 'cf_' + cid, [(p['name'], p['name']) for p in c['probes']])]
        ch = c.get('chain')
        if ch and ch['kind'] == 'consumer':
            targets.append((os.path.join(w, 'cons'), 'cons_' + cid, [(ch['consumer_probe'] + '@chained', ch['consumer_probe'])]))
        for dirp, bname, probes in targets:
            p = build(dirp, bname)
            if p.returncode != 0:
                for pn, _ in probes:
                    res[(cid, pn)] = failure(p)
                if not c.get('nocompile_ok'):
                    sys.stderr.write('BUILD FAIL %s\n%s\n' % (cid, p.stderr[-1500:]))
                else:
                    sys.stderr.write('NOCOMPILE %s: %s\n' % (cid, res[(cid, probes[0][0])]))
                if c.get('features'):
                    for pn, _ in probes:
                        res[(cid, pn + '+std')] = failure(p)
                continue
            if c.get('lib'):
                # a lib cell is BUILD-ONLY: its ground truth is "compiles" (the dependency's binding minted the fn the probe calls)
                for pn, _ in probes:
                    res[(cid, pn)] = 'builds'
                if c.get('features'):
                    p2 = build(dirp, bname, ['--features', ','.join(c['features'])])
                    for pn, _ in probes:
                        res[(cid, pn + '+std')] = 'builds' if p2.returncode == 0 else failure(p2)
                continue
            for pn, argv in probes:
                mark = os.path.join(scratch, 'marks', '%s.%s' % (cid, pn))
                os.makedirs(os.path.dirname(mark), exist_ok=True)
                if os.path.exists(mark):
                    os.remove(mark)
                r = subprocess.run([os.path.join(tgt, 'debug', bname), argv], env=dict(os.environ, MARK=mark), capture_output=True, text=True)
                if r.returncode != 0:
                    res[(cid, pn)] = 'RUN-FAIL'
                else:
                    res[(cid, pn)] = 'Fs' if os.path.exists(mark) else 'none'
        if ch and ch['kind'] in ('dep', 'twohop'):
            for p_ in c['probes']:
                res[(cid, p_['name'] + '@chained')] = res.get((cid, p_['name']), '?')
        if ch and ch['kind'] == 'cache-edit':
            # state A (pure, exec none) is the fixture as checked in; state B is the edit, built in a second copy
            w2 = w + '.B'
            shutil.copytree(w, w2)
            shutil.copy(os.path.join(w2, 'edit', ch['edit_file']), os.path.join(w2, 'src', ch['edit_file']))
            p = build(w2, 'cf_' + cid)
            pn = c['probes'][0]['name']
            mark = os.path.join(scratch, 'marks', '%s.%s.B' % (cid, pn))
            if os.path.exists(mark):
                os.remove(mark)
            if p.returncode == 0:
                subprocess.run([os.path.join(tgt, 'debug', 'cf_' + cid), pn], env=dict(os.environ, MARK=mark), capture_output=True)
            for tag in ('rescan', 'rescan-incr'):
                res[(cid, pn + '@' + tag)] = 'Fs' if os.path.exists(mark) else 'none'
                res[(cid, pn + '@' + tag + '.stateA')] = res.get((cid, pn), '?')
        # keep the shared target small
        shutil.rmtree(w, ignore_errors=True)
        shutil.rmtree(w + '.B', ignore_errors=True)
    return res


def load_expect():
    rows = {}
    order = []
    if os.path.exists(EXPECT):
        for l in open(EXPECT):
            if l.startswith('#') or not l.strip() or l.startswith('cell\tprobe\t'):
                continue
            p = l.rstrip('\n').split('\t')
            p += [''] * (len(COLS) - len(p))
            rows[(p[0], p[1])] = dict(zip(COLS, p))
            order.append((p[0], p[1]))
    return rows, order


def save_expect(rows, order):
    with open(EXPECT, 'w') as f:
        f.write('# soundness/cfgtwin/expect.tsv — recorded by run.py (--record / --exec --record). Empty = not recorded (cand is filled by the fix lanes).\n')
        f.write('\t'.join(COLS) + '\n')
        for k in sorted(set(order) | set(rows), key=lambda x: (x[0], x[1])):
            f.write('\t'.join(rows[k].get(c, '') for c in COLS) + '\n')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('binary', nargs='?')
    ap.add_argument('--col', default='cand', choices=['pub', 'main', 'cand'])
    ap.add_argument('--cells', default='')
    ap.add_argument('--gates', action='store_true')
    ap.add_argument('--record', action='store_true')
    ap.add_argument('--exec', action='store_true', help='rebuild + run every fixture and compare/record the exec column')
    ap.add_argument('--keep', action='store_true')
    ap.add_argument('--selftest', action='store_true', help="the reader's calibration (no binary needed)")
    ap.add_argument('--jobs', type=int, default=3)
    ap.add_argument('--typer', default='', help='candor-rust-typer binary: also measure the TYPED arm (candor-scan --typer-oracle), recorded in the typed / gate_typed columns')
    ap.add_argument('--strict', action='store_true', help='an XFAIL (a reading below the probe\'s required one) fails the run')
    ap.add_argument('--online', action='store_true', help='with --exec: also build and run the cells whose dependencies are registry crates (cell.json "online"), offline from the local cargo cache')
    ap.add_argument('--dump', default='', help='write the measured rows (effects, unknownWhy, invisible, dispatchesOn) to this JSON file')
    a = ap.parse_args()
    if a.selftest:
        return selftest()
    cs = cells(a.cells)
    scratch = os.environ.get('CFGTWIN_SCRATCH') or tempfile.mkdtemp(prefix='cfgtwin-run-')
    os.makedirs(scratch, exist_ok=True)
    exp, order = load_expect()
    bad = 0
    try:
        if a.exec:
            global EXEC_ONLINE
            EXEC_ONLINE = a.online
            truth = exec_truth(cs, scratch)
            for (cid, pn), v in sorted(truth.items()):
                r = exp.setdefault((cid, pn), {'cell': cid, 'probe': pn})
                order.append((cid, pn))
                if a.record:
                    r['exec'] = v
                elif r.get('exec') and r['exec'] != v:
                    print('EXEC DIFF %s %s: expect %s, measured %s' % (cid, pn, r['exec'], v)); bad += 1
                if v in ('BUILD-FAIL', 'RUN-FAIL'):  # NOCOMPILE(..) and `builds` are recorded answers
                    print('BROKEN FIXTURE %s %s: %s' % (cid, pn, v)); bad += 1
            if a.record:
                save_expect(exp, order)
            print('exec: %d probes measured, %d problem(s)' % (len(truth), bad))
            return 1 if bad else 0
        if not a.binary:
            ap.error('a candor-scan binary is required (or --exec)')
        binp = os.path.abspath(a.binary)
        assert os.access(binp, os.X_OK), binp
        typer = os.path.abspath(a.typer) if a.typer else None
        if typer:
            assert os.access(typer, os.X_OK), typer
        arms = [(a.col, None)] + ([('typed', typer)] if typer else [])
        meas = {}
        with cf.ThreadPoolExecutor(a.jobs) as ex:
            futs = {(col, c['id']): ex.submit(measure_cell, binp, c, scratch, a.gates, ty) for col, ty in arms for c in cs}
            for (col, cid), f in futs.items():
                meas.setdefault(cid, {})[col] = f.result()
        unrec = xf = 0
        meta = {c['id']: {p['name']: p for p in c['probes']} for c in cs}
        for cid in sorted(meas):
            names = []
            for col, _ in arms:
                for pn, _, _ in meas[cid][col]:
                    if pn not in names:
                        names.append(pn)
            for pn in names:
                r = exp.setdefault((cid, pn), {'cell': cid, 'probe': pn})
                order.append((cid, pn))
                ex_ = r.get('exec', '')
                line = '%-12s %-26s exec=%-4s' % (cid, pn, ex_ or '?')
                states = []
                pm = meta[cid].get(pn.split('@')[0], {})
                chained_cell = any(x.endswith('@chained') for x in names)
                for col, _ in arms:
                    hit = [(rd_full, g) for n_, rd_full, g in meas[cid][col] if n_ == pn]
                    if not hit:
                        continue
                    rd_full, g = hit[0]
                    rd, _, note = rd_full.partition(' ')    # the reading is the first token; the rest is an annotation, never recorded
                    if a.record:
                        r[col] = rd
                        if a.gates:
                            r['gate_' + col] = g
                    rec = r.get(col, '')
                    state = 'OK' if rec == rd else ('UNRECORDED' if rec == '' else 'DIFF(expect %s)' % rec)
                    grec = r.get('gate_' + col, '')
                    if g and grec and g != grec and not state.startswith('DIFF'):
                        state = 'DIFF(gate expect %s)' % grec
                    if state.startswith('DIFF'):
                        bad += 1
                    if state == 'UNRECORDED':
                        unrec += 1
                    req = pm.get('req_typed' if col == 'typed' else 'req', '')
                    binds = pm.get('binds', 'both')
                    judged = req and (binds == 'both' or (binds == 'H') == (col != 'typed')) and (pn.endswith('@chained') or not chained_cell)
                    if judged and not satisfies(rd, req):
                        state += ' XFAIL(req %s)' % req
                        xf += 1
                        if a.strict:
                            bad += 1
                    line += ' | %s=%s %s %s%s' % (col, rd, ('gate=' + g) if g else '', state, (' ' + note if note else ''))
                print(line)
        if a.dump:
            json.dump({'%s|%s|%s' % k: v for k, v in sorted(DUMP.items())}, open(a.dump, 'w'), indent=1, sort_keys=True)
        if a.record:
            save_expect(exp, order)
        print('cfgtwin: %d probe rows, %d differ from expect.tsv[%s%s], %d unrecorded, %d XFAIL (below the required reading)' % (sum(len(v) for m in meas.values() for v in m.values()), bad, a.col, '+typed' if typer else '', unrec, xf))
        return 1 if bad else 0
    finally:
        if not a.keep and not os.environ.get('CFGTWIN_SCRATCH'):
            shutil.rmtree(scratch, ignore_errors=True)


if __name__ == '__main__':
    sys.exit(main())
