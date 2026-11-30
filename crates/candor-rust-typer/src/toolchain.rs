//! The pinned toolchain, resolved WITHOUT executing rustup, and the one function through which the typer runs any
//! program (rust-real-typer-design §2.1/§2.2).
//!
//! The toolchain is the OPERATOR's: `--toolchain`, else `RUSTUP_TOOLCHAIN` in the invoking environment, else
//! `default_toolchain` in `$RUSTUP_HOME/settings.toml`, read as data. Nothing in the scanned tree is consulted
//! (no `rust-toolchain(.toml)`, no `.cargo/config.toml`): the typer never runs the rustup proxy, which reads them.
//!
//! The ALLOWED exec set is exactly `<toolchain>/bin/cargo metadata …` (planner) and `<toolchain>/bin/rustc` with
//! `-vV`, `--version` or `--print …`. `run()` refuses any other argv before spawning (belt); the exec audit
//! (`audit`, and strace on Linux CI) is the measurement (braces). rust-analyzer itself runs the SAME
//! `<toolchain>/bin/rustc` for its sysroot queries; those calls do not pass through `run()`, so the audit is what
//! covers them.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use anyhow::{Context, Result, bail};

#[derive(Clone, Debug)]
pub struct Toolchain {
    pub name: String,
    pub dir: PathBuf,
    pub bin: PathBuf,
    pub cargo: PathBuf,
    pub rustc: PathBuf,
    pub host: String,
    pub release: String,
    pub commit: String,
    pub rust_src: Option<PathBuf>,
}

impl Toolchain {
    /// `rust-src <release> (<commit>)`: the standard-library source the typer types std from. rust-src is a
    /// component of the same build as rustc, so its identity is the toolchain's commit.
    pub fn rust_src_id(&self) -> Option<String> {
        self.rust_src.as_ref().map(|_| format!("rust-src {} ({})", self.release, short(&self.commit)))
    }
    pub fn rustc_id(&self) -> String {
        format!("rustc {} ({})", self.release, short(&self.commit))
    }
}

fn short(c: &str) -> &str {
    &c[..c.len().min(9)]
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The operator's CARGO_HOME (its download cache is shared; its config and credentials are never read).
pub fn user_cargo_home() -> PathBuf {
    if let Some(h) = std::env::var_os("CANDOR_TYPER_USER_CARGO_HOME") {
        return PathBuf::from(h);
    }
    std::env::var_os("CARGO_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".cargo"))
}

pub fn rustup_home() -> PathBuf {
    if let Some(h) = std::env::var_os("RUSTUP_HOME") {
        return PathBuf::from(h);
    }
    home().join(".rustup")
}

/// The operator's HOME, captured before the scrub (the child processes get a candor-owned HOME instead).
pub fn home() -> PathBuf {
    std::env::var_os("CANDOR_TYPER_REAL_HOME")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn host_guess() -> &'static str {
    if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_arch = "x86_64", target_os = "macos")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        "x86_64-pc-windows-msvc"
    } else {
        ""
    }
}

/// Resolve the operator's toolchain to absolute paths. `tree` is the scanned tree: a toolchain that resolves inside
/// it is refused.
pub fn resolve(op: Option<&str>, tree: Option<&Path>) -> Result<Toolchain> {
    let rh = rustup_home();
    let name = match op {
        Some(n) => n.to_string(),
        None => match std::env::var("RUSTUP_TOOLCHAIN") {
            Ok(n) if !n.is_empty() => n,
            _ => {
                let s = std::fs::read_to_string(rh.join("settings.toml"))
                    .with_context(|| format!("no --toolchain, no RUSTUP_TOOLCHAIN, and no {}", rh.join("settings.toml").display()))?;
                let v: toml::Table = toml::from_str(&s)?;
                v.get("default_toolchain")
                    .and_then(|x| x.as_str())
                    .map(String::from)
                    .context("rustup settings.toml has no default_toolchain")?
            }
        },
    };
    if name.contains('/') || name.contains("..") {
        bail!("toolchain {name:?}: a toolchain is a NAME under $RUSTUP_HOME/toolchains, never a path");
    }
    let tdir = rh.join("toolchains");
    let mut dir = tdir.join(&name);
    if !dir.is_dir() {
        let hg = host_guess();
        let full = tdir.join(format!("{name}-{hg}"));
        if !hg.is_empty() && full.is_dir() {
            dir = full;
        } else {
            bail!("toolchain {name:?} is not installed under {} (remedy: `rustup toolchain install {name} --component rust-src`)", tdir.display());
        }
    }
    let name = dir.file_name().unwrap().to_string_lossy().to_string();
    let bin = dir.join("bin");
    let rustc = bin.join("rustc");
    let cargo = bin.join("cargo");
    for b in [&rustc, &cargo] {
        if !b.is_file() {
            bail!("{} missing from toolchain {name}", b.display());
        }
    }
    let rdir = real(&dir);
    if let Some(t) = tree
        && rdir.starts_with(real(t)) {
            bail!("the toolchain resolves INSIDE the scanned tree: refused");
        }
    let mut tc = Toolchain {
        name,
        dir: dir.clone(),
        bin,
        cargo,
        rustc,
        host: String::new(),
        release: String::new(),
        commit: String::new(),
        rust_src: None,
    };
    let vv = run_ok(&tc, Bin::Rustc, &["-vV"], &std::env::temp_dir(), &child_env(&tc, &Ctx::default()))?;
    for l in String::from_utf8_lossy(&vv.stdout).lines() {
        if let Some(h) = l.strip_prefix("host: ") {
            tc.host = h.trim().into();
        } else if let Some(h) = l.strip_prefix("release: ") {
            tc.release = h.trim().into();
        } else if let Some(h) = l.strip_prefix("commit-hash: ") {
            tc.commit = h.trim().into();
        }
    }
    // the sysroot rustc reports must be THIS toolchain's (its lib/rustlib, symlinks followed), so the std ra types
    // is the one whose rust-src identity the header names
    let sr = run_ok(&tc, Bin::Rustc, &["--print", "sysroot"], &std::env::temp_dir(), &child_env(&tc, &Ctx::default()))?;
    let sr = PathBuf::from(String::from_utf8_lossy(&sr.stdout).trim());
    if real(&sr.join("lib/rustlib")) != real(&dir.join("lib/rustlib")) {
        bail!("rustc reports sysroot {} which is not toolchain {}: refused", sr.display(), dir.display());
    }
    let src = dir.join("lib/rustlib/src/rust/library");
    if src.join("core").is_dir() && src.join("std").is_dir() {
        tc.rust_src = Some(src);
    }
    Ok(tc)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bin {
    Cargo,
    Rustc,
}

/// The argv the typer may give a toolchain binary. Any other is refused before a process exists.
pub fn allowed(b: Bin, args: &[&str]) -> bool {
    match b {
        Bin::Rustc => match args {
            ["-vV"] | ["--version"] => true,
            ["--print", rest @ ..] => {
                !rest.is_empty()
                    && rest.iter().enumerate().all(|(i, a)| {
                        (i == 0 && matches!(*a, "cfg" | "target-list" | "sysroot" | "target-spec-json"))
                            || *a == "--target"
                            || (i > 0 && rest[i - 1] == "--target" && is_triple(a))
                            || *a == "-O"
                    })
            }
            _ => false,
        },
        Bin::Cargo => matches!(args.first(), Some(&"metadata")),
    }
}

pub fn is_triple(s: &str) -> bool {
    !s.is_empty() && s.len() < 80 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
}

/// What the child environment needs from the plan.
#[derive(Default, Clone)]
pub struct Ctx {
    pub cargo_home: Option<PathBuf>,
    pub child_home: Option<PathBuf>,
    pub online: bool,
}

/// The ENTIRE environment of every child: nothing is inherited except the operator's network plumbing (proxies, CA
/// file) and TMPDIR. HOME is a candor-owned empty directory, so no `~/.gitconfig`, `~/.ssh/config`, `~/.netrc` or
/// `~/.cargo` is read. Git credential helpers and the CLI git are switched off.
pub fn child_env(tc: &Toolchain, c: &Ctx) -> BTreeMap<String, String> {
    let mut e = BTreeMap::new();
    for k in ["TMPDIR", "LANG", "SSL_CERT_FILE", "SSL_CERT_DIR", "HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "NO_PROXY", "no_proxy"] {
        if let Ok(v) = std::env::var(k) {
            e.insert(k.to_string(), v);
        }
    }
    // SOUNDNESS R2106 — the toolchain's own `bin/` and nothing else. cargo runs `git gc --auto` through a PATH lookup
    // after it fetches a git source (measured 2026-11-30 on cargo 1.99.1, an https git dependency that demanded
    // credentials: the git CLI ran from `/usr/bin`). T1's `<bin>:/usr/bin:/bin` put the system git on that lookup, an
    // execve outside the allowed set the first time the typer fetched. The toolchain's `bin/` holds no git, no `sh` and
    // no `ssh`, so a credential helper, a `git` or an `ssh` lookup finds nothing to run. Nothing the typer runs needs
    // another directory: cargo metadata and rustc --print link nothing.
    e.insert("PATH".into(), tc.bin.display().to_string());
    e.insert("RUSTUP_TOOLCHAIN".into(), tc.name.clone());
    e.insert("RUSTUP_HOME".into(), rustup_home().display().to_string());
    e.insert("RUSTC".into(), tc.rustc.display().to_string());
    e.insert("CARGO".into(), tc.cargo.display().to_string());
    e.insert("CARGO_BUILD_RUSTC".into(), tc.rustc.display().to_string());
    for k in ["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER", "GIT_ASKPASS", "SSH_ASKPASS", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"] {
        e.insert(k.into(), String::new());
    }
    e.insert("CARGO_NET_GIT_FETCH_WITH_CLI".into(), "false".into());
    e.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    e.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
    e.insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
    e.insert("CARGO_TERM_COLOR".into(), "never".into());
    e.insert("CARGO_NET_OFFLINE".into(), if c.online { "false" } else { "true" }.into());
    if let Some(h) = &c.cargo_home {
        e.insert("CARGO_HOME".into(), h.display().to_string());
    }
    if let Some(h) = &c.child_home {
        e.insert("HOME".into(), h.display().to_string());
    }
    e
}

/// Run `<toolchain>/bin/<b> args` under `env` (cleared first) from `cwd`. Refuses an argv outside `allowed`.
pub fn run(tc: &Toolchain, b: Bin, args: &[&str], cwd: &Path, env: &BTreeMap<String, String>) -> Result<Output> {
    if !allowed(b, args) {
        bail!("refusing to run {:?} {:?}: outside the typer's allowed exec set", b, args);
    }
    let exe = match b {
        Bin::Cargo => &tc.cargo,
        Bin::Rustc => &tc.rustc,
    };
    Ok(Command::new(exe)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .output()?)
}

pub fn run_ok(tc: &Toolchain, b: Bin, args: &[&str], cwd: &Path, env: &BTreeMap<String, String>) -> Result<Output> {
    let o = run(tc, b, args, cwd, env)?;
    if !o.status.success() {
        bail!("{:?} {:?} failed: {}", b, args, String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""));
    }
    Ok(o)
}

/// Replace THIS process's environment with the child environment before rust-analyzer starts, so the rustc calls
/// ra makes for its sysroot queries inherit nothing from the invoking shell (a user's `RUSTC_WRAPPER`,
/// `CARGO_HOME`, `RUSTFLAGS`). Called once from `main`, before any thread exists.
pub fn scrub_process_env(tc: &Toolchain, c: &Ctx) {
    let mut keep = child_env(tc, c);
    // the operator's HOME and CARGO_HOME survive under candor's own names only, for a serve re-plan's paths
    keep.insert("CANDOR_TYPER_REAL_HOME".into(), home().display().to_string());
    keep.insert("CANDOR_TYPER_USER_CARGO_HOME".into(), user_cargo_home().display().to_string());
    let cur: Vec<String> = std::env::vars_os().filter_map(|(k, _)| k.into_string().ok()).collect();
    for k in cur {
        if !keep.contains_key(&k) {
            // SAFETY: single-threaded at this point (called before rust-analyzer's load spawns workers).
            unsafe { std::env::remove_var(&k) };
        }
    }
    for (k, v) in keep {
        unsafe { std::env::set_var(k, v) };
    }
}
