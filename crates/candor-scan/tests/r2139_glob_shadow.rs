//! SOUNDNESS R2139 — a BODY-level glob beats every binding outside its block, and the engine reads the call through the outer
//! binding. THE HEDGE (`decls::r2139_glob_sites`, the scan.rs R2139 block): the unit carries `Unknown` naming the glob and the
//! name wherever the glob may supply it; the one exclusion is proven absence (`glob_may_supply`). Nothing is resolved, so no
//! concrete effect is added or removed. Fixtures under `soundness/glob-shadow`: `fxG` (the cells and controls), `appG` (the
//! chained consumer, the DEPENDENCY-glob spelling, and the Q cells over an unchained `depa`), `fxV`/`fxP` (visibility, cycles,
//! chains, type-only bindings, the diamond in both orders), `fxD`/`fxE` (external globs that export none of the names), `fxR`
//! (the round-2 residuals: std prefix-rule name, calibrated dependency, local re-export of an external glob), `fxJ` (+`depb`,
//! a dependency glob that lacks the name beside one that has it), `fxN` (nested fns).
//!
//! EXECUTED ground truth: `R2139_PROBE=executed cargo run --bin run` in `fxG` prints `true` for every `t*` cell (the glob's
//! body ran, reading the variable) and `false` for every control on the `pure:`/`pure2:` lines; with the variable unset every
//! line is `false`. The same in `appG` (its own `run` binary, `a_*` cells `true`, `pure:` line `false`).
//!
//! The others the same way (`R2139_PROBE=executed`); `fxE`/`fxD` print `false` throughout, `fxJ` `j2` only.
//!
//! `CANDOR_SEAMS_BIN` runs these against another candor-scan binary (how the pre-fix failures were recorded: 0.44.2 and
//! 3f67731e read every true cell ABSENT, `[Fs]`/`[Env]` without `Unknown`, or with only a pre-existing hedge, so `deny Env
//! Unknown` exited 0).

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
    let d = std::env::temp_dir().join(format!("candor-r2139-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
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

fn scan_cmd(dir: &Path, cache: &Path, deps: Option<&str>, instr: bool) -> Command {
    let mut cmd = Command::new(bin());
    cmd.arg(dir);
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY", "CANDOR_R977_DEBUG"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    if instr {
        cmd.env("CANDOR_R977_DEBUG", "1");
    }
    cmd.env("CANDOR_CACHE_DIR", cache);
    cmd
}

fn scan(dir: &Path, cache: &Path, deps: Option<&str>, instr: bool, out: Option<&Path>) -> Rows {
    let o = scan_cmd(dir, cache, deps, instr).arg("--json").output().expect("run candor-scan");
    assert_eq!(o.status.code(), Some(0), "scan failed: {}", String::from_utf8_lossy(&o.stderr));
    if let Some(p) = out {
        std::fs::write(p, &o.stdout).unwrap();
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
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

fn gate(dir: &Path, cache: &Path, deps: Option<&str>, policy: &str, work: &Path) -> i32 {
    let p = work.join(format!("p{}.pol", N.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    scan_cmd(dir, cache, deps, false).arg("--policy").arg(&p).output().expect("run candor-scan").status.code().unwrap_or(-1)
}

fn has(r: &Rows, q: &str, e: &str) -> bool {
    r.get(q).is_some_and(|v| v.0.iter().any(|x| x == e))
}

/// the unit carries THIS hedge: `Unknown` with a reason naming the glob and the name
fn hedged(r: &Rows, q: &str, glob: &str, name: &str) -> bool {
    let why = format!("unresolved:`{name}` may resolve through the body-level glob `use {glob}::*`");
    has(r, q, "Unknown") && r.get(q).is_some_and(|v| v.1.iter().any(|w| w.starts_with(&why)))
}

/// the unit carries no R2139 reason at all
fn unhedged(r: &Rows, q: &str) -> bool {
    !r.get(q).is_some_and(|v| v.1.iter().any(|w| w.contains("may resolve through the body-level glob")))
}

fn produce(fxn: &str, work: &Path, cache: &Path, deps: Option<&str>) -> (PathBuf, Rows, PathBuf) {
    let d = work.join(fxn);
    copy_tree(&fx(fxn), &d);
    let rep = work.join(format!("{fxn}.json"));
    let r = scan(&d, cache, deps, false, Some(&rep));
    (d, r, rep)
}

/// rustc runs the glob's body in every cell (EXECUTED): the outer binding is a module-level named `use` (t1), of a classified std
/// fn (t2), renamed (t3), a local `use` under a STD glob (t4), a `use` in an enclosing block (t5), a module-level glob (t6), the
/// call inside a local macro's expansion (t7), a `let` closure in an enclosing block (t8), the prelude `drop` (t9), a `pub(crate)`
/// glob member (t10), a glob of a module that re-exports by glob (t11), the module's own item (t12), a MODULE head (t13), the fn's
/// own parameter (t14), a nested fn (t15). (unit, glob, name)
const CELLS: &[(&str, &str, &str)] = &[
    ("k::t1_named_use", "crate::zz", "g"),
    ("k::t2_classified", "crate::zz", "metadata"),
    ("k::t3_renamed_use", "crate::zz", "gr"),
    ("k::t4_std_glob", "std::env", "var"),
    ("k::t5_block_use", "crate::zz", "g"),
    ("k::t6_modlevel_glob", "crate::zz", "h"),
    ("k::t7_macro", "crate::zz", "g"),
    ("k::t8_let_closure", "crate::zz", "lc"),
    ("k::t9_prelude", "crate::zz", "drop"),
    ("k::t10_pubcrate", "crate::zz", "gc"),
    ("k::t11_transitive", "crate::rd", "g"),
    ("t12_root_item", "crate::zz", "f"),
    ("t13_module_head", "crate::zz", "other"),
    ("k::t14_param", "crate::zz", "g"),
    ("k::t15_nested_fn", "crate::zz", "g"),
];
/// The outer binding wins and the exclusion PROVES it: an explicit `use` of a declared fn in the glob's block or nested in it
/// (c3, c4, c11), a glob of a read module that binds nothing named `g` (c5), no glob (c6, c7), a `let` in the glob's own block
/// before the call (c8).
const PURE_PROVEN: &[&str] = &[
    "k::c3_same_block", "k::c4_nested_use", "k::c5_glob_lacks", "k::c6_no_glob", "c7_module_head", "k::c8_same_block_let",
    "k::c11_nested_own_use",
];
/// The outer binding wins but the hedge cannot prove it, so these are OVER-HEDGED (executed pure): a PRIVATE glob member (c1 —
/// visibility is not consulted), a types-namespace-only one (c2 — the namespace is not split), std globs that export no `g`
/// (c9, c10 — an external glob's exports are not known). Asserted so a change to the over-hedge is seen.
/// SOUNDNESS R2143 round 3 — and c12, an enum glob whose payload is `u8` in a module that ALSO globs `crate::zz::*`: that glob
/// could supply a type named `u8`, so the payload is not proven drop-free and the variant `g` is hedged.
const OVER_HEDGED: &[(&str, &str, &str)] = &[
    ("k::c1_private", "crate::zz", "pv"),
    ("k::c2_types_ns", "crate::zz", "mt"),
    ("k::c9_std_fs_lacks", "std::fs", "g"),
    ("k::c10_std_other", "std::process", "g"),
    ("k::c12_enum_glob", "self::Ev", "g"),
];

#[test]
fn r2139_a_body_glob_that_may_supply_the_name_hedges_the_unit() {
    let work = tmp("fx");
    let cache = work.join("cache");
    let (d, r, _) = produce("fxG", &work, &cache, None);
    for (q, glob, name) in CELLS {
        // t6/t9/t12: the call stays a BARE leaf (no outer `use` binds it) and the glob's module declares the fn, so the engine's
        // leaf link already reaches the glob's fn — charged (t9 `Env`) or, beside a second same-named def, hedged `ambiguous:`
        // (t6, t12) — on 0.44.2 and main too; R2139 adds nothing there
        let amb = r.get(*q).is_some_and(|v| v.1.iter().any(|w| w == "ambiguous:same-name local defs"));
        let pre = matches!(*q, "k::t6_modlevel_glob" | "t12_root_item") && amb || *q == "k::t9_prelude" && has(&r, q, "Env");
        assert!(pre || hedged(&r, q, glob, name), "`{q}` must carry the R2139 hedge for `{name}` under `{glob}`: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env Unknown {q}"), &work), 1, "deny Env Unknown {q}");
    }
    // nothing is resolved: the outer binding's own charge stays, and no concrete effect appears that main did not have
    assert!(has(&r, "k::t2_classified", "Fs") && !has(&r, "k::t2_classified", "Env"), "{:?}", r.get("k::t2_classified"));
    assert!(!has(&r, "k::t1_named_use", "Env"), "a hedge, not a resolution: {:?}", r.get("k::t1_named_use"));
    for q in PURE_PROVEN {
        assert!(unhedged(&r, q) && !has(&r, q, "Unknown") && !has(&r, q, "Env"), "control `{q}` must stay clean: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env Unknown {q}"), &work), 0, "deny Env Unknown {q}");
    }
    for (q, glob, name) in OVER_HEDGED {
        assert!(hedged(&r, q, glob, name) && !has(&r, q, "Env"), "over-hedged control `{q}`: {:?}", r.get(*q));
    }
}

#[test]
fn r2139_the_fixture_reaches_the_hedge() {
    // The reach counter names the hedged site, so the `Unknown` above is this route's and not another's.
    let work = tmp("reach");
    let d = work.join("fxG");
    copy_tree(&fx("fxG"), &d);
    let o = scan_cmd(&d, &work.join("c"), None, true).arg("--json").output().expect("run candor-scan");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.lines().any(|l| l == "R2139HEDGE\tk::t1_named_use\tcrate::zz\tg\tv"), "no R2139HEDGE line for `k::t1`: {err}");
    assert!(err.lines().any(|l| l == "R2139HEDGE\tt13_module_head\tcrate::zz\tother\tt"), "no R2139HEDGE line for `t13`: {err}");
}

/// Visibility is NOT consulted (two hand resolutions of it fabricated), so every cell is hedged whether or not the glob's member is
/// visible to the importer: true cells (p4, p9, p7; `fxP` below) and the private/`pub(super)` controls alike. Only a glob that binds
/// nothing named so, at any visibility, is excluded.
#[test]
fn r2139_visibility_is_never_an_exclusion() {
    let work = tmp("vis");
    let cache = work.join("cache");
    let (d, r, _) = produce("fxV", &work, &cache, None);
    for (q, glob, name) in [("k::p4_pub_use", "crate::zz", "h"), ("k::p9_pub_mod_rename", "crate::zz", "ld"), ("outer::p7_pubsuper_seen", "self::zi", "q")] {
        assert!(hedged(&r, q, glob, name), "cell `{q}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env Unknown {q}"), &work), 1, "{q}");
    }
    // OVER-HEDGED (executed pure): private `use`, private glob, private child mod, pub glob of a private fn, `pub(super)` unseen
    for q in ["k::p1_priv_use", "k::p2_priv_glob", "k::p3_priv_mod", "k::p5_pub_glob_priv_fn", "k::p6_pubsuper_unseen"] {
        assert!(has(&r, q, "Unknown") && !has(&r, q, "Env"), "over-hedged control `{q}`: {:?}", r.get(q));
    }
    assert!(unhedged(&r, "k::c_none"), "{:?}", r.get("k::c_none"));
}

/// Fable's round-2 probe grid, every true cell (EXECUTED `true`) hedged — including the order-dependent diamond, in both orders,
/// the `pub(super)` glob seen from inside its parent, and a PRIVATE type-only binding beside a pub glob that supplies the value.
#[test]
fn r2139_the_round_two_grid_hedges_every_true_cell() {
    let work = tmp("grid");
    let cache = work.join("cache");
    let (d, r, _) = produce("fxP", &work, &cache, None);
    for q in [
        "a::k::v1_in_scope", "a::k::v9_in_scope_use", "par::v2_in_par", "par::v11_in_par", "k::v3_cycle_a", "k::v3_cycle_b",
        "k::v4_pubcrate_mod_chain", "k::v4_pubcrate_use_chain", "k::v5_shadow_h_control", "k::v6_type_only_pub",
        "k::v6_type_only_priv", "k::v7_struct_assoc", "a::k3::v10_diamond", "a::k4::v10_diamond_rev",
    ] {
        assert!(has(&r, q, "Unknown") && !unhedged(&r, q), "true cell `{q}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env Unknown {q}"), &work), 1, "{q}");
    }
    // a glob cycle that binds no `g` anywhere is PROVEN not to supply it
    assert!(unhedged(&r, "k::v3_cycle_none"), "{:?}", r.get("k::v3_cycle_none"));
    assert!(unhedged(&r, "k::c_none"), "{:?}", r.get("k::c_none"));
}

/// The round-2 residuals, silent on 0.44.2, 3f67731e and both resolution rounds: hedged now.
#[test]
fn r2139_the_round_two_residuals_are_hedged() {
    let work = tmp("res");
    let cache = work.join("cache");
    let (d, r, _) = produce("fxR", &work, &cache, None);
    for (q, glob, name) in [
        ("r1_std_prefix_real", "std::os::unix::fs", "symlink"),
        ("r2_calibrated_unchained", "tokio::fs", "read"),
        ("r3_local_reexport_ext_glob", "crate::rex", "g"),
        ("r3b_local_reexport_std_prefix", "crate::rex2", "symlink"),
    ] {
        assert!(hedged(&r, q, glob, name), "`{q}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Fs Unknown {q}"), &work), 1, "{q}");
    }
    assert!(unhedged(&r, "c_none"), "{:?}", r.get("c_none"));
    // nested fns: the glob reaches the nested fn's call (n3, n5, n6 true) and, as the engine's flat nested-fn model already
    // charges an uncalled nested body to its enclosing unit, n4 is over-hedged in the same way
    let (_, n, _) = produce("fxN", &work, &cache, None);
    for q in ["n3_nested_glob_called", "n5_param_masked", "n6_outer_glob_nested_call", "n4_nested_glob_uncalled"] {
        assert!(hedged(&n, q, "crate::loudm", "g"), "`{q}`: {:?}", n.get(q));
    }
    assert!(unhedged(&n, "c_none"), "{:?}", n.get("c_none"));
}

/// External globs whose exports are not known are never excluded: every `fxE`/`fxD` cell is executed PURE and hedged (the
/// over-hedge this row pays), and none gains a concrete effect.
#[test]
fn r2139_an_external_glob_is_hedged_and_never_charged() {
    let work = tmp("ext");
    let cache = work.join("cache");
    let (_, r, _) = produce("fxD", &work, &cache, None);
    for q in [
        "s_net", "s_io", "s_thread", "s_time", "s_unixfs", "s_proc", "s_mem", "s_ffi", "s_fs", "s_env", "d_tokio_fs",
        "d_tokio_process", "d_tokio_net", "d_async_std_fs", "d_tokio_root",
    ] {
        assert!(r.get(q).is_some_and(|v| v.0 == ["Unknown"]), "`{q}` must carry Unknown and no effect: {:?}", r.get(q));
    }
    assert!(!r.contains_key("c_none"), "{:?}", r.get("c_none"));
    let (_, e, _) = produce("fxE", &work, &cache, None);
    for q in ["e1_io_file", "e3_io_tcp", "e4_fmt_cmd", "e5_path_remove", "e7_io_var", "e9_tokio_io_file", "e12_tokio_sync_remove", "e14_tokio_net_file"] {
        assert!(e.get(q).is_some_and(|v| v.0 == ["Unknown"]), "`{q}`: {:?}", e.get(q));
    }
}

#[test]
fn r2139_the_chained_consumer_closes_deny_env_unknown() {
    let work = tmp("app");
    let cache = work.join("cache");
    let (_, _, rep) = produce("fxG", &work, &cache, None);
    let deps = rep.to_string_lossy().into_owned();
    let (app, r, _) = produce("appG", &work, &cache, Some(&deps));
    for u in ["a_t1", "a_t2", "a_t4", "a_t13", "a20_dep_glob", "q::q1_outer_unchained_glob_chained"] {
        assert!(has(&r, u, "Unknown"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env Unknown {u}"), &work), 1, "{u}");
    }
    assert!(hedged(&r, "a20_dep_glob", "gshlib::zz", "g"), "{:?}", r.get("a20_dep_glob"));
    // no glob: no R2139 reason (`a_c20` keeps the `ambiguous:` hedge it has on 0.44.2 and main)
    for u in ["a_c20_no_glob", "q::q2_outer_unchained"] {
        assert!(unhedged(&r, u) && !has(&r, u, "Env"), "`{u}`: {:?}", r.get(u));
    }
    // a dependency glob that lacks the name (j1, executed pure) is hedged like the one that has it (j2): a dependency module's
    // exports are not proven here, chained or not
    let (_, b, brep) = produce("depb", &work, &cache, None);
    assert!(b.values().all(|v| !v.0.iter().any(|x| x == "Unknown")), "{b:?}");
    let bdeps = brep.to_string_lossy().into_owned();
    for deps in [None, Some(bdeps.as_str())] {
        let (_, j, _) = produce("fxJ", &work.join(if deps.is_some() { "c" } else { "u" }), &cache, deps);
        assert!(hedged(&j, "j2_exact_hit", "depb::b", "g") && hedged(&j, "j1_tail2_miss", "depb::a::b", "g"), "{j:?}");
        assert!(!has(&j, "j1_tail2_miss", "Env"), "{j:?}");
    }
}
