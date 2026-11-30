//! SOUNDNESS R2121 — a consumer chaining a producer report that DECLARES ITSELF INCOMPLETE (a non-empty `unanalyzed`) must
//! read, on every unit, at least what it reads chaining the same producer's complete report. Withholding coverage ADDS the
//! κ ledger's `invisible`; it must not REPLACE a hedge, because `invisible` arms no `deny … Unknown`.
//!
//! Fixtures: `soundness/r2121/fx2` and `fx3`. Each `lib/` is the producer and each `app/` the consumer;
//! `R2121_PROBE=executed cargo run --bin run` in `app/` executes every effectful probe and prints the marker (the ground truth).
//!
//! - `fx2`: the producer's types are kind-only (an `impl` inside a block makes the crate unclosable), so a member read through
//!   them ends the `Deref`-chain walk OPEN and the complete arm hedges `Unknown`. The incomplete arm is the same tree plus one
//!   stray unparseable file that is not in the module tree, so it is ONE variable. On v0.44.1 every walked probe fell to
//!   `[]` + `invisible` (and the own-`Deref` probe to ABSENT), and `deny Env Unknown u_deref_leak` went 1 -> 0 over an
//!   executed `env::var`. A stale copy (another producer version) and a complete copy chained beside an incomplete one, in
//!   both orders, are the same loss by the other doors that distrust a manifest.
//! - `fx3`: `src/zz.rs` holds the only effectful implementor of `Sink`. The incomplete arm replaces it with an unparseable
//!   body. The incomplete report still publishes `Sink::put_r2121`'s `interfaceUnion` row — pure, from `Quiet` alone — and
//!   that HIT short-circuited the consumer's dispatch hedge: `[]` + `invisible` where the complete arm charged `Env`.
//! - `fx4`: a trait in scope whose declaration is in the unread file (see its test).
//! - `fx5`: a same-leaf sibling type's tail row hit on an incomplete producer skipped the walk (see its test).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

type Rows = BTreeMap<String, (Vec<String>, Vec<String>)>; // fn -> (inferred, unknownWhy)

static N: AtomicUsize = AtomicUsize::new(0);

fn fx(cell: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/r2121").join(cell)
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("candor-r2121-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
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
        } else {
            std::fs::copy(&s, &t).unwrap();
        }
    }
}

fn scan_cmd(dir: &Path, cache: &Path, deps: Option<&str>) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candor-scan"));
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

/// The producer's report, written to `out`.
fn produce(dir: &Path, out: &Path, cache: &Path) {
    let o = scan_cmd(dir, cache, None).arg("--json").output().expect("run candor-scan");
    assert!(o.status.code() == Some(0), "producer scan failed: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::write(out, &o.stdout).unwrap();
}

fn consume(app: &Path, cache: &Path, deps: &str) -> (Rows, serde_json::Value) {
    let o = scan_cmd(app, cache, Some(deps)).arg("--json").output().expect("run candor-scan");
    assert!(o.status.code() == Some(0), "consumer scan failed: {}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let mut r = Rows::new();
    for f in v["functions"].as_array().unwrap() {
        let s = |k: &str| -> Vec<String> {
            f[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        r.insert(f["fn"].as_str().unwrap().to_string(), (s("inferred"), s("unknownWhy")));
    }
    (r, v)
}

fn gate(app: &Path, cache: &Path, deps: &str, policy: &str, work: &Path) -> i32 {
    let p = work.join(format!("p{}.pol", N.fetch_add(1, Ordering::SeqCst)));
    std::fs::write(&p, format!("{policy}\n")).unwrap();
    let o = scan_cmd(app, cache, Some(deps)).arg("--policy").arg(&p).output().expect("run candor-scan");
    o.status.code().unwrap_or(-1)
}

/// The property, per unit: everything the complete arm charged or hedged is charged or hedged on `other` too — a concrete
/// effect the incomplete arm cannot see must at least be an `Unknown`.
fn at_least(complete: &Rows, other: &Rows, arm: &str) {
    for (fn_, (inf, _)) in complete {
        if inf.is_empty() {
            continue;
        }
        let got = other.get(fn_).map(|r| r.0.clone()).unwrap_or_default();
        for e in inf {
            assert!(got.contains(e) || got.iter().any(|g| g == "Unknown"),
                "{arm}: `{fn_}` read {inf:?} chaining the complete producer and {got:?} chaining this one — the loss R2121 closes");
        }
    }
}

struct Arms {
    work: PathBuf,
    cache: PathBuf,
    app: PathBuf,
    complete: String,
    incomplete: String,
}

fn arms(cell: &str, break_it: impl Fn(&Path)) -> Arms {
    let work = tmp(cell);
    let cache = work.join("cache");
    let lib = work.join("lib");
    let bad = work.join("libbad");
    copy_tree(&fx(cell).join("lib"), &lib);
    copy_tree(&fx(cell).join("lib"), &bad);
    break_it(&bad);
    let app = work.join("app");
    copy_tree(&fx(cell).join("app"), &app);
    let (c, i) = (work.join("c.json"), work.join("i.json"));
    produce(&lib, &c, &cache);
    produce(&bad, &i, &cache);
    let iv: serde_json::Value = serde_json::from_slice(&std::fs::read(&i).unwrap()).unwrap();
    assert!(iv["unanalyzed"].as_array().is_some_and(|a| !a.is_empty()), "the arm's premise: the producer is incomplete");
    let cv: serde_json::Value = serde_json::from_slice(&std::fs::read(&c).unwrap()).unwrap();
    assert!(cv.get("unanalyzed").is_none(), "the control's premise: the producer is complete");
    Arms { work, cache, app, complete: c.to_string_lossy().into_owned(), incomplete: i.to_string_lossy().into_owned() }
}

#[test]
fn r2121_a_walk_through_an_incomplete_or_stale_producer_keeps_its_hedge() {
    let a = arms("fx2", |bad| std::fs::write(bad.join("src/zz_bad_r2121.rs"), "fn broken( {\n").unwrap());
    let (complete, _) = consume(&a.app, &a.cache, &a.complete);
    // The control is live: the complete arm hedges every walked probe (else nothing below can fail).
    for p in ["u_deref_leak", "u_deref_quiet", "u_plain_size", "u_import_alias", "u_plain_path", "u_own_deref"] {
        assert!(complete.get(p).is_some_and(|r| r.0.contains(&"Unknown".to_string())), "control: `{p}` must hedge on the complete arm: {complete:?}");
    }
    // A stale copy: the same report, from another producer version.
    let stale = a.work.join("s.json");
    let mut sv: serde_json::Value = serde_json::from_slice(&std::fs::read(&a.complete).unwrap()).unwrap();
    sv["candor"]["version"] = serde_json::json!("scan-0.0.1");
    std::fs::write(&stale, serde_json::to_vec(&sv).unwrap()).unwrap();
    let stale = stale.to_string_lossy().into_owned();
    for (arm, deps) in [
        ("incomplete", a.incomplete.clone()),
        ("stale", stale),
        ("complete+incomplete", format!("{},{}", a.complete, a.incomplete)),
        ("incomplete+complete", format!("{},{}", a.incomplete, a.complete)),
    ] {
        let (rows, v) = consume(&a.app, &a.cache, &deps);
        at_least(&complete, &rows, arm);
        let leak = &rows["u_deref_leak"];
        assert!(leak.1.iter().any(|w| w == "dispatch:WrapD.leak_r2121"), "{arm}: the hedge keeps its reason: {leak:?}");
        // …and coverage is still withheld: the disclosure is ADDED beside the hedge, not traded for it.
        let inv = v["functions"].as_array().unwrap().iter().find(|f| f["fn"] == "u_deref_leak").unwrap()["invisible"].clone();
        assert_eq!(inv, serde_json::json!(["wraplib"]), "{arm}: coverage must stay withheld: {v:#}");
    }
    // The gate, over an executed `env::var` (run.rs): 1 on the complete arm, and 1 — not 0 — on the incomplete one.
    for deps in [&a.complete, &a.incomplete] {
        assert_eq!(gate(&a.app, &a.cache, deps, "deny Env Unknown u_deref_leak", &a.work), 1, "deps {deps}");
        assert_eq!(gate(&a.app, &a.cache, deps, "deny Unknown u_own_deref", &a.work), 1, "deps {deps}");
    }
    let _ = std::fs::remove_dir_all(&a.work);
}

#[test]
fn r2121_an_incomplete_producers_interface_union_is_not_a_closed_union() {
    let a = arms("fx3", |bad| std::fs::write(bad.join("src/zz.rs"), "fn broken( {\n").unwrap());
    let (complete, _) = consume(&a.app, &a.cache, &a.complete);
    for p in ["u_union_dyn", "u_union_gen", "u_lone_dyn", "u_holder"] {
        assert!(complete.get(p).is_some_and(|r| r.0.contains(&"Env".to_string())), "control: `{p}` charges Env on the complete arm: {complete:?}");
    }
    let (inc, _) = consume(&a.app, &a.cache, &a.incomplete);
    for p in ["u_union_dyn", "u_union_gen", "u_lone_dyn", "u_holder"] {
        assert!(inc.get(p).is_some_and(|r| r.0.contains(&"Unknown".to_string())), "`{p}` must hedge on the incomplete arm: {inc:?}");
    }
    assert!(inc["u_union_dyn"].1.iter().any(|w| w == "dispatch:Sink.put_r2121"), "{:?}", inc["u_union_dyn"]);
    for deps in [&a.complete, &a.incomplete] {
        assert_eq!(gate(&a.app, &a.cache, deps, "deny Env Unknown u_union_dyn", &a.work), 1, "deps {deps}");
    }
    // A union row from a COMPLETE report is unchanged: the effectful implementor is charged, with no hedge beside it.
    assert!(!complete["u_union_dyn"].0.contains(&"Unknown".to_string()), "{:?}", complete["u_union_dyn"]);
    let _ = std::fs::remove_dir_all(&a.work);
}

/// `fx4`: a trait declared in the producer file that could not be read (`extb::zz::Ext`, re-exported at the root), imported by
/// the consumer and called on a receiver of a THIRD, complete package (`basea::T`). The incomplete report publishes the trait
/// under no name, so neither the walk (over `basea`'s closed type) nor the in-scope-trait join saw it: `t.ext_r2121()` read
/// ABSENT, no `Unknown` and no `invisible`, where the complete report charged the impl's `Env` (executed).
#[test]
fn r2121_a_trait_in_scope_from_an_incomplete_producer_is_unread() {
    let work = tmp("fx4");
    let cache = work.join("cache");
    copy_tree(&fx("fx4").join("a"), &work.join("a"));
    copy_tree(&fx("fx4").join("lib"), &work.join("lib"));
    copy_tree(&fx("fx4").join("lib"), &work.join("libbad"));
    std::fs::write(work.join("libbad/src/zz.rs"), "fn broken( {\n").unwrap();
    copy_tree(&fx("fx4").join("app"), &work.join("app"));
    let app = work.join("app");
    for (n, d) in [("a", "a"), ("b", "lib"), ("bbad", "libbad")] {
        produce(&work.join(d), &work.join(format!("{n}.json")), &cache);
    }
    let arm = |b: &str| format!("{},{}", work.join("a.json").display(), work.join(format!("{b}.json")).display());
    let (complete, _) = consume(&app, &cache, &arm("b"));
    assert!(complete.get("u_ext").is_some_and(|r| r.0.contains(&"Env".to_string())), "control: {complete:?}");
    let (inc, _) = consume(&app, &cache, &arm("bbad"));
    at_least(&complete, &inc, "incomplete");
    assert_eq!(gate(&app, &cache, &arm("b"), "deny Env Unknown u_ext", &work), 1);
    assert_eq!(gate(&app, &cache, &arm("bbad"), "deny Env Unknown u_ext", &work), 1);
    let _ = std::fs::remove_dir_all(&work);
}

/// `fx5`: two published types share a leaf (`a::Raw`, `c::Raw`), and the written type's impl lives in the file the producer
/// could not read. On the complete report the call joins `c::Raw`'s rows. On the incomplete one the full qual misses and the
/// 2-segment tail `Raw::new_r2121` HITS `a::Raw`'s row, which skipped the walk from `c::Raw`: `[Fs]` alone over an executed
/// `env::var`, `deny Env Unknown` 1 -> 0 on the path AND the method spelling. The tail stays joined (it is a real row of the
/// producer) and the walk now runs beside it with the tail withheld, so its structural miss adds `Unknown`. (`u_sib_other`, a
/// call to `a::Raw` itself, reads `Env` on the complete report only through that same tail union; it is not asserted.)
#[test]
fn r2121_a_sibling_tail_hit_on_an_incomplete_producer_does_not_skip_the_walk() {
    let a = arms("fx5", |bad| std::fs::write(bad.join("src/zz.rs"), "fn broken( {\n").unwrap());
    let (complete, _) = consume(&a.app, &a.cache, &a.complete);
    let (inc, _) = consume(&a.app, &a.cache, &a.incomplete);
    for p in ["u_sib_path", "u_sib_method"] {
        assert!(complete.get(p).is_some_and(|r| r.0.contains(&"Env".to_string())), "control: `{p}` {complete:?}");
        assert!(inc.get(p).is_some_and(|r| r.0.contains(&"Unknown".to_string())), "`{p}` must hedge on the incomplete arm: {inc:?}");
        for deps in [&a.complete, &a.incomplete] {
            assert_eq!(gate(&a.app, &a.cache, deps, &format!("deny Env Unknown {p}"), &a.work), 1, "{p} deps {deps}");
        }
    }
    let _ = std::fs::remove_dir_all(&a.work);
}
