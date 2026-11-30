//! SOUNDNESS R2139 — a BODY-level glob beats every binding outside its block, and the engine read the call through the outer
//! binding (`decls::r2139_glob_calls`). Fixtures: `soundness/glob-shadow/fxG` (the cells and controls) and `appG` (the chained
//! consumer, plus the DEPENDENCY-glob spelling).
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

fn scan_cmd(dir: &Path, cache: &Path, deps: Option<&str>, off: bool) -> Command {
    let mut cmd = Command::new(bin());
    cmd.arg(dir);
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY", "CANDOR_R2139_OFF"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    if off {
        cmd.env("CANDOR_R2139_OFF", "1");
    }
    cmd.env("CANDOR_CACHE_DIR", cache);
    cmd
}

fn scan(dir: &Path, cache: &Path, deps: Option<&str>, off: bool, out: Option<&Path>) -> Rows {
    let o = scan_cmd(dir, cache, deps, off).arg("--json").output().expect("run candor-scan");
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
    "t13_module_head", "k::t14_param",
];
/// The outer binding wins: a private glob member (c1), a types-namespace-only one (c2), an explicit `use` in the glob's block
/// or nested in it (c3, c4), a glob that lacks the name (c5, c9 `std::fs`, c10 `std::process`), no glob (c6, c7), a `let` in the
/// glob's own block before the call (c8).
const PURE: &[&str] = &[
    "k::c1_private", "k::c2_types_ns", "k::c3_same_block", "k::c4_nested_use", "k::c5_glob_lacks", "k::c6_no_glob",
    "c7_module_head", "k::c8_same_block_let", "k::c9_std_fs_lacks", "k::c10_std_other",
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
fn r2139_the_kill_switch_restores_the_outer_binding_reading() {
    // The fixture reaches the code: with the switch set, the named-`use` cell reads as it did on 0.44.2.
    let work = tmp("off");
    let d = work.join("fxG");
    copy_tree(&fx("fxG"), &d);
    let on = scan(&d, &work.join("c1"), None, false, None);
    let off = scan(&d, &work.join("c2"), None, true, None);
    assert!(has(&on, "k::t1_named_use", "Env"), "{:?}", on.get("k::t1_named_use"));
    assert!(!off.contains_key("k::t1_named_use"), "{:?}", off.get("k::t1_named_use"));
    assert_eq!(off.get("k::t2_classified").cloned().unwrap_or_default(), vec!["Fs".to_string()]);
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
    for u in ["a_t1", "a_t2", "a_t4", "a_t13", "a20_dep_glob"] {
        assert!(has(&r, u, "Env"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env {u}"), &work), 1, "{u}");
    }
    for u in ["a_c1", "a_c20_no_glob"] {
        assert!(!has(&r, u, "Env"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, Some(&deps), &format!("deny Env {u}"), &work), 0, "{u}");
    }
}
