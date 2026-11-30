//! Lane rust-typer-t2a — candor-rust-typer's answers read from a HAND-OFF FILE (`--typer-oracle`) and unioned into the scan,
//! add-only (rust-real-typer-design §1.3 "Addition"; draft ⟨0.45⟩ S-A, S-F, S-G). The hand-offs under `tests/typer/` were
//! written by `candor-rust-typer run <cell> --out <h>` over the checked-in matrix cells named below (the typer's acceptance
//! `fixtures` check regenerates them and fails on a drift). Every `_e` probe writes its marker when run (`run.py --exec`),
//! every `_q` probe does not.
//!
//! What this pins:
//! - the union CHARGES what the hand arm reads `Unknown`-only or ABSENT over an executed write (R2061, the (C) row R1323
//!   chained), and the `deny Fs` gate flips 0 -> 1 on it, while the pure twins stay uncharged;
//! - it is ADD-ONLY: every field of every row of the plain scan is contained in the typed scan's row;
//! - `typedBy` is on the envelope iff a hand-off answered for the scan, copied verbatim;
//! - the hand-off is checked BEFORE the scan and refused whole (exit 2, no report) on an unknown `format`, another writer,
//!   a listed file whose bytes moved, a listed file that no longer resolves, and a path that leaves the root;
//! - an analysed file the hand-off does not list is `untyped:typer-unread`, and a configured gate over it is incomplete.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/cfgtwin/fx").join(cell)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("candor-t2a-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The checked-in hand-off, with its WRITER component set to this candor-scan's own version (the pair ships as one
/// version; the checked-in file names the version that wrote it).
fn handoff(name: &str, dir: &Path) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/typer").join(format!("{name}.handoff.json"));
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&src).unwrap()).unwrap();
    let want = format!("candor-rust-typer {}", env!("CARGO_PKG_VERSION"));
    let fix = |s: &str| -> String {
        let mut parts: Vec<&str> = s.split("; ").collect();
        parts[0] = &want;
        parts.join("; ")
    };
    let t = fix(v["handoff"]["typer"].as_str().unwrap());
    v["handoff"]["typer"] = t.clone().into();
    v["handoff"]["typedBy"]["typer"] = t.into();
    let p = dir.join(format!("{name}.handoff.json"));
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    p
}

struct Run {
    rc: i32,
    stderr: String,
    env: Option<serde_json::Value>,
    rows: BTreeMap<String, serde_json::Value>,
}

fn scan(dir: &Path, out: &Path, oracle: Option<&Path>, deps: Option<&Path>, policy: Option<&str>) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candor-scan"));
    cmd.arg(dir).arg("--out").arg(out.join("r"));
    if let Some(h) = oracle {
        cmd.arg("--typer-oracle").arg(h);
    }
    if let Some(p) = policy {
        let pf = out.join("policy");
        std::fs::create_dir_all(out).unwrap();
        std::fs::write(&pf, p).unwrap();
        cmd.arg("--policy").arg(&pf);
    }
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    cmd.env("CANDOR_CACHE_DIR", out.join("cache"));
    let o = cmd.output().expect("run candor-scan");
    let mut env = None;
    let mut rows = BTreeMap::new();
    if let Ok(rd) = std::fs::read_dir(out) {
        for e in rd.flatten() {
            let p = e.path();
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            if !n.ends_with(".scan.json") || n.contains("callgraph") {
                continue;
            }
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
            for f in v["functions"].as_array().unwrap() {
                rows.insert(f["fn"].as_str().unwrap().to_string(), f.clone());
            }
            env = Some(v);
        }
    }
    Run { rc: o.status.code().unwrap_or(-1), stderr: String::from_utf8_lossy(&o.stderr).to_string(), env, rows }
}

fn row<'a>(r: &'a Run, probe: &str) -> Option<&'a serde_json::Value> {
    r.rows.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v)
}

fn effects(r: &Run, probe: &str) -> Vec<String> {
    row(r, probe).and_then(|v| v["inferred"].as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Every list field of every plain row is contained in the typed row; every plain row exists typed.
fn assert_superset(plain: &Run, typed: &Run, what: &str) {
    for (k, p) in &plain.rows {
        let t = typed.rows.get(k).unwrap_or_else(|| panic!("{what}: row {k} present without the typer and ABSENT with it"));
        for (field, pv) in p.as_object().unwrap() {
            let Some(pa) = pv.as_array() else { continue };
            let ta = t[field.as_str()].as_array().cloned().unwrap_or_default();
            for x in pa {
                assert!(ta.contains(x), "{what}: row {k} field {field} lost {x} with the typer (plain {pv}, typed {})", t[field.as_str()]);
            }
        }
    }
}

#[test]
fn r2061_generic_parameter_field_is_charged_through_the_typer() {
    let d = tmp("r2061");
    let h = handoff("fh3b", &d);
    let plain = scan(&fx("fh3b"), &d.join("plain"), None, None, None);
    let typed = scan(&fx("fh3b"), &d.join("typed"), Some(&h), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    // the floor hedge alone on main: Unknown, no Fs; the typer's edge `self.inner.into_idle()` -> `Live::into_idle`
    assert!(!effects(&plain, "fh3b_gparam_e").contains(&"Fs".to_string()), "plain {:?}", effects(&plain, "fh3b_gparam_e"));
    assert!(effects(&typed, "fh3b_gparam_e").contains(&"Fs".to_string()), "typed {:?}", effects(&typed, "fh3b_gparam_e"));
    assert!(row(&typed, "fh3b_gparam_q").is_none(), "the pure twin stays absent: {:?}", row(&typed, "fh3b_gparam_q"));
    let calls = row(&typed, "Floating::f_into_idle").map(|r| r["calls"].to_string()).unwrap_or_default();
    assert!(calls.contains("Live::into_idle"), "the typer's edge is published in `calls`: {calls}");
    assert_superset(&plain, &typed, "fh3b");
    // the gate flip, scope `fh3b_gparam_e` (SPEC §3.3 prefix scope)
    let g0 = scan(&fx("fh3b"), &d.join("g0"), None, None, Some("deny Fs fh3b_gparam_e\n"));
    let g1 = scan(&fx("fh3b"), &d.join("g1"), Some(&h), None, Some("deny Fs fh3b_gparam_e\n"));
    assert_eq!((g0.rc, g1.rc), (0, 1), "deny Fs fh3b_gparam_e: without the typer {} / with {}", g0.rc, g1.rc);
    let q1 = scan(&fx("fh3b"), &d.join("q1"), Some(&h), None, Some("deny Fs fh3b_gparam_q\n"));
    assert_eq!(q1.rc, 0, "the pure twin's gate stays green with the typer");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn r1323_chained_dependency_call_is_joined_by_the_typers_key() {
    let d = tmp("r1323");
    let hr = handoff("c1323", &d);
    let hd = handoff("c1323-dep", &d);
    let dep = fx("c1323").join("fxdep_c1323");
    let dp = scan(&dep, &d.join("dep-plain"), None, None, None);
    let dt = scan(&dep, &d.join("dep-typed"), Some(&hd), None, None);
    assert_eq!((dp.rc, dt.rc), (0, 0), "{}", dt.stderr);
    let plain = scan(&fx("c1323"), &d.join("plain"), None, Some(&d.join("dep-plain")), None);
    let typed = scan(&fx("c1323"), &d.join("typed"), Some(&hr), Some(&d.join("dep-typed")), None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    for e in ["r1323_e", "r1323b_e"] {
        assert!(!effects(&plain, e).contains(&"Fs".to_string()), "{e} plain chained: {:?}", effects(&plain, e));
        assert!(effects(&typed, e).contains(&"Fs".to_string()), "{e} typed chained: {:?}", effects(&typed, e));
    }
    for q in ["r1323_q", "r1323b_q"] {
        assert!(!effects(&typed, q).contains(&"Fs".to_string()), "{q} (pure twin) typed chained: {:?}", effects(&typed, q));
    }
    assert_superset(&plain, &typed, "c1323 chained");
    let g0 = scan(&fx("c1323"), &d.join("g0"), None, Some(&d.join("dep-plain")), Some("deny Fs r1323_e\n"));
    let g1 = scan(&fx("c1323"), &d.join("g1"), Some(&hr), Some(&d.join("dep-typed")), Some("deny Fs r1323_e\n"));
    assert_eq!((g0.rc, g1.rc), (0, 1), "deny Fs r1323_e chained: without the typer {} / with {}", g0.rc, g1.rc);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn typed_by_is_on_the_envelope_iff_a_hand_off_answered() {
    let d = tmp("typedby");
    let h = handoff("fh3b", &d);
    let plain = scan(&fx("fh3b"), &d.join("plain"), None, None, None);
    let typed = scan(&fx("fh3b"), &d.join("typed"), Some(&h), None, None);
    assert!(plain.env.as_ref().unwrap().get("typedBy").is_none());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&h).unwrap()).unwrap();
    assert_eq!(typed.env.as_ref().unwrap()["typedBy"], v["handoff"]["typedBy"], "typedBy is copied verbatim from the hand-off");
    assert!(typed.env.as_ref().unwrap().get("unanalyzed").is_none(), "every analysed file is listed: no typer-unread entry");
    let _ = std::fs::remove_dir_all(&d);
}

/// A copy of fh3b and its hand-off, for the refusals (they edit the copy, never the checked-in cell).
fn copy_cell(d: &Path) -> (PathBuf, PathBuf) {
    let t = d.join("fh3b");
    std::fs::create_dir_all(t.join("src")).unwrap();
    for f in ["Cargo.toml", "cell.json", "probes.txt", "src/main.rs"] {
        std::fs::copy(fx("fh3b").join(f), t.join(f)).unwrap();
    }
    (t, handoff("fh3b", d))
}

fn edit_handoff(h: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(h).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(h, serde_json::to_vec(&v).unwrap()).unwrap();
}

fn assert_refused(r: &Run, needle: &str, what: &str) {
    assert_eq!(r.rc, 2, "{what}: exit {} (want 2): {}", r.rc, r.stderr);
    assert!(r.stderr.contains(needle), "{what}: the refusal names {needle:?}: {}", r.stderr);
    assert!(r.stderr.contains("remedy:"), "{what}: the refusal names the remedy: {}", r.stderr);
    assert!(r.rows.is_empty() && r.env.is_none(), "{what}: a refused hand-off produces no report");
}

#[test]
fn a_hand_off_is_refused_whole_before_the_scan() {
    let d = tmp("refuse");
    let (t, h) = copy_cell(&d);
    let ok = scan(&t, &d.join("ok"), Some(&h), None, None);
    assert_eq!(ok.rc, 0, "the CONTROL copy is accepted: {}", ok.stderr);
    // a listed file whose bytes moved after the typer ran
    let main = t.join("src/main.rs");
    let orig = std::fs::read(&main).unwrap();
    std::fs::write(&main, [orig.as_slice(), b"\n// edited\n"].concat()).unwrap();
    assert_refused(&scan(&t, &d.join("moved"), Some(&h), None, None), "src/main.rs (content differs)", "an edited file");
    std::fs::write(&main, &orig).unwrap();
    // a listed file that is not consulted by the scan at all still counts (Cargo.toml is not a source file)
    let mf = t.join("Cargo.toml");
    let m0 = std::fs::read(&mf).unwrap();
    std::fs::write(&mf, [m0.as_slice(), b"\n"].concat()).unwrap();
    assert_refused(&scan(&t, &d.join("manifest"), Some(&h), None, None), "Cargo.toml (content differs)", "an edited manifest");
    std::fs::write(&mf, &m0).unwrap();
    // a listed file that no longer resolves
    let h2 = d.join("gone.json");
    std::fs::copy(&h, &h2).unwrap();
    edit_handoff(&h2, |v| {
        v["handoff"]["files"].as_array_mut().unwrap().push(serde_json::json!({"path": "src/gone.rs", "digest": "00"}));
    });
    assert_refused(&scan(&t, &d.join("gone"), Some(&h2), None, None), "src/gone.rs (no longer resolves)", "a missing file");
    // a path that leaves the root
    let h3 = d.join("escape.json");
    std::fs::copy(&h, &h3).unwrap();
    edit_handoff(&h3, |v| {
        v["handoff"]["files"].as_array_mut().unwrap().push(serde_json::json!({"path": "../outside.rs", "digest": "00"}));
    });
    assert_refused(&scan(&t, &d.join("escape"), Some(&h3), None, None), "not a path inside the scanned root", "an escaping path");
    // an unknown header format
    let h4 = d.join("fmt.json");
    std::fs::copy(&h, &h4).unwrap();
    edit_handoff(&h4, |v| v["handoff"]["format"] = 2.into());
    assert_refused(&scan(&t, &d.join("fmt"), Some(&h4), None, None), "hand-off format 2", "format 2");
    // another writer version (compared EXACTLY)
    let h5 = d.join("writer.json");
    std::fs::copy(&h, &h5).unwrap();
    edit_handoff(&h5, |v| {
        let s = v["handoff"]["typer"].as_str().unwrap().replacen("candor-rust-typer ", "candor-rust-typer 9.", 1);
        v["handoff"]["typer"] = s.clone().into();
        v["handoff"]["typedBy"]["typer"] = s.into();
    });
    assert_refused(&scan(&t, &d.join("writer"), Some(&h5), None, None), "written by `candor-rust-typer 9.", "another writer");
    // the option needs a value
    let r = Command::new(env!("CARGO_BIN_EXE_candor-scan")).arg(&t).arg("--out").arg(d.join("nv/r")).arg("--typer-oracle").output().unwrap();
    assert_eq!(r.status.code(), Some(2), "--typer-oracle with no value");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_analysed_file_the_hand_off_does_not_list_is_typer_unread() {
    let d = tmp("unread");
    let (t, h) = copy_cell(&d);
    // a source file added AFTER the typer ran: no listed digest moved, so the hand-off is accepted, and the scan analyses
    // a file (an orphan module) the typer never read
    std::fs::write(t.join("src/later.rs"), "pub fn later_e() { std::fs::write(\"/tmp/l\", \"1\").unwrap(); }\n").unwrap();
    let r = scan(&t, &d.join("r"), Some(&h), None, None);
    assert_eq!(r.rc, 0, "{}", r.stderr);
    let un = r.env.as_ref().unwrap()["unanalyzed"].clone();
    assert!(
        un.as_array().is_some_and(|a| a.iter().any(|u| u["path"] == "src/later.rs" && u["reason"] == "untyped:typer-unread")),
        "S-F entry for the unlisted file: {un}"
    );
    assert!(!un.to_string().contains("src/main.rs"), "a listed file is not disclosed: {un}");
    // the ⟨0.21⟩ verdict applies unchanged: a configured gate over the report is incomplete (exit 2)
    let g = scan(&t, &d.join("g"), Some(&h), None, Some("deny Net fh3b_gparam_q\n"));
    assert_eq!(g.rc, 2, "a configured gate over a typer-unread file is INCOMPLETE: {}", g.stderr);
    let _ = std::fs::remove_dir_all(&d);
}

/// A candor key naming several source fns takes no typer edge: candor keys `impl Tr for Box<i8>` and `Box<u8>` both
/// `Box::m`, and four `impl Rec for nz!(..)` members `record`, so an edge to the key would charge the pure twin with the
/// effectful twin's body (measured before the guard: both `_q` probes read `Fs`). Executed: `_e` writes, `_q` does not.
#[test]
fn a_key_naming_several_fns_takes_no_typer_edge() {
    let d = tmp("collide");
    let h = handoff("collide", &d);
    let cell = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/typer/collide");
    let plain = scan(&cell, &d.join("plain"), None, None, None);
    let typed = scan(&cell, &d.join("typed"), Some(&h), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    for q in ["collide_box_q", "collide_mac_q"] {
        assert_eq!(effects(&typed, q).contains(&"Fs".to_string()), effects(&plain, q).contains(&"Fs".to_string()),
                   "{q}: the typer adds no charge through a colliding key (plain {:?}, typed {:?})", effects(&plain, q), effects(&typed, q));
    }
    assert_superset(&plain, &typed, "collide");
    let _ = std::fs::remove_dir_all(&d);
}
