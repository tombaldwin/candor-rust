//! The drop-glue attack matrix (rust-dropglue-design, SOUNDNESS R2198 / R2193 / R2192 / R2179 / R2200), pinned as a FLOOR.
//!
//! The cells are the checked-in cfgtwin fixtures `soundness/cfgtwin/fx/dg_*` (sources under `handwritten/`): drop-impl
//! location (module-level, body-local, a path dependency read unchained and CHAINED) x value shape (named, generic, `dyn`, APIT,
//! `dyn Any`, `Arc<dyn>`, a struct field) x release point, each with EXECUTED ground truth (`run.py --exec`: the `exec` column of
//! `soundness/cfgtwin/expect.tsv`; a `Drop` writes only while the probe runs), plus the pure twins and Fable's S0 controls.
//!
//! This test does not require the matrix to be right. It requires it to be NO WORSE than the `main` column recorded for it:
//!
//! * an executed-WRITES probe that the `main` column reads gate-visible (`U`, `E`, `E+U`) still reads gate-visible, and one that
//!   reads a concrete effect still reads one (a `deny Fs` 1 -> 0 is a cardinal sin, whatever route charged it);
//! * a probe whose `req` is `N` (no concrete effect: a NOWRITE control or a pure twin) and which the `main` column reads with no
//!   concrete effect still reads none (a new fabrication).
//!
//! What the `main` column reads SILENT is pinned in `cell.json` as a `req` the reading does not meet (`run.py` prints `XFAIL`),
//! and cells charged by the wrong route are named in the cell's `note` (R2192's bare-`drop` leaf route; R2179's forwarder
//! charge). LEGEND (Fable, FABLE-REVIEW §3.1(c)): `c_quiet_dyn_drop` reading `E` is SPEC §4's accepted CHA over-approximation,
//! not a fabrication — it carries no `req`. A change that legitimately LOWERS a reading here (removing R2192's or R2179's
//! fabrication) re-records the `main` column and says which removal each lowered cell is.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

type Rows = BTreeMap<String, Vec<String>>; // fn -> inferred

fn cfgtwin() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../soundness/cfgtwin")
}

fn scan(tree: &Path, tag: &str, deps: Option<&str>) -> (Rows, Vec<PathBuf>) {
    let d = std::env::temp_dir().join(format!("candor-dgmatrix-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_candor-scan"));
    cmd.arg(tree).arg("--out").arg(d.join("out").join("r"));
    for k in ["CANDOR_DEPS", "CANDOR_CONFIG", "CANDOR_POLICY"] {
        cmd.env_remove(k);
    }
    if let Some(x) = deps {
        cmd.env("CANDOR_DEPS", x);
    }
    cmd.env("CANDOR_CACHE_DIR", d.join("c"));
    let o = cmd.output().expect("run candor-scan");
    let rc = o.status.code().unwrap_or(-1);
    assert!(rc == 0 || rc == 1, "scan of {tag} failed: {}", String::from_utf8_lossy(&o.stderr));
    let mut r = Rows::new();
    let mut reps = Vec::new();
    for e in std::fs::read_dir(d.join("out")).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_string_lossy().to_string();
        if !n.ends_with(".scan.json") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        for f in v["functions"].as_array().unwrap() {
            let inf = f["inferred"].as_array().map(|a| a.iter().filter_map(|y| y.as_str().map(String::from)).collect()).unwrap_or_default();
            r.entry(f["fn"].as_str().unwrap().to_string()).or_insert(inf);
        }
        reps.push(p);
    }
    (r, reps)
}

/// `-` nothing; `U` Unknown only; `E` concrete; `E+U` both (run.py's reading, without the `[]` disclosure detail).
fn reading(r: &Rows, probe: &str) -> &'static str {
    let Some(i) = r.iter().find(|(k, _)| k.as_str() == probe || k.ends_with(&format!("::{probe}"))).map(|(_, v)| v) else { return "-" };
    let u = i.iter().any(|x| x == "Unknown");
    let c = i.iter().any(|x| x != "Unknown");
    match (c, u) {
        (true, true) => "E+U",
        (true, false) => "E",
        (false, true) => "U",
        _ => "-",
    }
}
fn concrete(s: &str) -> bool {
    s.starts_with('E')
}
fn visible(s: &str) -> bool {
    s.starts_with('E') || s.starts_with('U')
}

#[test]
fn the_drop_glue_matrix_reads_no_lower_than_its_recorded_main_column() {
    let root = cfgtwin();
    // expect.tsv: cell probe exec pub main ...
    let mut floor: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
    for l in std::fs::read_to_string(root.join("expect.tsv")).unwrap().lines() {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() < 5 || !p[0].starts_with("dg_") {
            continue;
        }
        let main = p[4].split('{').next().unwrap().to_string();
        floor.entry(p[0].to_string()).or_default().push((p[1].to_string(), p[2].to_string(), main));
    }
    assert!(floor.len() >= 13, "the dg_* rows of expect.tsv are missing: {:?}", floor.keys());
    let mut bad = Vec::new();
    let mut judged = 0;
    for (cell, probes) in &floor {
        let dir = root.join("fx").join(cell);
        let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("cell.json")).unwrap()).unwrap();
        let req: BTreeMap<String, String> = meta["probes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["name"].as_str().unwrap().to_string(), p["req"].as_str().unwrap_or("").to_string()))
            .collect();
        let (rows, _) = scan(&dir, cell, None);
        let chained = (meta["chain"]["kind"].as_str() == Some("dep")).then(|| {
            let dep = dir.join(meta["chain"]["dep_dir"].as_str().unwrap());
            let (_, reps) = scan(&dep, &format!("{cell}.dep"), None);
            let deps = std::env::join_paths(&reps).unwrap().to_string_lossy().to_string();
            scan(&dir, &format!("{cell}.ch"), Some(&deps)).0
        });
        for (probe, exec, main) in probes {
            let (name, r) = match probe.strip_suffix("@chained") {
                Some(n) => (n, chained.as_ref().map(|c| reading(c, n)).unwrap_or("NOCHAIN")),
                None => (probe.as_str(), reading(&rows, probe)),
            };
            judged += 1;
            if exec == "Fs" {
                if visible(main) && !visible(r) {
                    bad.push(format!("{cell} {probe}: executed WRITES, main reads {main}, now {r} (gate-visible -> silent)"));
                } else if concrete(main) && !concrete(r) {
                    bad.push(format!("{cell} {probe}: executed WRITES, main reads {main}, now {r} (`deny Fs` 1 -> 0)"));
                }
            } else if req.get(name).map(|s| s.as_str()) == Some("N") && !concrete(main) && concrete(r) {
                bad.push(format!("{cell} {probe}: NOWRITE control (req N), main reads {main}, now {r} (a new fabrication)"));
            }
        }
    }
    assert!(judged > 700, "only {judged} matrix rows judged");
    assert!(bad.is_empty(), "{} matrix cell(s) read lower than the recorded main column:\n{}", bad.len(), bad.join("\n"));
}
