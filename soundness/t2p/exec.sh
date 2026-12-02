#!/bin/sh
# exec.sh -- the T2p matrix's EXECUTED ground truth, as a step SEPARATE from any candor scan. Cargo builds each fixture (its own proc macros and
# build.rs run: that is cargo building the fixture for its author, never candor scanning it) and the runner runs every probe with $MARK set:
# `Fs` = the marker file appeared, `none` = it did not. Output: soundness/t2p/exec-ground-truth.tsv (cell, probe, exec).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
python3 "$here/../cfgtwin/run.py" --exec --record --cells 't2p_*'
python3 - "$here" <<'PY'
import sys
here = sys.argv[1]
rows = []
for l in open(here + '/../cfgtwin/expect.tsv'):
    p = l.rstrip('\n').split('\t')
    if p[0].startswith('t2p_') and '@' not in p[1]:
        rows.append((p[0], p[1], p[2]))
open(here + '/exec-ground-truth.tsv', 'w').write('cell\tprobe\texec\n' + ''.join('%s\t%s\t%s\n' % r for r in sorted(rows)))
PY
