//! SOUNDNESS R2122, R2124 (distrusted-manifest half) and R2125 — the incomplete-producer seams (Fable's attack matrix,
//! `~/candor-handoff/rust-incomplete-producer-matrix/MATRIX.md`). Fixtures: `soundness/incomplete-seams/`.
//!
//! Every fixture is EXECUTED ground truth: `R2121_PROBE=executed cargo run --bin run` in an `app/` (or in `fxN/`) prints
//! `<probe>=true` for every probe, and `false` with the variable unset, so the observation is the environment read and
//! not a constant. Each test asserts its COMPLETE arm first, as the live control, before any other arm.
//!
//! - `fxM`: the matrix's main fixture. `lib/src/zz.rs` holds the only effectful bodies a set of probes reach; arms seed
//!   it unparseable (`inc-zz`), add a stray unparseable file no `mod` declares (`inc-stray`, the COST control), replace
//!   the crate with a declarations-only copy (`jn-decl`, a real judged-nothing report), or edit the complete report
//!   (`stale`, `malformed`, `jn-edit`).
//! - `fxC`: the classified cfg alias arm (`sqlx_core`, member `fetch_all` -> `Db`).
//! - `fxR`: a cfg alias arm whose type is a RENAMED re-export on a TRUSTED manifest (an unkeyed walk start).
//! - `fxJ`: a trait in scope from a package whose report judged nothing.
//! - `fxN`: nested-module spellings of a producer call into an unread module.
//!
//! `CANDOR_SEAMS_BIN` runs these against another candor-scan binary (how the pre-fix failures were recorded).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Default)]
struct Row {
    inferred: Vec<String>,
    why: Vec<String>,
    invisible: Vec<String>,
}

type Rows = BTreeMap<String, Row>;

fn bin() -> PathBuf {
    std::env::var_os("CANDOR_SEAMS_BIN").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_candor-scan")))
}

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/incomplete-seams").join(cell)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("candor-seams-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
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
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY"] {
        cmd.env_remove(k);
    }
    if let Some(d) = deps {
        cmd.env("CANDOR_DEPS", d);
    }
    cmd.env("CANDOR_CACHE_DIR", cache);
    cmd
}

fn rows_of(v: &serde_json::Value) -> Rows {
    let mut r = Rows::new();
    for f in v["functions"].as_array().into_iter().flatten() {
        let s = |k: &str| -> Vec<String> {
            f[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        r.insert(f["fn"].as_str().unwrap().to_string(), Row { inferred: s("inferred"), why: s("unknownWhy"), invisible: s("invisible") });
    }
    r
}

/// The producer's report, written to `out`.
fn produce(dir: &Path, out: &Path, cache: &Path) -> serde_json::Value {
    let o = scan_cmd(dir, cache, None).arg("--json").output().expect("run candor-scan");
    assert!(o.status.code() == Some(0), "producer scan failed: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::write(out, &o.stdout).unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}

fn consume(app: &Path, cache: &Path, deps: &str) -> Rows {
    let o = scan_cmd(app, cache, Some(deps)).arg("--json").output().expect("run candor-scan");
    assert!(o.status.code() == Some(0), "consumer scan failed: {}", String::from_utf8_lossy(&o.stderr));
    rows_of(&serde_json::from_slice(&o.stdout).unwrap())
}

fn gate(app: &Path, cache: &Path, deps: &str, policy: &str, work: &Path) -> i32 {
    let p = work.join(format!("p{}.pol", N.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    let o = scan_cmd(app, cache, Some(deps)).arg("--policy").arg(&p).output().expect("run candor-scan");
    o.status.code().unwrap_or(-1)
}

fn has(r: Option<&Row>, e: &str) -> bool {
    r.is_some_and(|r| r.inferred.iter().any(|x| x == e))
}

fn edit(src: &Path, dst: &Path, f: impl Fn(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(dst, serde_json::to_vec(&v).unwrap()).unwrap();
    dst.to_string_lossy().into_owned()
}

/// The fxM producer arms, as report paths keyed by arm name.
struct Fxm {
    work: PathBuf,
    cache: PathBuf,
    app: PathBuf,
    rep: BTreeMap<&'static str, String>,
    doc: BTreeMap<&'static str, serde_json::Value>,
}

fn fxm() -> Fxm {
    let work = tmp("fxm");
    let cache = work.join("cache");
    let mut rep = BTreeMap::new();
    let mut doc = BTreeMap::new();
    type Seed = fn(&Path);
    let arms: [(&'static str, Seed); 5] = [
        ("complete", |_| {}),
        ("complete2", |_| {}),
        ("inc-zz", |d| std::fs::write(d.join("src/zz.rs"), "fn broken( {\n").unwrap()),
        ("inc-stray", |d| std::fs::write(d.join("src/stray_bad.rs"), "fn broken( {\n").unwrap()),
        ("jn-decl", |d| {
            std::fs::remove_file(d.join("src/zz.rs")).unwrap();
            std::fs::remove_file(d.join("src/other_file.rs")).unwrap();
            std::fs::write(
                d.join("src/lib.rs"),
                "pub struct Inner; pub struct WrapD(pub Inner); pub trait Sink { fn put_r2121(&self) -> bool; } pub struct Holder;\n",
            )
            .unwrap();
        }),
    ];
    for (name, seed) in arms {
        let d = work.join(format!("src-{name}"));
        copy_tree(&fx("fxM").join("lib"), &d);
        seed(&d);
        let out = work.join(format!("{name}.json"));
        doc.insert(name, produce(&d, &out, &cache));
        rep.insert(name, out.to_string_lossy().into_owned());
    }
    assert!(doc["complete"].get("unanalyzed").is_none(), "the control's premise: the producer is complete");
    assert!(doc["inc-zz"]["unanalyzed"].as_array().is_some_and(|a| !a.is_empty()), "the arm's premise: incomplete");
    assert_eq!(doc["jn-decl"]["analyzed"]["count"], 0, "the arm's premise: a declarations-only copy judges nothing");
    let c = PathBuf::from(&rep["complete"]);
    rep.insert("stale", edit(&c, &work.join("stale.json"), |v| v["candor"]["version"] = "scan-0.0.1".into()));
    rep.insert("malformed", edit(&c, &work.join("malformed.json"), |v| v["typeSurface"]["types"] = "x".into()));
    rep.insert(
        "jn-edit",
        edit(&c, &work.join("jn-edit.json"), |v| {
            v["functions"] = serde_json::json!([]);
            v["analyzed"]["count"] = 0.into();
            v.as_object_mut().unwrap().remove("typeSurface");
        }),
    );
    let app = work.join("app");
    copy_tree(&fx("fxM").join("app"), &app);
    copy_tree(&fx("fxM").join("lib"), &work.join("lib")); // the app's `path = "../lib"`
    Fxm { work, cache, app, rep, doc }
}

impl Fxm {
    fn deps(&self, arms: &[&str]) -> String {
        arms.iter().map(|a| self.rep[a].as_str()).collect::<Vec<_>>().join(",")
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// R2125 — a distrusted copy BESIDE a trusted copy erased the trusted copy's closed `Deref` (seam S1, `SurfaceIdx::finish`)
// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

#[test]
#[ignore = "xfail on 0.44.1 and main 4d5a9ea9 (recorded with CANDOR_SEAMS_BIN); un-ignored by the fix commit"]
fn r2125_a_distrusted_copy_beside_a_trusted_copy_keeps_the_closed_deref_and_adds_its_miss() {
    let m = fxm();
    let probe = "u_deref";
    // CONTROL FIRST: the complete copy alone, and two identical trusted copies in both orders, charge `Env` with no hedge.
    for arms in [&["complete"][..], &["complete", "complete2"], &["complete2", "complete"]] {
        let d = m.deps(arms);
        let r = consume(&m.app, &m.cache, &d);
        assert_eq!(r.get(probe).map(|r| r.inferred.clone()), Some(vec!["Env".to_string()]), "{arms:?}: {:?}", r.get(probe));
        assert_eq!(gate(&m.app, &m.cache, &d, &format!("deny Env {probe}"), &m.work), 1, "{arms:?}");
    }
    // THE CELLS: every kind of distrusted copy beside the trusted one, both load orders. The trusted copy's closed `Deref`
    // stands (`deny Env` 1 — a RESOLUTION, not a hedge in its place), and the distrusted copy ADDS `Unknown` (SPEC §2
    // ⟨0.40⟩ copy rule). Coverage stays withheld exactly where it was (`invisible` is never deleted).
    for b in ["jn-decl", "jn-edit", "stale", "inc-zz", "inc-stray", "malformed"] {
        for arms in [["complete", b], [b, "complete"]] {
            let d = m.deps(&arms);
            let r = consume(&m.app, &m.cache, &d);
            let row = r.get(probe);
            assert!(has(row, "Env"), "{arms:?}: the trusted copy's closed Deref was erased: {row:?}");
            assert!(has(row, "Unknown"), "{arms:?}: the distrusted copy's MISS adds `Unknown`: {row:?}");
            assert_eq!(gate(&m.app, &m.cache, &d, &format!("deny Env {probe}"), &m.work), 1, "{arms:?}: deny Env");
            assert_eq!(gate(&m.app, &m.cache, &d, &format!("deny Env Unknown {probe}"), &m.work), 1, "{arms:?}");
            let withheld = b != "malformed"; // a malformed manifest leaves the entries (and coverage) trusted
            assert_eq!(row.is_some_and(|r| !r.invisible.is_empty()), withheld, "{arms:?}: coverage moved: {row:?}");
        }
    }
    // The ALONE readings do not move: judged nothing stays κ-only (⟨0.24⟩), incomplete and malformed keep their hedge.
    for (b, want) in [("jn-decl", vec![]), ("jn-edit", vec![]), ("inc-zz", vec!["Unknown"]), ("malformed", vec!["Unknown"])] {
        let r = consume(&m.app, &m.cache, &m.deps(&[b]));
        let got = r.get(probe).map(|r| r.inferred.clone()).unwrap_or_default();
        assert_eq!(got, want.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{b} alone: {:?}", r.get(probe));
        if b.starts_with("jn") {
            assert_eq!(r.get(probe).map(|r| r.invisible.clone()), Some(vec!["mlib".to_string()]), "{b} alone keeps κ");
        }
    }
}

#[test]
#[ignore = "xfail on 0.44.1 and main 4d5a9ea9 (recorded with CANDOR_SEAMS_BIN); un-ignored by the fix commit"]
fn r2125b_a_trait_in_scope_from_a_judged_nothing_package_is_unread_as_if_unchained() {
    let work = tmp("fxj");
    let cache = work.join("cache");
    let root = fx("fxJ");
    // the dependency trees name siblings by relative path; copy all three so the relative paths still resolve
    for p in ["basea", "jnb", "app"] {
        copy_tree(&root.join(p), &work.join(p));
    }
    let basea = work.join("basea.json");
    produce(&work.join("basea"), &basea, &cache);
    let jnb = work.join("jnb.json");
    produce(&work.join("jnb"), &jnb, &cache);
    let jn = edit(&jnb, &work.join("jnb-jn.json"), |v| {
        v["functions"] = serde_json::json!([]);
        v["analyzed"]["count"] = 0.into();
        v.as_object_mut().unwrap().remove("typeSurface");
    });
    let (b, j) = (basea.to_string_lossy().into_owned(), jnb.to_string_lossy().into_owned());
    let app = work.join("app");
    let p = "u_ext_jn";
    // CONTROLS: the complete trait package charges the impl's `Env`; the package UNCHAINED takes the unread arm (`Unknown`),
    // which proves the arm is live on this fixture.
    let r = consume(&app, &cache, &format!("{b},{j}"));
    assert!(has(r.get(p), "Env"), "complete: {:?}", r.get(p));
    let r = consume(&app, &cache, &b);
    assert!(has(r.get(p), "Unknown"), "unchained: {:?}", r.get(p));
    // THE CELL: a judged-nothing report for the trait package reads as if unchained (⟨0.24⟩).
    let d = format!("{b},{jn}");
    let r = consume(&app, &cache, &d);
    assert!(has(r.get(p), "Unknown"), "judged nothing: {:?}", r.get(p));
    assert_eq!(gate(&app, &cache, &d, &format!("deny Env Unknown {p}"), &work), 1);
    // Beside the complete copy, in both orders: the impl's `Env` stays.
    for d in [format!("{b},{j},{jn}"), format!("{b},{jn},{j}")] {
        let r = consume(&app, &cache, &d);
        assert!(has(r.get(p), "Env"), "beside: {:?}", r.get(p));
        assert_eq!(gate(&app, &cache, &d, &format!("deny Env {p}"), &work), 1);
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// R2122 — the producer read its own call into an unread module as pure (seam S3)
// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

const ZZ_WHY: &str = "unresolved:module crate::zz was not analyzed";

#[test]
#[ignore = "xfail on 0.44.1 and main 4d5a9ea9 (recorded with CANDOR_SEAMS_BIN); un-ignored by the fix commit"]
fn r2122_a_producer_call_into_an_unread_module_carries_unknown_with_a_true_reason() {
    let m = fxm();
    let c = rows_of(&m.doc["complete"]);
    for q in ["via_zz_free_r2121", "via_zz_method_r2121", "Holder::hold_r2121", "via_dyn_r2121"] {
        assert!(has(c.get(q), "Env"), "control: the complete producer charges `{q}`: {:?}", c.get(q));
    }
    let i = rows_of(&m.doc["inc-zz"]);
    for q in ["via_zz_free_r2121", "via_zz_method_r2121", "Holder::hold_r2121"] {
        let r = i.get(q);
        assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == ZZ_WHY)),
            "`{q}` calls into the unread `zz` and must say so: {r:?}");
    }
    // dyn dispatch: the effectful implementor sits in the unread file, so the visible implementors are not the union
    let r = i.get("via_dyn_r2121");
    assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == "dispatch:Sink.put_r2121")), "{r:?}");
    // the COST control: a stray unparseable file no `mod` declares changes NO row
    assert_eq!(m.doc["inc-stray"]["functions"], m.doc["complete"]["functions"], "a stray file must add no hedge");
    // the consumer inherits it through the ordinary entry join
    let d = m.deps(&["inc-zz"]);
    for p in ["u_via_free", "u_via_method"] {
        assert_eq!(gate(&m.app, &m.cache, &d, &format!("deny Env Unknown {p}"), &m.work), 1, "consumer {p}");
    }
}

#[test]
#[ignore = "xfail on 0.44.1 and main 4d5a9ea9 (recorded with CANDOR_SEAMS_BIN); un-ignored by the fix commit"]
fn r2122_nested_module_spellings_hedge_and_a_read_child_of_an_unread_parent_does_not() {
    let work = tmp("fxn");
    let cache = work.join("cache");
    let arm = |name: &str, broken: Option<&str>| -> Rows {
        let d = work.join(name);
        copy_tree(&fx("fxN"), &d);
        if let Some(b) = broken {
            std::fs::write(d.join(b), "fn broken( {\n").unwrap();
        }
        rows_of(&produce(&d, &work.join(format!("{name}.json")), &cache))
    };
    let c = arm("complete", None);
    for q in ["via_deep_r2122", "via_use_r2122", "via_crate_r2122", "deep::via_rel_r2122", "deep::via_self_r2122"] {
        assert!(has(c.get(q), "Env"), "control `{q}`: {:?}", c.get(q));
    }
    let i = arm("inc-inner", Some("src/deep/inner.rs"));
    for q in ["via_deep_r2122", "via_use_r2122", "via_crate_r2122", "deep::via_rel_r2122", "deep::via_self_r2122"] {
        let r = i.get(q);
        assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == "unresolved:module crate::deep::inner was not analyzed")),
            "`{q}`: {r:?}");
    }
    // `deep/mod.rs` unread, `deep/inner.rs` read: `deep::inner::f_r2122` names a unit this scan HAS — no hedge.
    let p = arm("inc-deepmod", Some("src/deep/mod.rs"));
    let r = p.get("via_deep_r2122");
    assert_eq!(r.map(|r| r.inferred.clone()), Some(vec!["Env".to_string()]), "{r:?}");
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// R2124 — the cfg alias-arm join discarded its walk (distrusted-manifest half, and the trusted unkeyed start)
// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

#[test]
#[ignore = "xfail on 0.44.1 and main 4d5a9ea9 (recorded with CANDOR_SEAMS_BIN); un-ignored by the fix commit"]
fn r2124_the_cfg_alias_arm_reads_its_walk() {
    // fxM: unclassified arm, `c::Raw`'s impl in the unread file.
    let m = fxm();
    let c = consume(&m.app, &m.cache, &m.deps(&["complete"]));
    assert!(has(c.get("u_alias"), "Env") && !has(c.get("u_alias"), "Unknown"), "control: {:?}", c.get("u_alias"));
    let d = m.deps(&["inc-zz"]);
    let r = consume(&m.app, &m.cache, &d);
    assert!(has(r.get("u_alias"), "Unknown"), "{:?}", r.get("u_alias"));
    assert_eq!(gate(&m.app, &m.cache, &d, "deny Env Unknown u_alias", &m.work), 1);

    // fxC: the classified twin (`sqlx_core` / `fetch_all`).
    let work = tmp("fxc");
    let cache = work.join("cache");
    let (lib, bad, app) = (work.join("lib"), work.join("libbad"), work.join("app"));
    copy_tree(&fx("fxC").join("lib"), &lib);
    copy_tree(&fx("fxC").join("lib"), &bad);
    std::fs::write(bad.join("src/zz.rs"), "fn broken( {\n").unwrap();
    copy_tree(&fx("fxC").join("app"), &app);
    let (cj, ij) = (work.join("c.json"), work.join("i.json"));
    produce(&lib, &cj, &cache);
    produce(&bad, &ij, &cache);
    let r = consume(&app, &cache, &cj.to_string_lossy());
    assert!(has(r.get("u_alias_c"), "Env") && has(r.get("u_alias_c"), "Db"), "control: {:?}", r.get("u_alias_c"));
    let d = ij.to_string_lossy().into_owned();
    let r = consume(&app, &cache, &d);
    assert!(has(r.get("u_alias_c"), "Unknown") && has(r.get("u_alias_c"), "Db"), "{:?}", r.get("u_alias_c"));
    assert_eq!(gate(&app, &cache, &d, "deny Env Unknown u_alias_c", &work), 1);

    // fxR: a TRUSTED manifest, the arm's type a renamed re-export the manifest does not key (an unkeyed walk start); the
    // single-arm spelling already discloses it, the alias arm did not.
    let work = tmp("fxr");
    let cache = work.join("cache");
    let (lib, app) = (work.join("lib"), work.join("app"));
    copy_tree(&fx("fxR").join("lib"), &lib);
    copy_tree(&fx("fxR").join("app"), &app);
    let rj = work.join("r.json");
    produce(&lib, &rj, &cache);
    let d = rj.to_string_lossy().into_owned();
    let r = consume(&app, &cache, &d);
    assert!(has(r.get("u_single_renamed"), "Unknown"), "control: {:?}", r.get("u_single_renamed"));
    assert!(has(r.get("u_alias_renamed"), "Unknown"), "{:?}", r.get("u_alias_renamed"));
    assert_eq!(gate(&app, &cache, &d, "deny Env Unknown u_alias_renamed", &work), 1);
}
