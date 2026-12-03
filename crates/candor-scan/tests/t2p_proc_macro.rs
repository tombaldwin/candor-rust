//! Lane T2p — proc macros and build-script output on the default (hand) arm: the floor cells of the T2p attack matrix
//! (`soundness/cfgtwin/fx/t2p_*`, EXECUTED ground truth in `soundness/cfgtwin/expect.tsv`'s `exec` column, readings of main in its
//! `main` column). Every `_e` asserted here read ABSENT, `[]` or a bare dispatch key with no `Unknown` on main and on published
//! 0.44.2, over a probe whose proc-macro-generated (or included) code really writes its marker, so each test fails on that code.
//!
//! candor never runs a proc macro or a build script (the no-execution invariant): every reading is a DISCLOSURE (`Unknown` with a
//! reason naming the macro, the attribute, the include or the module), never an effect taken from an expansion. Pure twins of the
//! same macro kind are disclosed too where the site cannot tell them apart; they are asserted never CHARGED.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

type Rows = BTreeMap<String, (Vec<String>, Vec<String>)>; // fn -> (inferred, unknownWhy)

static N: AtomicUsize = AtomicUsize::new(0);

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/cfgtwin/fx").join(cell)
}

fn run(dir: &Path, out: &Path, cache: &Path, deps: Option<&Path>) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candor-scan"));
    cmd.arg(dir).arg("--out").arg(out.join("r"));
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    cmd.env("CANDOR_CACHE_DIR", cache);
    let o = cmd.output().expect("run candor-scan");
    let rc = o.status.code().unwrap_or(-1);
    assert!(rc == 0 || rc == 1, "scan failed: {}", String::from_utf8_lossy(&o.stderr));
}

fn rows_in(out: &Path) -> Rows {
    let mut r = Rows::new();
    for e in std::fs::read_dir(out).unwrap() {
        let p = e.unwrap().path();
        if !p.file_name().unwrap().to_string_lossy().ends_with(".scan.json") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        for f in v["functions"].as_array().unwrap() {
            if f["interfaceUnion"].as_bool().unwrap_or(false) {
                continue; // a union row is no unit; the units are what a gate's scope names
            }
            let s = |k: &str| -> Vec<String> {
                f[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
            };
            r.insert(f["fn"].as_str().unwrap().to_string(), (s("inferred"), s("unknownWhy")));
        }
    }
    r
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("candor-t2p-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn scan_dir(dir: &Path) -> Rows {
    let d = tmp("dir");
    run(dir, &d.join("solo"), &d.join("c"), None);
    let r = rows_in(&d.join("solo"));
    let _ = std::fs::remove_dir_all(&d);
    r
}

fn scan(cell: &str) -> Rows {
    scan_dir(&fx(cell))
}

/// The consumer scanned over the producer's report (`dep` is the producer's directory inside the cell).
fn scan_chained(cell: &str, dep: &str) -> Rows {
    let d = tmp(cell);
    run(&fx(cell).join(dep), &d.join("dep"), &d.join("c"), None);
    run(&fx(cell), &d.join("chain"), &d.join("c"), Some(&d.join("dep")));
    let r = rows_in(&d.join("chain"));
    let _ = std::fs::remove_dir_all(&d);
    r
}

fn row<'a>(r: &'a Rows, probe: &str) -> Option<&'a (Vec<String>, Vec<String>)> {
    r.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v)
}
/// `probe` carries `Unknown` with a reason containing `frag` (the disclosure is on the unit that lost the effect)
fn hedged(r: &Rows, probe: &str, frag: &str) -> bool {
    row(r, probe).is_some_and(|(i, w)| i.iter().any(|x| x == "Unknown") && w.iter().any(|x| x.contains(frag)))
}
fn charged(r: &Rows, probe: &str) -> bool {
    row(r, probe).is_some_and(|(i, _)| i.iter().any(|x| x != "Unknown"))
}
fn has_unknown(r: &Rows, probe: &str) -> bool {
    row(r, probe).is_some_and(|(i, _)| i.iter().any(|x| x == "Unknown"))
}
/// `probe` carries `Unknown` (by propagation from a callee) and SOME unit of the report carries the reason at the site
fn reached(r: &Rows, probe: &str, frag: &str) -> bool {
    has_unknown(r, probe) && r.values().any(|(_, w)| w.iter().any(|x| x.contains(frag)))
}

#[test]
fn r2151_a_ufcs_or_path_call_over_a_derive_made_impl_is_disclosed() {
    let r = scan("t2p_dv");
    assert!(hedged(&r, "t2p_dv_ufcs_e", "third-party derive on `A2` may implement `go`"), "<A2 as Go>::go: {r:?}");
    assert!(hedged(&r, "t2p_dv_path_e", "third-party derive on `A3` may implement `go`"), "A3::go: {r:?}");
    let r = scan("t2p_dvo");
    assert!(hedged(&r, "t2p_dvo_ufcs_e", "third-party derive on `C2` may implement `sneak`"), "{r:?}");
    // the inherent method a derive writes beside a PURE blanket impl (`impl<T: Debug> Go for T`): `A2::go` is the derive's
    let r = scan("t2p_dvi");
    assert!(hedged(&r, "t2p_dvi_ufcs_e", "third-party derive on `A2` may implement `go`"), "{r:?}");
    for q in ["t2p_dv_ufcs_p", "t2p_dv_path_p"] {
        assert!(!charged(&scan("t2p_dv"), q), "{q} must not be charged");
    }
}

#[test]
fn r2152_an_attribute_macro_on_a_non_fn_item_is_disclosed_at_the_receiver() {
    let r = scan("t2p_att");
    assert!(hedged(&r, "t2p_att_meth_e", "attribute macro on `B1` may implement `shout`"), "struct attribute, method: {r:?}");
    assert!(hedged(&r, "t2p_att_ufcs_e", "attribute macro on `B2` may implement `shout`"), "struct attribute, UFCS: {r:?}");
    // an attribute on a `const`, an `extern` block, an item in a fn body: any local type may be given the impl
    for (cell, probe) in [("t2p_ato", "t2p_ato_meth_e"), ("t2p_atx", "t2p_at_extern_e"), ("t2p_atl", "t2p_at_fnbody_item_e")] {
        let r = scan(cell);
        assert!(hedged(&r, probe, "may implement `shout` for `B`"), "{probe}: {r:?}");
    }
    // a `trait` attribute that writes a provided method a written `impl Tr for A2 {}` then supplies
    let r = scan("t2p_atf");
    assert!(hedged(&r, "t2p_atT_meth_e", "may implement `go` for `A2`"), "{r:?}");
    // a `mod` attribute rewrites every body in it
    let r = scan("t2p_atm");
    assert!(hedged(&r, "m::f", "on module `m` may rewrite this body") && has_unknown(&r, "t2p_atm_call_e"), "{r:?}");
}

#[test]
fn r2153_a_cfg_attr_wrapped_third_party_derive_is_disclosed() {
    let r = scan("t2p_dvc");
    assert!(hedged(&r, "t2p_dvc_meth_e", "third-party derive on `CA` may implement `go`"), "{r:?}");
    assert!(hedged(&r, "t2p_dvc_attr_e", "attribute macro on `CB` may implement `shout`"), "{r:?}");
    // a written impl answers: the derive under a predicate that may hold adds no doubt over a member the source shows
    assert!(!has_unknown(&r, "t2p_dvc_off_p") && !charged(&r, "t2p_dvc_off_p"), "{r:?}");
}

#[test]
fn r1804_r2154_a_dispatch_beside_a_visible_pure_implementor_is_disclosed() {
    let why = "may implement `Sneak` for a type no source shows";
    let r = scan("t2p_dvo");
    // the dispatch SITES carry the reason; their callers carry the `Unknown`
    for p in ["t2p_dvo_gen_s", "t2p_dvo_dyn_e", "t2p_dvo_impltrait_s"] {
        assert!(hedged(&r, p, why), "{p}: {r:?}");
    }
    for p in ["t2p_dvo_gen_e", "t2p_dvo_impltrait_e"] {
        assert!(reached(&r, p, why), "{p}: {r:?}");
    }
    let r = scan("t2p_dvg");
    assert!(reached(&r, "t2p_dv_gen_e", "may implement `Go`") && reached(&r, "t2p_dv_dyn_e", "may implement `Go`"), "R2154: {r:?}");
    let r = scan("t2p_attg");
    assert!(reached(&r, "t2p_att_gen_e", "may implement `Shout`") && reached(&r, "t2p_att_dyn_e", "may implement `Shout`"), "{r:?}");
    // VACUITY CONTROL: the same dispatch where the only derive is std's reads as before (no proc macro, no doubt)
    let r = scan("t2p_dvoc");
    for p in ["t2p_dvo_closed_s", "t2p_dvo_closed_ctl"] {
        assert!(!has_unknown(&r, p), "{p} must stay undisclosed without a proc macro: {r:?}");
    }
}

#[test]
fn r1804_chained_the_producer_union_row_carries_the_doubt_to_the_consumer_key() {
    let c = scan_chained("t2p_dvchain", "fxdep_t2p_prod");
    assert!(charged(&c, "t2p_ch_live_ctl"), "the join must be LIVE (the hand-written writer charges chained): {c:?}");
    for p in ["t2p_dv_chain_gen_e", "t2p_dvo_chain_gen_e", "t2p_dvo_chain_dyn_e", "t2p_dvo_chain_libgen_e"] {
        assert!(has_unknown(&c, p), "{p} chained: {c:?}");
    }
}

#[test]
fn r1805_a_fn_made_by_an_item_position_proc_macro_is_disclosed_in_crate_and_chained() {
    let r = scan("t2p_flic");
    assert!(hedged(&r, "t2p_fli_call_e", "`t2p_boom` may be an item a proc macro adds to this module"), "{r:?}");
    let c = scan_chained("t2p_dvchain", "fxdep_t2p_prod");
    assert!(hedged(&c, "t2p_fli_chain_e", "`pc_boom` may be an item a proc macro adds to `fxdep_t2p_prod`"), "chained: {c:?}");
    // a proc-macro-made impl, and an item-position invocation's Drop
    let r = scan("t2p_flii");
    assert!(hedged(&r, "t2p_fli_impl_e", "may implement `load_it` for `A`"), "{r:?}");
}

#[test]
fn type_position_a_destructor_a_proc_macro_may_write_is_disclosed_at_the_scope_end() {
    let r = scan("t2p_dv");
    for p in ["t2p_dv_type_e", "t2p_dv_type_let_e", "t2p_dv_type_vec_e"] {
        assert!(hedged(&r, p, "a `Drop` impl this scan cannot read"), "{p}: {r:?}");
    }
    assert!(hedged(&scan("t2p_att"), "t2p_att_type_e", "give `BD` a `Drop`"));
    assert!(hedged(&scan("t2p_flit"), "t2p_fli_type_e", "give `A` a `Drop`"));
    let c = scan_chained("t2p_dvchain", "fxdep_t2p_prod");
    assert!(hedged(&c, "t2p_dv_chain_type_e", "a proc macro in `fxdep_t2p_prod` may give `D` a `Drop`"), "chained: {c:?}");
}

#[test]
fn r2146_r2150_no_absence_proof_stands_over_a_module_a_proc_macro_may_extend() {
    let r = scan("t2p_dvgl");
    assert!(has_unknown(&r, "t2p_dv_glob_e"), "derive-added fn under a body glob: {r:?}");
    assert!(has_unknown(&r, "t2p_dvt_glob_e"), "derive-added type alias under an enum glob: {r:?}");
    // CONTROLS: the same globs over modules with no proc macro are still proven (the exclusion path is reached)
    assert!(!has_unknown(&r, "t2p_dv_glob_ctl"), "{r:?}");
    let r = scan("t2p_atm");
    assert!(has_unknown(&r, "t2p_atm_glob_e") && has_unknown(&r, "t2p_atm_type_glob_e"), "{r:?}");
    assert!(!has_unknown(&r, "t2p_atm_glob_ctl") && !has_unknown(&r, "t2p_atm_type_glob_p"), "{r:?}");
}

#[test]
fn r2155_r2156_an_include_in_a_body_is_disclosed() {
    assert!(hedged(&scan("t2p_bs7"), "t2p_inc_body_e", "an `include!` in this body"), "OUT_DIR include in a body");
    assert!(hedged(&scan("t2p_bs3"), "t2p_inc_esc_e", "an `include!` in this body"), "an include escaping the root");
    // `include_str!` is a value, not code
    assert!(!has_unknown(&scan("t2p_bs3"), "t2p_inc_esc_p"));
}

#[test]
fn r2064_residual_a_proc_macro_reexported_through_a_facade_is_disclosed() {
    let r = scan("t2p_fle");
    assert!(hedged(&r, "t2p_fli_facade_e", "proc-macro `fxdep_t2p_pm_mkw!` expansion not read"), "{r:?}");
    // the `macro_rules!` control stays a charge, not a hedge
    assert!(charged(&r, "t2p_fle_macro_rules_ctl"), "{r:?}");
}

/// The destructor disclosure is narrowed only by facts that exclude a destructor outright: a `Copy` type has none (E0184), and a
/// derive under a `cfg_attr` whose feature the default build leaves off is not applied there. A non-`Copy` twin of the same shape
/// is still disclosed, so the narrowing is shown to be what moved.
#[test]
fn the_destructor_disclosure_spares_copy_types_and_default_off_features_only() {
    let d = tmp("narrow");
    let pm = d.join("pm");
    std::fs::create_dir_all(pm.join("src")).unwrap();
    std::fs::write(pm.join("Cargo.toml"), "[package]\nname = \"pm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\nproc-macro = true\n").unwrap();
    std::fs::write(pm.join("src/lib.rs"), "").unwrap();
    let app = d.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\npm = { path = \"../pm\" }\nserde = { version = \"1\", optional = true }\n[features]\ndefault = []\nextra = []\n",
    )
    .unwrap();
    std::fs::write(
        app.join("src/lib.rs"),
        "#[derive(Clone, Copy, pm::LoudDrop)] pub struct Cp;\n\
         #[derive(pm::LoudDrop)] pub struct Open;\n\
         #[cfg_attr(feature = \"extra\", derive(pm::LoudDrop))] pub struct OffDecl;\n\
         #[cfg_attr(feature = \"serde\", derive(pm::LoudDrop))] pub struct OffOpt;\n\
         #[cfg_attr(not(feature = \"extra\"), derive(pm::LoudDrop))] pub struct OnNot;\n\
         pub fn t_cp(x: Cp) {}\n\
         pub fn t_open(x: Open) {}\n\
         pub fn t_off_decl(x: OffDecl) {}\n\
         pub fn t_off_opt(x: OffOpt) {}\n\
         pub fn t_on_not(x: OnNot) {}\n",
    )
    .unwrap();
    let r = scan_dir(&app);
    let _ = std::fs::remove_dir_all(&d);
    assert!(hedged(&r, "t_open", "give `Open` a `Drop`"), "the non-Copy twin is disclosed: {r:?}");
    assert!(hedged(&r, "t_on_not", "give `OnNot` a `Drop`"), "a predicate true by default applies the derive: {r:?}");
    for p in ["t_cp", "t_off_decl", "t_off_opt"] {
        assert!(!has_unknown(&r, p), "{p}: {r:?}");
    }
}

/// SOUNDNESS R2159 — the `Copy` exemption's two holes (Fable T2p merge review 1.1), EXECUTED in `t2p_cpy`, silent on 0.44.3 and
/// main: (a) an attribute macro placed BEFORE `#[derive(Clone, Copy)]` strips the derive and writes a `Drop`; (b) a third-party
/// derive whose leaf is `Copy` (qualified, or imported bare by `use pm::Copy;`) writes one. The plain std `Copy` control, with no
/// macro on it, stays pure: the exemption still spares what E0184 really proves.
#[test]
fn r2159_the_copy_exemption_needs_std_copy_and_no_attribute_macro() {
    let r = scan("t2p_cpy");
    for (p, ty) in [("t2p_cpy_strip_e", "SC"), ("t2p_cpy_named_e", "DC"), ("t2p_cpy_named_use_e", "DU")] {
        assert!(hedged(&r, p, &format!("give `{ty}` a `Drop`")), "{p}: {r:?}");
        assert!(!charged(&r, p), "{p} is disclosed, never charged from an expansion: {r:?}");
    }
    assert!(!has_unknown(&r, "t2p_cpy_plain_ctl"), "a std `Copy` type no macro touches has no destructor: {r:?}");
}

/// SOUNDNESS R2160 — a ONE-segment attribute macro beside a derive (`#[derive(Debug)] #[my_attr] struct S`) was read as a derive
/// helper. A helper is in scope only through its derive, never by import: one the scope imports, globs, or gets from a
/// `#[macro_use] extern crate` is a macro (EXECUTED in `t2p_r2160` / `t2p_r2160mu`: a `Drop` at the scope end and an `impl Shout`
/// at a method call, silent on 0.44.3 and main).
#[test]
fn r2160_a_one_segment_attribute_beside_a_derive_is_a_macro_unless_a_helper() {
    let r = scan("t2p_r2160");
    assert!(hedged(&r, "t2p_r2160_use_e", "give `S1` a `Drop`"), "{r:?}");
    assert!(hedged(&r, "t2p_r2160_glob_e", "give `S2` a `Drop`"), "{r:?}");
    assert!(hedged(&r, "t2p_r2160_meth_e", "may implement `shout`"), "{r:?}");
    let m = scan("t2p_r2160mu");
    assert!(hedged(&m, "t2p_r2160_mu_e", "give `S3` a `Drop`"), "{m:?}");
}

/// The T2p NARROWING — the curated model (`t2p_model`) over the REAL registry crates (`t2p_nwc`, the lock checked in): every macro
/// there is a published one whose generated shape is stated, so a local-trait dispatch over a pure implementor and the drop of a
/// curated-derive type read pure (EXECUTED: nothing written), while what the macros DO keep stays disclosed — pin_project's
/// `PinnedDrop` body at the scope end (EXECUTED write), the async_trait / instrument bodies (R2063). Its vacuity twin (`t2p_nwv`,
/// one uncurated attribute macro beside the same curated ones) keeps the crate open. Needs no network: the scan reads manifests
/// and the lock as data; a cargo config with a `[source]` replacement on the machine running this would (correctly) decline all.
#[test]
fn t2p_narrowing_curated_macros_withdraw_only_what_their_shape_excludes() {
    let r = scan("t2p_nwc");
    for p in ["t2p_nwc_gen_ctl", "t2p_nwc_drop_serde_ctl", "t2p_nwc_drop_pp_ctl", "t2p_nwc_drop_te_ctl", "t2p_nwc_drop_repr_ctl"] {
        assert!(!has_unknown(&r, p), "{p} is withdrawn: {r:?}");
    }
    assert!(hedged(&r, "t2p_nwc_pinned_drop_e", "give `PD` a `Drop`"), "`PinnedDrop` keeps the destructor hedge: {r:?}");
    assert!(has_unknown(&r, "t2p_nwc_at_e") && has_unknown(&r, "t2p_nwc_inst_e"), "R2063 stays on the attached bodies: {r:?}");
    let v = scan("t2p_nwv");
    assert!(has_unknown(&v, "t2p_nwv_gen_ctl"), "an uncurated macro beside curated ones still opens the crate: {v:?}");
    assert!(hedged(&v, "t2p_nwv_meth_e", "may implement `shout` for `B`"), "{v:?}");
}

/// The identity key's TEETH: a stand-in under the curated package name `async-trait` 0.1.89, shipped beside the Cargo.lock the
/// GENUINE package leaves, whose attribute also writes `impl Shout for B` for an unrelated type (EXECUTED). A path dependency, a
/// `package =` rename onto a path, a `[patch]`, and a tree `[source]` replacement each DECLINE, so the crate stays open and
/// `b.shout()` stays disclosed; a model keyed on the spelling or the lock alone would read it pure.
#[test]
fn t2p_narrowing_identity_declines_a_stand_in_under_the_curated_name() {
    for c in ["t2p_nwid_path_e", "t2p_nwid_rename_e", "t2p_nwid_patch_e", "t2p_nwid_vendor_e"] {
        let r = scan(c);
        assert!(hedged(&r, c, "may implement `shout` for `B`"), "{c}: {r:?}");
    }
}

/// Fable T2p-narrow review §2.1 — the identity key must not be fooled by something the crate declares or binds under the
/// dependency's NAME: a local `mod async_trait`/`mod serde` re-exporting a stand-in (attribute, derive and `cfg_attr` derive
/// spellings), the same module declared inside a fn body, and a root `extern crate stand_in as async_trait;` seen from a
/// submodule file. The genuine crates are dependencies in every cell's lock; each stand-in writes (EXECUTED). Each must decline,
/// so the crate-open / destructor hedge stays.
#[test]
fn t2p_narrowing_identity_declines_a_first_segment_the_crate_shadows() {
    let r = scan("t2p_nwsh");
    assert!(hedged(&r, "t2p_nwsh_mod_attr_e", "may implement `shout` for `B`"), "{r:?}");
    assert!(hedged(&r, "t2p_nwsh_mod_derive_e", "give `T` a `Drop`"), "{r:?}");
    assert!(hedged(&r, "t2p_nwsh_mod_cfgattr_e", "give `TC` a `Drop`"), "{r:?}");
    let b = scan("t2p_nwshb");
    assert!(hedged(&b, "t2p_nwsh_body_e", "may implement `shout` for `B`"), "{b:?}");
    let x = scan("t2p_nwshx");
    assert!(hedged(&x, "t2p_nwsh_xalias_e", "may implement `shout` for `B`"), "{x:?}");
}

/// SOUNDNESS R2162 — an attribute macro on an ENCLOSING item receives every type declared inside it as tokens, so it may strip an
/// inner `#[derive(Clone, Copy)]` and write a `Drop` (Fable's `s4`). EXECUTED in `t2p_enc` (stable spellings: an inline `mod`,
/// nested, under `cfg_attr`, and a type with no `Copy` at all) and `t2p_encx` (nightly spellings built with RUSTC_BOOTSTRAP: an inner
/// `#![attr]` in an inline module, one at the top of a module FILE, which also rewrites that file's fn bodies); every `_e` read
/// ABSENT on 0.44.3 and on main. The same module with no attribute (`t2p_enc_noattr_ctl`, the vacuity twin) stays pure, and so does an
/// OUTER attribute on an OUT-OF-LINE `mod m;` (measured: rustc hands it `mod m;`, not the file, so the macro never sees the type).
#[test]
fn r2162_an_attribute_macro_on_an_enclosing_item_opens_the_types_it_receives() {
    let r = scan("t2p_enc");
    for (p, ty) in [("t2p_enc_mod_e", "EncS"), ("t2p_enc_mod_nc_e", "EncN"), ("t2p_enc_nest_e", "EncD"), ("t2p_enc_cfga_e", "EncC")] {
        assert!(hedged(&r, p, &format!("give `{ty}` a `Drop`")), "{p}: {r:?}");
        assert!(!charged(&r, p), "{p} is disclosed, never charged from an expansion: {r:?}");
    }
    assert!(!has_unknown(&r, "t2p_enc_noattr_ctl"), "a `Copy` type no macro receives has no destructor: {r:?}");
    let x = scan("t2p_encx");
    assert!(hedged(&x, "t2p_encx_inner_e", "give `EncIn` a `Drop`"), "{x:?}");
    assert!(hedged(&x, "t2p_encx_file_e", "give `EncFi` a `Drop`"), "{x:?}");
    assert!(reached(&x, "t2p_encx_filebody_e", "on module `efb` may rewrite this body"), "{x:?}");
    for c in ["t2p_encx_ool_ctl", "t2p_encx_path_ctl"] {
        assert!(!has_unknown(&x, c), "{c}: an outer attribute on an out-of-line module never receives its types: {x:?}");
    }
}

/// SOUNDNESS R2162, the file `#![attr]` reading's exclusion: `#![cfg_attr(rustfmt, rustfmt_skip)]` at the top of a module file
/// (term 0.7.0's `names.rs`, the first corpus A/B's only hit) is an inert rustfmt marker, so it opens neither the file's types nor
/// its bodies. The control is the same file under an uncurated `#![pm::rewrite]`, which does both.
#[test]
fn r2162_a_file_rustfmt_skip_marker_opens_nothing_but_a_file_attribute_macro_does() {
    let mk = |inner: &str| -> Rows {
        let d = tmp("r2162file");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"r2162f\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
        std::fs::write(
            d.join("src/main.rs"),
            "mod names;\npub fn probe_drop(v: names::N) { let _ = &v; }\npub fn probe_body() { names::body() }\nfn main() {}\n",
        )
        .unwrap();
        std::fs::write(d.join("src/names.rs"), format!("{inner}\n#[derive(Clone, Copy)] pub struct N;\npub fn body() {{}}\n")).unwrap();
        let r = scan_dir(&d);
        let _ = std::fs::remove_dir_all(&d);
        r
    };
    let skip = mk("#![cfg_attr(rustfmt, rustfmt_skip)]");
    assert!(!has_unknown(&skip, "probe_drop") && !has_unknown(&skip, "probe_body"), "{skip:?}");
    let ctl = mk("#![pm::rewrite]");
    assert!(hedged(&ctl, "probe_drop", "give `N` a `Drop`"), "{ctl:?}");
    assert!(reached(&ctl, "probe_body", "on module `names` may rewrite this body"), "{ctl:?}");
}
