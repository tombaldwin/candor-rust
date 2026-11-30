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

/// SHA-256 for the synthetic hand-off below (FIPS 180-4; the test is its own crate, so it cannot reach candor-scan's).
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
        0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
        0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v = [t1.wrapping_add(s0.wrapping_add(maj)), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// The two DEPENDENCY branches of the join, over a synthetic hand-off (the dependency crates need not exist: candor-scan
/// reads only the manifest's dependency names, and the hand-off is what a typer that compiled against them would write).
/// A typer-resolved call into an unreported crate the classifier answers gets the classifier's effect and no `invisible`;
/// one it does not answer adds NOTHING (SOUNDNESS R2112: no disclosure-only addition). Neither call can be typed by the
/// hand arm (the receivers are untyped parameters).
#[test]
fn a_typer_dependency_call_adds_the_classifiers_effect_and_never_a_disclosure_alone() {
    let d = tmp("depjoin");
    let t = d.join("tree");
    std::fs::create_dir_all(t.join("src")).unwrap();
    let manifest = "[package]\nname = \"t2a_depjoin\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nweb_time = \"1\"\nzzt2a_unknown = \"1\"\n";
    let lib = "pub fn via_sink(c: impl Sized) { let _ = c; }\npub fn via_unknown(y: impl Sized) { let _ = y; }\n";
    std::fs::write(t.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(t.join("src/lib.rs"), lib).unwrap();
    let range = |needle: &str| -> (usize, usize) {
        let a = lib.find(needle).unwrap();
        (a, a + lib[a..].find('\n').unwrap())
    };
    let (a1, b1) = range("pub fn via_sink");
    let (a2, b2) = range("pub fn via_unknown");
    let typer = format!("candor-rust-typer {}; rust-analyzer ra_ap 0.0.358; rust-src 1.99.1 (x); rustc 1.99.1 (x)", env!("CARGO_PKG_VERSION"));
    let typed_by = serde_json::json!({"typer": typer, "configurations": [{"id": "c00", "target": "aarch64-apple-darwin", "conditions": []}],
        "plan": ["declared"], "environment": {}, "dependencies": []});
    let ans = |callee: &str, self_path: &str| serde_json::json!({"c00": {"r": "resolved", "callee": callee, "callee_at": "dep:x/src/lib.rs:0-1",
        "kind": "inherent", "origin": "dep", "target_kind": "DepSource", "self_path": self_path}});
    let h = serde_json::json!({
        "handoff": {"format": 1, "typer": typer, "digest": "sha256", "typedBy": typed_by, "files": [
            {"path": "Cargo.toml", "digest": sha256_hex(manifest.as_bytes())},
            {"path": "src/lib.rs", "digest": sha256_hex(lib.as_bytes())}]},
        "oracle": "candor-rust-typer-oracle/3",
        "decls": [{"at": format!("src/lib.rs:{a1}-{b1}")}, {"at": format!("src/lib.rs:{a2}-{b2}")}],
        "sites": [
            {"file": "src/lib.rs", "caller": format!("src/lib.rs:{a1}-{b1}"), "answers": ans("web_time::web::<Instant>::now", "web_time::Instant")},
            {"file": "src/lib.rs", "caller": format!("src/lib.rs:{a2}-{b2}"), "answers": ans("zzt2a_unknown::<Y>::frob", "zzt2a_unknown::Y")},
        ],
    });
    let hp = d.join("h.json");
    std::fs::write(&hp, serde_json::to_vec(&h).unwrap()).unwrap();
    let plain = scan(&t, &d.join("plain"), None, None, None);
    let typed = scan(&t, &d.join("typed"), Some(&hp), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    let inv = |r: &Run, p: &str| row(r, p).and_then(|v| v["invisible"].as_array().cloned()).unwrap_or_default();
    // `web_time` is classified (`Instant::now` is Clock) and NOT calibrated, so the κ filter downstream would keep an
    // entry for it: the classifier's answer is what must stop the `invisible` (measured: the previous commit wrote it)
    assert!(effects(&typed, "via_sink").contains(&"Clock".to_string()), "the classifier answers the sink: {:?}", row(&typed, "via_sink"));
    assert!(!inv(&typed, "via_sink").iter().any(|x| x == "web_time"), "a classified call is not a blind one: {:?}", inv(&typed, "via_sink"));
    // SOUNDNESS R2112: the union adds no disclosure-only content (an `invisible` the hand arm would not have written makes a
    // row APPEAR that a chained consumer then joins in place of its own hedge), so the unclassified call adds nothing
    assert!(row(&typed, "via_unknown").is_none(), "a disclosure-only addition is declined: {:?}", row(&typed, "via_unknown"));
    assert!(row(&plain, "via_sink").is_none() && row(&plain, "via_unknown").is_none(), "CONTROL: the hand arm sees neither call");
    assert_superset(&plain, &typed, "depjoin");
    let _ = std::fs::remove_dir_all(&d);
}

/// SOUNDNESS R2112 — the CHAIN half of add-only. A producer row the typer made APPEAR with disclosure-only content (pure, an
/// `invisible` or a `dispatchesOn` key reached through a new edge) lets a chained consumer join it in place of the dispatch
/// hedge it gives a member with no row, so the consumer loses an `Unknown`. Shape (the chained census, async-channel
/// `Sender::receiver_count`): the typer resolves `self.inner.blind()` in a producer member the hand arm cannot type, the
/// callee is pure apart from an unread crate. The typed producer must publish NO row for the member the untyped one omits.
#[test]
fn a_typer_edge_to_a_disclosure_only_callee_makes_no_row_appear() {
    let d = tmp("discl");
    let t = d.join("tree");
    std::fs::create_dir_all(t.join("src")).unwrap();
    let manifest = "[package]\nname = \"t2a_discl\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nzzt2a_blind = \"1\"\n";
    let lib = "pub struct In;\nimpl In { pub fn blind(&self) { zzt2a_blind::f() } }\npub struct S<C> { inner: C }\nimpl<C> S<C> { pub fn member(&self, x: impl Sized) { let _ = x; } }\n";
    std::fs::write(t.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(t.join("src/lib.rs"), lib).unwrap();
    let range = |needle: &str| -> (usize, usize) {
        let a = lib.find(needle).unwrap();
        (a, a + lib[a..].find(" }").unwrap() + 2)
    };
    let (a1, b1) = range("pub fn blind");
    let (a2, b2) = range("pub fn member");
    let typer = format!("candor-rust-typer {}; rust-analyzer ra_ap 0.0.358; rust-src 1.99.1 (x); rustc 1.99.1 (x)", env!("CARGO_PKG_VERSION"));
    let typed_by = serde_json::json!({"typer": typer, "configurations": [{"id": "c00", "target": "aarch64-apple-darwin", "conditions": []}],
        "plan": ["declared"], "environment": {}, "dependencies": []});
    let h = serde_json::json!({
        "handoff": {"format": 1, "typer": typer, "digest": "sha256", "typedBy": typed_by, "files": [
            {"path": "Cargo.toml", "digest": sha256_hex(manifest.as_bytes())},
            {"path": "src/lib.rs", "digest": sha256_hex(lib.as_bytes())}]},
        "oracle": "candor-rust-typer-oracle/3",
        "decls": [{"at": format!("src/lib.rs:{a1}-{b1}")}, {"at": format!("src/lib.rs:{a2}-{b2}")}],
        "sites": [{"file": "src/lib.rs", "caller": format!("src/lib.rs:{a2}-{b2}"), "answers": {"c00": {"r": "resolved",
            "callee": "t2a_discl::<In>::blind", "callee_at": format!("src/lib.rs:{a1}-{b1}"), "kind": "inherent", "origin": "member",
            "target_kind": "Local", "self_path": "t2a_discl::In"}}}],
    });
    let hp = d.join("h.json");
    std::fs::write(&hp, serde_json::to_vec(&h).unwrap()).unwrap();
    let plain = scan(&t, &d.join("plain"), None, None, None);
    let typed = scan(&t, &d.join("typed"), Some(&hp), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    let blind = row(&plain, "In::blind").map(|r| r["invisible"].to_string()).unwrap_or_default();
    assert!(blind.contains("zzt2a_blind"), "CONTROL: the callee is a disclosure-only row (pure + invisible): {blind}");
    assert!(row(&plain, "S::member").is_none(), "CONTROL: the hand arm publishes no row for the member");
    assert!(row(&typed, "S::member").is_none(), "the typed producer publishes no row the untyped one omits: {:?}", row(&typed, "S::member"));
    assert_superset(&plain, &typed, "discl");
    let _ = std::fs::remove_dir_all(&d);
}

/// R2112's edge rule reads the fixpoint WITH the union's own additions: a callee the hand arm reads pure can gain an
/// effect from its own typed sites, and the edge into it must be kept (the rule read the hand fixpoint alone for one
/// commit, and the macropath matrix lost 12 of its 24 new charges). Here `inner` has one site the hand arm cannot type
/// (an untyped parameter's method, which the typer resolves to `std::fs::write`), and `outer` calls `inner` through a
/// receiver only the typer types.
#[test]
fn an_edge_into_a_callee_the_typer_charges_is_kept() {
    let d = tmp("fixedge");
    let t = d.join("tree");
    std::fs::create_dir_all(t.join("src")).unwrap();
    let manifest = "[package]\nname = \"t2a_fixedge\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    let lib = "pub struct In;\nimpl In { pub fn inner(&self, p: impl Sized) { let _ = p; } }\npub fn outer(x: impl Sized) { let _ = x; }\n";
    std::fs::write(t.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(t.join("src/lib.rs"), lib).unwrap();
    let range = |needle: &str| -> (usize, usize) {
        let a = lib.find(needle).unwrap();
        (a, a + lib[a..].find(" }").unwrap() + 2)
    };
    let (a1, b1) = range("pub fn inner");
    let (a2, b2) = range("pub fn outer");
    let typer = format!("candor-rust-typer {}; rust-analyzer ra_ap 0.0.358; rust-src 1.99.1 (x); rustc 1.99.1 (x)", env!("CARGO_PKG_VERSION"));
    let typed_by = serde_json::json!({"typer": typer, "configurations": [{"id": "c00", "target": "aarch64-apple-darwin", "conditions": []}],
        "plan": ["declared"], "environment": {}, "dependencies": []});
    let h = serde_json::json!({
        "handoff": {"format": 1, "typer": typer, "digest": "sha256", "typedBy": typed_by, "files": [
            {"path": "Cargo.toml", "digest": sha256_hex(manifest.as_bytes())},
            {"path": "src/lib.rs", "digest": sha256_hex(lib.as_bytes())}]},
        "oracle": "candor-rust-typer-oracle/3",
        "decls": [{"at": format!("src/lib.rs:{a1}-{b1}")}, {"at": format!("src/lib.rs:{a2}-{b2}")}],
        "sites": [
            {"file": "src/lib.rs", "caller": format!("src/lib.rs:{a1}-{b1}"), "answers": {"c00": {"r": "resolved", "callee": "std::fs::write",
                "callee_at": "sysroot:std/src/fs.rs:0-1", "kind": "free", "origin": "sysroot", "target_kind": "DepSource"}}},
            {"file": "src/lib.rs", "caller": format!("src/lib.rs:{a2}-{b2}"), "answers": {"c00": {"r": "resolved",
                "callee": "t2a_fixedge::<In>::inner", "callee_at": format!("src/lib.rs:{a1}-{b1}"), "kind": "inherent", "origin": "member",
                "target_kind": "Local", "self_path": "t2a_fixedge::In"}}},
        ],
    });
    let hp = d.join("h.json");
    std::fs::write(&hp, serde_json::to_vec(&h).unwrap()).unwrap();
    let plain = scan(&t, &d.join("plain"), None, None, None);
    let typed = scan(&t, &d.join("typed"), Some(&hp), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    assert!(row(&plain, "outer").is_none() && row(&plain, "In::inner").is_none(), "CONTROL: the hand arm sees neither call");
    assert!(effects(&typed, "In::inner").contains(&"Fs".to_string()), "the typed site charges the callee: {:?}", row(&typed, "In::inner"));
    assert!(effects(&typed, "outer").contains(&"Fs".to_string()), "the edge into the typer-charged callee is kept: {:?}", row(&typed, "outer"));
    assert_superset(&plain, &typed, "fixedge");
    let _ = std::fs::remove_dir_all(&d);
}

/// SOUNDNESS R2117 (Fable's T2a merge review §B.1) — SPEC ⟨0.38⟩ R982 / R977 on the typed route. The covering set types a
/// `features: all` configuration to reach items the default build compiles out; its answers must not charge items the
/// default build compiles. And a path call on a cfg'd-out statement is not "resolved" in a configuration that compiles
/// the statement out (it was, in every configuration, while the method call on the same statement was not).
/// Executed (`cargo run --example run`): the default build writes nothing; `--features loud` writes `l` and `m`.
#[test]
fn a_non_default_feature_arm_charges_no_default_compiled_unit() {
    let d = tmp("featseed");
    let h = handoff("featseed", &d);
    let cell = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/typer/featseed");
    let plain = scan(&cell, &d.join("plain"), None, None, None);
    let typed = scan(&cell, &d.join("typed"), Some(&h), None, None);
    assert_eq!(typed.rc, 0, "{}", typed.stderr);
    let fs = |r: &Run, p: &str| effects(r, p).contains(&"Fs".to_string());
    // R982: the default build is described; neither feature arm is in it
    assert!(!fs(&typed, "gated_arm_e"), "gated_arm_e: a feature arm the default does not enable is not charged: {:?}", row(&typed, "gated_arm_e"));
    assert!(!fs(&typed, "calls_loud_e"), "calls_loud_e: no edge through a feature arm: {:?}", row(&typed, "calls_loud_e"));
    assert!(row(&typed, "gated_arm_q").is_none(), "the twin stays pure");
    // the negative controls: a platform arm still unions (⟨0.38⟩), and the compiled-out item keeps its own row (R977)
    assert!(fs(&typed, "platform_arm_e"), "platform_arm_e keeps Fs: {:?}", row(&typed, "platform_arm_e"));
    assert!(fs(&typed, "only_loud_e"), "loud_mod::only_loud_e keeps Fs: {:?}", row(&typed, "only_loud_e"));
    assert_superset(&plain, &typed, "featseed");
    // the typer's own per-site attribution: every site on the cfg'd-out statement reads InactiveCfg outside `features: all`
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&h).unwrap()).unwrap();
    let lib = std::fs::read_to_string(cell.join("src/lib.rs")).unwrap();
    let (a, b) = {
        let s = lib.find("pub fn gated_arm_e").unwrap();
        (s, s + lib[s..].find("\n}").unwrap())
    };
    let all: Vec<String> = v["plan"]["configurations"].as_array().unwrap().iter()
        .filter(|c| c["features"] != "default").map(|c| c["id"].as_str().unwrap().to_string()).collect();
    let mut n = 0;
    for s in v["sites"].as_array().unwrap() {
        let st = s["start"].as_u64().unwrap() as usize;
        if s["file"] != "src/lib.rs" || st < a || st > b {
            continue;
        }
        for (cid, ans) in s["answers"].as_object().unwrap() {
            if !all.contains(cid) {
                n += 1;
                assert_eq!(ans["why"], "InactiveCfg", "site {} ({}) in {cid}: {ans}", s["form"], st);
            }
        }
    }
    assert!(n >= 2, "CONTROL: the path call and the method call on the gated statement were both found ({n} answers)");
    let _ = std::fs::remove_dir_all(&d);
}
