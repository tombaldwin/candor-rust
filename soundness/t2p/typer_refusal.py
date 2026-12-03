#!/usr/bin/env python3
"""typer_refusal.py — SOUNDNESS R2157's acceptance: over EVERY T2p matrix cell (soundness/cfgtwin/fx/t2p_*), wherever the default
(hand) arm hedges a probe, the typer's hand-off must REFUSE the site the hedge stands on. T2b's removal reads the typer's answers
(rust-real-typer-design §1.3, conditions 1 and 6); a hedge whose site the typer answers `resolved` is one T2b could withdraw, so the
typer's own macro detector must be at least as wide as the hand arm's.

    python3 soundness/t2p/typer_refusal.py --typer BIN                       # check: recompute the typer column, diff typer-refusal.tsv
    python3 soundness/t2p/typer_refusal.py --typer BIN --scan BIN --record   # re-measure the hand arm too and rewrite the table

What is held constant: the fixture bytes (read-only), one `candor-rust-typer run <tree> --offline` per tree (cfgtwin/run.py's own
`handoff`), the hand arm by cfgtwin/run.py's own `scan` (fresh cache per tree, default flags, chained the way the matrix chains it).

Per hedged probe the ORIGIN units are the ones whose row carries the hedge DIRECTLY (the probe itself when it does; else every unit
reachable over `calls` that does). Each origin is mapped to the typer's declaration by its `loc`, and its sites (caller = that
declaration) are judged; a reason naming a member (`may implement `go``, ``hidden` may be an item`) narrows to the sites whose text
names it. Verdicts, strongest first:
  REFUSE-PM      a site answers NotTyped(ProcMacro) in some configuration, or the declaration carries `attr_proc_macro`
  REFUSE         a site answers NotTyped for another reason (Unresolved, DepMissing, BuildScriptOutput, SourceUnreadable, ...)
  OPEN-SET       every site resolves, one to a trait declaration whose impl set is `closed: false` (T2b condition 6 refuses it)
  MODEL-EDGE     the hedge is a destructor (drop glue): a model edge, outside every typer answer and every removal (condition 3)
  NO-SITE        the origin has no typer site and no attribute record (nothing a typer answer could license)
  TYPED          every judged site resolves to a definite, closed answer: a FINDING (T2b could withdraw this hedge)
  NO-DECL        the origin maps to no typer declaration (a dependency unit, a union row)
The check fails on a TYPED row unless the table explains it (`note` column non-empty, starting `FINDING:`), and on any row whose
recomputed typer verdict differs from the recorded one (a changed DETAIL alone is printed, not failed: it names crates the host's
registry may or may not hold). Each unhedged probe is recorded too, and a VACUITY CONTROL is required:
at least one probe with no macro anywhere near it must read TYPED (the detector can say "typed")."""
import argparse
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TSV = os.path.join(HERE, 'typer-refusal.tsv')
spec = importlib.util.spec_from_file_location('cfgtwin_run', os.path.join(HERE, '..', 'cfgtwin', 'run.py'))
R = importlib.util.module_from_spec(spec)
spec.loader.exec_module(R)
COLS = ['cell', 'probe', 'hand', 'hand_class', 'origins', 'typer', 'typer_detail', 'note']
RANK = ['REFUSE-PM', 'REFUSE', 'OPEN-SET', 'MODEL-EDGE', 'NO-SITE', 'NO-DECL', 'TYPED']


def reason_class(w):
    if 'Drop` impl' in w:
        return 'drop'
    if w.startswith('macro:'):
        return 'macro'
    if w.startswith('dispatch:'):
        return 'dispatch'
    if 'body-level glob' in w:
        return 'glob'
    return 'other'


def origins(rows, row, name):
    """the units carrying the probe's hedge directly: (fn, loc, reasons)"""
    if row is None:
        return []
    if 'Unknown' in (row.get('direct') or []):
        return [(name, row.get('loc'), row.get('unknownWhy') or [])]
    out, seen, todo = [], {name}, list(row.get('calls') or [])
    while todo:
        c = todo.pop(0)
        if c in seen:
            continue
        seen.add(c)
        r = R.find(rows, c)
        if r is None:
            continue
        if 'Unknown' in (r.get('direct') or []):
            out.append((c, r.get('loc'), r.get('unknownWhy') or []))
        elif 'Unknown' in (r.get('inferred') or []):
            todo.extend(r.get('calls') or [])
    return out


def offset(tree, loc):
    f, line, col = loc.rsplit(':', 2)
    data = open(os.path.join(tree, f), 'rb').read().split(b'\n')
    return f, sum(len(x) + 1 for x in data[:int(line) - 1]) + len(data[int(line) - 1].decode()[:int(col) - 1].encode())


def judge_site(s):
    """(verdict, detail) of one site over every configuration that compiled it"""
    ans = [b for b in s['answers'].values() if not (b.get('r') == 'not-typed' and b.get('why') == 'InactiveCfg')]
    if not ans:
        return 'REFUSE', 'InactiveCfg'
    pm = [b for b in ans if b.get('r') == 'not-typed' and b.get('why') == 'ProcMacro']
    if pm:
        return 'REFUSE-PM', 'ProcMacro/%s:%s' % (pm[0].get('kind'), pm[0].get('detail'))
    nt = [b for b in ans if b.get('r') == 'not-typed']
    if nt:
        return 'REFUSE', '%s:%s' % (nt[0].get('why'), nt[0].get('detail'))
    op = [b for b in ans if b.get('r') == 'resolved' and b.get('impl_set_closed') is False]
    if op:
        return 'OPEN-SET', 'open:%s' % op[0].get('callee')
    if all(b.get('r') == 'compiled-no-reference' for b in ans):
        return 'TYPED', 'ctor'
    return 'TYPED', 'resolved:%s' % next((b.get('callee') for b in ans if b.get('r') == 'resolved'), '?')


def origin_tag(reasons):
    """what of an origin's reasons the judgement needs, kept in the table: `DROP` (every reason a destructor hedge), or the members
    the reasons name (`may implement `go``, ``hidden` may be an item`), comma-joined"""
    if reasons and all(reason_class(w) == 'drop' for w in reasons):
        return 'DROP'
    members = set()
    for w in reasons:
        m = re.search(r'may implement `([a-z_][A-Za-z0-9_]*)`', w) or re.search(r'^\w+:`([a-z_][A-Za-z0-9_]*)` may (?:be|resolve)', w)
        if m:
            members.add(m.group(1))
    return ','.join(sorted(members))


def judge_origin(tree, h, fn, loc, tag):
    if tag == 'DROP':
        return 'MODEL-EDGE', 'drop glue'
    if not loc:
        return 'NO-DECL', fn
    f, off = offset(tree, loc)
    cands = []
    for d in h['decls']:
        df, rng = d['at'].rsplit(':', 1)
        a, b = map(int, rng.split('-'))
        if df == f and a <= off < b:
            cands.append((b - a, d))
    if not cands:
        return 'NO-DECL', '%s@%s' % (fn, loc)
    d = min(cands, key=lambda x: x[0])[1]
    if d.get('attr_proc_macro'):
        return 'REFUSE-PM', 'decl attr_proc_macro:%s' % d['attr_proc_macro']
    sites = [s for s in h['sites'] if s['caller'] == d['at']]
    members = [m for m in tag.split(',') if m]
    if members:
        src = open(os.path.join(tree, f), 'rb').read()
        named = [s for s in sites if any(re.search(rb'\b' + m.encode() + rb'\b', src[s['start']:s['end']]) for m in members)]
        if named:
            sites = named
    if not sites:
        return 'NO-SITE', 'no site in %s' % fn
    vs = [judge_site(s) for s in sites]
    best = min(vs, key=lambda v: RANK.index(v[0]))
    if best[0] == 'TYPED' or all(v[0] != 'TYPED' for v in vs):
        return best
    # a refusal on one site beside a TYPED one the reason names: the TYPED one is what a removal could read
    typed = [v for v in vs if v[0] == 'TYPED']
    return best[0], '%s; also %d typed (%s)' % (best[1], len(typed), typed[0][1])


def locked(d, scratch, cid):
    """The typer reads a COPY of the cell with a Cargo.lock generated offline (fixture setup, as acceptance.py's `lockgen` does; the
    fixtures carry none, so the typer would plan them members-only and answer every unresolved name `DepMissing`, a refusal that
    would hide whether the macro detector fired, and a state T2b condition 5 never removes from anyway). A cell whose lock cannot be
    generated offline (a registry dependency) is read members-only, as it is."""
    dst = os.path.join(scratch, cid + '.locked')
    shutil.rmtree(dst, ignore_errors=True)
    shutil.copytree(d, dst, ignore=shutil.ignore_patterns('target'))
    if not os.path.exists(os.path.join(dst, 'Cargo.lock')):
        tc = os.environ.get('CANDOR_TYPER_TEST_TOOLCHAIN', '1.99.1')
        subprocess.run(['cargo', '+' + tc, 'generate-lockfile', '--offline', '--manifest-path', os.path.join(dst, 'Cargo.toml')],
                       capture_output=True, text=True)
    return dst


def measure(a, scratch):
    rows_out = []
    for c in R.cells('t2p_*'):
        cid = c['id']
        d = R.stage(c, scratch, cid) if c.get('outside') else os.path.join(R.FX, cid)
        h = R.handoff(a.typer, locked(d, scratch, cid), scratch)
        hj = json.load(open(h)) if h else None
        hand = {}
        if a.record:
            _, rows = R.scan(a.scan, d, scratch, cid)
            for p in c['probes']:
                hand[p['name']] = (rows, R.find(rows, p['name']))
            ch = c.get('chain')
            if ch and ch['kind'] == 'dep':
                R.scan(a.scan, os.path.join(d, ch['dep_dir']), scratch, cid + '.dep')
                reps = [os.path.join(scratch, cid + '.dep', x) for x in os.listdir(os.path.join(scratch, cid + '.dep')) if x.endswith('.scan.json')]
                _, crows = R.scan(a.scan, d, scratch, cid + '.chained', {'CANDOR_DEPS': os.pathsep.join(reps)})
                for p in c['probes']:
                    hand[p['name'] + '@chained'] = (crows, R.find(crows, p['name']))
        else:
            for p in c['probes']:
                hand[p['name']] = None
            if c.get('chain') and c['chain']['kind'] == 'dep':
                for p in c['probes']:
                    hand[p['name'] + '@chained'] = None
        for name, v in hand.items():
            rows_out.append((cid, name, d, hj, v))
    return rows_out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--typer', required=True)
    ap.add_argument('--scan', default='')
    ap.add_argument('--record', action='store_true')
    ap.add_argument('--keep', default='', help='scratch dir to use and keep')
    a = ap.parse_args()
    a.typer = os.path.abspath(a.typer)
    if a.record:
        assert a.scan, '--record needs --scan'
        a.scan = os.path.abspath(a.scan)
    scratch = a.keep or tempfile.mkdtemp(prefix='typer-refusal-')
    os.makedirs(scratch, exist_ok=True)
    old = {}
    if os.path.exists(TSV):
        lines = open(TSV).read().splitlines()
        hdr = lines[0].split('\t')
        for ln in lines[1:]:
            r = dict(zip(hdr, ln.split('\t')))
            old[(r['cell'], r['probe'])] = r
    out, bad = [], 0
    for cid, name, d, hj, v in measure(a, scratch):
        if a.record:
            rows, row = v
            rd = R.reading(row)
            hedged = 'U' in rd
            org = origins(rows, row, name.split('@')[0]) if hedged else []
            cls = ','.join(sorted({reason_class(w) for _, _, ws in org for w in ws})) or ('inherited' if hedged else '-')
            prev = old.get((cid, name), {})
            rec = {'cell': cid, 'probe': name, 'hand': rd, 'hand_class': cls,
                   'origins': ';'.join('%s@%s#%s' % (fn, loc, origin_tag(ws)) for fn, loc, ws in org) or '-',
                   'note': prev.get('note', '')}
        else:
            rec = dict(old.get((cid, name)) or {})
            if not rec:
                print('UNRECORDED %s %s (re-run with --record)' % (cid, name))
                bad += 1
                continue
        if rec['hand'].find('U') < 0 or rec['origins'] == '-':
            # an unhedged probe: judge the probe's own sites (the vacuity control reads here)
            verdict = ('NOHANDOFF', '') if hj is None else probe_sites(d, hj, name.split('@')[0])
        elif hj is None:
            verdict = ('NOHANDOFF', '')
        else:
            vs = []
            for o in rec['origins'].split(';'):
                fn, _, rest = o.partition('@')
                loc, _, tag = rest.partition('#')
                vs.append(judge_origin(d, hj, fn, loc if loc != 'None' else None, tag))
            # the WEAKEST origin decides: every origin must refuse
            verdict = max(vs, key=lambda v: RANK.index(v[0]))
        rec['typer'], rec['typer_detail'] = verdict
        if not a.record:
            was = old[(cid, name)]
            if was['typer'] != verdict[0]:
                print('DIFFER %s %s: recorded %s (%s), measured %s (%s)' % (cid, name, was['typer'], was['typer_detail'], verdict[0], verdict[1]))
                bad += 1
            elif was['typer_detail'] != verdict[1]:
                # the verdict holds; the detail names crates and paths that differ with what the host's registry holds (a cell
                # with a registry dependency is typed members-only where its sources are absent), so it is reported, not judged
                print('detail %s %s: recorded %s, measured %s' % (cid, name, was['typer_detail'], verdict[1]))
        out.append(rec)
    hedged = [r for r in out if 'U' in r['hand'] and r['origins'] != '-']
    typed = [r for r in hedged if r['typer'] == 'TYPED']
    for r in typed:
        if not r['note'].startswith('FINDING:'):
            print('TYPED-UNEXPLAINED %s %s: hand %s (%s), typer %s' % (r['cell'], r['probe'], r['hand'], r['hand_class'], r['typer_detail']))
            bad += 1
    ctl = [r for r in out if r['probe'] in VACUITY and r['typer'] == 'TYPED']
    if len(ctl) != len(VACUITY):
        print('VACUITY: the no-macro controls %s must read TYPED; got %s' % (sorted(VACUITY), sorted((r['probe'], r['typer']) for r in out if r['probe'] in VACUITY)))
        bad += 1
    from collections import Counter
    print('typer-refusal: %d probe rows, %d hedged by the hand arm: %s; %d TYPED (%d explained); vacuity controls %d/%d TYPED' % (
        len(out), len(hedged), dict(Counter(r['typer'] for r in hedged)), len(typed), len(typed) - sum(1 for r in typed if not r['note'].startswith('FINDING:')),
        len(ctl), len(VACUITY)))
    if a.record:
        with open(TSV, 'w') as f:
            f.write('\t'.join(COLS) + '\n')
            for r in out:
                f.write('\t'.join(str(r.get(k, '')) for k in COLS) + '\n')
        print('recorded %s' % os.path.relpath(TSV))
        return 0
    print('typer-refusal: %d failure(s)' % bad)
    return 1 if bad else 0


# probes with no proc macro on any path to them, in cells whose crate holds none either: the typer must TYPE them, or a detector that
# refuses everything would pass this check vacuously
# (`t2p_fle_macro_rules_ctl` sits in a crate the attribute `#[pm::register]` opens: a std callee stays typed there, so the crate-wide
# opening refuses only what a macro could have supplied; the two `_glob_ctl` probes write the same glob over a module holding only
# `#[derive(Debug)]`, so the glob rule is shown to key on the macro, not on the glob)
VACUITY = {'t2p_fle_macro_rules_ctl', 't2p_bsc_cfgmacro_e', 't2p_bsc_arm_e', 't2p_ch_live_ctl', 't2p_dv_glob_ctl', 't2p_atm_glob_ctl'}


def probe_sites(tree, h, name):
    """an unhedged probe: the verdict over its own declaration's sites (the probe fn is found by name in the decl paths)"""
    ds = [d for d in h['decls'] if d['path'].split('::')[-1] == name and not d['at'].startswith(('fxdep', 'dep:', 'sysroot:'))]
    if not ds:
        return ('NO-DECL', name)
    d = ds[0]
    if d.get('attr_proc_macro'):
        return ('REFUSE-PM', 'decl attr_proc_macro:%s' % d['attr_proc_macro'])
    sites = [s for s in h['sites'] if s['caller'] == d['at']]
    if not sites:
        return ('NO-SITE', 'no site')
    vs = [judge_site(s) for s in sites]
    return min(vs, key=lambda v: RANK.index(v[0]))


if __name__ == '__main__':
    sys.exit(main())
