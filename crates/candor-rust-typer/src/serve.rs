//! `serve`: a resident typer for the agent edit loop (rust-real-typer-design §2.7).
//!
//! JSON lines on stdin, one reply line on stdout per request:
//!   {"op":"oracle","out":"<path>"}   write the oracle for the tree AS IT IS NOW ON DISK
//!   {"op":"quit"}
//!
//! Before every answer the server re-reads the tree:
//! - a PLAN file changed (any `Cargo.toml`, `Cargo.lock`, `.cargo/config(.toml)`, `rust-toolchain(.toml)` in the
//!   tree) -> it RE-PLANS and reloads every configuration (the plan-invalidation acceptance);
//! - a `.rs` file was added or deleted -> reload (ra's source-root file sets are fixed at load);
//! - a `.rs` file changed -> its new text is applied to every configuration's database in place.
//!
//! The answer's `typedBy.mode` is `serve` (draft S-A): a serve answer is never the release-bar arm and a serve
//! baseline is not a cold one. `--k` defaults to 2 (the first two configurations of the covering set); the plan
//! says `covering_complete: false` when that truncates, so a loop answer is never presented as the gate's.
//!
//! Calibration seed: CANDOR_TYPER_SEED_STALE=1 makes the server skip applying edits (a stale warm answer), so the
//! warm == cold check can be shown to FAIL before it is believed.
use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

use anyhow::Result;
use ide_db::ChangeWithProcMacros;
use serde_json::{Value, json};

use crate::oracle::{self, Loaded, Prepared};
use crate::planner;
use crate::{Opts, toolchain};

fn files(tree: &Path) -> BTreeMap<PathBuf, (bool, u64)> {
    use std::hash::{Hash, Hasher};
    let mut out = BTreeMap::new();
    let mut stack = vec![tree.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name();
            let ns = n.to_string_lossy();
            if d == tree && planner::SKIP_TOP.contains(&ns.as_ref()) {
                continue;
            }
            let p = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(p);
                continue;
            }
            let plan = matches!(ns.as_ref(), "Cargo.toml" | "Cargo.lock" | "config.toml" | "config" | "rust-toolchain" | "rust-toolchain.toml");
            if plan || ns.ends_with(".rs") {
                let mut h = std::hash::DefaultHasher::new();
                std::fs::read(&p).unwrap_or_default().hash(&mut h);
                out.insert(p, (plan, h.finish()));
            }
        }
    }
    out
}

struct State {
    p: Prepared,
    loaded: Vec<Loaded>,
    seen: BTreeMap<PathBuf, (bool, u64)>,
}

fn load_all(o: &Opts, scrubbed: &mut bool) -> Result<State> {
    let p = oracle::prepare(o)?;
    if !*scrubbed {
        toolchain::scrub_process_env(&p.tc, &p.work.ctx);
        *scrubbed = true;
    }
    let mut loaded = vec![];
    for c in &p.cfgs {
        loaded.push(oracle::load(c)?);
    }
    Ok(State { p, loaded, seen: files(&o.tree) })
}

pub fn serve(o0: &Opts) -> Result<i32> {
    let mut o = o0.clone();
    if o.k.is_none() {
        o.k = Some(2);
    }
    let stale_seed = std::env::var("CANDOR_TYPER_SEED_STALE").is_ok();
    let mut scrubbed = false;
    let mut st = load_all(&o, &mut scrubbed)?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                writeln!(stdout, "{}", json!({"ok": false, "error": e.to_string()}))?;
                continue;
            }
        };
        match req["op"].as_str() {
            Some("quit") => {
                writeln!(stdout, "{}", json!({"ok": true}))?;
                break;
            }
            Some("oracle") => {
                let now = files(&o.tree);
                let plan_changed = now.iter().filter(|(_, v)| v.0).ne(st.seen.iter().filter(|(_, v)| v.0));
                let set_changed = !now.keys().eq(st.seen.keys());
                let mut action = "warm";
                if plan_changed || set_changed {
                    st = load_all(&o, &mut scrubbed)?;
                    action = if plan_changed { "replanned" } else { "reloaded" };
                } else if !stale_seed {
                    let changed: Vec<PathBuf> = now.iter().filter(|(k, v)| st.seen.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
                    for l in st.loaded.iter_mut() {
                        let mut ch = ChangeWithProcMacros::default();
                        let mut any = false;
                        for p in &changed {
                            let bytes = std::fs::read(p)?;
                            let vp = ra_ap_vfs::VfsPath::from(ra_ap_paths::AbsPathBuf::assert_utf8(p.clone()));
                            if let Some((fid, _)) = l.vfs.file_id(&vp) {
                                l.vfs.set_file_contents(vp, Some(bytes.clone()));
                                ch.change_file(fid, Some(String::from_utf8_lossy(&bytes).to_string()));
                                any = true;
                            }
                        }
                        let _ = l.vfs.take_changes();
                        if any {
                            l.db.apply_change(ch);
                        }
                    }
                    st.seen = now;
                    if !changed.is_empty() {
                        action = "applied";
                    }
                }
                let h0 = planner::tree_hash(&o.tree);
                let mut outs = vec![];
                for (c, l) in st.p.cfgs.iter().zip(st.loaded.iter()) {
                    outs.push((c.id.clone(), oracle::walk_one(&st.p, c, l, &o.tree)));
                }
                let h = planner::tree_hash(&o.tree);
                let mut read = std::collections::BTreeSet::new();
                for l in &st.loaded {
                    read.extend(oracle::vfs_tree_files(&l.vfs, &o.tree));
                }
                let files = oracle::handoff_files(&o.tree, read);
                let v = oracle::merge(&st.p, &outs, true, &h0, &h, &files);
                let out = req["out"].as_str().map(PathBuf::from).unwrap_or_else(|| st.p.work.dir.join("serve-oracle.json"));
                oracle::write_oracle(&out, &v)?;
                writeln!(stdout, "{}", json!({"ok": true, "out": out, "action": action, "sites": v["summary"]["sites"], "configurations": st.p.cfgs.len()}))?;
            }
            _ => writeln!(stdout, "{}", json!({"ok": false, "error": "unknown op"}))?,
        }
        stdout.flush()?;
    }
    Ok(0)
}
