//! candor-rust-typer: candor-rust's rust-analyzer typer (rust-real-typer-design v2, lane T1). It changes no report:
//! candor-scan does not read its output yet (that is T2a), and candor-scan does not spawn it either: its own
//! `.candor/policy` says `deny Exec`, which ci/self-gate.sh checks on every push.
//!
//!   candor-rust-typer run <tree> --out <oracle.json> [--work DIR] [--target T]... [--offline|--online] [--toolchain NAME]
//!                         [--resolve-unpinned] [--k N] [--cover-only]
//!   candor-rust-typer serve <tree> [same options; --k defaults to 2]    (JSON lines on stdin, see serve.rs)
//!   candor-rust-typer keymap --tree <tree> --oracle <oracle.json> --report <cs report.json>
//!   candor-rust-typer --version
//!
//! THE INVARIANT: nothing from the scanned tree executes. What runs is the operator's toolchain's
//! `cargo metadata` (planner.rs) and `rustc --print …`/`-vV` (toolchain.rs, and rust-analyzer's own sysroot
//! queries), under a cleared environment with a candor-owned HOME and CARGO_HOME, from a neutral cwd, over a
//! symlink farm. rust-analyzer loads ONLY a rust-project.json candor wrote: no cargo load (it runs tree-chosen
//! wrappers and toolchains), no build scripts (`load_out_dirs_from_check: false`), no proc-macro server
//! (`ProcMacroServerChoice::None`). Neither is an option.
// type_complexity: the oracle merge keys are tuples by design (one per site identity), not worth a type alias each.
#![allow(clippy::type_complexity)]
extern crate ra_ap_hir as hir;
extern crate ra_ap_ide_db as ide_db;
extern crate ra_ap_load_cargo as load_cargo;
extern crate ra_ap_project_model as project_model;
extern crate ra_ap_syntax as syntax;
extern crate ra_ap_vfs;

mod cover;
mod keymap;
mod oracle;
mod planner;
mod serve;
mod sha256;
mod toolchain;
mod walk;

use anyhow::{Result, bail};

pub const RA_AP: &str = "0.0.358";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The oracle BODY's own format version (bumped on any change a reader must know about). /2: the file is a draft
/// ⟨0.45⟩ hand-off (a `handoff` header with per-file sha256 digests, `typedBy` inside it, one target per configuration),
/// and resolved answers carry `self_src`/`self_concrete` (T2a's join reads both). /3: every decl lists the `configs`
/// whose walk defined it (R2117), and a site on a cfg'd-out statement reads InactiveCfg in every form.
pub const ORACLE_FORMAT: &str = "candor-rust-typer-oracle/3";
/// The draft ⟨0.45⟩ S-A hand-off header's `format` (shared by every engine; a reader that does not know it refuses).
pub const HANDOFF_FORMAT: u64 = 1;

#[derive(Clone, Debug)]
pub struct Opts {
    pub tree: std::path::PathBuf,
    pub out: Option<std::path::PathBuf>,
    pub work: Option<std::path::PathBuf>,
    pub targets: Vec<String>,
    pub online: bool,
    pub toolchain: Option<String>,
    pub resolve_unpinned: bool,
    pub k: Option<usize>,
    pub cover_only: bool,
}

fn parse(args: &[String]) -> Result<Opts> {
    // ONLINE by default (Fable's T1 merge review §D.2, draft ⟨0.45⟩ S-G as amended: `--locked` is the property, offline
    // is not required): cargo fetches exactly what the tree's lock pins, anonymously over https, and resolves nothing.
    // Always offline left every dependency untyped on a cold cache (33 of 173 corpus crates on T1).
    let mut o = Opts { tree: Default::default(), out: None, work: None, targets: vec![], online: true, toolchain: None, resolve_unpinned: false, k: None, cover_only: false };
    let mut i = 0;
    let mut pos = vec![];
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || -> Result<String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| anyhow::anyhow!("{a} needs a value"))
        };
        match a {
            "--out" => o.out = Some(val()?.into()),
            "--work" => o.work = Some(val()?.into()),
            "--target" => {
                let t = val()?;
                if !toolchain::is_triple(&t) {
                    bail!("--target {t:?}: not a target triple (a path is never accepted)");
                }
                o.targets.push(t)
            }
            "--toolchain" => o.toolchain = Some(val()?),
            "--k" => o.k = Some(val()?.parse()?),
            "--offline" => o.online = false,
            "--online" => o.online = true,
            "--resolve-unpinned" => o.resolve_unpinned = true,
            "--cover-only" => o.cover_only = true,
            x if x.starts_with("--") => bail!("unknown option {x}"),
            _ => pos.push(args[i].clone()),
        }
        i += 1;
    }
    let Some(t) = pos.first() else { bail!("usage: candor-rust-typer run|serve <tree> …") };
    o.tree = std::fs::canonicalize(t)?;
    Ok(o)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let r = match args.get(1).map(|s| s.as_str()) {
        Some("--version") => {
            println!("candor-rust-typer {VERSION} (rust-analyzer ra_ap {RA_AP}; oracle {ORACLE_FORMAT})");
            Ok(0)
        }
        Some("run") => parse(&args[2..]).and_then(|o| oracle::run(&o)),
        Some("serve") => parse(&args[2..]).and_then(|o| serve::serve(&o)),
        Some("keymap") => keymap::main(&args[2..]),
        _ => {
            eprintln!("usage: candor-rust-typer run|serve <tree> [options] | keymap … | --version");
            Ok(2)
        }
    };
    match r {
        Ok(c) => std::process::exit(c),
        Err(e) => {
            eprintln!("candor-rust-typer: {e:#}");
            std::process::exit(2)
        }
    }
}
