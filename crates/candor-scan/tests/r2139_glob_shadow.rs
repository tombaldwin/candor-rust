//! SOUNDNESS R2139 — a BODY-level glob beats every binding outside its block, and the engine read the call through the outer
//! binding (`decls::r2139_glob_calls`). Fixtures: `soundness/glob-shadow/fxG` (the cells and controls), `appG` (the chained
//! consumer, the DEPENDENCY-glob spelling, and Fable's Q cells over an unchained `depa`), `fxV` (round 2: a glob imports only
//! what is VISIBLE to the importer through it) and `fxD` (round 2: std and dependency globs that export no `g`, where a
//! classifier PREFIX rule must not charge the synthesised path; `cargo run --offline --bin run` against the cargo cache).
//!
//! EXECUTED ground truth: `R2139_PROBE=executed cargo run --bin run` in `fxG` prints `true` for every `t*` cell (the glob's
//! body ran, reading the variable) and `false` for every control on the `pure:`/`pure2:` lines; with the variable unset every
//! line is `false`. The same in `appG` (its own `run` binary, `a_*` cells `true`, `pure:` line `false`).
//!
//! `CANDOR_SEAMS_BIN` runs these against another candor-scan binary (how the pre-fix failures were recorded: 0.44.2 and
//! 3f67731e read every `t*` cell ABSENT, `[Fs]`, or with only a pre-existing hedge, `deny Env` exit 0).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

type Rows = BTreeMap<String, Vec<String>>;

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
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY", "CANDOR_R2139_INSTR"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    if instr {
        cmd.env("CANDOR_R2139_INSTR", "1");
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
        let inf = f["inferred"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        r.insert(f["fn"].as_str().unwrap().to_string(), inf);
    }
    r
}

fn gate(dir: &Path, cache: &Path, deps: Option<&str>, policy: &str, work: &Path) -> i32 {
    let p = work.join(format!("p{}.pol", N.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    scan_cmd(dir, cache, deps, false).arg("--policy").arg(&p).output().expect("run candor-scan").status.code().unwrap_or(-1)
}

fn has(r: &Rows, q: &str, e: &str) -> bool {
    r.get(q).is_some_and(|v| v.iter().any(|x| x == e))
}

/// rustc runs the glob's body in every cell: the outer binding is a module-level named `use` (t1), of a classified std fn (t2),
/// renamed (t3), a local `use` under a STD glob (t4), a `use` in an enclosing block (t5), a module-level glob (t6), the call
/// inside a local macro's expansion (t7), a `let` closure in an enclosing block (t8), the prelude `drop` (t9), a `pub(crate)`
/// glob member (t10), a glob of a module that re-exports by glob (t11), the module's own item (t12), a MODULE head (t13), the
/// fn's own parameter (t14).
const CELLS: &[&str] = &[
    "k::t1_named_use", "k::t2_classified", "k::t3_renamed_use", "k::t4_std_glob", "k::t5_block_use", "k::t6_modlevel_glob",
    "k::t7_macro", "k::t8_let_closure", "k::t9_prelude", "k::t10_pubcrate", "k::t11_transitive", "t12_root_item",
    "t13_module_head", "k::t14_param", "k::t15_nested_fn",
];
/// The outer binding wins: a private glob member (c1), a types-namespace-only one (c2), an explicit `use` in the glob's block
/// or nested in it (c3, c4), a glob that lacks the name (c5, c9 `std::fs`, c10 `std::process`), no glob (c6, c7), a `let` in the
/// glob's own block before the call (c8).
const PURE: &[&str] = &[
    "k::c1_private", "k::c2_types_ns", "k::c3_same_block", "k::c4_nested_use", "k::c5_glob_lacks", "k::c6_no_glob",
    "c7_module_head", "k::c8_same_block_let", "k::c9_std_fs_lacks", "k::c10_std_other", "k::c11_nested_own_use",
];

#[test]
fn r2139_a_body_glob_beats_the_outer_binding_and_the_glob_s_callee_is_charged() {
    let work = tmp("fx");
    let cache = work.join("cache");
    let d = work.join("fxG");
    copy_tree(&fx("fxG"), &d);
    let r = scan(&d, &cache, None, false, None);
    for q in CELLS {
        assert!(has(&r, q, "Env"), "`{q}` must carry the glob's Env: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env {q}"), &work), 1, "deny Env {q}");
    }
    // the outer binding's own charge is kept (a union, nothing removed)
    assert!(has(&r, "k::t2_classified", "Fs"), "{:?}", r.get("k::t2_classified"));
    for q in PURE {
        assert!(!has(&r, q, "Env"), "control `{q}` must stay uncharged: {:?}", r.get(*q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env {q}"), &work), 0, "deny Env {q}");
    }
}

#[test]
fn r2139_the_fixture_reaches_the_synthesised_call() {
    // The reach counter names the path added for the named-`use` cell, so the charge above is this route's and not another's.
    let work = tmp("reach");
    let d = work.join("fxG");
    copy_tree(&fx("fxG"), &d);
    let o = scan_cmd(&d, &work.join("c"), None, true).arg("--json").output().expect("run candor-scan");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.lines().any(|l| l.starts_with("R2139GLOB\tk\tg\tcrate::zz::g")), "no R2139GLOB line for `k::t1`: {err}");
}

/// ROUND 2 — a glob imports only what is VISIBLE to the importer through it. Controls (rustc runs the outer pure binding): a
/// PRIVATE `use` in the glob's module (p1), a PRIVATE glob there (p2), a PRIVATE child module (p3), a pub glob of a module whose
/// fn is private (p5), a `pub(super)` fn seen from outside its parent (p6). Cells: a pub re-export (p4), a pub module rename
/// (p9), the `pub(super)` fn seen from inside its parent (p7).
#[test]
fn r2139_a_glob_supplies_only_names_visible_to_the_importer() {
    let work = tmp("vis");
    let cache = work.join("cache");
    let d = work.join("fxV");
    copy_tree(&fx("fxV"), &d);
    let r = scan(&d, &cache, None, false, None);
    for q in ["k::p4_pub_use", "k::p9_pub_mod_rename", "outer::p7_pubsuper_seen"] {
        assert!(has(&r, q, "Env"), "`{q}`: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env {q}"), &work), 1, "deny Env {q}");
    }
    for q in ["k::p1_priv_use", "k::p2_priv_glob", "k::p3_priv_mod", "k::p5_pub_glob_priv_fn", "k::p6_pubsuper_unseen", "k::c_none"] {
        assert!(!r.contains_key(q), "control `{q}` must stay ABSENT: {:?}", r.get(q));
        assert_eq!(gate(&d, &cache, None, &format!("deny Env {q}"), &work), 0, "deny Env {q}");
    }
}

/// ROUND 2 — an external glob that exports no `g` (rustc: `unused import`, the outer pure `g` runs) must not reach a classifier
/// PREFIX rule through the synthesised path (`std::os::unix::fs::`, `tokio::fs::`, `tokio::net::`, `async_std::fs::`).
#[test]
fn r2139_an_external_glob_charges_no_name_it_is_not_known_to_export() {
    let work = tmp("ext");
    let cache = work.join("cache");
    let d = work.join("fxD");
    copy_tree(&fx("fxD"), &d);
    let r = scan(&d, &cache, None, false, None);
    for q in [
        "s_net", "s_io", "s_thread", "s_time", "s_unixfs", "s_proc", "s_mem", "s_ffi", "s_fs", "s_env", "d_tokio_fs",
        "d_tokio_process", "d_tokio_net", "d_async_std_fs", "d_tokio_root", "c_none",
    ] {
        assert!(r.get(q).is_none_or(|v| v.is_empty()), "`{q}` must carry no effect: {:?}", r.get(q));
    }
}

#[test]
fn r2139_the_chained_consumer_and_a_dependency_glob_are_charged() {
    let work = tmp("app");
    let cache = work.join("cache");
    let d = work.join("fxG");
    copy_tree(&fx("fxG"), &d);
    let rep = work.join("fxG.json");
    scan(&d, &cache, None, false, Some(&rep));
    let app = work.join("appG");
    copy_tree(&fx("appG"), &app);
    let deps = rep.to_string_lossy().into_owned();
    let r = scan(&app, &cache, Some(&deps), false, None);
    for u in ["a_t1", "a_t2", "a_t4", "a_t13", "a20_dep_glob", "q::q1_outer_unchained_glob_chained"] {
        assert!(has(&r, u, "Env"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env {u}"), &work), 1, "{u}");
    }
    for u in ["a_c1", "a_c20_no_glob", "q::q2_outer_unchained", "q::m2::q3_glob_unchained"] {
        assert!(!has(&r, u, "Env"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env {u}"), &work), 0, "{u}");
    }
}
