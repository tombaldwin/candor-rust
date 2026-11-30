//! The §2.2 planner: cargo as a DATA READER, never a builder, and nothing the tree names is executed.
//!
//! 1. The toolchain is the operator's (toolchain.rs), invoked by absolute path, under a cleared environment.
//! 2. `CARGO_HOME` is candor's: its `config.toml` is WRITTEN here (allowlisted tree keys only); the download cache
//!    (`registry/`, `git/`) is the operator's, linked in. The operator's own `config.toml` and `credentials*` are
//!    never visible to cargo; their keys are listed as `config_dropped: user:<key>` (human channel).
//! 3. The tree's `.cargo/config(.toml)` is read as TOML DATA: `[source.*]` directory/local-registry replacement
//!    inside the tree, `[patch.*]` paths inside the tree, `[env]` values, and the `--cfg` atoms of
//!    `build.rustflags` (folded into the cfg list as BOUND atoms; no rustflag reaches rustc). Everything else is
//!    dropped and disclosed.
//! 4. Manifest-level reach is pre-scanned BEFORE cargo runs: a `path` outside the tree, a `registry =` dependency,
//!    a non-https git source -> the dependency is `DepMissing` and the plan is MEMBERS-ONLY (cargo cannot even parse
//!    a `registry =` manifest under candor's CARGO_HOME, measured).
//! 5. Lock-pinned only (draft ⟨0.45⟩ S-A, the ⟨0.42⟩ owner ruling): with a tree Cargo.lock, `cargo metadata
//!    --locked` (it refuses rather than writes); with none, or a stale one, the plan is members-only and every
//!    dependency is `dependency-unpinned`. `--resolve-unpinned` exists only as an INSTRUMENT (the cost measurement);
//!    its header says `lock: candor-resolved` and nothing may be removed on it.
//! 6. cargo runs from a neutral cwd over a symlink FARM in candor's scratch (the tree's `.cargo`, `rust-toolchain*`,
//!    `target`, `.git` left out; Cargo.lock COPIED). The tree's content hash is taken before and after: equal or
//!    the plan fails (litter guard).
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::cover::{self, Config};
use crate::toolchain::{self, Bin, Ctx, Toolchain};

pub const SKIP_TOP: &[&str] = &["target", ".git"];

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

// ------------------------------------------------------------------------------------------------ litter guard
/// A content hash of the tree: every path (relative), its kind, its symlink target and its bytes, as sha256 hex. The
/// top-level `.git/` is skipped (git's, never candor's or cargo's); everything else counts, the top-level `target/`
/// included: it is the one directory cargo writes to when it writes (`.rustc_info.json`), so an instrument that skips
/// it is blind to the likeliest litter (Fable T1 merge review §A.7).
///
/// sha256, never `std::hash::DefaultHasher`: the latter's output may change between Rust releases, so it is no
/// identity for a file that two binaries built by different compilers must agree on (Fable T1 merge review §B).
pub fn tree_hash(tree: &Path) -> String {
    let mut acc: Vec<u8> = Vec::new();
    for (rel, kind, body) in tree_entries(tree, LITTER_SKIP, Some("target")) {
        acc.extend_from_slice(rel.as_bytes());
        acc.push(0);
        acc.push(kind);
        acc.extend_from_slice(crate::sha256::sha256_hex(&body).as_bytes());
        acc.push(b'\n');
    }
    crate::sha256::sha256_hex(&acc)
}

/// The litter guard skips only `.git/` at the top level.
pub const LITTER_SKIP: &[&str] = &[".git"];

/// Every entry under `tree` (top-level names in `skip` left out), sorted by relative path: (rel, kind, bytes) where kind
/// is `l` (symlink, bytes = its target), `f` (file, bytes = content), `d` (directory) or `?`. Under the top-level
/// directory `meta_only` a file's bytes are its size and modification time instead of its content: a build directory
/// can hold gigabytes, and a write there still changes one or the other, or adds an entry.
pub fn tree_entries(tree: &Path, skip: &[&str], meta_only: Option<&str>) -> Vec<(String, u8, Vec<u8>)> {
    let mut stack = vec![tree.to_path_buf()];
    let mut entries: Vec<PathBuf> = Vec::new();
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if d == tree && skip.iter().any(|s| e.file_name() == *s) {
                continue;
            }
            entries.push(p.clone());
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(p);
            }
        }
    }
    entries.sort();
    entries
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(tree).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.file_type().is_symlink() => (rel, b'l', std::fs::read_link(&p).map(|t| t.to_string_lossy().as_bytes().to_vec()).unwrap_or_default()),
                Ok(m) if m.is_file() && meta_only.is_some_and(|t| rel.starts_with(&format!("{t}/"))) => {
                    let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
                    (rel, b'm', format!("{}:{mt}", m.len()).into_bytes())
                }
                Ok(m) if m.is_file() => (rel, b'f', std::fs::read(&p).unwrap_or_default()),
                Ok(_) => (rel, b'd', vec![]),
                Err(_) => (rel, b'?', vec![]),
            }
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ pre-scan
#[derive(Default, Debug, Clone)]
pub struct TreeFacts {
    /// tree config / user config keys not honoured (human channel only, per draft S-A).
    pub config_dropped: BTreeSet<String>,
    /// `[env]` values from the tree's cargo config (data for `env!`).
    pub env: BTreeMap<String, String>,
    /// `--cfg` atoms from the tree's `build.rustflags` (BOUND: both arms covered).
    pub rustflag_cfgs: BTreeSet<String>,
    /// dependencies cargo must not be asked to resolve: (name, why)
    pub missing: BTreeSet<(String, String)>,
    /// `[source.*]` / `[patch.*]` TOML candor writes into its own CARGO_HOME config (paths made absolute, inside tree)
    pub candor_config: toml::Table,
    pub has_lock: bool,
}

fn inside(tree: &Path, base: &Path, rel: &str) -> bool {
    let p = if Path::new(rel).is_absolute() { PathBuf::from(rel) } else { base.join(rel) };
    // a path that does not exist cannot be canonicalised; normalise lexically, then compare
    let p = real(&p);
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out.starts_with(real(tree))
}

fn scan_dep_table(tree: &Path, mdir: &Path, t: &toml::Table, facts: &mut TreeFacts, ctx: &str) {
    for (name, spec) in t {
        let Some(s) = spec.as_table() else { continue };
        let dname = s.get("package").and_then(|v| v.as_str()).unwrap_or(name).to_string();
        if let Some(p) = s.get("path").and_then(|v| v.as_str())
            && !inside(tree, mdir, p) {
                facts.missing.insert((dname.clone(), format!("path-outside-tree:{ctx}")));
            }
        if s.contains_key("registry") || s.contains_key("registry-index") {
            let r = s.get("registry").or(s.get("registry-index")).and_then(|v| v.as_str()).unwrap_or("?");
            facts.missing.insert((dname.clone(), format!("registry:{r}")));
        }
        if let Some(g) = s.get("git").and_then(|v| v.as_str())
            && !g.starts_with("https://") {
                facts.missing.insert((dname.clone(), format!("git-url:{g}")));
            }
    }
}

fn scan_manifest(tree: &Path, path: &Path, facts: &mut TreeFacts) {
    let Ok(s) = std::fs::read_to_string(path) else { return };
    let Ok(m) = toml::from_str::<toml::Table>(&s) else {
        facts.missing.insert(("<manifest>".into(), format!("unparsable:{}", rel(tree, path))));
        return;
    };
    let mdir = path.parent().unwrap();
    let tables = ["dependencies", "dev-dependencies", "build-dependencies"];
    for k in tables {
        if let Some(t) = m.get(k).and_then(|v| v.as_table()) {
            scan_dep_table(tree, mdir, t, facts, k);
        }
    }
    if let Some(ws) = m.get("workspace").and_then(|v| v.as_table())
        && let Some(t) = ws.get("dependencies").and_then(|v| v.as_table()) {
            scan_dep_table(tree, mdir, t, facts, "workspace.dependencies");
        }
    if let Some(tg) = m.get("target").and_then(|v| v.as_table()) {
        for (_, v) in tg {
            if let Some(v) = v.as_table() {
                for k in tables {
                    if let Some(t) = v.get(k).and_then(|v| v.as_table()) {
                        scan_dep_table(tree, mdir, t, facts, k);
                    }
                }
            }
        }
    }
    for k in ["patch", "replace"] {
        if let Some(p) = m.get(k).and_then(|v| v.as_table()) {
            for (_, v) in p {
                if let Some(t) = v.as_table() {
                    scan_dep_table(tree, mdir, t, facts, k);
                }
            }
        }
    }
}

pub fn rel(tree: &Path, p: &Path) -> String {
    p.strip_prefix(tree).unwrap_or(p).to_string_lossy().to_string()
}

/// Every Cargo.toml in the tree (nested packages included), skipping the top-level target/ and .git/.
pub fn manifests(tree: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![tree.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name();
            if d == tree && SKIP_TOP.iter().any(|s| n == *s) {
                continue;
            }
            let ft = e.file_type().ok();
            if ft.map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(e.path());
            } else if n == "Cargo.toml" {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

fn tree_config(tree: &Path, facts: &mut TreeFacts) {
    for name in ["config.toml", "config"] {
        let p = tree.join(".cargo").join(name);
        let Ok(s) = std::fs::read_to_string(&p) else { continue };
        let Ok(t) = toml::from_str::<toml::Table>(&s) else {
            facts.config_dropped.insert(format!("tree:.cargo/{name}:unparsable"));
            continue;
        };
        for (k, v) in &t {
            match (k.as_str(), v) {
                ("env", toml::Value::Table(e)) => {
                    for (ek, ev) in e {
                        let val = match ev {
                            toml::Value::String(s) => Some(s.clone()),
                            toml::Value::Table(tt) => {
                                if tt.get("relative").is_some() || tt.get("force").is_some() {
                                    facts.config_dropped.insert(format!("tree:env.{ek}.relative/force"));
                                }
                                tt.get("value").and_then(|v| v.as_str()).map(String::from)
                            }
                            _ => None,
                        };
                        match val {
                            Some(v) => {
                                facts.env.insert(ek.clone(), v);
                            }
                            None => {
                                facts.config_dropped.insert(format!("tree:env.{ek}"));
                            }
                        }
                    }
                }
                ("build", toml::Value::Table(b)) => {
                    for (bk, bv) in b {
                        if bk == "rustflags" {
                            let flags: Vec<String> = match bv {
                                toml::Value::String(s) => s.split_whitespace().map(String::from).collect(),
                                toml::Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                                _ => vec![],
                            };
                            let mut i = 0;
                            let mut other = false;
                            while i < flags.len() {
                                if flags[i] == "--cfg" && i + 1 < flags.len() {
                                    facts.rustflag_cfgs.insert(flags[i + 1].clone());
                                    i += 2;
                                } else if let Some(c) = flags[i].strip_prefix("--cfg=") {
                                    facts.rustflag_cfgs.insert(c.to_string());
                                    i += 1;
                                } else {
                                    other = true;
                                    i += 1;
                                }
                            }
                            if other {
                                facts.config_dropped.insert("tree:build.rustflags(non-cfg)".into());
                            }
                        } else {
                            facts.config_dropped.insert(format!("tree:build.{bk}"));
                        }
                    }
                }
                ("source", toml::Value::Table(src)) => {
                    let mut kept = toml::Table::new();
                    for (sn, sv) in src {
                        let Some(st) = sv.as_table() else { continue };
                        let mut ok = toml::Table::new();
                        for (sk, svv) in st {
                            match (sk.as_str(), svv.as_str()) {
                                ("replace-with", Some(r)) => {
                                    ok.insert(sk.clone(), toml::Value::String(r.into()));
                                }
                                ("directory" | "local-registry", Some(d)) if inside(tree, tree, d) => {
                                    ok.insert(sk.clone(), toml::Value::String(real(&tree.join(d)).display().to_string()));
                                }
                                ("registry", Some(u)) if sn == "crates-io" && u.contains("crates.io") => {
                                    ok.insert(sk.clone(), toml::Value::String(u.into()));
                                }
                                _ => {
                                    facts.config_dropped.insert(format!("tree:source.{sn}.{sk}"));
                                }
                            }
                        }
                        if !ok.is_empty() {
                            kept.insert(sn.clone(), toml::Value::Table(ok));
                        }
                    }
                    if !kept.is_empty() {
                        facts.candor_config.insert("source".into(), toml::Value::Table(kept));
                    }
                }
                ("patch", toml::Value::Table(pt)) => {
                    let mut kept = toml::Table::new();
                    for (reg, deps) in pt {
                        let Some(deps) = deps.as_table() else { continue };
                        let mut kd = toml::Table::new();
                        for (dn, ds) in deps {
                            match ds.as_table().and_then(|d| d.get("path")).and_then(|p| p.as_str()) {
                                Some(p) if inside(tree, tree, p) && ds.as_table().unwrap().len() <= 2 => {
                                    let mut d = toml::Table::new();
                                    d.insert("path".into(), toml::Value::String(real(&tree.join(p)).display().to_string()));
                                    if let Some(pk) = ds.as_table().unwrap().get("package") {
                                        d.insert("package".into(), pk.clone());
                                    }
                                    kd.insert(dn.clone(), toml::Value::Table(d));
                                }
                                _ => {
                                    facts.config_dropped.insert(format!("tree:patch.{reg}.{dn}"));
                                }
                            }
                        }
                        if !kd.is_empty() {
                            kept.insert(reg.clone(), toml::Value::Table(kd));
                        }
                    }
                    if !kept.is_empty() {
                        facts.candor_config.insert("patch".into(), toml::Value::Table(kept));
                    }
                }
                (k, _) => {
                    facts.config_dropped.insert(format!("tree:{k}"));
                }
            }
        }
    }
    for n in ["rust-toolchain", "rust-toolchain.toml"] {
        if tree.join(n).exists() {
            facts.config_dropped.insert(format!("tree:{n}"));
        }
    }
}

fn user_config_keys(facts: &mut TreeFacts) {
    let ch = toolchain::user_cargo_home();
    for n in ["config.toml", "config"] {
        if let Ok(s) = std::fs::read_to_string(ch.join(n))
            && let Ok(t) = toml::from_str::<toml::Table>(&s) {
                for k in t.keys() {
                    facts.config_dropped.insert(format!("user:{k}"));
                }
            }
    }
}

/// The lock's packages: name -> [(version, source, checksum)]
pub fn lock_packages(lock: &Path) -> Vec<(String, String, String, String)> {
    let Ok(s) = std::fs::read_to_string(lock) else { return vec![] };
    let Ok(t) = toml::from_str::<toml::Table>(&s) else { return vec![] };
    let mut out = vec![];
    for p in t.get("package").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let g = |k: &str| p.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        out.push((g("name"), g("version"), g("source"), g("checksum")));
    }
    out
}

pub fn prescan(tree: &Path) -> TreeFacts {
    let mut f = TreeFacts::default();
    for m in manifests(tree) {
        scan_manifest(tree, &m, &mut f);
    }
    tree_config(tree, &mut f);
    user_config_keys(&mut f);
    let lock = tree.join("Cargo.lock");
    f.has_lock = lock.is_file();
    for (name, _v, src, _c) in lock_packages(&lock) {
        if src.is_empty() {
            continue;
        }
        let ok = src.starts_with("registry+https://github.com/rust-lang/crates.io-index")
            || src.starts_with("sparse+https://index.crates.io/")
            || src.starts_with("git+https://");
        if !ok {
            f.missing.insert((name, format!("lock-source:{}", src.split('#').next().unwrap_or(""))));
        }
    }
    f
}

// ------------------------------------------------------------------------------------------------ the plan
pub struct Work {
    pub dir: PathBuf,
    pub farm: PathBuf,
    pub neutral: PathBuf,
    pub ctx: Ctx,
}

/// The working directory of EVERY cargo the typer runs: `/`.
///
/// Draft ⟨0.45⟩ S-G, third rule: a configuration file a tool finds for itself MUST change nothing the producer reports,
/// and cargo discovers `.cargo/config.toml` by walking up from its working directory, with no switch to turn the walk
/// off. A cwd inside candor's scratch (T1's `work/cwd`) still has the operator's ancestors above it, so a `--work` under
/// `$HOME` put `~/.cargo/config.toml` on the walk. From `/` the walk has one stop, `/.cargo/`, which only the machine's
/// administrator can write. rust-analyzer's own sysroot `cargo metadata` (cwd = the toolchain's `library/`, under the
/// operator's home on a default install) is not run at all: the plan hands ra a `sysroot_project` (`sysroot_project`
/// below) built from candor's own library metadata, run from here.
pub const CARGO_CWD: &str = "/";

/// candor's CARGO_HOME (written config + the operator's download cache linked in), a candor HOME (empty), and the
/// farm. Every cargo runs from `CARGO_CWD`.
pub fn prepare(tree: &Path, work: &Path, facts: &TreeFacts, online: bool) -> Result<Work> {
    if work.exists() {
        std::fs::remove_dir_all(work)?;
    }
    let ch = work.join("cargo-home");
    let home = work.join("home");
    let neutral = PathBuf::from(CARGO_CWD);
    for d in [&ch, &home] {
        std::fs::create_dir_all(d)?;
    }
    let user_ch = toolchain::user_cargo_home();
    for d in ["registry", "git"] {
        let src = user_ch.join(d);
        if src.is_dir() {
            std::os::unix::fs::symlink(&src, ch.join(d))?;
        }
    }
    let mut cfg = facts.candor_config.clone();
    let mut net = toml::Table::new();
    net.insert("git-fetch-with-cli".into(), toml::Value::Boolean(false));
    cfg.insert("net".into(), toml::Value::Table(net));
    std::fs::write(ch.join("config.toml"), toml::to_string(&cfg)?)?;
    let name = tree.file_name().map(|n| n.to_owned()).unwrap_or_else(|| "tree".into());
    let farm = work.join("farm").join(name);
    std::fs::create_dir_all(&farm)?;
    for e in std::fs::read_dir(tree)?.flatten() {
        let n = e.file_name();
        let ns = n.to_string_lossy();
        if SKIP_TOP.contains(&ns.as_ref()) || ns == "Cargo.lock" || ns == ".cargo" || ns.starts_with("rust-toolchain") {
            continue;
        }
        std::os::unix::fs::symlink(e.path(), farm.join(&n))?;
    }
    if facts.has_lock {
        std::fs::copy(tree.join("Cargo.lock"), farm.join("Cargo.lock"))?;
    }
    Ok(Work { dir: work.to_path_buf(), farm, neutral, ctx: Ctx { cargo_home: Some(ch), child_home: Some(home), online } })
}

pub fn metadata(tc: &Toolchain, w: &Work, extra: &[&str]) -> Result<Value> {
    let mf = w.farm.join("Cargo.toml");
    let mfs = mf.display().to_string();
    // `--locked` whenever the tree has a lock (the callers pass it), so cargo neither resolves nor writes one (draft
    // ⟨0.45⟩ S-G: that is the property, and `--locked` is sufficient). ONLINE by default: cargo fetches exactly the
    // pinned revisions, anonymously over https, under candor's CARGO_HOME (no credential, no CLI git, no helper on
    // PATH). `--offline` adds `--offline`: a dependency not in the operator's download cache then fails the plan, which
    // degrades to members-only with the cause named.
    let mut args = vec!["metadata", "--format-version", "1", "--manifest-path", &mfs];
    if !w.ctx.online {
        args.push("--offline");
    }
    args.extend_from_slice(extra);
    let o = toolchain::run(tc, Bin::Cargo, &args, &w.neutral, &toolchain::child_env(tc, &w.ctx))?;
    if !o.status.success() {
        bail!("{}", String::from_utf8_lossy(&o.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("cargo metadata failed"));
    }
    Ok(serde_json::from_slice(&o.stdout)?)
}

fn lib_target(p: &Value) -> Option<&Value> {
    p["targets"].as_array()?.iter().find(|t| {
        t["kind"].as_array().is_some_and(|k| k.iter().any(|x| matches!(x.as_str(), Some("lib" | "rlib" | "proc-macro" | "dylib" | "cdylib" | "staticlib"))))
    })
}

fn kinds(t: &Value) -> Vec<String> {
    t["kind"].as_array().map(|k| k.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn pkg_env(p: &Value, t: &Value, extra: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let ver = p["version"].as_str().unwrap_or("0.0.0");
    let core = ver.split(['-', '+']).next().unwrap_or("0.0.0");
    let mut v: Vec<&str> = core.split('.').collect();
    v.resize(3, "0");
    let pre = ver.split_once('-').map(|x| x.1.split('+').next().unwrap_or("")).unwrap_or("");
    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
    let mut e: BTreeMap<String, String> = extra.clone();
    for (k, val) in [
        ("CARGO_PKG_NAME", s("name")),
        ("CARGO_PKG_VERSION", ver.to_string()),
        ("CARGO_PKG_VERSION_MAJOR", v[0].into()),
        ("CARGO_PKG_VERSION_MINOR", v[1].into()),
        ("CARGO_PKG_VERSION_PATCH", v[2].into()),
        ("CARGO_PKG_VERSION_PRE", pre.into()),
        ("CARGO_PKG_AUTHORS", p["authors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(":")).unwrap_or_default()),
        ("CARGO_PKG_DESCRIPTION", s("description")),
        ("CARGO_PKG_HOMEPAGE", s("homepage")),
        ("CARGO_PKG_REPOSITORY", s("repository")),
        ("CARGO_PKG_LICENSE", s("license")),
        ("CARGO_PKG_LICENSE_FILE", s("license_file")),
        ("CARGO_PKG_RUST_VERSION", s("rust_version")),
        ("CARGO_PKG_README", s("readme")),
        ("CARGO_CRATE_NAME", t["name"].as_str().unwrap_or("").replace('-', "_")),
        ("CARGO_MANIFEST_DIR", real(Path::new(p["manifest_path"].as_str().unwrap_or("/"))).parent().unwrap().display().to_string()),
    ] {
        e.insert(k.into(), val);
    }
    if kinds(t).iter().any(|k| k == "bin") {
        e.insert("CARGO_BIN_NAME".into(), t["name"].as_str().unwrap_or("").into());
    }
    e
}

/// One configuration's crate-graph inputs, from a full metadata (resolve present) or members-only.
pub struct Graph {
    pub md: Value,
    pub full: bool,
}

/// rust-project.json for one configuration, plus the members' root modules (the `--local-roots` list).
pub fn project_json(g: &Graph, c: &Config, tc: &Toolchain, triple_cfgs: &[String], facts: &TreeFacts, sysroot_proj: Option<&Value>) -> (Value, Vec<String>) {
    let md = &g.md;
    let pk: BTreeMap<&str, &Value> = md["packages"].as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p)).collect();
    let members: BTreeSet<&str> = md["workspace_members"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    // the base cfg: the triple's own atoms minus the free (bound) atoms the configuration decides, plus those it sets
    let mut base: Vec<String> = triple_cfgs.iter().filter(|a| !cover::is_debug_key(cover::atom_key(a))).cloned().collect();
    base.extend(c.free.iter().cloned());
    if c.free.iter().any(|a| a == "debug_assertions") {
        base.extend(["overflow_checks".to_string(), "ub_checks".to_string()]);
    }
    base.sort();
    base.dedup();
    let nodes: BTreeMap<&str, &Value> = if g.full {
        md["resolve"]["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n)).collect()
    } else {
        BTreeMap::new()
    };
    let ids: Vec<&str> = if g.full { nodes.keys().copied().collect() } else { members.iter().copied().collect() };
    let mut order: Vec<(&str, &Value, bool)> = vec![];
    for id in &ids {
        let p = pk[id];
        let lt = lib_target(p);
        if let Some(l) = lt {
            order.push((id, l, true));
        }
        if members.contains(id) {
            for t in p["targets"].as_array().unwrap() {
                let k = kinds(t);
                if k.iter().any(|x| matches!(x.as_str(), "bin" | "example" | "test" | "bench")) {
                    order.push((id, t, false));
                }
            }
        }
    }
    let index: BTreeMap<(&str, &str, bool), usize> = order.iter().enumerate().map(|(i, (id, t, l))| ((*id, t["name"].as_str().unwrap(), *l), i)).collect();
    let lib_idx = |id: &str| -> Option<usize> { lib_target(pk[id]).and_then(|l| index.get(&(id, l["name"].as_str().unwrap(), true)).copied()) };
    let test_on = c.free.iter().any(|a| a == "test");
    let mut crates = vec![];
    let mut local = vec![];
    for (id, t, is_lib) in &order {
        let p = pk[id];
        let member = members.contains(id);
        let feats: Vec<String> = if g.full {
            nodes[id]["features"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|f| format!("feature=\"{f}\"")).collect()).unwrap_or_default()
        } else {
            cover::manifest_features(p, c.feat).into_iter().map(|f| format!("feature=\"{f}\"")).collect()
        };
        let mut deps = vec![];
        if g.full {
            for d in nodes[id]["deps"].as_array().unwrap() {
                let ks: BTreeSet<Option<&str>> = d["dep_kinds"].as_array().unwrap().iter().map(|k| k["kind"].as_str()).collect();
                let want_dev = !is_lib || (test_on && member);
                let ok = ks.contains(&None) || ks.contains(&Some("normal")) || (want_dev && ks.contains(&Some("dev")));
                if !ok {
                    continue;
                }
                if let Some(j) = lib_idx(d["pkg"].as_str().unwrap()) {
                    deps.push(json!({"crate": j, "name": d["name"].as_str().unwrap()}));
                }
            }
        } else {
            for d in p["dependencies"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                if d["kind"].as_str() == Some("build") {
                    continue;
                }
                let target_pkg = ids.iter().find(|i| pk[*i]["name"] == d["name"]);
                if let Some(tp) = target_pkg
                    && let Some(j) = lib_idx(tp) {
                        let nm = d["rename"].as_str().or(d["name"].as_str()).unwrap().replace('-', "_");
                        deps.push(json!({"crate": j, "name": nm}));
                    }
            }
        }
        if !is_lib
            && let Some(j) = lib_idx(id) {
                deps.push(json!({"crate": j, "name": lib_target(p).unwrap()["name"].as_str().unwrap().replace('-', "_")}));
            }
        let root = real(Path::new(t["src_path"].as_str().unwrap())).display().to_string();
        let mut cfg = base.clone();
        // SOUNDNESS R2107 — cargo compiles an integration test or a (harnessed) bench target with `--test`, so `cfg(test)`
        // holds there in EVERY configuration. Without the atom every `#[test]` fn of `tests/*.rs` and `benches/*.rs` had
        // no definition in any configuration: the cover counted those arms satisfied while the walk read InactiveCfg,
        // the T1 merge review's 0.65% site residue (measured: itoa 101 of 101 residue sites, regex 57 of 57)
        if !*is_lib && kinds(t).iter().any(|k| k == "test" || (k == "bench" && t["harness"].as_bool() != Some(false))) && !cfg.iter().any(|a| a == "test") {
            cfg.push("test".into());
        }
        cfg.extend(feats);
        // the tree's [env] is data for env!() in the MEMBERS; a dependency gets only its own CARGO_PKG_*
        let none = BTreeMap::new();
        let env = pkg_env(p, t, if member { &facts.env } else { &none });
        crates.push(json!({
            "display_name": t["name"].as_str().unwrap().replace('-', "_"),
            "root_module": root, "edition": t["edition"], "deps": deps, "cfg": cfg, "target": c.triple,
            "is_workspace_member": member, "is_proc_macro": kinds(t).iter().any(|k| k == "proc-macro"),
            "env": env, "version": p["version"],
        }));
        if member {
            local.push(root);
        }
    }
    local.sort();
    local.dedup();
    let sysroot = tc.dir.display().to_string();
    let mut pj = json!({"sysroot": sysroot, "sysroot_src": format!("{sysroot}/lib/rustlib/src/rust/library"), "crates": crates});
    if let Some(sp) = sysroot_proj {
        pj["sysroot_project"] = sp.clone();
    }
    (pj, local)
}

/// The standard library's crate graph for one configuration, as candor's OWN `cargo metadata` over the toolchain's
/// `library/Cargo.toml` (run from `CARGO_CWD`), for `sysroot_project`. Draft ⟨0.45⟩ S-G third rule: ra's sysroot load
/// otherwise runs that metadata itself with its cwd at `library/`, whose ancestor walk reaches the operator's
/// `~/.cargo/config.toml` on a default install (Fable T1 merge review §A.5). The library's own `.cargo/config.toml` (the
/// vendored-sources replacement rust-src ships) is TOOLCHAIN data: it is read as TOML and the one key cargo needs from
/// it, a `[source]` directory replacement inside the toolchain's `library/`, is written into a candor CARGO_HOME.
pub fn sysroot_metadata(tc: &Toolchain, w: &Work, triple: &str) -> Result<Value> {
    let lib = tc.rust_src.clone().context("no rust-src")?;
    let rlib = real(&lib);
    let ch = w.dir.join("sysroot-cargo-home");
    if !ch.join("config.toml").is_file() {
        std::fs::create_dir_all(&ch)?;
        let mut cfg = toml::Table::new();
        if let Ok(src) = std::fs::read_to_string(lib.join(".cargo/config.toml"))
            && let Ok(t) = toml::from_str::<toml::Table>(&src)
            && let Some(srcs) = t.get("source").and_then(|v| v.as_table())
        {
            let mut kept = toml::Table::new();
            for (sn, sv) in srcs {
                let Some(st) = sv.as_table() else { continue };
                let mut ok = toml::Table::new();
                for (k, v) in st {
                    match (k.as_str(), v.as_str()) {
                        ("replace-with", Some(r)) => {
                            ok.insert(k.clone(), toml::Value::String(r.into()));
                        }
                        ("directory", Some(d)) if real(&lib.join(d)).starts_with(&rlib) => {
                            ok.insert(k.clone(), toml::Value::String(real(&lib.join(d)).display().to_string()));
                        }
                        _ => {}
                    }
                }
                if !ok.is_empty() {
                    kept.insert(sn.clone(), toml::Value::Table(ok));
                }
            }
            if !kept.is_empty() {
                cfg.insert("source".into(), toml::Value::Table(kept));
            }
        }
        std::fs::write(ch.join("config.toml"), toml::to_string(&cfg)?)?;
    }
    let ctx = Ctx { cargo_home: Some(ch), child_home: w.ctx.child_home.clone(), online: false };
    let mut env = toolchain::child_env(tc, &ctx);
    // the library uses `public-dependency`; ra makes cargo read it as a nightly the same way (sysroot.rs)
    env.insert("__CARGO_TEST_CHANNEL_OVERRIDE_DO_NOT_USE_THIS".into(), "nightly".into());
    let mf = lib.join("Cargo.toml").display().to_string();
    let args = ["metadata", "--format-version", "1", "--manifest-path", mf.as_str(), "--offline", "--locked", "--filter-platform", triple];
    let o = toolchain::run(tc, Bin::Cargo, &args, &w.neutral, &env)?;
    if !o.status.success() {
        bail!("sysroot cargo metadata: {}", String::from_utf8_lossy(&o.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("failed"));
    }
    Ok(serde_json::from_slice(&o.stdout)?)
}

/// ra's `ProjectJsonData` for the standard library, from `sysroot_metadata`: one crate per library package with a lib
/// target, its normal dependencies from the resolve, its resolved features, and the `rustc-std-workspace-{core,alloc,
/// std}` shims patched to the real crates, as ra's own cargo sysroot load does (`sysroot.rs` `load_library_via_cargo`).
/// `bootstrap` is added to every crate's cfg because ra's cargo sysroot branch adds it (`workspace.rs`
/// `sysroot_to_crate_graph`); its Json branch adds `debug_assertions` and `miri` itself.
pub fn sysroot_project(md: &Value) -> Value {
    let pk: BTreeMap<&str, &Value> = md["packages"].as_array().map(|a| a.iter().map(|p| (p["id"].as_str().unwrap_or(""), p)).collect()).unwrap_or_default();
    let nodes: Vec<&Value> = md["resolve"]["nodes"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let shim = |name: &str| name.strip_prefix("rustc-std-workspace-").map(|r| r.to_string());
    let real_of: BTreeMap<String, &str> = pk.values().filter_map(|p| p["name"].as_str().map(|n| (n.to_string(), p["id"].as_str().unwrap_or("")))).collect();
    let mut ids: Vec<&str> = nodes.iter().filter_map(|n| n["id"].as_str()).filter(|id| pk.get(id).is_some_and(|p| lib_target(p).is_some() && shim(p["name"].as_str().unwrap_or("")).is_none())).collect();
    ids.sort();
    let idx: BTreeMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut crates = vec![];
    for id in &ids {
        let p = pk[id];
        let lt = lib_target(p).unwrap();
        let node = nodes.iter().find(|n| n["id"].as_str() == Some(id)).unwrap();
        let mut cfg: Vec<String> = node["features"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|f| format!("feature=\"{f}\"")).collect()).unwrap_or_default();
        cfg.push("bootstrap".into());
        let mut deps = vec![];
        for d in node["deps"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let ks: BTreeSet<Option<&str>> = d["dep_kinds"].as_array().map(|a| a.iter().map(|k| k["kind"].as_str()).collect()).unwrap_or_default();
            if !(ks.contains(&None) || ks.contains(&Some("normal"))) {
                continue;
            }
            let mut to = d["pkg"].as_str().unwrap_or("");
            if let Some(r) = pk.get(to).and_then(|p| shim(p["name"].as_str().unwrap_or(""))) {
                to = real_of.get(&r).copied().unwrap_or(to);
            }
            if let Some(j) = idx.get(to) {
                deps.push(json!({"crate": j, "name": d["name"].as_str().unwrap_or("")}));
            }
        }
        let none = BTreeMap::new();
        crates.push(json!({
            "display_name": lt["name"].as_str().unwrap_or("").replace('-', "_"),
            "root_module": real(Path::new(lt["src_path"].as_str().unwrap_or(""))).display().to_string(),
            "edition": lt["edition"], "deps": deps, "cfg": cfg, "is_workspace_member": false,
            "is_proc_macro": false, "env": pkg_env(p, lt, &none), "version": p["version"],
        }));
    }
    json!({"crates": crates})
}

/// The dependency records for the header (draft ⟨0.45⟩ S-A `dependencies[]`), one per non-member package of the plan.
///
/// SOUNDNESS R2105 — `origin` says where the content came from and what vouches for it, never what the lock's `source`
/// line says. It was `pin` for every package whose lock entry named a registry, which labelled a tree `[source]
/// replace-with` vendor directory `pin`: the content and the `.cargo-checksum.json` cargo checks are both the tree's,
/// and nothing was fetched. The rule now, by where cargo found the package's manifest (realpath):
/// - INSIDE the scanned root → `tree` (a path dependency, a `[patch]` path, a vendor or local-registry directory a
///   `[source]` replacement points at, a checkout kept under the root). `revision` is the lock's version.
/// - OUTSIDE it → `checkout`: the typer runs cargo offline over the operator's download cache, so it obtained none of
///   this content itself, and the revision is the cache's claim. Nothing is labelled `pin` today. `pin` needs content
///   the producer fetched and verified against an authority the tree does not control (S-A); a producer that cannot
///   tell `pin` from another origin records the other one.
pub fn dependencies(md: &Value, lock: &Path, tree: &Path) -> Vec<Value> {
    let members: BTreeSet<&str> = md["workspace_members"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let lockp = lock_packages(lock);
    let rtree = real(tree);
    let mut out = vec![];
    for p in md["packages"].as_array().unwrap() {
        if members.contains(p["id"].as_str().unwrap()) {
            continue;
        }
        let name = p["name"].as_str().unwrap();
        let ver = p["version"].as_str().unwrap();
        let mf = real(Path::new(p["manifest_path"].as_str().unwrap_or("/")));
        let in_tree = mf.starts_with(&rtree);
        let ck = lockp.iter().find(|l| l.0 == name && l.1 == ver).map(|l| l.3.clone()).unwrap_or_default();
        let rev = if ck.is_empty() || in_tree { ver.to_string() } else { format!("{ver}+sha256:{}", &ck[..ck.len().min(16)]) };
        let origin = if in_tree { "tree" } else { "checkout" };
        out.push(json!({"package": name, "revision": rev, "origin": origin}));
    }
    out.sort_by(|a, b| a["package"].as_str().cmp(&b["package"].as_str()).then(a["revision"].as_str().cmp(&b["revision"].as_str())));
    out.dedup();
    out
}

/// A members-only graph when cargo cannot be asked (forbidden source, no lock, stale lock): `cargo metadata
/// --no-deps` over the farm, or failing that (cargo cannot even PARSE a `registry =` manifest under candor's
/// CARGO_HOME) the members read from the manifests as data.
pub fn members_only(tc: &Toolchain, w: &Work, tree: &Path) -> Result<Value> {
    if let Ok(md) = metadata(tc, w, &["--no-deps"]) {
        return Ok(md);
    }
    manual_members(tree).context("members-only plan: neither `cargo metadata --no-deps` nor the manifest reader could name the members")
}

/// The root package's lib and bin targets, read from its manifest as data (cargo's autodiscovery rules for the
/// common layouts only). Used only when cargo cannot parse the manifest.
fn manual_members(tree: &Path) -> Result<Value> {
    let s = std::fs::read_to_string(tree.join("Cargo.toml"))?;
    let m: toml::Table = toml::from_str(&s)?;
    let pkg = m.get("package").and_then(|v| v.as_table()).context("no [package]")?;
    let name = pkg.get("name").and_then(|v| v.as_str()).context("no package.name")?;
    let edition = pkg.get("edition").and_then(|v| v.as_str()).unwrap_or("2015");
    let ver = pkg.get("version").and_then(|v| v.as_str()).unwrap_or("0.0.0");
    let mut targets = vec![];
    let lib = m.get("lib").and_then(|v| v.get("path")).and_then(|v| v.as_str()).map(String::from).unwrap_or("src/lib.rs".into());
    if tree.join(&lib).is_file() {
        let pm = m.get("lib").and_then(|v| v.get("proc-macro")).and_then(|v| v.as_bool()).unwrap_or(false);
        targets.push(json!({"name": name.replace('-', "_"), "kind": [if pm {"proc-macro"} else {"lib"}], "src_path": tree.join(&lib), "edition": edition}));
    }
    if tree.join("src/main.rs").is_file() {
        targets.push(json!({"name": name, "kind": ["bin"], "src_path": tree.join("src/main.rs"), "edition": edition}));
    }
    let id = format!("path+file://{}#{name}@{ver}", tree.display());
    Ok(json!({"packages": [{"id": id, "name": name, "version": ver, "targets": targets, "manifest_path": tree.join("Cargo.toml"),
        "dependencies": [], "authors": []}], "workspace_members": [id]}))
}
