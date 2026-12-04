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

fn cell(cell: &str) -> Rows {
    scan(&cfgtwin().join("fx").join(cell), cell, None).0
}

/// SOUNDNESS R2193 (drop-glue design S0): a by-value `dyn`/`impl`/generic parameter bounded by a LOCAL trait, released in its
/// own frame, is charged with the destructors of the crate's module-level implementors (an edge), or discloses
/// `dispatch:Drop.drop` where naming them is unsafe. Every `_e`-shaped cell below executed its destructor's write and read
/// ABSENT on 0.44.3 and on 975d7f36 (`deny Fs` and `deny Unknown` exit 0; expect.tsv `pub` / `main`).
#[test]
fn r2193_an_opaque_parameter_released_in_its_frame_is_charged_with_the_local_implementors_destructor() {
    // R2193's own three cells (`let _g = g;` over `Box<dyn Tr>`, `T: Tr`, `impl Drop`): the edge, not a hedge.
    let c = cell("r2187ctl");
    for p in ["r2187c_dropdynscope_ctl", "r2187c_dropgenscope_ctl", "r2187c_dropimplscope_ctl"] {
        assert_eq!(reading(&c, p), "E", "`{p}` runs `Loud2187c::drop` (executed):\n{c:#?}");
    }
    // The design's S0 cells (`dg_mod_l`, and `dg_mod2_l` where a second, pure `Drop` type takes R2192's leaf route away).
    for cl in ["dg_mod_l", "dg_mod2_l"] {
        let r = cell(cl);
        for sh in ["gen", "dyn", "impl", "arc", "field"] {
            for rel in ["drop", "scope", "letscope"] {
                let p = format!("p_{sh}_{rel}");
                assert!(concrete(reading(&r, &p)), "{cl} `{p}` releases a `G` (executed) in its own frame:\n{r:#?}");
            }
            if sh != "impl" {
                let p = format!("p_{sh}_replace");
                assert!(visible(reading(&r, &p)), "{cl} `{p}` releases a `G` (executed):\n{r:#?}");
            }
        }
        // §4's CHA over-approximation, not a fabrication (Fable §3.1(c)): any visible implementor of `Tr` could be the value.
        assert!(visible(reading(&r, "c_quiet_dyn_drop")), "{cl}: the CHA reading of `c_quiet_dyn_drop` was lost:\n{r:#?}");
        // No `Drop` implementor of `Other` exists: nothing to charge (R2192's leaf route aside, which S0 does not touch).
        assert_eq!(reading(&r, "c_other_scope"), "-", "{cl} `c_other_scope` (`dyn Other`, no Drop implementor) was charged:\n{r:#?}");
    }
    // Pure twin: the edge reaches a pure destructor. A hedge may read Unknown; a concrete effect is a fabrication.
    let q = cell("dg_mod_q");
    for (p, _) in q.iter() {
        let n = p.rsplit("::").next().unwrap();
        if n.starts_with("p_") || n.starts_with("c_") {
            assert!(!concrete(reading(&q, n)), "dg_mod_q `{n}`: every destructor is pure:\n{q:#?}");
        }
    }
    // Fable's controls (FABLE-REVIEW §3.1(a)/(b)).
    let f = cell("dg_fdg");
    for p in ["p_store_dyn", "p_forget_dyn", "t_scope_a"] {
        assert!(!concrete(reading(&f, p)), "`{p}` runs no destructor in its frame (NOWRITE), and was charged one:\n{f:#?}");
    }
    assert_eq!(reading(&f, "t_scope_b"), "U", "`t_scope_b` (twin-leaf trait `b::Tw`, executed) must be disclosed, not edged:\n{f:#?}");
    // `p_pass_dyn` hands the value to `p_scope_dyn`: charged THROUGH the callee, never with a direct destructor edge.
    assert!(concrete(reading(&f, "p_scope_dyn")) && concrete(reading(&f, "p_pass_dyn")), "the callee / caller pair lost its charge:\n{f:#?}");
    // Vacuity: no module-level type satisfies a LOCAL bound with an effectful destructor here; the `impl Drop` release resolves
    // to the crate's only (pure) `Drop`, so nothing is hedged and nothing is charged.
    let n = cell("r2187none");
    for p in ["r2187n_dropdyn_q", "r2187n_dropany_q", "r2187n_dropgen_q", "r2187n_dropimpl_q"] {
        assert_eq!(reading(&n, p), "-", "`{p}`: nothing effectful can be released here:\n{n:#?}");
    }
}
