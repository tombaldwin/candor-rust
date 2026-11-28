//! Lane rust-floor-hedges-3 — the pre-existing silences the floor rule exposes on published v0.44.0, from the rust-analyzer
//! shadow differential: the 17 unhedged (B) corpus sites as one-variable shapes (`fh3b`, `fh3u`), R2061, the three proc-macro
//! shapes (`fh3pm`: R2062 derive, R2063 attribute, R2064 function-like), and the (C) rows this lane closes (R1323, R1571, R1701,
//! R1735, R1764, R1777/R1778, R1827). The fixtures are checked-in matrix cells (`soundness/cfgtwin/fx`); every `_e` probe writes
//! its marker when run (`run.py --exec`) and every `_q` probe does not. Each `_e` reads ABSENT or `[]` with no `Unknown` on
//! v0.44.0 and on main (the `pub` / `main` columns of `soundness/cfgtwin/expect.tsv`), so a test here fails on that code.
//!
//! Resolutions read the real effect (`Fs`); hedges read `Unknown` with a reason true of the site. A `_q` asserted `Unknown` is a
//! pure twin the same undecidable site covers (a proc-macro attribute that rewrites nothing, a glob-named trait's quiet default),
//! named here so it is counted rather than hidden.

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
            let s = |k: &str| -> Vec<String> {
                f[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
            };
            r.insert(f["fn"].as_str().unwrap().to_string(), (s("inferred"), s("unknownWhy")));
        }
    }
    r
}

/// (standalone rows, chained rows) — chained over the cell's dependency report when it has one (`dep`), else equal to standalone.
fn scan(cell: &str, dep: Option<&str>) -> (Rows, Rows) {
    let d = std::env::temp_dir().join(format!("candor-floor3-{cell}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    run(&fx(cell), &d.join("solo"), &d.join("c"), None);
    let solo = rows_in(&d.join("solo"));
    let chained = match dep {
        Some(dep) => {
            run(&fx(cell).join(dep), &d.join("dep"), &d.join("c"), None);
            run(&fx(cell), &d.join("chain"), &d.join("c"), Some(&d.join("dep")));
            rows_in(&d.join("chain"))
        }
        None => solo.clone(),
    };
    let _ = std::fs::remove_dir_all(&d);
    (solo, chained)
}

fn row<'a>(r: &'a Rows, probe: &str) -> Option<&'a (Vec<String>, Vec<String>)> {
    r.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v)
}
fn has(r: &Rows, p: &str, e: &str) -> bool {
    row(r, p).is_some_and(|(i, _)| i.iter().any(|x| x == e))
}
fn pure(r: &Rows, p: &str) -> bool {
    row(r, p).is_none_or(|(i, _)| i.is_empty())
}
/// The reason is on the unit that lost the effect (the site), asked of the whole report.
fn why(r: &Rows, frag: &str) -> bool {
    r.values().any(|(_, w)| w.iter().any(|x| x.contains(frag)))
}

#[test]
fn b_sqlx_await_on_a_provided_member_of_a_generic_field_drives_the_local_future() {
    // `self.socket.flush().await` with `socket: S`, `S: Sock`, `fn flush(&mut self) -> Fl<'_, Self>`: a RESOLUTION, `Fl::poll`'s `Fs`.
    let (r, _) = scan("fh3b", None);
    assert!(has(&r, "fh3b_await_e", "Fs"), "fh3b_await_e: {r:?}");
    assert!(pure(&r, "fh3b_await_q"), "the `Cm` twin must stay pure: {r:?}");
}

#[test]
fn r2061_a_field_typed_by_an_instantiated_struct_parameter_is_disclosed() {
    let (r, _) = scan("fh3b", None);
    assert!(has(&r, "fh3b_gparam_e", "Unknown") && why(&r, "untyped receiver of `into_idle`"), "fh3b_gparam_e: {r:?}");
    assert!(pure(&r, "fh3b_gparam_q"), "{r:?}");
}

#[test]
fn b_cc_a_std_handle_out_of_a_tuple_payload_is_disclosed() {
    let (r, _) = scan("fh3b", None);
    assert!(has(&r, "fh3b_pat_e", "Unknown") && why(&r, "untyped tuple-payload binding `cmd` (`status` is effectful on std Command)"), "{r:?}");
    assert!(pure(&r, "fh3b_pat_q"), "`s.len()` names no handle member: {r:?}");
}

#[test]
fn b_criterion_path_to_owned_and_join_type_a_pathbuf() {
    let (r, _) = scan("fh3b", None);
    assert!(has(&r, "fh3b_owned_e", "Fs") && has(&r, "fh3b_join_e", "Fs"), "{r:?}");
    assert!(pure(&r, "fh3b_owned_q"), "`is_absolute` is no Fs member: {r:?}");
}

#[test]
fn b_ureq_and_async_lock_payload_chains_reach_the_floor() {
    let (r, _) = scan("fh3b", None);
    assert!(has(&r, "fh3b_opt_e", "Unknown") && why(&r, "untyped receiver of `read`"), "{r:?}");
    assert!(has(&r, "fh3b_optmis_e", "Unknown") && why(&r, "untyped receiver of `poll_strat`"), "{r:?}");
    assert!(pure(&r, "fh3b_opt_q") && pure(&r, "fh3b_optmis_q"), "{r:?}");
}

#[test]
fn b_ureq_a_local_extension_trait_on_a_dependency_value_is_disclosed() {
    let (s, c) = scan("fh3u", Some("fxdep_fh3u"));
    assert!(has(&s, "fh3u_e", "Unknown") && why(&s, "untyped receiver of `default_port`"), "standalone: {s:?}");
    assert!(has(&c, "fh3u_e", "Unknown"), "chained: {c:?}");
    assert!(!has(&s, "fh3u_q", "Unknown"), "the quiet member has no effectful candidate standalone: {s:?}");
}

#[test]
fn r2062_r2063_r2064_proc_macro_shapes_are_disclosed_standalone_and_chained() {
    let (s, c) = scan("fh3pm", Some("fxdep_fh3pm"));
    for r in [&s, &c] {
        assert!(has(r, "fh3pm_derive_e", "Unknown") && why(r, "third-party derive on `A` may implement `go`"), "R2062: {r:?}");
        assert!(has(r, "fh3pm_attr_e", "Unknown") && why(r, "attribute macro `fxdep_fh3pm_inject` may rewrite this body"), "R2063: {r:?}");
        assert!(has(r, "fh3pm_fnlike_e", "Unknown") && why(r, "proc-macro `fxdep_fh3pm_mkw!` expansion not read"), "R2064: {r:?}");
        // the twins are the same macro kinds and cannot be told apart without expanding them: disclosed, never charged
        for q in ["fh3pm_derive_q", "fh3pm_attr_q", "fh3pm_fnlike_q"] {
            assert!(!has(r, q, "Fs"), "{q} must not be charged: {r:?}");
        }
    }
}

#[test]
fn r1323_r1571_chaining_no_longer_deletes_the_payload_disclosure() {
    let (s, c) = scan("c1323", Some("fxdep_c1323"));
    for p in ["r1323_e", "r1323b_e"] {
        assert!(row(&s, p).is_some(), "standalone keeps its row ({p}): {s:?}");
        assert!(has(&c, p, "Unknown") && why(&c, "untyped cross-package receiver"), "chained {p}: {c:?}");
    }
    let (_, c) = scan("c1571", Some("fxdep_c1571"));
    assert!(has(&c, "r1571_e", "Unknown") && why(&c, "untyped cross-package receiver"), "chained r1571_e: {c:?}");
}

#[test]
fn r1701_await_on_a_dependency_type_joins_its_into_future() {
    let (_, c) = scan("c1701", Some("fxdep_c1701"));
    assert!(has(&c, "r1701_e", "Fs"), "{c:?}");
    assert!(pure(&c, "r1701_q"), "{c:?}");
}

#[test]
fn r1735_qself_call_of_a_local_impl_through_a_dependency_glob_trait_forms_the_edge() {
    let (s, c) = scan("c1735", Some("fxdep_c1735"));
    for r in [&s, &c] {
        assert!(has(r, "r1735_e", "Fs") && has(r, "r1735c_e", "Fs") && has(r, "r1735d_e", "Fs"), "{r:?}");
        assert!(pure(r, "r1735_q"), "{r:?}");
    }
}

#[test]
fn r1764_a_glob_named_dependency_trait_default_is_disclosed() {
    let (s, c) = scan("c1764", Some("fxdep_c1764"));
    for r in [&s, &c] {
        assert!(has(r, "r1764_e", "Unknown") && has(r, "r1764b_e", "Unknown"), "{r:?}");
        assert!(why(r, "may be a provided method of `Tr`, named only through a glob import"), "{r:?}");
    }
    assert!(has(&c, "r1764c_e", "Fs"), "the explicit import still joins: {c:?}");
}

#[test]
fn r1777_r1778_a_head_naming_a_module_and_a_dependency_is_disclosed() {
    let (s, c) = scan("c1777", Some("fxdep_c1777"));
    for r in [&s, &c] {
        assert!(has(r, "r1777_e", "Unknown") && has(r, "r1778_e", "Unknown"), "{r:?}");
        assert!(why(r, "ambiguous:`fxdep_c1777` names a local module and a dependency"), "{r:?}");
    }
}

#[test]
fn r1827_a_raw_identifier_macro_name_expands() {
    let (r, _) = scan("c1827", None);
    assert!(has(&r, "r1827_e", "Fs") && has(&r, "r1827b_e", "Fs") && has(&r, "r1827c_e", "Fs"), "{r:?}");
    assert!(pure(&r, "r1827_q") && pure(&r, "r1827b_q"), "{r:?}");
}

#[test]
fn round2_a_keyword_raw_macro_name_stays_raw_and_still_expands() {
    // Fable merge review block 1: `r#yield` / `r#async` / `r#try` blanked to bare keywords stopped parsing (item level: the file went unanalyzed)
    let (r, _) = scan("c1827", None);
    for p in ["r1827kw_top_e", "r1827kw_async_e", "r1827kw_try_e", "r1827kw_nested_e"] {
        assert!(has(&r, p, "Fs"), "{p}: {r:?}");
    }
}

#[test]
fn round2_a_dependency_owner_sharing_a_local_leaf_takes_no_local_poll() {
    // Fable merge review block 2: `dep::Socket::flush().await` and `dep::Ready.await` beside a local `trait Socket` / `Flush` / `Ready`
    let (s, c) = scan("fh3aw", Some("fxdep_fh3aw"));
    for r in [&s, &c] {
        assert!(has(r, "fh3aw_bound_e", "Fs") && has(r, "fh3aw_local_ready_e", "Fs"), "local controls: {r:?}");
        assert!(!has(r, "fh3aw_dep_socket_q", "Fs") && !has(r, "fh3aw_dep_ready_q", "Fs"), "dependency owners are not charged: {r:?}");
    }
}
