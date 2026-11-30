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
//! - `soundness/unread-leaf/` (R2130, R2131, R2132): a producer call that reaches the call list as a bare leaf into a file
//!   the scan could not read — glob-imported (module-level, body-level, transitive, `#[path]`, `cfg_if!`-declared), an
//!   in-tree `include!` whose file failed to parse, the crate ROOT unread (every spelling that names a root item) — and the
//!   dispatch union over a module tree with an unread file. `app/` is the chained consumer of all five producers. Ground
//!   truth: `R2130_PROBE=executed cargo run --bin run` in each prints `true` for every probe, `false` unset (the `pure:`
//!   line is the pure twins, `false`/`0` on both).
//! - `soundness/unread-leaf/fxS`, `fxS2`, `appS` (R2135): a one-segment call under a BODY-level glob of a module the scan
//!   could not read (`fxS`: `zz.rs` unparseable; `fxS2`: an `include!` of `OUT_DIR` text) where the enclosing module binds the
//!   same name. Ground truth: `R2135_PROBE=executed cargo run --bin run` in each prints `true` for every cell (the glob's body
//!   ran), `false` unset; the `pure:` line is `false` on both.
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
    // R2130 (U6b): the BODY-level glob of a nested unread module, `{ use deep::inner::*; f_r2122() }`, hedges like the paths.
    assert!(has(c.get("via_glob_r2122"), "Env"), "control `via_glob_r2122`: {:?}", c.get("via_glob_r2122"));
    for q in ["via_deep_r2122", "via_use_r2122", "via_crate_r2122", "deep::via_rel_r2122", "deep::via_self_r2122", "via_glob_r2122"] {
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

// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// R2130 / R2131 / R2132 — a bare leaf, a root item, a dispatch union: a file the producer could not read (soundness/unread-leaf)
// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

fn ul(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/unread-leaf").join(cell)
}

/// (fixture, the file the incomplete arm makes unparseable, [(unit, the reason it must carry)], [pure controls]).
type UlCell = (&'static str, &'static str, &'static [(&'static str, &'static str)], &'static [&'static str]);

const ZZ: &str = "unresolved:module crate::zz was not analyzed";
const ROOT: &str = "unresolved:module crate was not analyzed";
const INC: &str = "unresolved:include! file src/inc.rs was not analyzed";

const UL_CELLS: &[UlCell] = &[
    (
        "fxU",
        "src/zz.rs",
        &[
            ("u1_modglob", ZZ),             // U1 module-level glob at the root
            ("u1_mixed", ZZ),               // U1 beside a visible effect (the row a consumer JOINS)
            ("m::u2_sibling_glob", ZZ),     // U2 sibling module's glob
            ("t9::u9_transitive", ZZ),      // U9 glob of a read prelude that re-exports the unread module
            ("b6::u6a_bodyglob_crate", ZZ), // U6a body-level glob, `crate::` head
            ("b6::u6a_bodyglob_super", ZZ), // U6a body-level glob, `super::` head
            ("t13::u13_minted", ZZ),        // U13 a name the unread file mints with its own `macro_rules!`
        ],
        &["c1_root_local", "m::c1_glob_shadowed", "m::c2_glob_prelude", "m::c4_read_glob", "m::c8_closure", "b6::c_b6_local",
          "o::o_local", "o::o_prelude"],
    ),
    (
        "fxRoot",
        "src/lib.rs",
        &[
            ("zz::u5_crate", ROOT),     // U5 `crate::root_eff()`
            ("zz::u5_super", ROOT),     // U5 `super::root_eff()`
            ("zz::u5_use", ROOT),       // U5 `use crate::root_eff; root_eff()`
            ("zz::u5_mixed", ROOT),     // U5 beside a visible effect
            ("zz::u3_superglob", ROOT), // U3 body-level `use super::*;`
            ("kid::u4_modglob", ROOT),  // U4 module-level `use crate::*;`
        ],
        &["zz::c_local_only", "zz::c_prelude", "kid::c_kid_local"],
    ),
    (
        "fxQ",
        "src/inc.rs",
        &[("u7_include", INC), ("u7_mixed", INC), ("kid8::u8_include_glob", INC)], // U7, U8
        &["c_q_local", "o::o_local"],
    ),
    ("fxK", "src/zz.rs", &[("u10_cfgif_glob", ZZ), ("via_fwd3", "dispatch:Loud3.go")], &[]), // U10, R2131
    ("fxI", "src/other_file.rs", &[("user::u11_path_glob", "unresolved:module crate::pm was not analyzed")], &[]), // U11
];

fn ul_arms(work: &Path, cache: &Path, fx: &str, broken: &str) -> (serde_json::Value, serde_json::Value, PathBuf) {
    let c = work.join(format!("{fx}-complete"));
    copy_tree(&ul(fx), &c);
    let i = work.join(format!("{fx}-inc"));
    copy_tree(&ul(fx), &i);
    std::fs::write(i.join(broken), "fn broken( {\n").unwrap();
    let cd = produce(&c, &work.join(format!("{fx}-complete.json")), cache);
    let id = produce(&i, &work.join(format!("{fx}-inc.json")), cache);
    assert!(cd.get("unanalyzed").is_none(), "{fx}: the control's premise: complete");
    assert!(id["unanalyzed"].as_array().is_some_and(|a| !a.is_empty()), "{fx}: the arm's premise: incomplete");
    (cd, id, i)
}

fn gate_dir(dir: &Path, cache: &Path, policy: &str, work: &Path) -> i32 {
    let p = work.join(format!("p{}.pol", N.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    scan_cmd(dir, cache, None).arg("--policy").arg(&p).output().expect("run candor-scan").status.code().unwrap_or(-1)
}

#[test]
fn r2130_a_bare_leaf_or_root_item_a_file_went_unread_under_carries_unknown_and_the_controls_stay_pure() {
    let work = tmp("ul");
    let cache = work.join("cache");
    for (fx, broken, cells, pure) in UL_CELLS {
        let (cd, id, idir) = ul_arms(&work, &cache, fx, broken);
        let (c, i) = (rows_of(&cd), rows_of(&id));
        // CONTROL FIRST: the complete producer charges every cell `Env`, with no hedge.
        for (q, _) in *cells {
            assert!(has(c.get(*q), "Env") && !has(c.get(*q), "Unknown"), "{fx} control `{q}`: {:?}", c.get(*q));
        }
        // THE CELLS: a site hedge with the true reason. `deny Env Unknown` closes (exit 1); `deny Env` stays INCOMPLETE
        // (exit 2, ⟨0.21⟩ fail-closed): the hedge adds no effect.
        for (q, why) in *cells {
            let r = i.get(*q);
            assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == why)), "{fx} `{q}` must carry `{why}`: {r:?}");
            assert!(!has(r, "Env"), "{fx} `{q}`: a hedge, not a charge: {r:?}");
            assert_eq!(gate_dir(&idir, &cache, &format!("deny Env Unknown {q}"), &work), 1, "{fx} {q}");
            assert_eq!(gate_dir(&idir, &cache, &format!("deny Env {q}"), &work), 2, "{fx} {q}: deny Env stays incomplete");
        }
        // PURE CONTROLS: a local fn the glob does not shadow, a prelude call, a read module's fn, a closure, a module no
        // glob of the unread file reaches — no hedge on either arm.
        for q in *pure {
            for (arm, rows) in [("complete", &c), ("inc", &i)] {
                assert!(!has(rows.get(*q), "Unknown"), "{fx} {arm} `{q}` must stay unhedged: {:?}", rows.get(*q));
            }
        }
    }
    // The P2 control: a stray unparseable file no `mod`, glob or `include!` names changes NO row, in a crate full of globs.
    let s = work.join("fxU-stray");
    copy_tree(&ul("fxU"), &s);
    std::fs::write(s.join("src/stray_bad.rs"), "fn broken( {\n").unwrap();
    let sd = produce(&s, &work.join("fxU-stray.json"), &cache);
    let cd: serde_json::Value = serde_json::from_slice(&std::fs::read(work.join("fxU-complete.json")).unwrap()).unwrap();
    assert!(sd["unanalyzed"].as_array().is_some_and(|a| !a.is_empty()), "the stray arm's premise: incomplete");
    assert_eq!(sd["functions"], cd["functions"], "a stray file must add no hedge");
}

#[test]
fn r2130_the_chained_consumer_of_each_cell_closes_deny_env_unknown() {
    let work = tmp("ulapp");
    let cache = work.join("cache");
    let mut reps = Vec::new();
    for (fx, broken, _, _) in UL_CELLS {
        let (_, _, _) = ul_arms(&work, &cache, fx, broken);
        reps.push(work.join(format!("{fx}-inc.json")).to_string_lossy().into_owned());
    }
    let comp: Vec<String> = UL_CELLS.iter().map(|(fx, ..)| work.join(format!("{fx}-complete.json")).to_string_lossy().into_owned()).collect();
    let app = work.join("app");
    copy_tree(&ul("app"), &app);
    let (dc, di) = (comp.join(","), reps.join(","));
    let units = ["a_u01", "a_u02", "a_u09", "a_u06a", "a_u13", "a_u05", "a_u04", "a_u07", "a_u08", "a_u10", "a_u11", "a_fwd3", "a_m01",
        "a_m05", "a_m07"];
    let c = consume(&app, &cache, &dc);
    for u in units {
        assert!(has(c.get(u), "Env"), "control: the complete chain charges `{u}`: {:?}", c.get(u));
    }
    let r = consume(&app, &cache, &di);
    for u in units {
        let row = r.get(u);
        assert!(has(row, "Unknown") && row.is_some_and(|r| !r.invisible.is_empty()), "`{u}`: Unknown beside κ: {row:?}");
        assert_eq!(gate(&app, &cache, &di, &format!("deny Env Unknown {u}"), &work), 1, "{u}");
    }
    // The pure twins: κ only (the producer is incomplete), no hedge.
    for u in ["a_pure_u", "a_pure_root"] {
        assert!(!has(r.get(u), "Unknown"), "`{u}`: {:?}", r.get(u));
        assert_eq!(gate(&app, &cache, &di, &format!("deny Env Unknown {u}"), &work), 0, "{u}");
    }
}

#[test]
fn r2131_r2132_a_module_declared_inside_cfg_if_is_in_the_tree_for_the_dispatch_and_the_union_row() {
    let work = tmp("ulk");
    let cache = work.join("cache");
    let (cd, id, _) = ul_arms(&work, &cache, "fxK", "src/zz.rs");
    let union = |v: &serde_json::Value| -> Option<Row> {
        rows_of(&serde_json::json!({ "functions": v["functions"].as_array().unwrap().iter()
            .filter(|f| f["interfaceUnion"].as_bool() == Some(true)).cloned().collect::<Vec<_>>() })).remove("Loud3::go")
    };
    // CONTROL: complete, the union is the implementors' (`Z::go` reads the env) and the dispatch site charges it.
    assert!(has(union(&cd).as_ref(), "Env"), "control union: {:?}", union(&cd));
    assert!(has(rows_of(&cd).get("via_fwd3"), "Env"));
    // R2131: the in-crate dispatch site — `zz` is declared only inside `cfg_if!`.
    let r = rows_of(&id);
    assert!(has(r.get("via_fwd3"), "Unknown") && r.get("via_fwd3").is_some_and(|r| r.why.iter().any(|w| w == "dispatch:Loud3.go")),
        "{:?}", r.get("via_fwd3"));
    // R2132: the union row a chained consumer joins.
    let u = union(&id);
    assert!(has(u.as_ref(), "Unknown") && u.as_ref().is_some_and(|r| r.why.iter().any(|w| w == "dispatch:Loud3.go")), "{u:?}");
    // …and fxM's plainly declared `zz`: the `Sink::put_r2121` union row.
    let m = fxm();
    let ui = rows_of(&serde_json::json!({ "functions": m.doc["inc-zz"]["functions"].as_array().unwrap().iter()
        .filter(|f| f["interfaceUnion"].as_bool() == Some(true)).cloned().collect::<Vec<_>>() }));
    let r = ui.get("Sink::put_r2121");
    assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == "dispatch:Sink.put_r2121")), "{r:?}");
    // the stray control: a file no `mod` declares is not in the tree
    let us = rows_of(&serde_json::json!({ "functions": m.doc["inc-stray"]["functions"].as_array().unwrap().iter()
        .filter(|f| f["interfaceUnion"].as_bool() == Some(true)).cloned().collect::<Vec<_>>() }));
    assert!(!has(us.get("Sink::put_r2121"), "Unknown"), "{:?}", us.get("Sink::put_r2121"));
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// R2135 — a BODY-level glob of a module the scan could not read shadows the item the call resolved to (soundness/unread-leaf
// fxS, fxS2, appS)
// ═════════════════════════════════════════════════════════════════════════════════════════════════════════════════════

/// Every cell writes a one-segment call under a body glob of `zz`; rustc runs `zz`'s body (EXECUTED: `R2135_PROBE=executed
/// cargo run --bin run` in `fxS` prints `true` for each, `false` unset). The enclosing module binds the same name: its own `fn`
/// (s1–s7, s10–s12, s14), a module-level named `use` (s8), a module-level `use` of a classified std fn (s9), a module-level glob
/// of a read module (s13).
const R2135_CELLS: &[&str] = &[
    "s1_root_crate", "s2_root_self", "k::s3_child_super", "s4_nested_call", "s5_inner_block", "s6_closure", "S::s7_method",
    "k::s8_modlevel_use", "k::s9_classified", "s10_macro_call", "s11_macro_minted", "s12_transitive", "k::s13_outer_glob",
    "s14_mixed",
];
/// No shadowing is possible: no body glob, a same-block item or a same-block explicit `use` beats the glob, or the glob is of a
/// read module that supplies nothing.
const R2135_PURE: &[&str] = &["c_plain", "c_block_item", "c_read_glob", "k::ck_local", "k::ck_use", "k::ck_outer_glob", "k::ck_block_use"];
const R145: &str = "macro:items hidden by an include! this scan could not read";

#[test]
fn r2135_a_body_glob_of_an_unread_module_shadowing_an_enclosing_item_carries_unknown() {
    let work = tmp("uls");
    let cache = work.join("cache");
    let (cd, id, idir) = ul_arms(&work, &cache, "fxS", "src/zz.rs");
    let (c, i) = (rows_of(&cd), rows_of(&id));
    // CONTROL FIRST: complete, `zz`'s `f` is a second local claimant and the bare leaf is disclosed `ambiguous:` — and the hedge
    // this row adds does not appear (nothing went unread). s8/s9 read through their module-level `use` on the complete arm: a
    // separate defect, recorded in the lane report, asserted here only so a change to it is seen.
    for q in R2135_CELLS {
        let r = c.get(*q);
        assert!(!r.is_some_and(|r| r.why.iter().any(|w| w == ZZ)), "complete `{q}`: {r:?}");
        if !matches!(*q, "k::s8_modlevel_use" | "k::s9_classified") {
            assert!(r.is_some_and(|r| r.why.iter().any(|w| w == "ambiguous:same-name local defs")), "complete `{q}`: {r:?}");
        }
    }
    // THE CELLS: the site hedge with the unread file's reason. `deny Env Unknown` closes (exit 1); `deny Env` stays INCOMPLETE
    // (exit 2, ⟨0.21⟩ fail-closed). A visible effect beside the lost call is kept.
    for q in R2135_CELLS {
        let r = i.get(*q);
        assert!(has(r, "Unknown") && r.is_some_and(|r| r.why.iter().any(|w| w == ZZ)), "inc `{q}` must carry `{ZZ}`: {r:?}");
        assert_eq!(gate_dir(&idir, &cache, &format!("deny Env Unknown {q}"), &work), 1, "{q}");
        assert_eq!(gate_dir(&idir, &cache, &format!("deny Env {q}"), &work), 2, "{q}: deny Env stays incomplete");
    }
    for q in ["k::s9_classified", "s14_mixed"] {
        assert!(has(i.get(q), "Fs"), "`{q}` keeps its visible effect: {:?}", i.get(q));
    }
    for q in R2135_PURE {
        // SOUNDNESS R2143 — `c_block_item`'s nested `fn fb() -> bool` writes the TYPE `bool` under the glob of the UNREAD `zz`,
        // which may declare a type of that name (a glob shadows a primitive type), so R2139's position hedge names it: an
        // over-hedge on the incomplete arm only (on the complete arm `zz` is read and proven not to bind `bool`). It never
        // carries this row's reason.
        if *q == "c_block_item" {
            let r = i.get(*q);
            assert!(r.is_none_or(|r| r.why.iter().all(|w| w.starts_with("unresolved:`bool` may resolve through the body-level glob"))), "inc `{q}`: {r:?}");
            assert!(!c.get(*q).is_some_and(|r| r.inferred.iter().any(|x| x == "Unknown")), "complete `{q}`: {:?}", c.get(*q));
            continue;
        }
        assert!(!has(i.get(*q), "Unknown"), "inc `{q}` must stay unhedged: {:?}", i.get(*q));
    }
}

#[test]
fn r2135_the_r145_copy_a_body_glob_of_unreadable_include_text_carries_unknown() {
    let work = tmp("uls2");
    let cache = work.join("cache");
    let d = work.join("fxS2");
    copy_tree(&ul("fxS2"), &d);
    let v = produce(&d, &work.join("fxS2.json"), &cache);
    // The premise: the producer's report is COMPLETE (an `include!` of OUT_DIR is not a file the walk failed to parse), so no
    // ⟨0.21⟩ verdict stands behind the unit — on 0.44.2 these read ABSENT and `deny Env Unknown` exited 0.
    assert!(v.get("unanalyzed").is_none(), "premise: complete report");
    let r = rows_of(&v);
    for q in ["s15_include_glob", "s16_include_unresolved", "kid::s17_include_super"] {
        let row = r.get(q);
        assert!(has(row, "Unknown") && row.is_some_and(|x| x.why.iter().any(|w| w == R145)), "`{q}`: {row:?}");
        assert_eq!(gate_dir(&d, &cache, &format!("deny Env Unknown {q}"), &work), 1, "{q}");
    }
    for q in ["c2_plain", "kid::c2_kid_plain"] {
        assert!(!has(r.get(q), "Unknown"), "`{q}` must stay unhedged: {:?}", r.get(q));
    }
}

#[test]
fn r2135_the_chained_consumer_closes_deny_env_unknown_and_keeps_its_ledger() {
    let work = tmp("ulsapp");
    let cache = work.join("cache");
    let (_, _, _) = ul_arms(&work, &cache, "fxS", "src/zz.rs");
    let s2 = work.join("fxS2");
    copy_tree(&ul("fxS2"), &s2);
    produce(&s2, &work.join("fxS2.json"), &cache);
    let app = work.join("appS");
    copy_tree(&ul("appS"), &app);
    let p = |n: &str| work.join(n).to_string_lossy().into_owned();
    let di = format!("{},{}", p("fxS-inc.json"), p("fxS2.json"));
    let r = consume(&app, &cache, &di);
    for u in ["a_s1", "a_s3", "a_s9", "a_s12", "a_s14"] {
        let row = r.get(u);
        assert!(has(row, "Unknown") && row.is_some_and(|r| !r.invisible.is_empty()), "`{u}`: Unknown beside κ: {row:?}");
        assert_eq!(gate(&app, &cache, &di, &format!("deny Env Unknown {u}"), &work), 1, "{u}");
    }
    assert!(has(r.get("a_s15"), "Unknown"), "{:?}", r.get("a_s15"));
    assert_eq!(gate(&app, &cache, &di, "deny Env Unknown a_s15", &work), 1);
    assert!(!has(r.get("a_pure_s"), "Unknown"), "{:?}", r.get("a_pure_s"));
    assert_eq!(gate(&app, &cache, &di, "deny Env Unknown a_pure_s", &work), 0);
}
