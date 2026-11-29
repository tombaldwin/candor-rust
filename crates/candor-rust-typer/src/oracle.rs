//! Plan -> cover -> type every configuration -> one canonical oracle file.
//!
//! The oracle (format `candor-rust-typer-oracle/1`):
//! - `typedBy`: the draft ⟨0.45⟩ S-A object (candor-spec lane/typer-t0 9aaf9ed), so T2a can copy it onto the report
//!   envelope verbatim: `typer` (`; `-joined pinned components), `target`, `configurations[]` (id + sorted
//!   conditions), `plan`, `environment` (`{}`), `dependencies[]`, and `mode: "serve"` only from a resident session.
//! - `plan`: what candor needs and the wire does not carry: deps state, lock source, the cover (arms, residue),
//!   `config_dropped` (human channel), the litter-guard hashes, the dependencies cargo was not asked about.
//! - `decls`: every fn decl of the member crates (`at` = `<file>:<start>-<end>` byte range), for the def->key map.
//! - `sites`: one per call site, keyed (`file`, `start`, `end`, `form`, `n`), with one answer per configuration:
//!   `resolved` | `compiled-no-reference` | `not-typed` (+ `why`). A site no walk of a configuration reached is
//!   `not-typed`/`InactiveCfg` there. `config_dependent` is set where any configuration answers differently or a
//!   resolved answer's callee sits under a cfg (§3.4 (a), syntactic) or shares a name with a cfg-gated fn (§3.4 (b),
//!   members only).
//!
//! Meant to be byte-identical for equal inputs (acceptance.py `determinism` and `serve` measure it): no timestamps, no host paths (files are tree-relative,
//! `sysroot:` or `dep:`), every list sorted, keys in fixed order. Timings go to stderr.
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use load_cargo::{LoadCargoConfig, ProcMacroServerChoice, load_workspace_at};
use project_model::{CargoConfig, RustLibSource};
use serde_json::{Value, json};

use crate::cover::{self, Config};
use crate::planner::{self, Graph, TreeFacts, Work};
use crate::toolchain::{self, Toolchain};
use crate::walk::{self, Paths, WalkOut};
use crate::{ORACLE_FORMAT, Opts, RA_AP, VERSION};

pub struct Cfg {
    pub id: String,
    pub config: Config,
    pub pdir: PathBuf,
    pub local: Vec<String>,
    pub conditions: Vec<String>,
    /// this configuration's own deps state (`full`, or `members-only:<cause>`)
    pub deps: String,
    /// member crate root -> its cfg list in this configuration's project file
    pub crate_cfgs: BTreeMap<String, Vec<String>>,
}

pub struct Prepared {
    pub tc: Toolchain,
    pub facts: TreeFacts,
    pub work: Work,
    pub deps_state: String,
    pub lock: String,
    pub cfgs: Vec<Cfg>,
    pub cover: Value,
    pub cfg_names: BTreeSet<String>,
    pub data_env: BTreeSet<String>,
    pub dependencies: Vec<Value>,
    pub hash_before: u64,
    pub notes: Vec<String>,
    pub truncated: bool,
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("CANDOR_CACHE_DIR")
        .map(|d| PathBuf::from(d).join("typer"))
        .unwrap_or_else(|| toolchain::home().join(".cache/candor/typer"))
}

pub fn default_work(tree: &Path) -> PathBuf {
    let h = {
        use std::hash::{Hash, Hasher};
        let mut s = std::hash::DefaultHasher::new();
        tree.hash(&mut s);
        s.finish()
    };
    std::env::temp_dir().join(format!("candor-rust-typer-{h:016x}"))
}

/// Plan the tree and choose the covering configuration set. Executes only the toolchain's cargo metadata/rustc --print.
pub fn prepare(o: &Opts) -> Result<Prepared> {
    let tree = &o.tree;
    let tc = toolchain::resolve(o.toolchain.as_deref(), Some(tree))?;
    if tc.rust_src.is_none() {
        bail!("typer-unavailable: toolchain {} has no rust-src (remedy: `rustup component add rust-src --toolchain {}`)", tc.name, tc.name);
    }
    let hash_before = planner::tree_hash(tree);
    let facts = planner::prescan(tree);
    let work = planner::prepare(tree, &o.work.clone().unwrap_or_else(|| default_work(tree)), &facts, o.online)?;
    let mut notes = vec![];
    // ---- the deps decision: lock-pinned only (draft ⟨0.45⟩ S-A), forbidden sources never reach cargo
    let host = tc.host.clone();
    let mut deps_state;
    let lock;
    let first: Graph;
    let lockarg: Vec<&str> = if facts.has_lock { vec!["--locked"] } else { vec![] };
    if !facts.missing.is_empty() {
        let why: Vec<String> = facts.missing.iter().map(|(n, w)| format!("{n}({w})")).collect();
        deps_state = format!("members-only:dependency-unfetchable:{}", why.join(","));
        lock = if facts.has_lock { "tree" } else { "none" }.to_string();
        first = Graph { md: planner::members_only(&tc, &work, tree)?, full: false };
    } else if !facts.has_lock && !o.resolve_unpinned {
        deps_state = "members-only:dependency-unpinned".into();
        lock = "none".into();
        first = Graph { md: planner::members_only(&tc, &work, tree)?, full: false };
    } else {
        let mut a = lockarg.clone();
        a.extend(["--filter-platform", host.as_str()]);
        match planner::metadata(&tc, &work, &a) {
            Ok(md) => {
                deps_state = "full".into();
                lock = if facts.has_lock { "tree" } else { "candor-resolved" }.into();
                first = Graph { md, full: true };
            }
            Err(e) => {
                notes.push(format!("cargo metadata: {e}"));
                // S-B causes: a pinned dependency absent from the operator's cache (cargo runs offline only) is
                // `dependency-unfetchable`; a lock `--locked` refuses (stale, or not matching the manifest) pins
                // nothing usable, `dependency-unpinned`
                let es = e.to_string();
                let cause = if es.contains("--offline") || es.contains("download") || es.contains("offline") {
                    "dependency-unfetchable:offline-cache-miss"
                } else if facts.has_lock {
                    "dependency-unpinned:lock-unusable"
                } else {
                    "metadata-failed"
                };
                deps_state = format!("members-only:{cause}");
                lock = if facts.has_lock { "tree" } else { "none" }.into();
                first = Graph { md: planner::members_only(&tc, &work, tree)?, full: false };
            }
        }
    }
    // ---- arms over every member package's module tree
    let md = &first.md;
    let members: BTreeSet<&str> = md["workspace_members"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let mut arms = vec![];
    let mut cfg_names = BTreeSet::new();
    let mut pk: BTreeMap<String, Value> = BTreeMap::new();
    let mut nfiles = 0;
    for p in md["packages"].as_array().unwrap() {
        if !members.contains(p["id"].as_str().unwrap()) {
            continue;
        }
        let name = p["name"].as_str().unwrap().to_string();
        let mdir = PathBuf::from(p["manifest_path"].as_str().unwrap()).parent().unwrap().to_path_buf();
        let roots: Vec<PathBuf> = p["targets"].as_array().unwrap().iter().filter_map(|t| t["src_path"].as_str().map(PathBuf::from)).filter(|r| !r.ends_with("build.rs")).collect();
        let _ = &mdir;
        let cc = cover::package_arms(&name, tree, &roots);
        nfiles += cc.files;
        arms.extend(cc.arms);
        cfg_names.extend(cc.cfg_names);
        pk.insert(name, p.clone());
    }
    let table = cover::triple_table(&tc, &cache_dir())?;
    let seeds: Vec<String> = if o.targets.is_empty() {
        let mut v = vec![host.clone()];
        for t in ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"] {
            if !v.iter().any(|x| x == t) {
                v.push(t.into());
            }
        }
        v
    } else {
        for t in &o.targets {
            if !table.iter().any(|(x, _)| x == t) {
                bail!("--target {t}: not in `rustc --print target-list` of toolchain {}", tc.name);
            }
        }
        o.targets.clone()
    };
    let tree_free: BTreeSet<cover::Atom> = facts.rustflag_cfgs.iter().map(|s| cover::parse_atom(s)).collect();
    let cv = cover::cover(&cover::CoverInput { arms: &arms, packages: &pk, table: &table, seeds: &seeds, tree_free: &tree_free });
    let k_full = cv.configs.len();
    let mut configs = cv.configs.clone();
    let truncated = o.k.is_some_and(|k| k < configs.len());
    if let Some(k) = o.k {
        configs.truncate(k.max(1));
    }
    let cover_json = json!({"arms": cv.arms_total, "arms_distinct": cv.arms_distinct, "files": nfiles, "k": k_full,
        "k_typed": configs.len(), "truncated": truncated,
        "configurations": cv.configs.iter().map(|c| json!({"triple": c.triple, "features": c.feat.as_str(), "free": c.free, "why": c.why})).collect::<Vec<_>>(),
        "residue": cover::residue_json(&cv.residue)});
    // ---- one graph + project per configuration
    let mut data_env: BTreeSet<String> = facts.env.keys().cloned().collect();
    data_env.insert("OUT_DIR_NEVER".into());
    let mut cfgs = vec![];
    let mut deps_all: BTreeSet<String> = BTreeSet::new();
    let mut dependencies: Vec<Value> = vec![];
    let mut mdcache: BTreeMap<(String, &'static str), Value> = BTreeMap::new();
    let mut members_md: Option<Value> = None;
    if !o.cover_only {
        for (i, c) in configs.iter().enumerate() {
            let id = format!("c{i:02}");
            // a configuration whose own graph cannot be read (a dependency only that configuration needs is not in
            // the cache) degrades ALONE to members-only, with the cause on that configuration: the failure's own
            // granularity, never the run's
            let mut cdeps = deps_state.clone();
            let g = if first.full {
                let key = (c.triple.clone(), c.feat.as_str());
                let md = match mdcache.get(&key) {
                    Some(m) => Ok(m.clone()),
                    None => {
                        let mut a = lockarg.clone();
                        a.extend(["--filter-platform", c.triple.as_str()]);
                        if let Some(f) = c.feat.cargo_flag() {
                            a.push(f);
                        }
                        let m = planner::metadata(&tc, &work, &a);
                        if let Ok(m) = &m {
                            mdcache.insert(key, m.clone());
                        }
                        m
                    }
                };
                match md {
                    Ok(md) => Graph { md, full: true },
                    Err(e) => {
                        let es = e.to_string();
                        cdeps = format!("members-only:{}", if es.contains("offline") { "dependency-unfetchable:offline-cache-miss" } else { "metadata-failed" });
                        notes.push(format!("configuration {}: cargo metadata: {es}", c.render()));
                        if members_md.is_none() {
                            members_md = Some(planner::members_only(&tc, &work, tree)?);
                        }
                        Graph { md: members_md.clone().unwrap(), full: false }
                    }
                }
            } else {
                Graph { md: first.md.clone(), full: false }
            };
            if g.full {
                for d in planner::dependencies(&g.md, &tree.join("Cargo.lock")) {
                    if deps_all.insert(d.to_string()) {
                        dependencies.push(d);
                    }
                }
            }
            let tcfg: Vec<String> = table.iter().find(|(t, _)| *t == c.triple).map(|(_, a)| a.iter().map(cover::render_atom).collect()).unwrap_or_default();
            let (pj, local) = planner::project_json(&g, c, &tc, &tcfg, &facts);
            let pdir = work.dir.join(format!("cfg-{id}"));
            std::fs::create_dir_all(&pdir)?;
            std::fs::write(pdir.join("rust-project.json"), serde_json::to_vec(&pj)?)?;
            // the configuration's conditions: platform + free atoms, and every member's resolved features
            let mut crate_cfgs: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for cr in pj["crates"].as_array().unwrap() {
                if cr["is_workspace_member"] == true {
                    crate_cfgs.insert(cr["root_module"].as_str().unwrap().to_string(), cr["cfg"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect());
                }
            }
            let mut cond: BTreeSet<String> = BTreeSet::new();
            for cr in pj["crates"].as_array().unwrap() {
                if cr["is_workspace_member"] == true {
                    for a in cr["cfg"].as_array().unwrap() {
                        cond.insert(a.as_str().unwrap().to_string());
                    }
                }
            }
            cfgs.push(Cfg { id, config: c.clone(), pdir, local, conditions: cond.into_iter().collect(), deps: cdeps, crate_cfgs });
        }
    }
    dependencies.sort_by_key(|a| a.to_string());
    if deps_state != "full" {
        deps_state = deps_state.to_string();
    }
    Ok(Prepared { tc, facts, work, deps_state, lock, cfgs, cover: cover_json, cfg_names, data_env, dependencies, hash_before, notes, truncated })
}

pub struct Loaded {
    pub db: ide_db::RootDatabase,
    pub vfs: ra_ap_vfs::Vfs,
    pub dep_roots: HashSet<ra_ap_vfs::FileId>,
}

/// Load one configuration's rust-project.json. ra's only child processes are the sysroot rustc's `--print`/`-vV`
/// queries; the exec audit measures that.
pub fn load(c: &Cfg) -> Result<Loaded> {
    let pj = c.pdir.join("rust-project.json");
    if !pj.is_file() || c.pdir.join("Cargo.toml").exists() {
        bail!("refusing to load {}: a project directory holds candor's rust-project.json and no Cargo.toml", c.pdir.display());
    }
    let mut cc = CargoConfig { sysroot: Some(RustLibSource::Discover), all_targets: true, target: Some(c.config.triple.clone()), ..Default::default() };
    // ra adds a `rust_analyzer` cfg atom to every workspace member; no real build sets it, so it is switched off:
    // `#[cfg(not(rust_analyzer))]` code is typed as a build compiles it
    cc.cfg_overrides = project_model::CfgOverrides {
        global: ra_ap_cfg::CfgDiff::new(vec![], vec![ra_ap_cfg::CfgAtom::Flag(ra_ap_intern::Symbol::intern("rust_analyzer"))]),
        selective: Default::default(),
    };
    cc.extra_env.insert("RUSTC_WRAPPER".into(), Some(String::new()));
    cc.extra_env.insert("RUSTC_WORKSPACE_WRAPPER".into(), Some(String::new()));
    let lc = LoadCargoConfig { load_out_dirs_from_check: false, with_proc_macro_server: ProcMacroServerChoice::None, prefill_caches: false, num_worker_threads: 1, proc_macro_processes: 0 };
    let (db, vfs, _pm) = load_workspace_at(&c.pdir, &cc, &lc, &|_| {})?;
    let lr: HashSet<&str> = c.local.iter().map(|s| s.as_str()).collect();
    let mut dep_roots = HashSet::new();
    for k in hir::Crate::all(&db) {
        if k.origin(&db).is_lang() {
            continue;
        }
        let rf = k.root_file(&db);
        if !lr.contains(vfs.file_path(rf).to_string().as_str()) {
            dep_roots.insert(rf);
        }
    }
    Ok(Loaded { db, vfs, dep_roots })
}

pub fn walk_one(p: &Prepared, c: &Cfg, l: &Loaded, tree: &Path) -> WalkOut {
    let paths = Paths { tree: tree.display().to_string(), sysroot_src: p.tc.rust_src.as_ref().unwrap().display().to_string() };
    walk::walk_members(&l.db, &l.vfs, &paths, &l.dep_roots, &p.data_env, &p.cfg_names, c.deps == "full", &c.crate_cfgs)
}

fn site_key(s: &Value) -> (String, u64, u64, String, u64) {
    (s["file"].as_str().unwrap_or("").into(), s["start"].as_u64().unwrap_or(0), s["end"].as_u64().unwrap_or(0), s["form"].as_str().unwrap_or("").into(), s["n"].as_u64().unwrap_or(0))
}

/// The answer with the configuration-independent parts only, for "do the configurations agree".
fn answer_core(b: &Value) -> String {
    match b["r"].as_str() {
        Some("resolved") => format!("R|{}|{}", b["callee"].as_str().unwrap_or(""), b["callee_at"].as_str().unwrap_or("")),
        Some("not-typed") => format!("N|{}", b["why"].as_str().unwrap_or("")),
        Some(x) => x.to_string(),
        None => String::new(),
    }
}

pub fn typed_by(p: &Prepared, mode_serve: bool) -> Value {
    let mut typer = format!("candor-rust-typer {VERSION}; rust-analyzer ra_ap {RA_AP}");
    if let Some(s) = p.tc.rust_src_id() {
        typer.push_str(&format!("; {s}"));
    }
    typer.push_str(&format!("; {}", p.tc.rustc_id()));
    let triples: BTreeSet<&str> = p.cfgs.iter().map(|c| c.config.triple.as_str()).collect();
    let mut cfgs: Vec<Value> = p.cfgs.iter().map(|c| json!({"id": c.id, "conditions": c.conditions})).collect();
    cfgs.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut t = json!({
        "typer": typer,
        // draft S-A has ONE `target`; a covering set types several. Named here, sorted, space-joined (reported).
        "target": triples.into_iter().collect::<Vec<_>>().join(" "),
        "configurations": cfgs,
        "plan": ["declared"],
        "environment": {},
        "dependencies": p.dependencies,
    });
    if mode_serve {
        t["mode"] = json!("serve");
    }
    t
}

/// `hash_before` is the tree's content hash when this answer's inputs were read: the plan's for a cold run, the
/// answer's own for a serve answer (the operator edits the tree between answers; the typer never writes it, which
/// a re-plan re-checks).
pub fn merge(p: &Prepared, outs: &[(String, WalkOut)], mode_serve: bool, hash_before: u64, hash_after: u64) -> Value {
    let ids: Vec<&str> = p.cfgs.iter().map(|c| c.id.as_str()).collect();
    let mut sites: BTreeMap<(String, u64, u64, String, u64), (Value, BTreeMap<String, Value>)> = BTreeMap::new();
    let mut decls: BTreeMap<String, Value> = BTreeMap::new();
    let mut open: BTreeSet<String> = BTreeSet::new();
    let mut tally: BTreeMap<String, BTreeMap<&'static str, u64>> = BTreeMap::new();
    for (id, w) in outs {
        for s in &w.sites {
            let k = site_key(s);
            let e = sites.entry(k).or_insert_with(|| (json!({"file": s["file"], "start": s["start"], "end": s["end"], "form": s["form"], "n": s["n"], "macro": s["macro"], "caller": s["caller"]}), BTreeMap::new()));
            e.1.insert(id.clone(), s["b"].clone());
        }
        for d in &w.decls {
            decls.entry(d["at"].as_str().unwrap().to_string()).or_insert_with(|| d.clone());
        }
        open.extend(w.open_types.iter().cloned());
        tally.insert(id.clone(), w.tally.clone());
    }
    let mut out_sites = vec![];
    let mut n_dep = 0u64;
    for (_, (mut head, ans)) in sites {
        let mut answers = serde_json::Map::new();
        let mut cores = BTreeSet::new();
        let mut dep = false;
        for id in &ids {
            let b = ans.get(*id).cloned().unwrap_or_else(|| json!({"r": "not-typed", "why": "InactiveCfg", "detail": "not walked in this configuration"}));
            // configurations where the site is compiled and answer differently (an arm inactive in one
            // configuration is that configuration's own answer, kept per configuration, not a disagreement)
            if b["why"] != "InactiveCfg" {
                cores.insert(answer_core(&b));
            }
            dep |= b["config_dependent"] == true;
            answers.insert(id.to_string(), b);
        }
        dep |= cores.len() > 1;
        if dep {
            n_dep += 1;
        }
        head["config_dependent"] = json!(dep);
        head["answers"] = Value::Object(answers);
        out_sites.push(head);
    }
    let mut plan = json!({
        "producer": "candor-rust-typer plan",
        "deps": p.deps_state, "lock": p.lock,
        "config_dropped": p.facts.config_dropped,
        "dependencies_not_asked": p.facts.missing.iter().map(|(n, w)| json!([n, w])).collect::<Vec<_>>(),
        "tree_free_atoms": p.facts.rustflag_cfgs,
        "cover": p.cover,
        "litter": {"before": format!("{hash_before:016x}"), "after": format!("{hash_after:016x}"), "equal": hash_before == hash_after},
        "configurations": p.cfgs.iter().map(|c| json!({"id": c.id, "triple": c.config.triple, "features": c.config.feat.as_str(), "free": c.config.free, "why": c.config.why, "deps": c.deps})).collect::<Vec<_>>(),
        "covering_complete": !p.truncated,
    });
    if !p.notes.is_empty() {
        plan["notes"] = json!(p.notes);
    }
    json!({
        "oracle": ORACLE_FORMAT,
        "typedBy": typed_by(p, mode_serve),
        "plan": plan,
        "summary": {"sites": out_sites.len(), "config_dependent": n_dep, "decls": decls.len(), "per_config": tally},
        "open_types": open,
        "decls": decls.into_values().collect::<Vec<_>>(),
        "sites": out_sites,
    })
}

pub fn write_oracle(path: &Path, v: &Value) -> Result<()> {
    // compact header, one site per line: diffable and byte-stable
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut head = v.clone();
    let sites = head.as_object_mut().unwrap().remove("sites").unwrap_or(json!([]));
    let decls = head.as_object_mut().unwrap().remove("decls").unwrap_or(json!([]));
    let hs = serde_json::to_string(&head)?;
    write!(f, "{},\n\"decls\": [\n", &hs[..hs.len() - 1])?;
    let d = decls.as_array().unwrap();
    for (i, x) in d.iter().enumerate() {
        writeln!(f, "{}{}", serde_json::to_string(x)?, if i + 1 < d.len() { "," } else { "" })?;
    }
    write!(f, "],\n\"sites\": [\n")?;
    let s = sites.as_array().unwrap();
    for (i, x) in s.iter().enumerate() {
        writeln!(f, "{}{}", serde_json::to_string(x)?, if i + 1 < s.len() { "," } else { "" })?;
    }
    writeln!(f, "]}}")?;
    Ok(())
}

pub fn run(o: &Opts) -> Result<i32> {
    let t0 = Instant::now();
    let p = prepare(o)?;
    let t_plan = t0.elapsed().as_secs_f64();
    if o.cover_only {
        let v = json!({"oracle": ORACLE_FORMAT, "plan": {"deps": p.deps_state, "lock": p.lock, "cover": p.cover, "config_dropped": p.facts.config_dropped}});
        let h = planner::tree_hash(&o.tree);
        let s = serde_json::to_string(&json!({"cover_only": v, "litter_equal": h == p.hash_before}))?;
        match &o.out {
            Some(out) => std::fs::write(out, s)?,
            None => println!("{s}"),
        }
        return Ok(if h == p.hash_before { 0 } else { 3 });
    }
    toolchain::scrub_process_env(&p.tc, &p.work.ctx);
    let mut outs = vec![];
    let mut times = vec![];
    for c in &p.cfgs {
        let t1 = Instant::now();
        let l = load(c).with_context(|| format!("loading configuration {}", c.id))?;
        let t_load = t1.elapsed().as_secs_f64();
        let w = walk_one(&p, c, &l, &o.tree);
        times.push(json!({"id": c.id, "load_s": t_load, "walk_s": t1.elapsed().as_secs_f64() - t_load}));
        drop(l);
        outs.push((c.id.clone(), w));
    }
    let hash_after = planner::tree_hash(&o.tree);
    let v = merge(&p, &outs, false, p.hash_before, hash_after);
    let out = o.out.clone().context("--out is required")?;
    write_oracle(&out, &v)?;
    eprintln!("{}", json!({"plan_s": t_plan, "total_s": t0.elapsed().as_secs_f64(), "configs": times, "sites": v["summary"]["sites"]}));
    if hash_after != p.hash_before {
        eprintln!("candor-rust-typer: LITTER: the scanned tree changed during the run (content hash {:016x} -> {hash_after:016x})", p.hash_before);
        return Ok(3);
    }
    Ok(0)
}
