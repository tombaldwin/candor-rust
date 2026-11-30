//! SOUNDNESS R2143 — R2139's hedge recorded only CALL heads written under a body-level glob. rustc resolves a name INTO the glob in
//! every position, so a value, a type, a struct literal, a trait, a format capture, a macro's own name, a crate-local template's
//! names and a dependency macro's expansion were silent (`deny Env Unknown` exit 0 on 0.44.2 and ea531b16). THE HEDGE: every
//! such position carries R2139's `Unknown`, and a macro whose template this crate does not hold carries one naming the macro;
//! an ENUM glob (declared at the glob's path, as main places it) is excluded only when its values are proven to run nothing when
//! dropped. Nothing here removes a hedge main ea531b16 has: round 4 withdrew the re-export placement.
//!
//! EXECUTED ground truth, `soundness/glob-shadow/fxH`: `R2143_PROBE=1 cargo run --bin run` prints `true` for every `e*` cell or a
//! `DROP ..` line on stderr (e8d, e10b, e13, e18, e19d, e21, e22), and `false` with nothing on stderr for every `c*` control;
//! with the variable unset nothing prints `true` or `DROP`. `appH` (chained over fxH) the same for its `a*` wrappers.
//! `CANDOR_SEAMS_BIN` runs these against another binary (0.44.2 and ea531b16 fail every true cell).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

/// fn -> (inferred, unknownWhy)
type Rows = BTreeMap<String, (Vec<String>, Vec<String>)>;

fn bin() -> PathBuf {
    std::env::var_os("CANDOR_SEAMS_BIN").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_candor-scan")))
}

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/glob-shadow").join(cell)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("candor-r2143-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let (s, t) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            if e.file_name() != "target" && e.file_name() != ".candor" {
                copy_tree(&s, &t);
            }
        } else if e.file_name() != "Cargo.lock" {
            std::fs::copy(&s, &t).unwrap();
        }
    }
}

fn scan_cmd(dir: &Path, cache: &Path, deps: Option<&str>) -> Command {
    let mut cmd = Command::new(bin());
    cmd.arg(dir);
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY", "CANDOR_R977_DEBUG"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    cmd.env("CANDOR_CACHE_DIR", cache);
    cmd
}

fn scan(dir: &Path, cache: &Path, deps: Option<&str>, out: &Path) -> Rows {
    let o = scan_cmd(dir, cache, deps).arg("--out").arg(out).output().expect("run candor-scan");
    assert_eq!(o.status.code(), Some(0), "scan failed: {}", String::from_utf8_lossy(&o.stderr));
    let parent = out.parent().unwrap();
    let stem = out.file_name().unwrap().to_string_lossy().into_owned();
    let rep = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.starts_with(&format!("{stem}.")) && n.ends_with(".scan.json")
        }))
        .expect("report");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&rep).unwrap()).unwrap();
    assert!(v.get("unanalyzed").is_none(), "premise: a COMPLETE report");
    let mut r = Rows::new();
    for f in v["functions"].as_array().into_iter().flatten() {
        let strs = |k: &str| -> Vec<String> {
            f[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        r.insert(f["fn"].as_str().unwrap().to_string(), (strs("inferred"), strs("unknownWhy")));
    }
    r
}

fn report_path(out: &Path) -> String {
    let parent = out.parent().unwrap();
    let stem = out.file_name().unwrap().to_string_lossy().into_owned();
    std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.starts_with(&format!("{stem}.")) && n.ends_with(".scan.json")
        }))
        .expect("report")
        .to_string_lossy()
        .into_owned()
}

fn gate(dir: &Path, cache: &Path, deps: Option<&str>, policy: &str, work: &Path) -> i32 {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let p = work.join(format!("p{n}.pol"));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    scan_cmd(dir, cache, deps)
        .arg("--policy")
        .arg(&p)
        .arg("--out")
        .arg(work.join(format!("g{n}")))
        .output()
        .expect("run candor-scan")
        .status
        .code()
        .unwrap_or(-1)
}

fn has(r: &Rows, q: &str, e: &str) -> bool {
    r.get(q).is_some_and(|v| v.0.iter().any(|x| x == e))
}

fn why(r: &Rows, q: &str, needle: &str) -> bool {
    r.get(q).is_some_and(|v| v.1.iter().any(|w| w.contains(needle)))
}

fn unhedged(r: &Rows, q: &str) -> bool {
    !r.get(q).is_some_and(|v| v.1.iter().any(|w| w.contains("body-level glob")))
}

/// (unit, the reason fragment that must name the glob and the position's name or macro)
const CELLS: &[(&str, &str)] = &[
    ("k::e8b_dep_macro_metavar", "the macro `depm::callx!` expands here with a template this scan did not read"),
    ("k::e8c_dep_macro_template", "the macro `depm::callg8c_ext!` expands here with a template this scan did not read"),
    ("k::e8d_dep_macro_value", "the macro `depm::bindv!` expands here"),
    ("k::e10b_unit_struct_value", "`S10b` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e11_type_annotation", "`D11` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e12a_fn_value_local", "`g12` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e12b_fn_value_map", "`gu12` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e13_struct_literal", "`S13` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e14_qself_trait", "`Tr14` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e15_turbofish", "`D11` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e16_dyn_trait", "`Tr16` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e17f_format_capture", "`S17f` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e18_enum_glob_drop", "`S18` may resolve through the body-level glob `use crate::zz::E18::*`"),
    ("k::e19d_reexported_enum_drop", "`Io19d` may resolve through the body-level glob `use crate::pm::Er19d::*`"),
    ("k::e20_reexported_module", "`g20` may resolve through the body-level glob `use crate::pm::m20::*`"),
    ("k::e21_local_template_value", "`S10b` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e22_local_macro_value", "`S10b` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e24_macro_name", "the macro `mac24!` may resolve through the body-level glob `use crate::zz::*`"),
    ("k::e27_local_impl_trait", "`Tr27` may resolve through the body-level glob `use crate::zz::*`"),
    // round 2 (Fable's `pq` cells, EXECUTED `DROP Loud` / `true`): an enum glob whose variant PAYLOAD owns a Drop, re-exported
    // (q6–q8, q10: hedged on ea531b16, deleted by 8aacc82c) or direct (q9: silent on 0.44.2 and ea531b16), and the macro-name
    // residuals (r1: a crate-local `foo` out of textual scope beside `use depm::foo`; r2: `use depm::println`)
    ("pq::k::q6_reexport_vec_pop", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    ("pq::k::q7_reexport_option", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    ("pq::k::q8_reexport_take", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    ("pq::k::q9_direct_vec_pop", "`A` may resolve through the body-level glob `use crate::pq::zz::ErD::*`"),
    ("pq::k::q10_reexport_holder_vec", "`AH` may resolve through the body-level glob `use crate::pq::pm::ErH::*`"),
    ("pq::k::r1_local_macro_name_collides_with_dep", "the macro `foo!` expands here with a template this scan did not read"),
    ("pq::k::q17_matches_guard_value", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    // round 3 (Fable's round-2 `pq2` cells, EXECUTED): a closure scrutinee in `matches!` (a1; the round-2 pattern skip mis-split
    // it), payloads spelled with std names that the enum's module binds elsewhere (b1 `use std::io::Result`, b2 a crate alias) or
    // that are not proven (b4 `Box<dyn Tr>`, b6 generic `T`), the scrutinee side (a6), a dependency `matches!` (a3), and a glob
    // const beating a fn parameter (d1)
    ("pq::k2::a1_matches_closure_params", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    ("pq::k2::a6_matches_scrutinee_value", "`A` may resolve through the body-level glob `use crate::pq::pm::ErP::*`"),
    ("pq::k2::b1_reexport_io_result_payload", "`AR` may resolve through the body-level glob `use crate::pq::pm::ErR::*`"),
    ("pq::k2::b2_reexport_local_alias_result", "`AR2` may resolve through the body-level glob `use crate::pq::pm::ErR2::*`"),
    ("pq::k2::b4_reexport_dyn_payload", "`AT` may resolve through the body-level glob `use crate::pq::pm::ErT::*`"),
    ("pq::k2::b6_reexport_generic_payload", "`AG` may resolve through the body-level glob `use crate::pq::pm::ErG::*`"),
    ("pq::r3::a3_dep_matches_named_use", "the macro `matches!` expands here with a template this scan did not read"),
    ("pq::k2::d1_param_vs_glob_const", "`v` may resolve through the body-level glob `use crate::pq::cst::*`"),
    ("pq::r2::r2_dep_macro_named_like_std", "the macro `println!` expands here with a template this scan did not read"),
    ("k::e8a_local_macro", "`g8` may resolve through the body-level glob `use crate::zz::*`"),
];
/// executed PURE and proven: a glob that binds none of the names
/// (c31), std macros and a captured LOCAL (c32), an enum glob with no Drop in value/call/pattern position (c33) and under a
/// dependency macro (c34)
/// and round 2's: a re-exported enum whose payload is `u32` (c6), the q6–q10 bodies with no glob (c6b, c7b, c8b, c10b), the
/// dependency macros with no glob (c7, c8)
const CONTROLS: &[&str] = &[
    "k::c31_glob_lacks_names", "k::c32_std_macros_local_capture", "k::c33_enum_glob_values",
    "k::c34_dep_macro_enum_glob", "pq::k::c6b_vec_pop_no_glob", "pq::k::c7b_option_no_glob",
    "pq::k::c8b_take_no_glob", "pq::k::c10b_holder_vec_no_glob", "pq::k::c7_dep_macro_no_glob", "pq::r2::c8_dep_std_named_no_glob",
    // round 3: the same bodies with no glob (Fable's round-2 `pq2` controls)
    "pq::k2::c_a1_closure_params_no_glob", "pq::k2::c_b1_io_result_no_glob", "pq::k2::c_b2_local_alias_no_glob",
    "pq::k2::c_d1_param_no_glob", "pq::r3::c_a3_dep_matches_no_glob",
];

fn produce(work: &Path, cache: &Path) -> (PathBuf, Rows, String, String) {
    let depm = work.join("depm");
    copy_tree(&fx("depm"), &depm);
    scan(&depm, cache, None, &work.join("out/depm"));
    let dep = report_path(&work.join("out/depm"));
    let d = work.join("fxH");
    copy_tree(&fx("fxH"), &d);
    let r = scan(&d, cache, Some(&dep), &work.join("out/fxH"));
    let rep = report_path(&work.join("out/fxH"));
    (d, r, rep, dep)
}

#[test]
fn r2143_every_position_under_a_body_glob_is_hedged() {
    let work = tmp("fx");
    let cache = work.join("cache");
    let (d, r, _, dep) = produce(&work, &cache);
    for (q, w) in CELLS {
        assert!(has(&r, q, "Unknown") && why(&r, q, w), "`{q}` must carry `{w}`: {:?}", r.get(*q));
        // a hedge, not a resolution: no concrete effect is added
        assert!(!has(&r, q, "Env"), "`{q}`: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, Some(&dep), &format!("deny Env Unknown {q}"), &work), 1, "deny Env Unknown {q}");
    }
    for q in CONTROLS {
        assert!(unhedged(&r, q) && !has(&r, q, "Unknown") && !has(&r, q, "Env"), "control `{q}`: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, Some(&dep), &format!("deny Env Unknown {q}"), &work), 0, "deny Env Unknown {q}");
    }
}

#[test]
fn r2143_the_chained_consumer_closes_deny_env_unknown() {
    let work = tmp("app");
    let cache = work.join("cache");
    let (_, _, rep, dep) = produce(&work, &cache);
    let deps = format!("{rep}:{dep}");
    let app = work.join("appH");
    copy_tree(&fx("appH"), &app);
    let r = scan(&app, &cache, Some(&deps), &work.join("out/appH"));
    for u in ["a8b", "a8c", "a10b", "a11", "a12a", "a13", "a17f", "a18", "a19d", "a24", "aq6", "aq9", "ar1", "ar2"] {
        assert!(has(&r, u, "Unknown"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env Unknown {u}"), &work), 1, "{u}");
    }
    // control (`ac19`, a re-exported enum glob, is hedged as on main since round 4)
    let u = "ac31";
    assert!(!has(&r, u, "Unknown"), "`{u}`: {:?}", r.get(u));
    assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env Unknown {u}"), &work), 0, "{u}");
}

/// Round 4 — an enum reached through a RE-EXPORT is not placed (three rounds of placing it deleted true hedges main carried), so a
/// glob of one is hedged exactly as on main ea531b16: the payload-free c19/c6 (over-hedges, as on main) and the payload-drop
/// e19d/q6/q10 alike; and a re-exported module (e20) too.
#[test]
fn r2143_a_reexported_enum_glob_is_hedged_as_on_main() {
    let work = tmp("reexp");
    let cache = work.join("cache");
    let (_, r, _, _) = produce(&work, &cache);
    for (q, n) in [
        ("k::e19d_reexported_enum_drop", "Io19d"),
        ("k::c19_reexported_enum", "Io19"),
        ("k::e20_reexported_module", "g20"),
        ("pq::k::q6_reexport_vec_pop", "A"),
        ("pq::k::q10_reexport_holder_vec", "AH"),
        ("pq::k::c6_reexport_nothing_loud", "AN"),
    ] {
        assert!(why(&r, q, &format!("`{n}` may resolve through the body-level glob")), "{q}: {:?}", r.get(q));
    }
}

/// Round 3 — Fable's round-2 `pq3`, ported as `fxH3`: a crate that declares no type named `Result`, so a payload spelled
/// `Result<u8>` under `use std::io::Result` (b1) or `use std::thread::Result` (b3) was proven drop-free by its std LEAF on
/// 80b45021 (0/0) while rustc drops a `LoudErr` / `Loud` (EXECUTED). Std-named containers are no longer proven. And a crate-root
/// `#[macro_use] extern crate depm` binds `matches!` (a4). (`a4n`, a re-exported enum glob, is hedged as on main since round 4.)
/// (round 3 text:) `a4n` (an enum whose only payload is `u32`, its module binding nothing
/// of that name) is the removal that stands.
#[test]
fn r2143_std_named_payloads_are_not_proven_drop_free() {
    let work = tmp("h3");
    let cache = work.join("cache");
    let depm = work.join("depm");
    copy_tree(&fx("depm"), &depm);
    scan(&depm, &cache, None, &work.join("out/depm"));
    let dep = report_path(&work.join("out/depm"));
    let d = work.join("fxH3");
    copy_tree(&fx("fxH3"), &d);
    let r = scan(&d, &cache, Some(&dep), &work.join("out/fxH3"));
    for (q, w) in [
        ("k3::b1_reexport_io_result_payload", "`AR` may resolve through the body-level glob `use crate::pm::ErR::*`"),
        ("k3::b3_reexport_thread_result_payload", "`AR3` may resolve through the body-level glob `use crate::pm::ErR3::*`"),
        ("k3::a4_macro_use_dep_matches", "the macro `matches!` expands here with a template this scan did not read"),
    ] {
        assert!(has(&r, q, "Unknown") && why(&r, q, w), "`{q}` must carry `{w}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, Some(&dep), &format!("deny Env Unknown {q}"), &work), 1, "{q}");
    }
    for q in ["k3::c_b1_io_result_no_glob", "k3::c_b3_thread_result_no_glob"] {
        assert!(!has(&r, q, "Unknown"), "`{q}`: {:?}", r.get(q));
    }
}

/// Round 4 — Fable's round-3 probe `pq4` (+ the attribute proc-macro `depm4`), ported as `fxH4`. Each `t*` cell is a re-exported enum
/// glob whose payload drops a `Loud` (EXECUTED) through a `#[cfg]` twin (t1 alias, t1b `use`, t2 `super::`, t5 `crate::` path),
/// an attribute macro's `type u8` (t8), a struct twin (t3), a `use`-bound primitive (t6), a recursive enum (t7), or a body-level enum
/// shadow (t9); 80b67deb read t1/t1b/t2/t5/t8 drop-free. With no re-export placement every one is hedged as on main, and so is
/// t10 (executed pure; an over-hedge main also has).
#[test]
fn r2143_cfg_twin_and_attr_macro_payloads_stay_hedged() {
    let work = tmp("h4");
    let cache = work.join("cache");
    let m = work.join("depm4");
    copy_tree(&fx("depm4"), &m);
    let d = work.join("fxH4");
    copy_tree(&fx("fxH4"), &d);
    let r = scan(&d, &cache, None, &work.join("out/fxH4"));
    for q in [
        "k4::t1_cfg_twin_alias", "k4::t1b_cfg_twin_use", "k4::t2_cfg_twin_super_path", "k4::t5_cfg_twin_crate_path",
        "k4::t6_prim_bound_by_use", "k4::t7_recursive_enum_loud", "k4::t8_attr_macro_alias_u8", "k4::t9_body_enum_shadows_module_enum",
        "k4::t10_drop_free_enum_payload",
    ] {
        assert!(has(&r, q, "Unknown") && why(&r, q, "may resolve through the body-level glob"), "`{q}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env Unknown {q}"), &work), 1, "{q}");
    }
    assert!(!has(&r, "k4::c_t1_no_glob", "Unknown"), "{:?}", r.get("k4::c_t1_no_glob"));
}
