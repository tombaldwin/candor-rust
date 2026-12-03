#!/usr/bin/env python3
"""author.py -- writes the T2p attack matrix (ATTACK-MATRIX.md section 2) as hand-written cfgtwin cells.

    python3 soundness/t2p/author.py            # (re)write soundness/cfgtwin/handwritten/t2p_*/  (then: python3 soundness/cfgtwin/gen.py)
    python3 soundness/t2p/author.py --check    # write to a temp dir and diff against the checked-in handwritten/t2p_* trees

The proc-macro vocabulary is the MASTER crate soundness/t2p/fxdep_t2p_pm (copied into every cell that uses it).
Every cell is a BIN crate `cf_<cell>` whose `main` dispatches argv[1] to one probe, so a marker file written (or not) under $MARK
is that probe's executed ground truth (`run.py --exec`). Probe names are the matrix's cell names, unique; every `_e` cell has a
pure twin `_p` (or `_q`) with its own unique macro/type names, and the controls are named `_ctl`.

Per probe, cell.json carries what the runner needs to judge it:
  req / req_typed   the matrix's REQUIRED reading on the default / typed arm (tokens: P pure, U Unknown-or-charged, E charged,
                    K keyed `[]`, I invisible `[]`; `|` separates alternatives; see run.py `satisfies`)
  binds             which arm the requirement binds: both | H | T
  floor             a release-bar floor item (an executed effect silent on BOTH arms on main today)
  sect              the matrix section

NOT BUILT HERE (FINAL TIER: they need the real registry crates, so network): ATTACK-MATRIX 2.8 `t2p_id_rename_ok_ctl`, `t2p_id_git_https_e`,
`t2p_id_range_lo_e`, `t2p_id_facade_ctl`, `t2p_id_two_versions_e` and the vendor VACUITY control (the same tree without the vendor directory);
`t2p_id_range_hi_ctl` (a unit test over the identity key function, which does not exist on main); every 2.9 helper cell `t2p_hd_*` (serde, tracing,
thiserror, pin_project, tokio, async_trait: the model's entries do not exist on main, and the cells need the real crates); and the lane-level
instruments of 2.10 (`t2p_ch_lower_ctl` = bin/corpus-chained-judge.py, `t2p_c3_seed`, `t2p_gate_flip`, `t2p_default_bytes`). The hermetic identity seeds
(`t2p_id_path_e`, `t2p_id_rename_bad_e`, `t2p_id_patch_e`, `t2p_id_git_file_e`, `t2p_id_vendor_e`) are built here and read DECLINE trivially on main
(there is no model yet), which is exactly why they are pins for the lane that adds one.
"""
import json
import os
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PM = os.path.join(HERE, 'fxdep_t2p_pm')
OUT_REL = os.path.join('..', 'cfgtwin', 'handwritten')
EFF = '::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap();'
PMC = 'fxdep_t2p_pm'
HDR = '#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]\n'

CELLS = {}


def probe(name, call, kind='e', req=None, req_t=None, binds='both', floor=False, sect='', unch=None):
    """kind: e effectful, q pure twin, c control.  call: the dispatcher's statement (None -> `name()`)."""
    if req is None:
        req = 'N' if kind == 'q' else 'U'
    return dict(name=name, call=call if call is not None else name + '()', kind=kind, req=req, req_typed=req_t or req,
                binds=binds, floor=floor, sect=sect)


def cell(cid, src, probes, note, pm=True, features=None, build_rs=None, extra=None, chain=None, deps_extra=None, toml_extra='',
         exec_env=None, no_exec=False, nocompile=False, outside=None, dep_files=None, consumer_main=None):
    CELLS[cid] = dict(id=cid, src=src, probes=probes, note=note, pm=pm, features=features, build_rs=build_rs, extra=extra or {},
                      chain=chain, deps_extra=deps_extra or {}, toml_extra=toml_extra, exec_env=exec_env, no_exec=no_exec,
                      nocompile=nocompile, outside=outside, dep_files=dep_files or {})


# =================================================================================================================== 2.1
PRE_GO = 'pub trait Go { fn go(&self); }\n'
cell('t2p_dv', HDR + PRE_GO + f'''
#[derive({PMC}::Loud)] pub struct A1;   #[derive({PMC}::Quiet)] pub struct Q1;
#[derive({PMC}::Loud)] pub struct A2;   #[derive({PMC}::Quiet)] pub struct Q2;
#[derive({PMC}::Loud)] pub struct A3;   #[derive({PMC}::Quiet)] pub struct Q3;
#[derive({PMC}::LoudDrop)] pub struct D1;  #[derive({PMC}::QuietDrop)] pub struct DQ1;
#[derive({PMC}::LoudDrop)] pub struct D2;  #[derive({PMC}::QuietDrop)] pub struct DQ2;
#[derive({PMC}::LoudDrop)] pub struct D3;  #[derive({PMC}::QuietDrop)] pub struct DQ3;
pub fn t2p_dv_meth_e(a: &A1) {{ a.go() }}
pub fn t2p_dv_meth_p(q: &Q1) {{ q.go() }}
pub fn t2p_dv_ufcs_e(a: &A2) {{ <A2 as Go>::go(a) }}
pub fn t2p_dv_ufcs_p(q: &Q2) {{ <Q2 as Go>::go(q) }}
pub fn t2p_dv_path_e(a: &A3) {{ A3::go(a) }}
pub fn t2p_dv_path_p(q: &Q3) {{ Q3::go(q) }}
pub fn t2p_dv_type_e(a: D1) {{}}
pub fn t2p_dv_type_p(a: DQ1) {{}}
pub fn t2p_dv_type_let_e() {{ let _ = D2; }}
pub fn t2p_dv_type_let_p() {{ let _ = DQ2; }}
pub fn t2p_dv_type_vec_e(v: Vec<D3>) {{}}
pub fn t2p_dv_type_vec_p(v: Vec<DQ3>) {{}}
''', [
    probe('t2p_dv_meth_e', 't2p_dv_meth_e(&A1)', sect='2.1'), probe('t2p_dv_meth_p', 't2p_dv_meth_p(&Q1)', 'q', sect='2.1'),
    probe('t2p_dv_ufcs_e', 't2p_dv_ufcs_e(&A2)', floor=True, sect='2.1'), probe('t2p_dv_ufcs_p', 't2p_dv_ufcs_p(&Q2)', 'q', sect='2.1'),
    probe('t2p_dv_path_e', 't2p_dv_path_e(&A3)', floor=True, sect='2.1'), probe('t2p_dv_path_p', 't2p_dv_path_p(&Q3)', 'q', sect='2.1'),
    probe('t2p_dv_type_e', 't2p_dv_type_e(D1)', floor=True, sect='2.1'), probe('t2p_dv_type_p', 't2p_dv_type_p(DQ1)', 'q', sect='2.1'),
    probe('t2p_dv_type_let_e', None, floor=True, sect='2.1'), probe('t2p_dv_type_let_p', None, 'q', sect='2.1'),
    probe('t2p_dv_type_vec_e', 't2p_dv_type_vec_e(vec![D3])', floor=True, sect='2.1'),
    probe('t2p_dv_type_vec_p', 't2p_dv_type_vec_p(vec![DQ3])', 'q', sect='2.1'),
], 'T2p 2.1: a derive that implements the SAME-named trait; method / UFCS / path / drop-glue (type position) spellings, one pure twin each')

cell('t2p_dvg', HDR + PRE_GO + 'pub trait Gq { fn gq(&self); }\n' + f'''
pub struct PL; impl Go for PL {{ fn go(&self) {{}} }}
pub struct PQ; impl Gq for PQ {{ fn gq(&self) {{}} }}
#[derive({PMC}::Go)] pub struct A;   #[derive({PMC}::Gq)] pub struct Q;
pub fn g<T: Go>(t: &T) {{ t.go() }}
pub fn gq<T: Gq>(t: &T) {{ t.gq() }}
pub fn t2p_dv_gen_e(a: &A) {{ g(a) }}
pub fn t2p_dv_gen_p(q: &Q) {{ gq(q) }}
pub fn t2p_dv_dyn_e(a: &A) {{ let d: &dyn Go = a; d.go() }}
pub fn t2p_dv_dyn_p(q: &Q) {{ let d: &dyn Gq = q; d.gq() }}
''', [
    probe('t2p_dv_gen_e', 't2p_dv_gen_e(&A)', sect='2.1'), probe('t2p_dv_gen_p', 't2p_dv_gen_p(&Q)', 'q', sect='2.1'),
    probe('t2p_dv_dyn_e', 't2p_dv_dyn_e(&A)', sect='2.1'), probe('t2p_dv_dyn_p', 't2p_dv_dyn_p(&Q)', 'q', sect='2.1'),
], 'T2p 2.1: the derive NAMES the trait (derive Go -> impl Go), so the R828 hold applies (the control for 2.2); generic and dyn spellings beside a visible pure implementor')

cell('t2p_dvgn', HDR + PRE_GO + f'''
#[derive({PMC}::Go)] pub struct A;
pub fn g<T: Go>(t: &T) {{ t.go() }}
pub fn t2p_dv_gen_nopl_e(a: &A) {{ g(a) }}
pub fn t2p_dv_dyn_nopl_e(a: &A) {{ let d: &dyn Go = a; d.go() }}
''', [
    probe('t2p_dv_gen_nopl_e', 't2p_dv_gen_nopl_e(&A)', sect='2.1'), probe('t2p_dv_dyn_nopl_e', 't2p_dv_dyn_nopl_e(&A)', sect='2.1'),
], 'T2p 2.1 toggle: as t2p_dvg but with NO visible pure implementor (the I1 pmapp shape, where the R828 hold fires): isolates what the visible pure implementor changes')

# =================================================================================================================== 2.2
PRE_SNEAK = 'pub trait Sneak { fn sneak(&self); }\npub trait Calm { fn calm(&self) -> u8; }\n'
cell('t2p_dvo', HDR + PRE_SNEAK + f'''
pub struct PS; impl Sneak for PS {{ fn sneak(&self) {{}} }}
pub struct PC; impl Calm for PC {{ fn calm(&self) -> u8 {{ 1 }} }}
#[derive({PMC}::Other)] pub struct C1;   #[derive({PMC}::Other2)] pub struct Q1;
#[derive({PMC}::Other)] pub struct C2;   #[derive({PMC}::Other2)] pub struct Q2;
#[derive({PMC}::Other)] pub struct C3;   #[derive({PMC}::Other2)] pub struct Q3;
#[derive({PMC}::Other)] pub struct C4;   #[derive({PMC}::Other2)] pub struct Q4;
#[derive({PMC}::Other)] pub struct C5;   #[derive({PMC}::Other2)] pub struct Q5;
pub fn t2p_dvo_meth_e(c: &C1) {{ c.sneak() }}
pub fn t2p_dvo_meth_p(q: &Q1) -> u8 {{ q.calm() }}
pub fn t2p_dvo_ufcs_e(c: &C2) {{ <C2 as Sneak>::sneak(c) }}
pub fn t2p_dvo_ufcs_p(q: &Q2) -> u8 {{ <Q2 as Calm>::calm(q) }}
pub fn t2p_dvo_gen_s<T: Sneak>(t: &T) {{ t.sneak() }}
pub fn t2p_dvo_gen_e(c: &C3) {{ t2p_dvo_gen_s(c) }}
pub fn t2p_dvo_gen_q<T: Calm>(t: &T) -> u8 {{ t.calm() }}
pub fn t2p_dvo_gen_p(q: &Q3) -> u8 {{ t2p_dvo_gen_q(q) }}
pub fn t2p_dvo_dyn_e(c: &C4) {{ let d: &dyn Sneak = c; d.sneak() }}
pub fn t2p_dvo_dyn_p(q: &Q4) -> u8 {{ let d: &dyn Calm = q; d.calm() }}
pub fn t2p_dvo_impltrait_s(t: &impl Sneak) {{ t.sneak() }}
pub fn t2p_dvo_impltrait_e(c: &C5) {{ t2p_dvo_impltrait_s(c) }}
pub fn t2p_dvo_impltrait_q(t: &impl Calm) -> u8 {{ t.calm() }}
pub fn t2p_dvo_impltrait_p(q: &Q5) -> u8 {{ t2p_dvo_impltrait_q(q) }}
''', [
    probe('t2p_dvo_meth_e', 't2p_dvo_meth_e(&C1)', sect='2.2'), probe('t2p_dvo_meth_p', 't2p_dvo_meth_p(&Q1)', 'q', sect='2.2'),
    probe('t2p_dvo_ufcs_e', 't2p_dvo_ufcs_e(&C2)', floor=True, sect='2.2'), probe('t2p_dvo_ufcs_p', 't2p_dvo_ufcs_p(&Q2)', 'q', sect='2.2'),
    probe('t2p_dvo_gen_s', 't2p_dvo_gen_s(&C3)', floor=True, sect='2.2'),
    probe('t2p_dvo_gen_e', 't2p_dvo_gen_e(&C3)', floor=True, sect='2.2'), probe('t2p_dvo_gen_p', 't2p_dvo_gen_p(&Q3)', 'q', sect='2.2'),
    probe('t2p_dvo_dyn_e', 't2p_dvo_dyn_e(&C4)', floor=True, sect='2.2'), probe('t2p_dvo_dyn_p', 't2p_dvo_dyn_p(&Q4)', 'q', sect='2.2'),
    probe('t2p_dvo_impltrait_s', 't2p_dvo_impltrait_s(&C5)', floor=True, sect='2.2'),
    probe('t2p_dvo_impltrait_e', 't2p_dvo_impltrait_e(&C5)', floor=True, sect='2.2'),
    probe('t2p_dvo_impltrait_p', 't2p_dvo_impltrait_p(&Q5)', 'q', sect='2.2'),
], "T2p 2.2: a derive whose NAME is not the trait (R1804 in-crate); beside a pure visible implementor; generic / dyn / impl-Trait spellings")

cell('t2p_dvoc', HDR + PRE_SNEAK + '''
pub struct PS; impl Sneak for PS { fn sneak(&self) {} }
#[derive(Debug)] pub struct C;
pub fn t2p_dvo_closed_s<T: Sneak>(t: &T) { t.sneak() }
pub fn t2p_dvo_closed_ctl(p: &PS) { t2p_dvo_closed_s(p) }
''', [
    probe('t2p_dvo_closed_s', 't2p_dvo_closed_s(&PS)', 'c', req='P|K', sect='2.2'),
    probe('t2p_dvo_closed_ctl', 't2p_dvo_closed_ctl(&PS)', 'c', req='P|K', sect='2.2'),
], "T2p 2.2 vacuity control: the same shape as t2p_dvo_gen_e with only #[derive(Debug)] and PS the only implementor; must NOT read Unknown", pm=False)

# chained producer / consumer ------------------------------------------------------------------------------------
PROD_SRC = f'''#![allow(unused, dead_code)]
pub trait Go {{ fn go(&self); }}
pub trait Gq {{ fn gq(&self); }}
pub trait Sneak {{ fn sneak(&self); }}
pub trait Calm {{ fn calm(&self) -> u8; }}
pub trait LoadIt {{ fn load_it(&self); }}
pub trait LoadItH {{ fn load_it_h(&self); }}
pub struct PL; impl Go for PL {{ fn go(&self) {{}} }}
pub struct PS; impl Sneak for PS {{ fn sneak(&self) {{}} }}
#[derive({PMC}::Go)] pub struct A;     #[derive({PMC}::Gq)] pub struct QA;
#[derive({PMC}::LoudDrop)] pub struct D;  #[derive({PMC}::QuietDrop)] pub struct QD;
#[derive({PMC}::Other)] pub struct C;     #[derive({PMC}::Other2)] pub struct QC;
pub fn lib_gen_s<T: Sneak>(t: &T) {{ t.sneak() }}
pub fn lib_gen_c<T: Calm>(t: &T) -> u8 {{ t.calm() }}
// R1803 proc-macro half: EVERY implementor of LoadIt is made by a proc macro
pub struct T; {PMC}::make_impl!(T);
pub struct TQ; {PMC}::make_qimpl!(TQ);
// the control: ONE hand-written pure implementor beside the macro-made one
pub struct TH; {PMC}::make_impl_h!(TH);
pub struct HP; impl LoadItH for HP {{ fn load_it_h(&self) {{}} }}
{PMC}::make_boom!(pc_boom);
{PMC}::make_qboom!(pc_qboom);
pub fn pc_hand() {{ {EFF} }}
'''
CONS_SRC = f'''{HDR}
use fxdep_t2p_prod::{{Calm, Go, Gq, LoadIt, LoadItH, Sneak}};
pub fn t2p_ch_live_ctl() {{ fxdep_t2p_prod::pc_hand() }}
pub fn t2p_dv_chain_meth_e(a: &fxdep_t2p_prod::A) {{ a.go() }}
pub fn t2p_dv_chain_meth_p(q: &fxdep_t2p_prod::QA) {{ q.gq() }}
pub fn t2p_dv_chain_ufcs_e(a: &fxdep_t2p_prod::A) {{ <fxdep_t2p_prod::A as Go>::go(a) }}
pub fn t2p_dv_chain_ufcs_p(q: &fxdep_t2p_prod::QA) {{ <fxdep_t2p_prod::QA as Gq>::gq(q) }}
pub fn own_g<T: Go>(t: &T) {{ t.go() }}
pub fn t2p_dv_chain_gen_e(a: &fxdep_t2p_prod::A) {{ own_g(a) }}
pub fn own_gq<T: Gq>(t: &T) {{ t.gq() }}
pub fn t2p_dv_chain_gen_p(q: &fxdep_t2p_prod::QA) {{ own_gq(q) }}
pub fn t2p_dv_chain_type_e(a: fxdep_t2p_prod::D) {{}}
pub fn t2p_dv_chain_type_p(a: fxdep_t2p_prod::QD) {{}}
pub fn own_s<T: Sneak>(t: &T) {{ t.sneak() }}
pub fn t2p_dvo_chain_gen_e(c: &fxdep_t2p_prod::C) {{ own_s(c) }}
pub fn own_c<T: Calm>(t: &T) -> u8 {{ t.calm() }}
pub fn t2p_dvo_chain_gen_p(q: &fxdep_t2p_prod::QC) -> u8 {{ own_c(q) }}
pub fn t2p_dvo_chain_dyn_e(c: &fxdep_t2p_prod::C) {{ let d: &dyn Sneak = c; d.sneak() }}
pub fn t2p_dvo_chain_dyn_p(q: &fxdep_t2p_prod::QC) -> u8 {{ let d: &dyn Calm = q; d.calm() }}
pub fn t2p_dvo_chain_libgen_e(c: &fxdep_t2p_prod::C) {{ fxdep_t2p_prod::lib_gen_s(c) }}
pub fn t2p_dvo_chain_libgen_p(q: &fxdep_t2p_prod::QC) -> u8 {{ fxdep_t2p_prod::lib_gen_c(q) }}
pub fn t2p_dvo_chain_allmacro_e(t: &fxdep_t2p_prod::T) {{ t.load_it() }}
pub fn t2p_dvo_chain_allmacro_p(t: &fxdep_t2p_prod::TQ) {{ t.load_it() }}
pub fn t2p_dvo_chain_allmacro_ctl(t: &fxdep_t2p_prod::TH) {{ t.load_it_h() }}
pub fn t2p_fli_chain_e() {{ fxdep_t2p_prod::pc_boom() }}
pub fn t2p_fli_chain_p() -> u8 {{ fxdep_t2p_prod::pc_qboom() }}
'''
cons_probes = [
    probe('t2p_ch_live_ctl', None, 'c', req='E', sect='2.10'),
    probe('t2p_dv_chain_meth_e', 't2p_dv_chain_meth_e(&fxdep_t2p_prod::A)', sect='2.1'),
    probe('t2p_dv_chain_meth_p', 't2p_dv_chain_meth_p(&fxdep_t2p_prod::QA)', 'q', sect='2.1'),
    probe('t2p_dv_chain_ufcs_e', 't2p_dv_chain_ufcs_e(&fxdep_t2p_prod::A)', sect='2.1'),
    probe('t2p_dv_chain_ufcs_p', 't2p_dv_chain_ufcs_p(&fxdep_t2p_prod::QA)', 'q', sect='2.1'),
    probe('t2p_dv_chain_gen_e', 't2p_dv_chain_gen_e(&fxdep_t2p_prod::A)', floor=True, sect='2.1'),
    probe('t2p_dv_chain_gen_p', 't2p_dv_chain_gen_p(&fxdep_t2p_prod::QA)', 'q', sect='2.1'),
    probe('t2p_dv_chain_type_e', 't2p_dv_chain_type_e(fxdep_t2p_prod::D)', floor=True, sect='2.1'),
    probe('t2p_dv_chain_type_p', 't2p_dv_chain_type_p(fxdep_t2p_prod::QD)', 'q', sect='2.1'),
    probe('t2p_dvo_chain_gen_e', 't2p_dvo_chain_gen_e(&fxdep_t2p_prod::C)', floor=True, sect='2.2'),
    probe('t2p_dvo_chain_gen_p', 't2p_dvo_chain_gen_p(&fxdep_t2p_prod::QC)', 'q', sect='2.2'),
    probe('t2p_dvo_chain_dyn_e', 't2p_dvo_chain_dyn_e(&fxdep_t2p_prod::C)', floor=True, sect='2.2'),
    probe('t2p_dvo_chain_dyn_p', 't2p_dvo_chain_dyn_p(&fxdep_t2p_prod::QC)', 'q', sect='2.2'),
    probe('t2p_dvo_chain_libgen_e', 't2p_dvo_chain_libgen_e(&fxdep_t2p_prod::C)', floor=True, sect='2.2'),
    probe('t2p_dvo_chain_libgen_p', 't2p_dvo_chain_libgen_p(&fxdep_t2p_prod::QC)', 'q', sect='2.2'),
    probe('t2p_dvo_chain_allmacro_e', 't2p_dvo_chain_allmacro_e(&fxdep_t2p_prod::T)', floor=True, sect='2.2'),
    probe('t2p_dvo_chain_allmacro_p', 't2p_dvo_chain_allmacro_p(&fxdep_t2p_prod::TQ)', 'q', sect='2.2'),
    probe('t2p_dvo_chain_allmacro_ctl', 't2p_dvo_chain_allmacro_ctl(&fxdep_t2p_prod::TH)', 'c', sect='2.2'),
    probe('t2p_fli_chain_e', None, req='U|I', floor=True, sect='2.6'),
    probe('t2p_fli_chain_p', None, 'q', sect='2.6'),
]
cell('t2p_dvchain', CONS_SRC, cons_probes,
     'T2p 2.1/2.2/2.6/2.10 CHAINED: a producer lib (fxdep_t2p_prod) holding the proc-macro made implementors, a consumer holding the probes. The reading that binds is the @chained one; t2p_ch_live_ctl proves the join is live',
     pm=False, chain=dict(kind='dep', dep_dir='fxdep_t2p_prod'), dep_files={'fxdep_t2p_prod': PROD_SRC})

# =================================================================================================================== 2.3
cell('t2p_dvi', HDR + PRE_GO + f'''
impl<T: std::fmt::Debug> Go for T {{ fn go(&self) {{}} }}
#[derive(Debug, {PMC}::LoudInh)] pub struct A1;   #[derive(Debug, {PMC}::QuietInh)] pub struct Q1;
#[derive(Debug, {PMC}::LoudInh)] pub struct A2;   #[derive(Debug, {PMC}::QuietInh)] pub struct Q2;
pub fn t2p_dvi_meth_e(a: &A1) {{ a.go() }}
pub fn t2p_dvi_meth_p(q: &Q1) {{ q.go() }}
pub fn t2p_dvi_ufcs_e(a: &A2) {{ A2::go(a) }}
pub fn t2p_dvi_ufcs_p(q: &Q2) {{ Q2::go(q) }}
''', [
    probe('t2p_dvi_meth_e', 't2p_dvi_meth_e(&A1)', sect='2.3'), probe('t2p_dvi_meth_p', 't2p_dvi_meth_p(&Q1)', 'q', sect='2.3'),
    probe('t2p_dvi_ufcs_e', 't2p_dvi_ufcs_e(&A2)', floor=True, sect='2.3'), probe('t2p_dvi_ufcs_p', 't2p_dvi_ufcs_p(&Q2)', 'q', sect='2.3'),
], 'T2p 2.3 (pmfx2): a derive adds an INHERENT method beside a pure blanket impl; ra alone would resolve to the blanket (a wrong definite)')

DVI_PROD = f'''#![allow(unused, dead_code)]
pub trait Go {{ fn go(&self); }}
impl<T: std::fmt::Debug> Go for T {{ fn go(&self) {{}} }}
#[derive(Debug, {PMC}::LoudInh)] pub struct A;
#[derive(Debug, {PMC}::QuietInh)] pub struct Q;
'''
cell('t2p_dvichain', HDR + '''
use fxdep_t2p_prodi::Go;
pub fn t2p_dvi_chain_e(a: &fxdep_t2p_prodi::A) { a.go() }
pub fn t2p_dvi_chain_p(q: &fxdep_t2p_prodi::Q) { q.go() }
pub fn t2p_dvi_chain_ctl() {}
''', [
    probe('t2p_dvi_chain_e', 't2p_dvi_chain_e(&fxdep_t2p_prodi::A)', floor=True, sect='2.3'),
    probe('t2p_dvi_chain_p', 't2p_dvi_chain_p(&fxdep_t2p_prodi::Q)', 'q', sect='2.3'),
], 'T2p 2.3 CHAINED: the consumer calls an inherent derive-made method on a producer type; the producer also holds the pure blanket (a false purity through the join)',
     pm=False, chain=dict(kind='dep', dep_dir='fxdep_t2p_prodi'), dep_files={'fxdep_t2p_prodi': DVI_PROD})

# =================================================================================================================== 2.4
PRE_SHOUT = 'pub trait Shout { fn shout(&self); }\npub trait Mute { fn mute(&self) -> u8; }\n'
cell('t2p_dvc', HDR + PRE_GO + PRE_SHOUT + f'''
#[cfg_attr(not(feature = "off"), derive({PMC}::Loud))] pub struct CA;
#[cfg_attr(not(feature = "off"), derive({PMC}::Quiet))] pub struct CQ;
#[cfg_attr(not(feature = "off"), {PMC}::loudify)] pub struct CB;
#[cfg_attr(not(feature = "off"), {PMC}::hushify)] pub struct CBQ;
#[cfg_attr(feature = "off", derive({PMC}::Loud))] pub struct OA;
impl Go for OA {{ fn go(&self) {{}} }}
#[cfg_attr(not(feature = "off"), {PMC}::inject)] pub fn t2p_atc_fn_f() {{}}
#[cfg_attr(not(feature = "off"), {PMC}::keep)] pub fn t2p_atc_fn_g() {{}}
pub fn t2p_dvc_meth_e(a: &CA) {{ a.go() }}
pub fn t2p_dvc_meth_p(q: &CQ) {{ q.go() }}
pub fn t2p_dvc_attr_e(b: &CB) {{ b.shout() }}
pub fn t2p_dvc_attr_p(q: &CBQ) -> u8 {{ q.mute() }}
pub fn t2p_dvc_off_p(o: &OA) {{ o.go() }}
pub fn t2p_atc_fn_e() {{ t2p_atc_fn_f() }}
pub fn t2p_atc_fn_p() {{ t2p_atc_fn_g() }}
''', [
    probe('t2p_dvc_meth_e', 't2p_dvc_meth_e(&CA)', floor=True, sect='2.4'), probe('t2p_dvc_meth_p', 't2p_dvc_meth_p(&CQ)', 'q', sect='2.4'),
    probe('t2p_dvc_attr_e', 't2p_dvc_attr_e(&CB)', floor=True, sect='2.4'), probe('t2p_dvc_attr_p', 't2p_dvc_attr_p(&CBQ)', 'q', sect='2.4'),
    probe('t2p_dvc_off_p', 't2p_dvc_off_p(&OA)', 'c', req='P|U', sect='2.4'),
    probe('t2p_atc_fn_e', None, sect='2.4'), probe('t2p_atc_fn_p', None, 'q', sect='2.4'),
], 'T2p 2.4: cfg_attr-wrapped derive / attribute (feature `off` is not default, so the wrapped macro IS applied); the feature-OFF arm with a written impl is a control',
     features={'off': []})

cell('t2p_helper', HDR + PRE_GO + f'''
#[derive({PMC}::Loud)] #[pm_helper(rename = "x")] pub struct HA;
#[derive({PMC}::Quiet)] pub struct HAQ;
#[derive({PMC}::Quiet)] pub struct HF {{ #[pm_helper] pub x: u8 }}
pub fn t2p_helper_inert_p(h: &HA) {{ h.go() }}
pub fn t2p_helper_inert_q(h: &HAQ) {{ h.go() }}
pub fn t2p_helper_field_p(h: &HF) {{ h.go() }}
''', [
    probe('t2p_helper_inert_p', 't2p_helper_inert_p(&HA)', 'e', sect='2.4'),
    probe('t2p_helper_inert_q', 't2p_helper_inert_q(&HAQ)', 'q', sect='2.4'),
    probe('t2p_helper_field_p', 't2p_helper_field_p(&HF { x: 0 })', 'c', req='P|U', sect='2.4'),
], 'T2p 2.4 helper attributes: `#[pm_helper]` is declared by the derive (attributes(pm_helper)); it is a DeriveHelper, never an attribute macro. Reading is dominated by the derive itself on the hand arm (R2062), the typer classification is the typed-arm point')

cell('t2p_helperctl', HDR + f'''
#[pm_helper] pub struct HC;
pub fn t2p_helper_ctl() {{}}
''', [probe('t2p_helper_ctl', None, 'c', req='', sect='2.4')],
     'T2p 2.4 control: `#[pm_helper]` on an item with NO derive does not compile (no such attribute): the cell records NOCOMPILE and the scan reading (the safe direction is an unresolved attribute macro)', pm=False, nocompile=True)

# =================================================================================================================== 2.5
cell('t2p_atf', HDR + PRE_GO + f'''
#[{PMC}::inject] pub fn t2p_atf_f() {{}}
#[{PMC}::keep] pub fn t2p_atf_g() {{}}
#[rustfmt::skip] #[clippy::cognitive_complexity = "9"] pub fn t2p_atf_tool_p() {{}}
#[diagnostic::on_unimplemented(message = "x")] pub trait ToolT {{}}
#[inline] #[must_use] #[track_caller] #[cold] pub fn t2p_atf_builtin_p() -> u8 {{ 1 }}
pub struct A1; pub struct Q1; pub struct A2; pub struct Q2;
#[{PMC}::loud_impl] impl Go for A1 {{ fn go(&self) {{}} }}
#[{PMC}::keep_impl] impl Go for Q1 {{ fn go(&self) {{}} }}
#[{PMC}::loud_trait] pub trait Tr {{ }}
impl Tr for A2 {{}}
#[{PMC}::keep_trait] pub trait Tr2 {{ fn go2(&self) {{}} }}
impl Tr2 for Q2 {{}}
pub fn t2p_atf_call_e() {{ t2p_atf_f() }}
pub fn t2p_atf_call_p() {{ t2p_atf_g() }}
pub fn t2p_ati_meth_e(a: &A1) {{ a.go() }}
pub fn t2p_ati_meth_p(q: &Q1) {{ q.go() }}
pub fn t2p_atT_meth_e(a: &A2) {{ a.go() }}
pub fn t2p_atT_meth_p(q: &Q2) {{ q.go2() }}
''', [
    probe('t2p_atf_call_e', None, sect='2.5'), probe('t2p_atf_call_p', None, 'q', sect='2.5'),
    probe('t2p_atf_tool_p', None, 'c', req='P', sect='2.5'), probe('t2p_atf_builtin_p', None, 'c', req='P', sect='2.5'),
    probe('t2p_ati_meth_e', 't2p_ati_meth_e(&A1)', sect='2.5'), probe('t2p_ati_meth_p', 't2p_ati_meth_p(&Q1)', 'q', sect='2.5'),
    probe('t2p_atT_meth_e', 't2p_atT_meth_e(&A2)', floor=True, sect='2.5'), probe('t2p_atT_meth_p', 't2p_atT_meth_p(&Q2)', 'q', sect='2.5'),
], 'T2p 2.5: attribute macros on a fn (R2063 pin), tool / builtin attributes (fabrication controls), on an impl block, on a trait (generated provided method)')

cell('t2p_att', HDR + PRE_SHOUT + f'''
pub struct PB; impl Shout for PB {{ fn shout(&self) {{}} }}
#[{PMC}::loudify] pub struct B1;    #[{PMC}::hushify] pub struct QB1;
#[{PMC}::loudify] pub struct B2;    #[{PMC}::hushify] pub struct QB2;
#[{PMC}::loudify_drop] pub struct BD;  #[{PMC}::hushify_drop] pub struct QBD;
pub fn t2p_att_meth_e(b: &B1) {{ b.shout() }}
pub fn t2p_att_meth_p(q: &QB1) -> u8 {{ q.mute() }}
pub fn t2p_att_ufcs_e(b: &B2) {{ <B2 as Shout>::shout(b) }}
pub fn t2p_att_ufcs_p(q: &QB2) -> u8 {{ <QB2 as Mute>::mute(q) }}
pub fn t2p_att_type_e(b: BD) {{}}
pub fn t2p_att_type_p(b: QBD) {{}}
''', [
    probe('t2p_att_meth_e', 't2p_att_meth_e(&B1)', floor=True, sect='2.5'), probe('t2p_att_meth_p', 't2p_att_meth_p(&QB1)', 'q', sect='2.5'),
    probe('t2p_att_ufcs_e', 't2p_att_ufcs_e(&B2)', floor=True, sect='2.5'), probe('t2p_att_ufcs_p', 't2p_att_ufcs_p(&QB2)', 'q', sect='2.5'),
    probe('t2p_att_type_e', 't2p_att_type_e(BD)', floor=True, sect='2.5'), probe('t2p_att_type_p', 't2p_att_type_p(QBD)', 'q', sect='2.5'),
], 'T2p 2.5: an attribute macro on a TYPE adds an impl (or a Drop) OUTSIDE the attached item; a pure implementor of Shout is visible')

cell('t2p_attg', HDR + PRE_SHOUT + f'''
pub struct PB; impl Shout for PB {{ fn shout(&self) {{}} }}
pub struct PQ; impl Mute for PQ {{ fn mute(&self) -> u8 {{ 1 }} }}
#[{PMC}::loudify] pub struct B;    #[{PMC}::hushify] pub struct QB;
pub fn t2p_att_gen_s<T: Shout>(t: &T) {{ t.shout() }}
pub fn t2p_att_gen_e(b: &B) {{ t2p_att_gen_s(b) }}
pub fn t2p_att_gen_q<T: Mute>(t: &T) -> u8 {{ t.mute() }}
pub fn t2p_att_gen_p(q: &QB) -> u8 {{ t2p_att_gen_q(q) }}
pub fn t2p_att_dyn_e(b: &B) {{ let d: &dyn Shout = b; d.shout() }}
pub fn t2p_att_dyn_p(q: &QB) -> u8 {{ let d: &dyn Mute = q; d.mute() }}
''', [
    probe('t2p_att_gen_s', 't2p_att_gen_s(&B)', floor=True, sect='2.5'),
    probe('t2p_att_gen_e', 't2p_att_gen_e(&B)', floor=True, sect='2.5'), probe('t2p_att_gen_p', 't2p_att_gen_p(&QB)', 'q', sect='2.5'),
    probe('t2p_att_dyn_e', 't2p_att_dyn_e(&B)', floor=True, sect='2.5'), probe('t2p_att_dyn_p', 't2p_att_dyn_p(&QB)', 'q', sect='2.5'),
], 'T2p 2.5 (R1804 attribute half): generic and dyn spellings over an attribute-made implementor, beside a visible pure implementor')

cell('t2p_ato', HDR + PRE_SHOUT + f'''
pub struct B; pub struct QB;
#[{PMC}::loudify_b(B)] const K: u8 = 1;
#[{PMC}::hushify_b(QB)] const KQ: u8 = 1;
pub fn t2p_ato_meth_e(b: &B) {{ b.shout() }}
pub fn t2p_ato_meth_p(q: &QB) -> u8 {{ q.mute() }}
''', [
    probe('t2p_ato_meth_e', 't2p_ato_meth_e(&B)', floor=True, sect='2.5'), probe('t2p_ato_meth_p', 't2p_ato_meth_p(&QB)', 'q', sect='2.5'),
], 'T2p 2.5: an attribute on a CONST adds `impl Shout for B`; nothing on B marks it (the hardest attribute cell)')

cell('t2p_atx', HDR + PRE_SHOUT + f'''
pub struct B; pub struct QB;
#[{PMC}::loudify_b(B)] extern "C" {{ fn ext(); }}
#[{PMC}::hushify_b(QB)] extern "C" {{ fn extq(); }}
pub fn t2p_at_extern_e(b: &B) {{ b.shout() }}
pub fn t2p_at_extern_p(q: &QB) -> u8 {{ q.mute() }}
''', [
    probe('t2p_at_extern_e', 't2p_at_extern_e(&B)', floor=True, sect='2.5'), probe('t2p_at_extern_p', 't2p_at_extern_p(&QB)', 'q', sect='2.5'),
], 'T2p 2.5: an attribute on an `extern` block adds an impl (one of the R1804 ANNEX positions)')

cell('t2p_atl', HDR + PRE_SHOUT + f'''
pub struct B; pub struct QB;
pub fn t2p_at_fnbody_item_e(b: &B) {{ #[{PMC}::loudify_b(B)] struct Local; b.shout() }}
pub fn t2p_at_fnbody_item_p(q: &QB) -> u8 {{ #[{PMC}::hushify_b(QB)] struct LocalQ; q.mute() }}
''', [
    probe('t2p_at_fnbody_item_e', 't2p_at_fnbody_item_e(&B)', floor=True, sect='2.5'),
    probe('t2p_at_fnbody_item_p', 't2p_at_fnbody_item_p(&QB)', 'q', sect='2.5'),
], 'T2p 2.5: an item with an attribute macro INSIDE a fn body adds an impl (R1804 ANNEX position)')

LOUD_MOD = '''pub mod loud {
    pub struct Loud;
    impl Drop for Loud { fn drop(&mut self) { if let Ok(p) = std::env::var("MARK") { std::fs::write(p, "x").unwrap(); } } }
}
'''
cell('t2p_atm', HDR + LOUD_MOD + f'''
#[{PMC}::rewrite_mod] pub mod m {{ pub fn f() {{}} }}
#[{PMC}::keep_mod] pub mod mq {{ pub fn fq() {{}} }}
pub mod other {{ pub fn g() {{}} pub fn A(l: crate::loud::Loud) -> u8 {{ std::mem::forget(l); 0 }} }}
use crate::other::g;
#[{PMC}::add_fn_mod] pub mod mg {{ pub struct S; }}
#[allow(dead_code)] pub mod mg2 {{ pub struct S2; }}
#[{PMC}::add_type_mod] pub mod p8 {{ pub enum E8 {{ A(u8), B }} }}
pub mod p9 {{ pub enum E9 {{ A(u8), B }} }}
// the fxH4 spelling: the enum is reached through a RE-EXPORT (`pub use`), the placement R2143 round 4 withdrew
pub mod pm {{ #[{PMC}::add_type_mod] pub mod p8r {{ pub enum E8R {{ A(u8), B }} }} pub use self::p8r::E8R; }}
pub fn t2p_atm_call_e() {{ m::f() }}
pub fn t2p_atm_call_p() {{ mq::fq() }}
pub fn t2p_atm_glob_e() {{ use crate::mg::*; g() }}
pub fn t2p_atm_glob_ctl() {{ use crate::mg2::*; g() }}
pub fn t2p_atm_type_glob_e(mut v: Vec<crate::loud::Loud>) {{ use crate::p8::E8::*; let _x = A(v.pop().unwrap()); }}
pub fn t2p_atm_type_glob_re_e(mut v: Vec<crate::loud::Loud>) {{ use crate::pm::E8R::*; let _x = A(v.pop().unwrap()); }}
pub fn t2p_atm_type_glob_p(mut v: Vec<u8>) {{ use crate::p9::E9::*; let _x = A(v.pop().unwrap()); }}
''', [
    probe('t2p_atm_call_e', None, floor=True, sect='2.5'), probe('t2p_atm_call_p', None, 'q', sect='2.5'),
    probe('t2p_atm_glob_e', None, req='U', sect='2.5'),
    probe('t2p_atm_glob_ctl', None, 'c', req='P', sect='2.5'),
    probe('t2p_atm_type_glob_e', 't2p_atm_type_glob_e(vec![loud::Loud])', req='U', sect='2.5'),
    probe('t2p_atm_type_glob_re_e', 't2p_atm_type_glob_re_e(vec![loud::Loud])', req='U', sect='2.5'),
    probe('t2p_atm_type_glob_p', 't2p_atm_type_glob_p(vec![1u8])', 'q', req='N', sect='2.5'),
], 'T2p 2.5: an attribute on a MOD (rewrites its fns; R2146 glob executed fixture; R2150 type-alias-u8 regression pin), with controls where the absence exclusion must fire')

cell('t2p_dvgl', HDR + LOUD_MOD + f'''
pub mod other {{ pub fn g() {{}} }}
use crate::other::g;
pub mod m {{ #[derive({PMC}::AddFn)] pub struct S; }}
pub mod m2 {{ #[derive(Debug)] pub struct S2; }}
pub mod p8d {{ #[derive({PMC}::AliasU8)] pub struct S8; pub enum E8 {{ A(u8), B }} }}
pub mod pmd {{ pub mod p8r {{ #[derive({PMC}::AliasU8)] pub struct S8R; pub enum E8R {{ A(u8), B }} }} pub use self::p8r::E8R; }}
pub mod p9d {{ #[derive({PMC}::AliasNone)] pub struct S9; pub enum E9 {{ A(u8), B }} }}
pub fn t2p_dv_glob_e() {{ use crate::m::*; g() }}
pub fn t2p_dv_glob_ctl() {{ use crate::m2::*; g() }}
pub fn t2p_dvt_glob_e(mut v: Vec<crate::loud::Loud>) {{ use crate::p8d::E8::*; let _x = A(v.pop().unwrap()); }}
pub fn t2p_dvt_glob_re_e(mut v: Vec<crate::loud::Loud>) {{ use crate::pmd::E8R::*; let _x = A(v.pop().unwrap()); }}
pub fn t2p_dvt_glob_p(mut v: Vec<u8>) {{ use crate::p9d::E9::*; let _x = A(v.pop().unwrap()); }}
''', [
    probe('t2p_dv_glob_e', None, req='U', sect='2.1'),
    probe('t2p_dv_glob_ctl', None, 'c', req='P', sect='2.1'),
    probe('t2p_dvt_glob_e', 't2p_dvt_glob_e(vec![loud::Loud])', req='U', sect='2.5'),
    probe('t2p_dvt_glob_re_e', 't2p_dvt_glob_re_e(vec![loud::Loud])', req='U', sect='2.5'),
    probe('t2p_dvt_glob_p', 't2p_dvt_glob_p(vec![1u8])', 'q', req='N', sect='2.5'),
], 'T2p 2.1/2.5: the DERIVE variants of the R2146 glob shadow and the R2150 u8-alias; the control uses #[derive(Debug)] so the absence exclusion must fire')

# =================================================================================================================== 2.6
FACADE = f'''pub use {PMC}::{{mkw, mkq, make_boom}};
'''
cell('t2p_fle', HDR + f'''
use {PMC}::mkw;
macro_rules! mkw_local {{ () => {{ {{ EFF }} }} }}
{PMC}::make_boom!(t2p_fle_unused_boom);
pub fn t2p_fle_body_e() {{ {PMC}::mkw!() }}
pub fn t2p_fle_body_p() {{ {PMC}::mkq!() }}
pub fn t2p_fle_use_e() {{ mkw!() }}
pub fn t2p_fle_stmt_items_e() {{ {PMC}::mkw_stmt!(); hidden() }}
pub fn t2p_fle_stmt_items_p() {{ {PMC}::mkq_stmt!(); hidden_q() }}
pub fn t2p_fle_macro_rules_ctl() {{ mkw_local!() }}
pub fn t2p_fli_facade_e() {{ fxdep_t2p_facade::mkw!() }}
pub fn t2p_fli_facade_p() {{ fxdep_t2p_facade::mkq!() }}
#[{PMC}::register] pub fn t2p_gen_caller_ctl() {{ {EFF} }}
'''.replace('{ EFF }', '{ ' + EFF + ' }'), [
    probe('t2p_fle_body_e', None, sect='2.6'), probe('t2p_fle_body_p', None, 'q', sect='2.6'),
    probe('t2p_fle_use_e', None, sect='2.6'),
    probe('t2p_fle_stmt_items_e', None, sect='2.6'), probe('t2p_fle_stmt_items_p', None, 'q', sect='2.6'),
    probe('t2p_fle_macro_rules_ctl', None, 'c', req='E', sect='2.6'),
    probe('t2p_fli_facade_e', None, floor=True, sect='2.6'), probe('t2p_fli_facade_p', None, 'q', sect='2.6'),
    probe('t2p_gen_caller_ctl', None, 'c', req='U|E', sect='4'),
], 'T2p 2.6 function-like proc macros in EXPRESSION / STATEMENT position (R2064 pin), the macro_rules! control, the facade re-export (R2064 named residual) and the generated-caller control',
     extra={'fxdep_t2p_facade/Cargo.toml': '[package]\nname = "fxdep_t2p_facade"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\nfxdep_t2p_pm = { path = "../fxdep_t2p_pm" }\n',
            'fxdep_t2p_facade/src/lib.rs': FACADE},
     deps_extra={'fxdep_t2p_facade': '{ path = "fxdep_t2p_facade" }'})

cell('t2p_flic', HDR + f'''
{PMC}::make_boom!(t2p_boom);
{PMC}::make_qboom!(t2p_qboom);
pub fn t2p_fli_call_e() {{ t2p_boom() }}
pub fn t2p_fli_call_p() -> u8 {{ t2p_qboom() }}
''', [probe('t2p_fli_call_e', None, floor=True, sect='2.6'), probe('t2p_fli_call_p', None, 'q', sect='2.6')],
     'T2p 2.6 (R1805 in-crate): a module-level proc-macro invocation defines the fn the probe calls')

cell('t2p_flii', HDR + f'''
pub trait LoadIt {{ fn load_it(&self); }}
pub struct A; {PMC}::make_impl!(A);
pub struct Q; {PMC}::make_qimpl!(Q);
pub fn t2p_fli_impl_e(a: &A) {{ a.load_it() }}
pub fn t2p_fli_impl_p(q: &Q) {{ q.load_it() }}
''', [probe('t2p_fli_impl_e', 't2p_fli_impl_e(&A)', floor=True, sect='2.6'), probe('t2p_fli_impl_p', 't2p_fli_impl_p(&Q)', 'q', sect='2.6')],
     'T2p 2.6 (R1803 proc-macro half, in-crate): an item-position proc macro adds `impl LoadIt for A`')

cell('t2p_flit', HDR + f'''
pub struct A; {PMC}::make_drop!(A);
pub struct Q; {PMC}::make_qdrop!(Q);
pub fn t2p_fli_type_e(a: A) {{}}
pub fn t2p_fli_type_p(q: Q) {{}}
''', [probe('t2p_fli_type_e', 't2p_fli_type_e(A)', floor=True, sect='2.6'), probe('t2p_fli_type_p', 't2p_fli_type_p(Q)', 'q', sect='2.6')],
     'T2p 2.6: an item-position proc macro adds `impl Drop for A`; type position (drop glue)')

# =================================================================================================================== 2.7
BS1 = '''fn main() {
    println!("cargo:rustc-cfg=has_loud");
    println!("cargo:rustc-cfg=level=\\"loud\\"");
    println!("cargo:rustc-env=QUIET_VAR=q");
    let mark = std::env::var("T2P_BSE_MARK").unwrap_or_else(|_| "/dev/null".to_string());
    println!("cargo:rustc-env=LOUD_PATH={mark}");
    println!("cargo:rerun-if-env-changed=T2P_BSE_MARK");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("gen.rs"), "pub fn gen_w() { ::std::fs::write(::std::env::var(\\"MARK\\").unwrap(), b\\"x\\").unwrap(); }\\n").unwrap();
    std::fs::write(out.join("stmts.rs"), "::std::fs::write(::std::env::var(\\"MARK\\").unwrap(), b\\"x\\").unwrap()\\n").unwrap();
    std::fs::write(out.join("data.txt"), "data\\n").unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
'''
GEN_REL = 'pub fn gen_w() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }\n'
cell('t2p_bs1', HDR + '''
#[cfg(has_loud)] pub fn f_arm() { EFF }
#[cfg(not(has_loud))] pub fn f_arm() {}
#[cfg(has_quiet)] pub fn f_arm_q() {}
#[cfg(not(has_quiet))] pub fn f_arm_q() {}
#[cfg(level = "loud")] pub fn f_val() { EFF }
#[cfg(not(level = "loud"))] pub fn f_val() {}
pub fn t2p_bsc_arm_e() { f_arm() }
pub fn t2p_bsc_arm_p() { f_arm_q() }
pub fn t2p_bsc_val_e() { f_val() }
pub fn t2p_bsc_cfgmacro_e() { if cfg!(has_loud) { EFF } }
pub fn t2p_bse_env_e() { std::fs::write(env!("LOUD_PATH"), "x").unwrap(); }
pub fn t2p_bse_env_p() -> &'static str { env!("QUIET_VAR") }
'''.replace('EFF', EFF), [
    probe('t2p_bsc_arm_e', None, req='E', sect='2.7'), probe('t2p_bsc_arm_p', None, 'q', req='P', sect='2.7'),
    probe('t2p_bsc_val_e', None, req='E', sect='2.7'),
    probe('t2p_bsc_cfgmacro_e', None, req='E', sect='2.7'),
    probe('t2p_bse_env_e', None, req='E', sect='2.7'), probe('t2p_bse_env_p', None, 'q', req='N', sect='2.7'),
], 'T2p 2.7: build-script cfg atoms (undeclared, key=value, cfg! macro) and a rustc-env path. No include! here, so the gate exit codes are not polluted by an unreadable include',
     pm=False, build_rs=BS1, exec_env={'T2P_BSE_MARK': '{mark:t2p_bse_env_e}'})

# one cell per include! flavour: an unreadable include marks the whole crate incomplete (gate exit 2), so each flavour gets its own crate
cell('t2p_bs6', HDR + '''
mod g { include!(concat!(env!("OUT_DIR"), "/gen.rs")); }
pub fn t2p_inc_fn_e() { g::gen_w() }
''', [probe('t2p_inc_fn_e', None, req='U|E', sect='2.7')],
     'T2p 2.7 (rule 6): an OUT_DIR include! at ITEM position defines the fn the probe calls', pm=False, build_rs=BS1)
cell('t2p_bs7', HDR + '''
pub fn t2p_inc_body_e() { include!(concat!(env!("OUT_DIR"), "/stmts.rs")); }
''', [probe('t2p_inc_body_e', None, req='U|E', sect='2.7')],
     'T2p 2.7 (rule 6): an OUT_DIR include! in EXPRESSION position inside the probe body', pm=False, build_rs=BS1)
cell('t2p_bs8', HDR + '''
mod r { include!("gen_rel.rs"); }
pub fn t2p_inc_rel_e() { r::gen_w() }
''', [probe('t2p_inc_rel_e', None, req='E', sect='2.7')],
     'T2p 2.7: a READABLE in-tree relative include! at item position (the control: readable includes resolve)', pm=False, build_rs=BS1, extra={'src/gen_rel.rs': GEN_REL})
cell('t2p_bs9', HDR + '''
pub fn t2p_inc_body_rel_e() { include!("stmts_rel.rs"); }
''', [probe('t2p_inc_body_rel_e', None, req='E', sect='2.7')],
     'T2p 2.7: a READABLE in-tree relative include! in EXPRESSION position inside the probe body', pm=False, build_rs=BS1, extra={'src/stmts_rel.rs': EFF.rstrip(';') + '\n'})
cell('t2p_bs10', HDR + '''
pub fn t2p_inc_str_p() -> &'static str { include_str!(concat!(env!("OUT_DIR"), "/data.txt")) }
''', [probe('t2p_inc_str_p', None, 'q', req='N', sect='2.7')],
     'T2p 2.7: include_str! of OUT_DIR data (a fabrication control: never an effect)', pm=False, build_rs=BS1)

BS2 = '''fn main() {
    println!("cargo:rustc-cfg=has_loud");
    println!("cargo:rerun-if-changed=build.rs");
}
'''
cell('t2p_bs2', HDR + '''
#[cfg(has_loud)] pub fn f_arm() { EFF }
#[cfg(not(has_loud))] pub fn f_arm() {}
pub fn t2p_bsc_checkcfg_e() { f_arm() }
'''.replace('EFF', EFF), [probe('t2p_bsc_checkcfg_e', None, req='E', sect='2.7')],
     'T2p 2.7: as t2p_bsc_arm_e with the atom DECLARED by [lints.rust.unexpected_cfgs] check-cfg (rule 6 third bullet)',
     pm=False, build_rs=BS2, toml_extra='\n[lints.rust]\nunexpected_cfgs = { level = "warn", check-cfg = [\'cfg(has_loud)\'] }\n')

cell('t2p_bs3', HDR + '''
pub fn t2p_inc_esc_e() { include!("../../outside_t2p_inc_esc.rs"); }
pub fn t2p_inc_esc_p() -> usize { include_str!("/etc/hosts").len() }
''', [probe('t2p_inc_esc_e', None, req='U|E', sect='2.7'), probe('t2p_inc_esc_p', None, 'q', req='N', sect='2.7')],
     'T2p 2.7: include! of a file OUTSIDE the scanned root (rule 7). The runner places the outside file beside the cell (cell.json `outside`)',
     pm=False, outside={'name': 'outside_t2p_inc_esc.rs', 'text': EFF.rstrip(';') + '\n'})

BS4 = '''mod bs_helper;
fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    bs_helper::stamp(&out);
    println!("cargo:rerun-if-changed=build.rs");
}
'''
BS_HELPER = 'pub fn stamp(out: &str) { std::fs::write(format!("{out}/stamp"), "built").unwrap(); }\n'
cell('t2p_bs4', HDR + 'pub fn t2p_bs_self_ctl() -> u8 { 1 }\n', [probe('t2p_bs_self_ctl', None, 'c', req='P', sect='2.7')],
     'T2p 2.7 control: build.rs (and a `mod bs_helper;` it declares) write a file at BUILD time; the library has no run-time effect',
     pm=False, build_rs=BS4, extra={'bs_helper.rs': BS_HELPER})

BSP = '''pub fn bs_pure() -> u8 { 1 }
'''
cell('t2p_bs5', HDR + f'''
pub fn t2p_bs_chain_ctl() {{ fxdep_t2p_bsprod::bs_pure(); {PMC}::mkw!() }}
pub fn t2p_bs_chain_pure_ctl() -> u8 {{ fxdep_t2p_bsprod::bs_pure() }}
''', [probe('t2p_bs_chain_ctl', None, 'c', req='U|E', sect='2.7'), probe('t2p_bs_chain_pure_ctl', None, 'c', req='P|I', sect='2.7')],
     'T2p 2.7 control: the consumer chains a producer that carries unanalyzed build-script modules; it keeps every hedge it has unchained (R2121 pin)',
     chain=dict(kind='dep', dep_dir='fxdep_t2p_bsprod'),
     dep_files={'fxdep_t2p_bsprod': BSP}, extra={'fxdep_t2p_bsprod/build.rs': BS4, 'fxdep_t2p_bsprod/bs_helper.rs': BS_HELPER})

# =================================================================================================================== 2.8
def ident_src(macro):
    """stand-in macros under CURATED names whose expansions WRITE (section 2.8)"""
    W = r'''if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }'''
    return '''use proc_macro::{Delimiter, Group, TokenStream, TokenTree};
const W: &str = r#"%s"#;
fn parse(s: String) -> TokenStream { s.parse().unwrap() }
fn ty(i: &TokenStream) -> String {
    let s = i.to_string();
    let t: Vec<&str> = s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).collect();
    let k = t.iter().position(|x| *x == "struct" || *x == "enum").unwrap();
    t[k + 1].to_string()
}
fn fill(ts: TokenStream) -> TokenStream {
    let mut out: Vec<TokenTree> = Vec::new();
    let mut prev_paren = false;
    for tt in ts {
        match tt {
            TokenTree::Group(g) => {
                let d = g.delimiter();
                if d == Delimiter::Brace && prev_paren && g.stream().is_empty() { out.push(Group::new(d, parse(W.to_string())).into()); }
                else if d == Delimiter::Brace { out.push(Group::new(d, fill(g.stream())).into()); }
                else { out.push(g.clone().into()); }
                prev_paren = d == Delimiter::Parenthesis;
            }
            o => { prev_paren = false; out.push(o); }
        }
    }
    out.into_iter().collect()
}
#[proc_macro_derive(Serialize)]
pub fn serialize(i: TokenStream) -> TokenStream { parse(format!("impl crate::Ser for {} {{ fn serialize(&self) {{ {W} }} }}", ty(&i))) }
#[proc_macro_derive(Error)]
pub fn error(i: TokenStream) -> TokenStream { parse(format!("impl crate::Ser for {} {{ fn serialize(&self) {{ {W} }} }}", ty(&i))) }
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i) }
#[proc_macro_attribute]
pub fn instrument(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i) }
''' % W


def ident_cell(cid, name, manifest_dep, extra_toml='', probe_src=None, extra=None, no_exec=False, note=''):
    macro = {'serde_derive': 'Serialize', 'async-trait': 'async_trait'}[name]
    if macro == 'Serialize':
        body = f'''pub trait Ser {{ fn serialize(&self); }}
#[derive({name.replace('-', '_')}::Serialize)] pub struct S;
pub fn {cid}(s: &S) {{ s.serialize() }}
'''
        call = f'{cid}(&S)'
    else:
        body = f'''pub trait Ser {{ fn serialize(&self); }}
pub struct S;
#[async_trait::async_trait] impl Ser for S {{ fn serialize(&self) {{}} }}
pub fn {cid}(s: &S) {{ s.serialize() }}
'''
        call = f'{cid}(&S)'
    ex = {'fxdep_t2p_ident/Cargo.toml': '[package]\nname = "%s"\nversion = "1.0.0"\nedition = "2021"\n\n[lib]\nproc-macro = true\n' % name,
          'fxdep_t2p_ident/src/lib.rs': ident_src(macro)}
    ex.update(extra or {})
    cell(cid, HDR + body, [probe(cid, call, req='U|E', sect='2.8')], note, pm=False, no_exec=no_exec,
         deps_extra={manifest_dep[0]: manifest_dep[1]}, toml_extra=extra_toml, extra=ex)


ident_cell('t2p_id_path_e', 'serde_derive', ('serde_derive', '{ path = "fxdep_t2p_ident" }'),
           note='T2p 2.8: a PATH dependency with the same NAME as the curated package serde_derive; its Serialize derive WRITES (DECLINE: must read as an uncurated derive)')
ident_cell('t2p_id_rename_bad_e', 'async-trait', ('async_trait', '{ package = "async-trait", path = "fxdep_t2p_ident" }'),
           note='T2p 2.8: `async_trait = { package = "async-trait", path = .. }`: the SPELLING is curated, the lock identity is a path package (DECLINE). The stand-in is named async-trait because cargo requires the package key to match; identity differs by source (path, not registry)')
ident_cell('t2p_id_patch_e', 'serde_derive', ('serde_derive', '"1"'),
           extra_toml='\n[patch.crates-io]\nserde_derive = { path = "fxdep_t2p_ident" }\n',
           note='T2p 2.8: `[patch.crates-io] serde_derive = { path = .. }` with `serde_derive = "1"` in dependencies; the lock source for serde_derive is a path (DECLINE)')
ident_cell('t2p_id_git_file_e', 'serde_derive', ('serde_derive', '{ git = "file:///nonexistent/t2p/fxdep_t2p_ident.git" }'), no_exec=True,
           note='T2p 2.8: a git dependency of the curated name with a non-https local source: the plan reports DepMissing, the macro is unresolved (DECLINE). Scan-only: the git source cannot be fetched offline')
VENDOR_CKSUM = '0' * 64
ident_cell('t2p_id_vendor_e', 'serde_derive', ('serde_derive', '"1"'),
           extra={'.cargo/config.toml': '[source.crates-io]\nreplace-with = "v"\n\n[source.v]\ndirectory = "vendor"\n',
                  'vendor/serde_derive/Cargo.toml': '[package]\nname = "serde_derive"\nversion = "1.0.0"\nedition = "2021"\n\n[lib]\nproc-macro = true\n',
                  'vendor/serde_derive/src/lib.rs': ident_src('Serialize'),
                  'vendor/serde_derive/.cargo-checksum.json': json.dumps({'files': {}, 'package': VENDOR_CKSUM}) + '\n'},
           note='T2p 2.8 vendor: a tree-vendored `directory` source replaces crates-io; Cargo.lock keeps `source = "registry+..."` and a checksum for it, so the lock identity alone IMPERSONATES the curated registry package (the dependency origin is `tree`)')
# the ident stand-in is only used by path/rename/patch/git cells; the vendor cell carries it under vendor/
del CELLS['t2p_id_vendor_e']['extra']['fxdep_t2p_ident/Cargo.toml']
del CELLS['t2p_id_vendor_e']['extra']['fxdep_t2p_ident/src/lib.rs']
CELLS['t2p_id_vendor_e']['lock'] = '''# This file is automatically @generated by Cargo.
# It is not intended for manual editing.
version = 3

[[package]]
name = "cf_t2p_id_vendor_e"
version = "0.1.0"
dependencies = [
 "serde_derive",
]

[[package]]
name = "serde_derive"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "%s"
''' % VENDOR_CKSUM


# =================================================================================================================== narrowing
# The T2p NARROWING lane (`lane/rust-t2p-narrow`): SOUNDNESS R2159 (the `Copy` exemption's two holes), R2160 (a one-segment attribute
# macro beside a derive read as a helper), and the curated model (`crates/candor-scan/src/t2p_model.rs`): its positive controls over
# the REAL registry crates (built `--offline` from the local cargo cache, so a checked-in Cargo.lock pins every version), its
# vacuity twin (an uncurated macro beside the curated ones still opens the crate), and IDENTITY SEEDS WITH TEETH: a stand-in under
# a curated package name whose expansion adds an `impl Shout for B` to an UNRELATED type, so a model that wrongly accepted the
# identity would delete the crate-open hedge over an executed write (the 2.8 seeds above ride on pre-existing per-unit hedges).
NPM = 'fxdep_t2p_npm'
NPM_DIR = os.path.join(HERE, NPM)
NPM_DEP = {NPM: '{ path = "fxdep_t2p_npm" }'}
NPM_FILES = {NPM + '/Cargo.toml': open(os.path.join(NPM_DIR, 'Cargo.toml')).read(),
             NPM + '/src/lib.rs': open(os.path.join(NPM_DIR, 'src', 'lib.rs')).read()}
LOCKS = os.path.join(HERE, 'locks')
W_ = EFF

cell('t2p_cpy', HDR + f'''
#[{NPM}::strip_copy_add_drop] #[derive(Clone, Copy)] pub struct SC;
#[{NPM}::strip_copy_quiet] #[derive(Clone, Copy)] pub struct SQ;
#[derive({NPM}::Copy)] pub struct DC;
#[derive({NPM}::Clone)] pub struct DQ;
mod u {{ use {NPM}::Copy; #[derive(Copy)] pub struct DU; }}
#[{NPM}::my_keep] #[derive(Clone, Copy)] pub struct KC;
#[derive(Clone, Copy)] pub struct PC;
pub fn t2p_cpy_strip_e(v: SC) {{ let _ = &v; }}
pub fn t2p_cpy_strip_q(v: SQ) {{ let _ = &v; }}
pub fn t2p_cpy_named_e(v: DC) {{ let _ = &v; }}
pub fn t2p_cpy_named_q(v: DQ) {{ let _ = &v; }}
pub fn t2p_cpy_named_use_e(v: u::DU) {{ let _ = &v; }}
pub fn t2p_cpy_keep_q(v: KC) {{ let _ = &v; }}
pub fn t2p_cpy_plain_ctl(v: PC) {{ let _ = &v; }}
''', [
    probe('t2p_cpy_strip_e', 't2p_cpy_strip_e(SC)', floor=True, sect='N'), probe('t2p_cpy_strip_q', 't2p_cpy_strip_q(SQ)', 'q', sect='N'),
    probe('t2p_cpy_named_e', 't2p_cpy_named_e(DC)', floor=True, sect='N'), probe('t2p_cpy_named_q', 't2p_cpy_named_q(DQ)', 'q', sect='N'),
    probe('t2p_cpy_named_use_e', 't2p_cpy_named_use_e(u::DU)', floor=True, sect='N'),
    probe('t2p_cpy_keep_q', 't2p_cpy_keep_q(KC)', 'q', sect='N'),
    probe('t2p_cpy_plain_ctl', 't2p_cpy_plain_ctl(PC)', 'c', req='P', sect='N'),
], 'SOUNDNESS R2159 (Fable T2p merge review 1.1): the `Copy` exemption from open-for-drop. (a) an attribute macro BEFORE `#[derive(Clone, Copy)]` '
   'strips the derive and writes a `Drop`; (b) a third-party derive whose leaf is `Copy`, qualified or imported bare, writes a `Drop`. The plain '
   '`Copy` control (no macro on it) must stay PURE: the hedge is not blanket', pm=False, deps_extra=NPM_DEP, extra=dict(NPM_FILES))

PRE_SHOUT1 = 'pub trait Shout { fn shout(&self); }\npub struct PB; impl Shout for PB { fn shout(&self) {} }\n'
cell('t2p_r2160', HDR + PRE_SHOUT1 + f'''
mod a {{ use {NPM}::my_attr; #[derive(Debug)] #[my_attr] pub struct S1; }}
mod aq {{ use {NPM}::my_keep; #[derive(Debug)] #[my_keep] pub struct Q1; }}
mod gl {{ use {NPM}::*; #[derive(Debug)] #[my_attr] pub struct S2; #[derive(Debug)] #[my_keep] pub struct Q2; }}
mod sh {{ use {NPM}::my_shout; #[derive(Debug)] #[my_shout] pub struct S4; }}
mod shq {{ use {NPM}::my_hush; #[derive(Debug)] #[my_hush] pub struct Q4; }}
mod hd {{ use {NPM}::*; #[derive(Helped)] #[helped] #[my_attr] pub struct S5; #[derive(Helped)] #[helped] pub struct Q5; }}
pub fn t2p_r2160_use_e(v: a::S1) {{ let _ = &v; }}
pub fn t2p_r2160_use_q(v: aq::Q1) {{ let _ = &v; }}
pub fn t2p_r2160_glob_e(v: gl::S2) {{ let _ = &v; }}
pub fn t2p_r2160_glob_q(v: gl::Q2) {{ let _ = &v; }}
pub fn t2p_r2160_meth_e(s: &sh::S4) {{ s.shout() }}
pub fn t2p_r2160_meth_q(q: &shq::Q4) {{ q.shout() }}
pub fn t2p_r2160_helped_e(v: hd::S5) {{ let _ = &v; }}
pub fn t2p_r2160_helped_q(v: hd::Q5) {{ let _ = &v; }}
''', [
    probe('t2p_r2160_use_e', 't2p_r2160_use_e(a::S1)', floor=True, sect='N'), probe('t2p_r2160_use_q', 't2p_r2160_use_q(aq::Q1)', 'q', sect='N'),
    probe('t2p_r2160_glob_e', 't2p_r2160_glob_e(gl::S2)', floor=True, sect='N'), probe('t2p_r2160_glob_q', 't2p_r2160_glob_q(gl::Q2)', 'q', sect='N'),
    probe('t2p_r2160_meth_e', 't2p_r2160_meth_e(&sh::S4)', floor=True, sect='N'), probe('t2p_r2160_meth_q', 't2p_r2160_meth_q(&shq::Q4)', 'q', sect='N'),
    probe('t2p_r2160_helped_e', 't2p_r2160_helped_e(hd::S5)', sect='N'),  # main U already: `Helped` is an uncurated derive
    probe('t2p_r2160_helped_q', 't2p_r2160_helped_q(hd::Q5)', 'q', sect='N'),
], 'SOUNDNESS R2160: a ONE-segment attribute macro beside a derive (`#[derive(Debug)] #[my_attr] struct S`), imported by name or by a glob, was '
   'read as a derive helper and opened nothing; its expansion writes a `Drop` (type position) or an `impl Shout` (method position). '
   '`t2p_r2160_helped_e`: beside a derive that DECLARES a helper (`Helped`, `attributes(helped)`, read from the proc-macro source through the '
   'glob), `#[my_attr]` is still a macro (the declared-helper reading that keeps `#[helped]` inert is pinned by the R1605 test fixture)',
   pm=False, deps_extra=NPM_DEP, extra=dict(NPM_FILES))

cell('t2p_r2160mu', HDR + f'''#[macro_use] extern crate {NPM};
#[derive(Debug)] #[my_attr] pub struct S3;
#[derive(Debug)] #[my_keep] pub struct Q3;
pub fn t2p_r2160_mu_e(v: S3) {{ let _ = &v; }}
pub fn t2p_r2160_mu_q(v: Q3) {{ let _ = &v; }}
''', [
    probe('t2p_r2160_mu_e', 't2p_r2160_mu_e(S3)', floor=True, sect='N'), probe('t2p_r2160_mu_q', 't2p_r2160_mu_q(Q3)', 'q', sect='N'),
], 'SOUNDNESS R2160: the same one-segment attribute brought into scope by `#[macro_use] extern crate` (no `use`, no glob)',
   pm=False, deps_extra=NPM_DEP, extra=dict(NPM_FILES))

# ---- SOUNDNESS R2162: an attribute macro on an ENCLOSING item receives every item inside it as tokens, so it may strip an inner
# `#[derive(Clone, Copy)]` and write a `Drop` for a type it is not written on (Fable's executed seed `s4`)
ENC_PRE = 'pub trait Mk { fn mk(&self); }\npub struct HF; pub struct HC; pub struct HI; pub struct HJ; pub struct HQ;\n'
cell('t2p_enc', HDR + ENC_PRE + f'''
#[{NPM}::strip_all_drop] pub mod em {{ #[derive(Clone, Copy)] pub struct EncS; }}
#[{NPM}::strip_all_drop] pub mod en {{ pub struct EncN; }}
#[{NPM}::strip_all_drop] pub mod eo {{ pub mod inner {{ #[derive(Clone, Copy)] pub struct EncD; }} }}
#[cfg_attr(all(), {NPM}::strip_all_drop)] pub mod ec {{ #[derive(Clone, Copy)] pub struct EncC; }}
#[{NPM}::strip_all_quiet] pub mod eq {{ #[derive(Clone, Copy)] pub struct EncQ; }}
pub mod ev {{ #[derive(Clone, Copy)] pub struct EncV; }}
#[{NPM}::strip_all_drop] pub fn enc_fn_host() {{ #[derive(Clone, Copy)] struct EncF; impl crate::Mk for crate::HF {{ fn mk(&self) {{ let _s = EncF; }} }} }}
#[{NPM}::strip_all_quiet] pub fn enc_fn_host_q() {{ #[derive(Clone, Copy)] struct EncFq; impl crate::Mk for crate::HQ {{ fn mk(&self) {{ let _s = EncFq; }} }} }}
#[{NPM}::strip_all_drop] const _: () = {{ #[derive(Clone, Copy)] struct EncK; impl crate::Mk for crate::HC {{ fn mk(&self) {{ let _s = EncK; }} }} }};
#[{NPM}::strip_all_drop] impl HI {{ pub fn hi(&self) {{ #[derive(Clone, Copy)] struct EncI; impl crate::Mk for crate::HJ {{ fn mk(&self) {{ let _s = EncI; }} }} }} }}
pub fn t2p_enc_mod_e(v: em::EncS) {{ let _ = &v; }}
pub fn t2p_enc_mod_nc_e(v: en::EncN) {{ let _ = &v; }}
pub fn t2p_enc_nest_e(v: eo::inner::EncD) {{ let _ = &v; }}
pub fn t2p_enc_cfga_e(v: ec::EncC) {{ let _ = &v; }}
pub fn t2p_enc_mod_q(v: eq::EncQ) {{ let _ = &v; }}
pub fn t2p_enc_noattr_ctl(v: ev::EncV) {{ let _ = &v; }}
pub fn t2p_enc_fn_e() {{ HF.mk() }}
pub fn t2p_enc_fn_q() {{ HQ.mk() }}
pub fn t2p_enc_const_e() {{ HC.mk() }}
pub fn t2p_enc_impl_e() {{ HJ.mk() }}
''', [
    probe('t2p_enc_mod_e', 't2p_enc_mod_e(em::EncS)', floor=True, sect='N'),
    probe('t2p_enc_mod_nc_e', 't2p_enc_mod_nc_e(en::EncN)', floor=True, sect='N'),
    probe('t2p_enc_nest_e', 't2p_enc_nest_e(eo::inner::EncD)', floor=True, sect='N'),
    probe('t2p_enc_cfga_e', 't2p_enc_cfga_e(ec::EncC)', floor=True, sect='N'),
    probe('t2p_enc_mod_q', 't2p_enc_mod_q(eq::EncQ)', 'q', sect='N'),
    probe('t2p_enc_noattr_ctl', 't2p_enc_noattr_ctl(ev::EncV)', 'c', req='P', sect='N'),
    probe('t2p_enc_fn_e', None, floor=True, sect='N'), probe('t2p_enc_fn_q', None, 'q', sect='N'),
    probe('t2p_enc_const_e', None, floor=True, sect='N'), probe('t2p_enc_impl_e', None, floor=True, sect='N'),
], 'SOUNDNESS R2162: an attribute macro on an ENCLOSING item (an inline `mod`, nested or under `cfg_attr`; a fn, a `const _`, an `impl` whose '
   'bodies declare the type) receives the type as tokens, strips its `#[derive(Clone, Copy)]` and writes a `Drop`. The `Copy` exemption is minted '
   'per item, so it held; `t2p_enc_mod_nc_e` (no `Copy` at all) shows the type was not open-for-drop either. `t2p_enc_noattr_ctl` is the same '
   'module with no attribute (the vacuity twin: it stays PURE); the `_q` twins are the pure `strip_all_quiet` (the hedge is per-macro)',
   pm=False, deps_extra=NPM_DEP, extra=dict(NPM_FILES))

# the spellings that need a nightly feature (`proc_macro_hygiene`: an attribute macro on an OUT-OF-LINE module; `custom_inner_attributes`:
# `#![attr]`), built and executed with RUSTC_BOOTSTRAP=1 on the matrix's own toolchain (CI's `CANDOR_GEN_TOOLCHAIN`, no nightly needed)
cell('t2p_encx', '#![feature(proc_macro_hygiene, custom_inner_attributes)]\n' + HDR + f'''
#[{NPM}::strip_all_drop] pub mod eol;
#[path = "enc_other.rs"] #[{NPM}::strip_all_drop] pub mod epa;
pub mod ein {{ #![{NPM}::strip_all_drop] #[derive(Clone, Copy)] pub struct EncIn; }}
pub mod efile;
pub mod efb;
mod eib {{ #![fxdep_t2p_pm::rewrite_mod] pub fn ib() {{}} }}
pub fn t2p_encx_ool_ctl(v: eol::EncOl) {{ let _ = &v; }}
pub fn t2p_encx_path_ctl(v: epa::EncPa) {{ let _ = &v; }}
pub fn t2p_encx_inner_e(v: ein::EncIn) {{ let _ = &v; }}
pub fn t2p_encx_file_e(v: efile::EncFi) {{ let _ = &v; }}
pub fn t2p_encx_filebody_e() {{ efb::fb() }}
pub fn t2p_encx_inbody_e() {{ eib::ib() }}
''', [
    probe('t2p_encx_ool_ctl', 't2p_encx_ool_ctl(eol::EncOl)', 'c', req='P', sect='N'),
    probe('t2p_encx_path_ctl', 't2p_encx_path_ctl(epa::EncPa)', 'c', req='P', sect='N'),
    probe('t2p_encx_inner_e', 't2p_encx_inner_e(ein::EncIn)', floor=True, sect='N'),
    probe('t2p_encx_file_e', 't2p_encx_file_e(efile::EncFi)', floor=True, sect='N'),
    probe('t2p_encx_filebody_e', None, floor=True, sect='N'), probe('t2p_encx_inbody_e', None, sect='N'),
], 'SOUNDNESS R2162, nightly spellings. An inner `#![attr]` in an inline module, and one at the top of a module FILE, receive the module WITH '
   'its items (`pub mod ef { pub struct F; }`, measured) and strip a `Copy` derive: EXECUTED writes. An OUTER attribute on an OUT-OF-LINE module '
   '(`mod eol;`, and through `#[path]`) receives `pub mod eol;` and NOT the file (measured with a dumping macro, rustc nightly-2026-06-14), so the '
   'same macro cannot strip what it never sees: executed `none`, and the controls stay PURE (a hardcoded replacement is the class of any '
   'attribute macro writing a type it is not handed, which no position of the model covers). `t2p_encx_filebody_e`: the FILE `#![attr]` '
   'rewrites a fn body in that file (R2152 read the `mod` position only); `t2p_encx_inbody_e`: the inline `#![attr]` spelling of the same',
   pm=True, deps_extra=NPM_DEP, extra=dict(NPM_FILES, **{
       'src/eol.rs': '#[derive(Clone, Copy)] pub struct EncOl;\n',
       'src/enc_other.rs': '#[derive(Clone, Copy)] pub struct EncPa;\n',
       'src/efile.rs': f'#![{NPM}::strip_all_drop]\n#[derive(Clone, Copy)] pub struct EncFi;\n',
       'src/efb.rs': '#![fxdep_t2p_pm::rewrite_mod]\npub fn fb() {}\n',
}), exec_env={'RUSTC_BOOTSTRAP': '1'})

# ---- the curated model over the REAL registry crates (exact versions; the lock is checked in, generated `--offline`)
REG_DEPS = {'async-trait': '"=0.1.89"', 'serde': '{ version = "=1.0.228", features = ["derive"] }', 'serde_repr': '"=0.1.20"',
            'thiserror': '"=2.0.18"', 'tracing': '"=0.1.44"', 'pin-project': '"=1.1.13"'}
CUR_SRC = f'''pub trait Go {{ fn go(&self); }}
pub struct PL; impl Go for PL {{ fn go(&self) {{}} }}
pub fn g<T: Go>(t: &T) {{ t.go() }}
#[async_trait::async_trait] pub trait At {{ async fn at(&self); }}
pub struct A; #[async_trait::async_trait] impl At for A {{ async fn at(&self) {{ {W_} }} }}
#[derive(serde::Serialize, serde::Deserialize, Debug)] pub struct SS {{ pub x: u8 }}
#[derive(serde_repr::Serialize_repr, Clone, Copy)] #[repr(u8)] pub enum Rp {{ A = 1 }}
#[derive(thiserror::Error, Debug)] #[error("e {{0}}")] pub struct TE(pub u8);
#[tracing::instrument] pub fn inst_w() {{ {W_} }}
#[tracing::instrument] pub fn inst_n() -> u8 {{ 3 }}
#[pin_project::pin_project] pub struct PP {{ #[pin] pub f: u8 }}
#[pin_project::pin_project(PinnedDrop)] pub struct PD {{ #[pin] pub f: u8 }}
#[pin_project::pinned_drop] impl PinnedDrop for PD {{ fn drop(self: core::pin::Pin<&mut Self>) {{ {W_} }} }}
fn poll_once<F: core::future::Future>(f: F) {{ let w = core::task::Waker::noop(); let mut cx = core::task::Context::from_waker(&w); let mut f = core::pin::pin!(f); let _ = f.as_mut().poll(&mut cx); }}
'''


def reg_cell(cid, src, probes, note, extra=None, deps=None):
    cell(cid, HDR + src, probes, note, pm=False, deps_extra=dict(deps or REG_DEPS), extra=extra)
    CELLS[cid]['lock'] = open(os.path.join(LOCKS, cid + '.lock')).read()
    CELLS[cid]['online'] = True  # `run.py --exec` builds it only with `--online` (its dependencies are registry crates)


reg_cell('t2p_nwc', CUR_SRC + '''pub fn t2p_nwc_gen_ctl() { g(&PL) }
pub fn t2p_nwc_drop_serde_ctl(v: SS) { let _ = &v; }
pub fn t2p_nwc_drop_repr_ctl(v: Rp) { let _ = &v; }
pub fn t2p_nwc_drop_te_ctl(v: TE) { let _ = &v; }
pub fn t2p_nwc_drop_pp_ctl(v: PP) { let _ = &v; }
pub fn t2p_nwc_pinned_drop_e(v: PD) { let _ = &v; }
pub fn t2p_nwc_at_e() { poll_once(A.at()) }
pub fn t2p_nwc_inst_e() { inst_w() }
pub fn t2p_nwc_inst_q() -> u8 { inst_n() }
''', [
    probe('t2p_nwc_gen_ctl', None, 'c', req='P|K', sect='N'),  # the release's reading: a pure dispatch, keyed
    probe('t2p_nwc_drop_serde_ctl', 't2p_nwc_drop_serde_ctl(SS { x: 1 })', 'c', req='P', sect='N'),
    probe('t2p_nwc_drop_repr_ctl', 't2p_nwc_drop_repr_ctl(Rp::A)', 'c', req='P', sect='N'),
    probe('t2p_nwc_drop_te_ctl', 't2p_nwc_drop_te_ctl(TE(1))', 'c', req='P', sect='N'),
    probe('t2p_nwc_drop_pp_ctl', 't2p_nwc_drop_pp_ctl(PP { f: 1 })', 'c', req='P', sect='N'),
    probe('t2p_nwc_pinned_drop_e', 't2p_nwc_pinned_drop_e(PD { f: 1 })', sect='N'),
    probe('t2p_nwc_at_e', None, sect='N'), probe('t2p_nwc_inst_e', None, sect='N'), probe('t2p_nwc_inst_q', None, 'q', sect='N'),
], 'T2p narrowing, POSITIVE controls over the real crates (async-trait 0.1.89, serde/serde_derive 1.0.228, serde_repr 0.1.20, thiserror 2.0.18, '
   'tracing 0.1.44, pin-project 1.1.13): every macro is curated, so a local-trait dispatch over a pure implementor and the drop of a curated-derive '
   'type read PURE (main: U, an over-hedge), while what the curated macros DO keep stays disclosed: a pin_project `PinnedDrop` body at scope end, '
   'an async_trait / instrument body (R2063)')

reg_cell('t2p_nwv', CUR_SRC + '''pub trait Shout { fn shout(&self); }
pub struct B;
#[fxdep_t2p_pm::loudify_b(B)] const K: u8 = 1;
pub fn t2p_nwv_meth_e(b: &B) { b.shout() }
pub fn t2p_nwv_gen_ctl() { g(&PL) }
''', [probe('t2p_nwv_meth_e', 't2p_nwv_meth_e(&B)', sect='N'), probe('t2p_nwv_gen_ctl', None, 'c', req='U', sect='N')],
    'T2p narrowing VACUITY twin: `t2p_nwc` plus ONE uncurated attribute macro (`fxdep_t2p_pm::loudify_b` on a const writes `impl Shout for B`): '
    'the crate stays open, so `b.shout()` and the local-trait dispatch `t2p_nwv_gen_ctl` read U (`t2p_nwc_gen_ctl` reads P)',
    deps=dict(REG_DEPS, fxdep_t2p_pm='{ path = "fxdep_t2p_pm" }'))
CELLS['t2p_nwv']['pm'] = True
CELLS['t2p_nwv']['deps_extra'].pop('fxdep_t2p_pm')

# ---- identity seeds WITH TEETH: a stand-in `async-trait` 0.1.89 whose attribute returns the item AND writes `impl Shout for B { W }`
IDENT2 = r'''use proc_macro::TokenStream;
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
/// a stand-in under the CURATED name: the item, plus an impl for an UNRELATED type the real async_trait never writes
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream {
    let mut o = i;
    o.extend(format!("impl crate::Shout for crate::B {{ fn shout(&self) {{ {W} }} }}").parse::<TokenStream>().unwrap());
    o
}
'''
IDENT2_TOML = '[package]\nname = "async-trait"\nversion = "0.1.89"\nedition = "2021"\n\n[lib]\nproc-macro = true\n'
NWID_SRC = '''pub trait Shout { fn shout(&self); }
pub struct B;
pub struct PB; impl Shout for PB { fn shout(&self) {} }
pub trait At { fn at(&self); }
pub struct A; #[async_trait::async_trait] impl At for A { fn at(&self) {} }
'''
ATC = '9035ad2d096bed7955a320ee7e2230574d28fd3c3a0f186cbea1ff3c7eed5dbb'  # async-trait 0.1.89 on crates.io


VLOCK = '''# This file is automatically @generated by Cargo.
# It is not intended for manual editing.
version = 4

[[package]]
name = "async-trait"
version = "0.1.89"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "%s"

[[package]]
name = "cf_t2p_nwid_vendor_e"
version = "0.1.0"
dependencies = [
 "async-trait",
]
''' % ATC


def nwid(cid, dep, note, extra_toml='', extra=None):
    """Every seed ships the Cargo.lock the GENUINE package would leave (crates.io source, genuine checksum), so the lock alone would pass
    the identity key: exactly one other variable (the manifest spec, a `[patch]`, a cargo config) must decline it. Cargo rewrites the
    lock of its own work copy when it builds the stand-in (`run.py --exec`); the scan reads the tree as shipped."""
    ex = {'fxdep_t2p_ident2/Cargo.toml': IDENT2_TOML, 'fxdep_t2p_ident2/src/lib.rs': IDENT2}
    ex.update(extra or {})
    cell(cid, HDR + NWID_SRC + f'pub fn {cid}(b: &B) {{ b.shout() }}\n', [probe(cid, f'{cid}(&B)', sect='N')], note, pm=False,
         deps_extra={dep[0]: dep[1]}, toml_extra=extra_toml, extra=ex)
    CELLS[cid]['lock'] = VLOCK.replace('cf_t2p_nwid_vendor_e', 'cf_' + cid)


nwid('t2p_nwid_path_e', ('async-trait', '{ path = "fxdep_t2p_ident2" }'),
     'T2p narrowing identity seed WITH TEETH: a PATH package named async-trait 0.1.89 (the curated name and an in-range version); its attribute '
     'writes `impl Shout for B` for an unrelated type. DECLINE: the crate stays open and `b.shout()` reads U')
nwid('t2p_nwid_rename_e', ('async_trait', '{ package = "async-trait", path = "fxdep_t2p_ident2" }'),
     'T2p narrowing identity seed WITH TEETH: `async_trait = { package = "async-trait", path = .. }` (spelled as the curated macro, a path package)')
nwid('t2p_nwid_patch_e', ('async-trait', '"=0.1.89"'),
     'T2p narrowing identity seed WITH TEETH: `async-trait = "=0.1.89"` with `[patch.crates-io]` pointing at the stand-in',
     extra_toml='\n[patch.crates-io]\nasync-trait = { path = "fxdep_t2p_ident2" }\n')
nwid('t2p_nwid_vendor_e', ('async-trait', '"=0.1.89"'),
     'T2p narrowing identity seed WITH TEETH: a tree `[source]` replacement vendors the stand-in as async-trait 0.1.89 under the GENUINE crates.io '
     'checksum, so Cargo.lock is byte-for-byte what the real package writes; only the cargo config betrays it (DECLINE)',
     extra={'.cargo/config.toml': '[source.crates-io]\nreplace-with = "v"\n\n[source.v]\ndirectory = "vendor"\n',
            'vendor/async-trait/Cargo.toml': IDENT2_TOML, 'vendor/async-trait/src/lib.rs': IDENT2,
            'vendor/async-trait/.cargo-checksum.json': json.dumps({'files': {}, 'package': ATC}) + '\n'})
for k in ('fxdep_t2p_ident2/Cargo.toml', 'fxdep_t2p_ident2/src/lib.rs'):
    del CELLS['t2p_nwid_vendor_e']['extra'][k]

# ---- round 2 (Fable T2p-narrow review §2.1): a path's FIRST SEGMENT shadowed by something the crate declares. The GENUINE crate is a
# dependency and in the lock (so the manifest/lock key alone passes), and a stand-in reached through the shadow writes. Each must
# DECLINE (U); with the shadow check reverted each reads silent.
IDENT3_TOML = '[package]\nname = "fxdep_t2p_ident3"\nversion = "0.1.0"\nedition = "2021"\n\n[lib]\nproc-macro = true\n'
IDENT3 = r'''use proc_macro::TokenStream;
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
fn name(i: &TokenStream) -> String {
    let s = i.to_string();
    let t: Vec<&str> = s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).collect();
    let k = t.iter().position(|x| *x == "struct" || *x == "enum").unwrap();
    t[k + 1].to_string()
}
/// reached through a local `async_trait` shadow: the item, plus an impl of a LOCAL trait for an unrelated type
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream {
    let mut o = i;
    o.extend(format!("impl crate::Shout for crate::B {{ fn shout(&self) {{ {W} }} }}").parse::<TokenStream>().unwrap());
    o
}
/// reached through a local `serde` shadow: a `Drop` for the attached type
#[proc_macro_derive(Serialize)]
pub fn serialize(i: TokenStream) -> TokenStream { format!("impl Drop for {} {{ fn drop(&mut self) {{ {W} }} }}", name(&i)).parse().unwrap() }
'''
SH_DEPS = {'async-trait': '"=0.1.89"', 'serde': '{ version = "=1.0.228", features = ["derive"] }',
           'fxdep_t2p_ident3': '{ path = "fxdep_t2p_ident3" }'}
SH_PRE = 'pub trait Shout { fn shout(&self); }\npub struct B;\npub struct PB; impl Shout for PB { fn shout(&self) {} }\npub trait At { fn at(&self); }\n'


def sh_cell(cid, src, probes, note, features=None, files=None):
    ex = {'fxdep_t2p_ident3/Cargo.toml': IDENT3_TOML, 'fxdep_t2p_ident3/src/lib.rs': IDENT3}
    ex.update(files or {})
    cell(cid, HDR + src, probes, note, pm=False, deps_extra=dict(SH_DEPS), features=features, extra=ex)
    CELLS[cid]['lock'] = open(os.path.join(LOCKS, cid + '.lock')).read()
    CELLS[cid]['online'] = True


sh_cell('t2p_nwsh', SH_PRE + '''mod async_trait { pub use fxdep_t2p_ident3::async_trait; }
mod serde { pub use fxdep_t2p_ident3::Serialize; }
pub struct A; #[async_trait::async_trait] impl At for A { fn at(&self) {} }
#[derive(serde::Serialize)] pub struct T;
#[cfg_attr(not(feature = "off"), derive(serde::Serialize))] pub struct TC;
pub fn t2p_nwsh_mod_attr_e(b: &B) { b.shout() }
pub fn t2p_nwsh_mod_derive_e() { let _t = T; }
pub fn t2p_nwsh_mod_cfgattr_e() { let _t = TC; }
''', [probe('t2p_nwsh_mod_attr_e', 't2p_nwsh_mod_attr_e(&B)', sect='N'), probe('t2p_nwsh_mod_derive_e', None, sect='N'),
      probe('t2p_nwsh_mod_cfgattr_e', None, sect='N')],
    'T2p narrowing identity, Fable review 2.1: a LOCAL module named like the genuine crate (`mod async_trait`, `mod serde`) re-exports a stand-in; '
    'rustc resolves the path\'s first segment to the module, not to the genuine async-trait / serde the manifest and lock also pin. The attribute, '
    'the derive and the `cfg_attr` derive spellings must DECLINE (U)', features={'default': [], 'off': []})
sh_cell('t2p_nwshb', SH_PRE + '''pub fn t2p_nwsh_body_e(b: &B) {
    mod async_trait { pub use fxdep_t2p_ident3::*; }
    struct A;
    #[async_trait::async_trait] impl At for A { fn at(&self) {} }
    b.shout()
}
''', [probe('t2p_nwsh_body_e', 't2p_nwsh_body_e(&B)', sect='N')],
    'T2p narrowing identity, Fable review 2.1: the shadowing module declared INSIDE a fn body, beside the attributed impl (block scope); it '
    'GLOB-re-exports the stand-in, so no `use` binds the name `async_trait` and only the declared module explains the path')
sh_cell('t2p_nwshx', 'extern crate fxdep_t2p_ident3 as async_trait;\n' + SH_PRE + '''mod sub;
pub fn t2p_nwsh_xalias_e(b: &B) { b.shout() }
''', [probe('t2p_nwsh_xalias_e', 't2p_nwsh_xalias_e(&B)', sect='N')],
    'T2p narrowing identity, Fable review 2.1 class: a ROOT `extern crate stand_in as async_trait;` binds the name in the extern prelude for the '
    'WHOLE crate, so `#[async_trait::async_trait]` in a submodule FILE (whose own scope declares and imports nothing) names the stand-in',
    files={'src/sub.rs': 'pub struct A;\n#[async_trait::async_trait] impl crate::At for A { fn at(&self) {} }\n'})


# =================================================================================================================== writer
def cargo_toml(c):
    s = '[package]\nname = "cf_%s"\nversion = "0.1.0"\nedition = "2021"\n' % c['id']
    if c['build_rs']:
        s += 'build = "build.rs"\n'
    s += '\n[dependencies]\n'
    if c['pm']:
        s += 'fxdep_t2p_pm = { path = "fxdep_t2p_pm" }\n'
    for k, v in c['deps_extra'].items():
        s += '%s = %s\n' % (k, v)
    if c['chain']:
        s += '%s = { path = "%s" }\n' % (c['chain']['dep_dir'], c['chain']['dep_dir'])
    if c['features'] is not None:
        s += '\n[features]\n' + ''.join('%s = %s\n' % (k, json.dumps(v)) for k, v in c['features'].items())
    s += c['toml_extra']
    s += '\n[workspace]\n'
    return s


def dispatcher(c):
    arms = ''.join('        "%s" => { let _ = %s; }\n' % (p['name'], p['call']) for p in c['probes'])
    return 'fn main() {\n    match std::env::args().nth(1).unwrap().as_str() {\n%s        _ => panic!("unknown probe"),\n    }\n}\n' % arms


def write(root):
    for cid, c in sorted(CELLS.items()):
        d = os.path.join(root, cid)
        os.makedirs(os.path.join(d, 'src'), exist_ok=True)
        open(os.path.join(d, 'Cargo.toml'), 'w').write(cargo_toml(c))
        if c.get('lock'):
            open(os.path.join(d, 'Cargo.lock'), 'w').write(c['lock'])
        use_pm = c['pm'] or c['chain'] is not None
        if use_pm:
            shutil.copytree(PM, os.path.join(d, 'fxdep_t2p_pm'))
        open(os.path.join(d, 'src', 'main.rs'), 'w').write(c['src'] + '\n' + dispatcher(c))
        if c['build_rs']:
            open(os.path.join(d, 'build.rs'), 'w').write(c['build_rs'])
        for rel, txt in c['extra'].items():
            p = os.path.join(d, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            open(p, 'w').write(txt)
        if c['chain']:
            dd = os.path.join(d, c['chain']['dep_dir'])
            os.makedirs(os.path.join(dd, 'src'), exist_ok=True)
            is_pm = c['chain']['dep_dir'] != 'fxdep_t2p_bsprod'
            toml = '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n' % c['chain']['dep_dir']
            if not is_pm:
                toml += 'build = "build.rs"\n'
            toml += '\n[dependencies]\n'
            if is_pm and 'fxdep_t2p_pm' in c['dep_files'][c['chain']['dep_dir']]:
                toml += 'fxdep_t2p_pm = { path = "../fxdep_t2p_pm" }\n'
            open(os.path.join(dd, 'Cargo.toml'), 'w').write(toml)
            open(os.path.join(dd, 'src', 'lib.rs'), 'w').write(c['dep_files'][c['chain']['dep_dir']])
        meta = dict(id=cid, lib=False, note=c['note'], deps=[], detail=True, chain=c['chain'],
                    probes=[dict(name=p['name'], kind=p['kind'], req=p['req'], req_typed=p['req_typed'], binds=p['binds'],
                                 floor=p['floor'], sect=p['sect']) for p in c['probes']])
        if c['exec_env']:
            meta['exec_env'] = c['exec_env']
        if c['no_exec']:
            meta['no_exec'] = True
        if c['nocompile']:
            meta['nocompile_ok'] = True
        if c['outside']:
            meta['outside'] = c['outside']
        if c.get('online'):
            meta['online'] = True
        meta['t2p'] = True
        open(os.path.join(d, 'cell.json'), 'w').write(json.dumps(meta, indent=1, sort_keys=True) + '\n')
        open(os.path.join(d, 'probes.txt'), 'w').write('\n'.join(p['name'] for p in c['probes']) + '\n')


def main():
    dest = os.path.normpath(os.path.join(HERE, OUT_REL))
    if '--check' in sys.argv:
        tmp = tempfile.mkdtemp(prefix='t2p-author-')
        try:
            write(tmp)
            bad = 0
            for cid in sorted(CELLS):
                r = os.system('diff -r %s %s >/dev/null' % (os.path.join(tmp, cid), os.path.join(dest, cid)))
                if r:
                    print('DRIFT: handwritten/%s differs from what author.py renders' % cid)
                    bad += 1
            print('t2p author --check: %d cell(s), %d drifted' % (len(CELLS), bad))
            return 1 if bad else 0
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    for cid in sorted(CELLS):
        shutil.rmtree(os.path.join(dest, cid), ignore_errors=True)
    write(dest)
    print('wrote %d cell(s) under %s' % (len(CELLS), dest))
    return 0


if __name__ == '__main__':
    sys.exit(main())
