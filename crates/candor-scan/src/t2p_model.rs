//! T2p narrowing — THE CURATED PROC-MACRO MODEL: data about what a handful of PUBLISHED proc macros generate, so the T2p
//! disclosures (`scan.rs`, "WHAT THIS CRATE'S PROC MACROS MAY ADD") need not treat them as arbitrary token rewriters.
//!
//! candor never runs a proc macro (the no-execution invariant): nothing here expands, builds or executes anything. Each entry is a
//! STATEMENT about the published package's generated code, read from its source at the versions in its range, and it applies only
//! when the scanned tree's manifest and lock pin THAT package from crates.io. What an entry withdraws is exactly what its shape says
//! the macro cannot do; everything it may still do keeps its hedge:
//!
//! Each entry also records the highest version whose generating source was read (`audited`); the range runs to the next major, a
//! semver bet past it, so the reach counter marks a lock above it `above-audited` for the next sweep to read.
//!
//! | macro (kind) | proc-macro package (facade) | range | generated shape, as read |
//! |---|---|---|---|
//! | `Serialize`, `Deserialize` (derive) | `serde_derive` (`serde`) | 1.0.118 ≤ v < 2 | `const _: () = { extern crate serde as _serde; impl _serde::Serialize/Deserialize for T {..} }` (1.0.118 names the const `_IMPL_..`): impls of serde's FOREIGN traits only, visitor types inside the const; no `Drop`, no module-level fn or type. `#[serde(crate = "..")]` re-paths `_serde`: DECLINED (flag `c`) |
//! | `Serialize_repr`, `Deserialize_repr` (derive) | `serde_repr` | 0.1.20 ≤ v < 0.2 | `impl serde::Serialize/Deserialize for T` with a `match`; no `Drop`, no other item. Spelled RELATIVELY (`serde::`): a scope that rebinds `serde` is DECLINED (flag `S`) |
//! | `Error` (derive) | `thiserror_impl` (`thiserror`) | 1.0.56 ≤ v < 3 | `impl Display`, `impl Error`, `impl From<Source>` for T (std traits); no `Drop`, no module-level item. 1.x spells `std::error::Error` relatively: a scope that rebinds `std` is DECLINED (flag `T`) |
//! | `Display` (derive) | `displaydoc` | 0.2.5 ≤ v < 0.3 | `const _: () = { <helper traits private to the const>; impl ::core::fmt::Display for T {..} }`: a std trait, absolute paths; no `Drop`, no module-level item |
//! | `async_trait` (attribute) | `async_trait` | 0.1.89 ≤ v < 0.2 | the attached `trait`/`impl` only (`quote!(#item)`), its async fns' bodies boxed; adds no item and no impl |
//! | `instrument` (attribute) | `tracing_attributes` (`tracing`) | 0.1.30 ≤ v < 0.2 | the attached fn only, its body wrapped in a span; adds no item and no impl |
//! | `pin_project` (attribute) | `pin_project_internal` (`pin_project`) | 1.1.12 ≤ v < 2 | the ADT, `impl T { project/project_ref/project_replace }`, `Unpin`, projection types inside `const _`. NOT withdrawn: with `PinnedDrop` (flag `d`) it writes `impl Drop for T` that runs the user's `#[pinned_drop]` body, so `T` stays open-for-drop; with a NAMED projection (`project = P`, flag `n`) `P` is a module-level type, so the module stays open |
//! | `pinned_drop` (attribute) | `pin_project_internal` (`pin_project`) | 1.1.12 ≤ v < 2 | the attached `impl PinnedDrop for T` only, rewritten to pin-project's private trait; adds no item |
//!
//! The derives' declared HELPERS (`serde`; thiserror's `backtrace`, `error`, `from`, `source`; serde_repr's `Deserialize_repr`:
//! `serde`; displaydoc's `ignore_extra_doc_attributes`, `prefix_enum_doc_attributes`, `displaydoc`) are read from each `#[proc_macro_derive(.., attributes(..))]` and settle SOUNDNESS R2160's question for them: a helper
//! the item's derive declares is no attribute macro, even where the scope imports or globs the name (EXECUTED: rustc resolves a
//! declared helper after its derive over an imported attribute macro of that name, and rejects one before it with E0659).
//!
//! None of them implements a LOCAL trait, writes a `Drop` (pin_project's `PinnedDrop` aside) or adds a module-level fn, so a
//! curated occurrence does not: open the crate (`CRATE_OPEN_PREFIX`), feed `t2p_any_open` (local-trait dispatch and union rows),
//! open its attached ADT for drop, name types for drop through its arguments, or open its module's namespace. It STILL gets every
//! hedge main had before T2p and every per-unit T2p hedge on the attached item: R2062's member key for a derive, R2063's
//! attached-unit hedge for an attribute, R2152's attached-ADT member hedge (`attr_open_key`).
//!
//! IDENTITY (the key, never the spelling). An occurrence's path is absolutised through the scope's `use` map (`mbe::t2p_macro_target`)
//! and must read `<root>::<name>` with `<root>` a dependency alias that nothing in the crate SHADOWS: not an item the scope declares
//! (`mod async_trait { pub use evil::async_trait; }`, read as `self::..`), not a `use` binding (read through it), not a renamed
//! `extern crate x as <root>` anywhere in the crate (`set_shadowed`). Then, all of:
//!   * the alias's every manifest spec is a plain registry requirement — no `path`, `git`, `registry`, `registry-index`, `branch`,
//!     `tag`, `rev` — directly or through `workspace = true` (the verified workspace root's entry); a `package =` rename resolves to
//!     the package it names, which is what is keyed (`evil = { package = "async-trait" }` models; `async_trait = { package =
//!     "other" }` does not);
//!   * no `[patch]`/`[replace]` in the package's or its workspace root's manifest, and no cargo config in any ancestor of the scanned
//!     directory or in `$CARGO_HOME` declares a `[source]` replacement, `paths` override or `[patch]` (a vendored `directory` keeps the
//!     lock's `registry+` line, so the lock alone would let a tree-written stand-in impersonate the package);
//!   * the package (and, through a facade, the proc-macro package too) has lock entries, every one from crates.io with a checksum
//!     and a version inside the entry's range (a pre-release is outside every range);
//!   * neither name is in `deps::non_registry_manifest_names`.
//!
//! Anything else DECLINES, and the occurrence reads exactly as an uncurated macro does on main.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A macro's kind, as the occurrence key spells it (`derive=` / `attr=`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Derive,
    Attr,
}

/// A version `major.minor.patch` (a pre-release or build suffix is unparsable, so outside every range).
type V = (u64, u64, u64);

struct Entry {
    kind: Kind,
    name: &'static str,
    /// the package that DEFINES the macro (`-` normalised to `_`)
    pm: &'static str,
    lo: V,
    hi: V,
    /// non-proc-macro packages that re-export it, each with the range in which they do (normalised)
    facades: &'static [(&'static str, V, V)],
    /// occurrence flags that DECLINE the entry (`mbe::t2p_flags`)
    decline: &'static [char],
    /// the occurrence flag under which the ADT stays open-for-drop, and the one under which the module stays open
    drop_flag: Option<char>,
    names_flag: Option<char>,
    /// the derive HELPER attributes the macro declares (`#[proc_macro_derive(Name, attributes(..))]`, read from its source)
    helpers: &'static [&'static str],
    /// the highest version of `pm` whose generating source was READ for the stated shape (Fable T2p-narrow review Q3): `hi` is the
    /// next major, a semver bet past this; a lock above it is still curated, and the reach counter says `above-audited`
    audited: V,
}

const SERDE_LO: V = (1, 0, 118);
const SERDE_HI: V = (2, 0, 0);
const THISERROR_LO: V = (1, 0, 56);
const THISERROR_HI: V = (3, 0, 0);
const PIN_LO: V = (1, 1, 12);
const PIN_HI: V = (2, 0, 0);

const ENTRIES: &[Entry] = &[
    Entry { kind: Kind::Derive, name: "Serialize", pm: "serde_derive", lo: SERDE_LO, hi: SERDE_HI, facades: &[("serde", SERDE_LO, SERDE_HI)], decline: &['c'], drop_flag: None, names_flag: None, helpers: &["serde"], audited: (1, 0, 228) },
    Entry { kind: Kind::Derive, name: "Deserialize", pm: "serde_derive", lo: SERDE_LO, hi: SERDE_HI, facades: &[("serde", SERDE_LO, SERDE_HI)], decline: &['c'], drop_flag: None, names_flag: None, helpers: &["serde"], audited: (1, 0, 228) },
    Entry { kind: Kind::Derive, name: "Serialize_repr", pm: "serde_repr", lo: (0, 1, 20), hi: (0, 2, 0), facades: &[], decline: &['c', 'S'], drop_flag: None, names_flag: None, helpers: &[], audited: (0, 1, 20) },
    Entry { kind: Kind::Derive, name: "Deserialize_repr", pm: "serde_repr", lo: (0, 1, 20), hi: (0, 2, 0), facades: &[], decline: &['c', 'S'], drop_flag: None, names_flag: None, helpers: &["serde"], audited: (0, 1, 20) },
    Entry { kind: Kind::Derive, name: "Error", pm: "thiserror_impl", lo: THISERROR_LO, hi: THISERROR_HI, facades: &[("thiserror", THISERROR_LO, THISERROR_HI)], decline: &['T'], drop_flag: None, names_flag: None, helpers: &["backtrace", "error", "from", "source"], audited: (2, 0, 21) },
    Entry { kind: Kind::Derive, name: "Display", pm: "displaydoc", lo: (0, 2, 5), hi: (0, 3, 0), facades: &[], decline: &[], drop_flag: None, names_flag: None, helpers: &["ignore_extra_doc_attributes", "prefix_enum_doc_attributes", "displaydoc"], audited: (0, 2, 7) },
    Entry { kind: Kind::Attr, name: "async_trait", pm: "async_trait", lo: (0, 1, 89), hi: (0, 2, 0), facades: &[], decline: &[], drop_flag: None, names_flag: None, helpers: &[], audited: (0, 1, 89) },
    Entry { kind: Kind::Attr, name: "instrument", pm: "tracing_attributes", lo: (0, 1, 30), hi: (0, 2, 0), facades: &[("tracing", (0, 1, 41), (0, 2, 0))], decline: &[], drop_flag: None, names_flag: None, helpers: &[], audited: (0, 1, 30) },
    Entry { kind: Kind::Attr, name: "pin_project", pm: "pin_project_internal", lo: PIN_LO, hi: PIN_HI, facades: &[("pin_project", PIN_LO, PIN_HI)], decline: &[], drop_flag: Some('d'), names_flag: Some('n'), helpers: &[], audited: (1, 1, 13) },
    Entry { kind: Kind::Attr, name: "pinned_drop", pm: "pin_project_internal", lo: PIN_LO, hi: PIN_HI, facades: &[("pin_project", PIN_LO, PIN_HI)], decline: &[], drop_flag: None, names_flag: None, helpers: &[], audited: (1, 1, 13) },
];

/// The lock `source` of a crates.io package (cargo writes this for the sparse protocol too).
const CRATES_IO: &[&str] = &["registry+https://github.com/rust-lang/crates.io-index", "sparse+https://index.crates.io/"];

/// What a CURATED occurrence may still do (`Curator::shape`): `drop` — write a `Drop` for its attached ADT; `names` — add a
/// module-level name. Everything else an uncurated macro may do, it does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) drop: bool,
    pub(crate) names: bool,
    /// the entry's macro name, for the reach counter
    pub(crate) entry: &'static str,
    /// the derive helpers the macro declares (SOUNDNESS R2160: a one-segment attribute it declares is no macro)
    pub(crate) helpers: &'static [&'static str],
}

/// One lock entry: version, source, checksum.
type LockRow = (String, Option<String>, Option<String>);
/// `identify`'s answers, per (target, kind tag)
type Memo = std::cell::RefCell<HashMap<(String, char), Option<(&'static Entry, String)>>>;

/// The identity facts of one scanned package, read once (`Curator::new`): manifest specs, lock entries, overrides.
pub(crate) struct Curator {
    /// a reason no occurrence can be curated in this tree (an override, or no lock), for the reach counter; `None` = may curate
    blocked: Option<String>,
    /// a source override (a cargo config `[source]`/`paths`/`[patch]`, a manifest `[patch]`/`[replace]`): the source a scan reads may
    /// not be the one cargo builds
    overridden: Option<String>,
    /// dependency alias (normalised) → the package it names, `None` if any spec for it is not a plain registry requirement
    specs: HashMap<String, Option<String>>,
    lock: HashMap<String, Vec<LockRow>>,
    impostors: std::collections::HashSet<String>,
    /// names a RENAMED `extern crate x as name;` binds crate-wide (the extern prelude): no dependency's identity
    shadowed: std::collections::HashSet<String>,
    memo: Memo,
}

fn parse_v(s: &str) -> Option<V> {
    let mut it = s.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    it.next().is_none().then_some((a, b, c))
}

fn norm(s: &str) -> String {
    s.replace('-', "_")
}

/// Is `t` a manifest dependency spec naming a plain crates.io requirement (no source key)? `Some(package)` (normalised) if so.
fn plain_spec(alias: &str, v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(_) => Some(norm(alias)),
        toml::Value::Table(t) => {
            const SOURCE_KEYS: &[&str] = &["path", "git", "registry", "registry-index", "branch", "tag", "rev"];
            if SOURCE_KEYS.iter().any(|k| t.contains_key(*k)) {
                return None;
            }
            Some(norm(t.get("package").and_then(|p| p.as_str()).unwrap_or(alias)))
        }
        _ => None,
    }
}

/// Does this cargo config / manifest document carry a source override this model must decline under?
fn overrides(doc: &toml::Table, config: bool) -> bool {
    let nonempty = |k: &str| doc.get(k).and_then(|v| v.as_table()).is_some_and(|t| !t.is_empty());
    nonempty("patch") || nonempty("replace") || (config && (nonempty("source") || doc.contains_key("paths")))
}

impl Curator {
    /// Read the identity facts of the package at `dir` (DATA only: manifests, the lock, cargo configs).
    pub(crate) fn new(dir: &str) -> Curator {
        let mut c = Curator { blocked: None, overridden: None, shadowed: Default::default(), specs: HashMap::new(), lock: HashMap::new(), impostors: std::collections::HashSet::new(), memo: Default::default() };
        let d = Path::new(dir);
        let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| t.parse::<toml::Table>().ok());
        let root = crate::deps::find_workspace_root(d);
        let own = read(&d.join("Cargo.toml"));
        let root_doc = root.as_ref().and_then(|r| read(&r.join("Cargo.toml")));
        // overrides: the manifests, then every cargo config cargo would read for a build started here, then $CARGO_HOME's
        if own.as_ref().is_some_and(|m| overrides(m, false)) || root_doc.as_ref().is_some_and(|m| overrides(m, false)) {
            c.overridden = Some("a [patch]/[replace] in the manifest".to_string());
        }
        let mut configs: Vec<PathBuf> = Vec::new();
        for a in d.ancestors() {
            configs.push(a.join(".cargo").join("config.toml"));
            configs.push(a.join(".cargo").join("config"));
        }
        let home = candor_report::env::operator_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| candor_report::env::operator_os("HOME").map(|h| PathBuf::from(h).join(".cargo")));
        if let Some(h) = home {
            configs.push(h.join("config.toml"));
            configs.push(h.join("config"));
        }
        for p in &configs {
            if p.is_file() {
                // an unreadable config is an override this model cannot rule out
                if read(p).is_none_or(|t| overrides(&t, true)) {
                    c.overridden.get_or_insert_with(|| format!("a cargo config source override ({})", p.display()));
                }
            }
        }
        // manifest specs: every dependency table of the package (and `workspace = true` through the verified root)
        if let Some(m) = &own {
            let root_deps = root_doc.as_ref().and_then(|r| r.get("workspace")?.get("dependencies")?.as_table().cloned());
            let mut tables: Vec<&toml::Table> = crate::deps::manifest_dependency_tables(m);
            let build_dev: Vec<&toml::Table> = ["dev-dependencies", "build-dependencies"].iter().filter_map(|k| m.get(*k)?.as_table()).collect();
            tables.extend(build_dev);
            for t in tables {
                for (k, v) in t {
                    let inherited = v.as_table().and_then(|x| x.get("workspace")).and_then(|w| w.as_bool()) == Some(true);
                    let pkg = if inherited {
                        root_deps.as_ref().and_then(|rd| rd.get(k)).and_then(|rv| plain_spec(k, rv))
                    } else {
                        plain_spec(k, v)
                    };
                    let e = c.specs.entry(norm(k)).or_insert_with(|| pkg.clone());
                    if *e != pkg {
                        *e = None; // two specs naming different things (or one not plain): no identity
                    }
                }
            }
        }
        // the lock: the package's own, else its workspace root's
        let lock_text = std::fs::read_to_string(d.join("Cargo.lock")).ok().or_else(|| root.as_ref().and_then(|r| std::fs::read_to_string(r.join("Cargo.lock")).ok()));
        match lock_text {
            Some(t) => c.lock = parse_lock(&t),
            None => {
                c.blocked.get_or_insert_with(|| "no Cargo.lock".to_string());
            }
        }
        c.impostors = crate::deps::non_registry_manifest_names(dir);
        if let Some(o) = &c.overridden {
            c.blocked = Some(o.clone());
        }
        c
    }

    /// The names renamed `extern crate`s bind (`mbe::walk_open`'s `xalias` keys): a path rooted at one names that crate.
    pub(crate) fn set_shadowed(&mut self, names: std::collections::HashSet<String>) {
        self.shadowed = names;
    }

    /// Does any lock entry of the proc-macro package `src` curates sit above the version whose source was read?
    pub(crate) fn above_audited(&self, src: &str) -> bool {
        let Some(rest) = src.strip_prefix("attr=").or_else(|| src.strip_prefix("derive=")) else { return false };
        let target = rest.split_once('~').map_or(rest, |(t, _)| t);
        let kind = if src.starts_with("attr=") { 'a' } else { 'd' };
        let hit = self.memo.borrow().get(&(target.to_string(), kind)).cloned().flatten();
        hit.is_some_and(|(e, _)| self.lock.get(e.pm).is_some_and(|rows| rows.iter().any(|(v, _, _)| parse_v(v).is_some_and(|v| v > e.audited))))
    }

    /// A source override in force (see `overridden`), if any.
    pub(crate) fn overridden(&self) -> Option<&str> {
        self.overridden.as_deref()
    }

    /// Is every lock entry of `pkg` a crates.io package with a checksum and a version in `[lo, hi)`?
    fn locked_ok(&self, pkg: &str, lo: V, hi: V) -> bool {
        let Some(rows) = self.lock.get(pkg) else { return false };
        !rows.is_empty()
            && !self.impostors.contains(pkg)
            && rows.iter().all(|(v, src, ck)| {
                src.as_deref().is_some_and(|s| CRATES_IO.contains(&s)) && ck.is_some() && parse_v(v).is_some_and(|v| v >= lo && v < hi)
            })
    }

    /// The curated SHAPE of the occurrence `src` (`attr=<target>~<flags>` / `derive=<target>~<flags>`, `mbe::walk_open`), or
    /// `None` = uncurated (DECLINE): read as an arbitrary proc macro, exactly as main reads it.
    pub(crate) fn shape(&self, src: &str) -> Option<Shape> {
        let (kind, rest) = match src.strip_prefix("attr=") {
            Some(r) => (Kind::Attr, r),
            None => (Kind::Derive, src.strip_prefix("derive=")?),
        };
        let (target, flags) = rest.split_once('~').unwrap_or((rest, ""));
        let key = (target.to_string(), if kind == Kind::Attr { 'a' } else { 'd' });
        let hit = {
            let mut memo = self.memo.borrow_mut();
            memo.entry(key).or_insert_with(|| self.identify(kind, target)).clone()
        };
        let (e, _) = hit?;
        if e.decline.iter().any(|f| flags.contains(*f)) {
            return None;
        }
        Some(Shape {
            drop: e.drop_flag.is_some_and(|f| flags.contains(f)),
            names: e.names_flag.is_some_and(|f| flags.contains(f)),
            entry: e.name,
            helpers: e.helpers,
        })
    }

    /// The derive helpers the macro `src` declares when its IDENTITY holds, whatever its occurrence flags (a flag declines what the
    /// generated code may do; the helper list is the genuine package's either way). Empty for anything uncurated.
    pub(crate) fn declared_helpers(&self, src: &str) -> &'static [&'static str] {
        let Some(rest) = src.strip_prefix("derive=") else { return &[] };
        let target = rest.split_once('~').map_or(rest, |(t, _)| t);
        let hit = {
            let mut memo = self.memo.borrow_mut();
            memo.entry((target.to_string(), 'd')).or_insert_with(|| self.identify(Kind::Derive, target)).clone()
        };
        hit.map_or(&[], |(e, _)| e.helpers)
    }

    /// The entry a two-segment target names, if the identity holds (see the module doc).
    fn identify(&self, kind: Kind, target: &str) -> Option<(&'static Entry, String)> {
        if self.blocked.is_some() {
            return None;
        }
        let (root, leaf) = target.split_once("::")?;
        if leaf.contains("::") || matches!(root, "crate" | "self" | "super" | "std" | "core" | "alloc") || self.shadowed.contains(root) {
            return None;
        }
        let pkg = self.specs.get(&norm(root))?.clone()?;
        for e in ENTRIES.iter().filter(|e| e.kind == kind && e.name == leaf) {
            if pkg == e.pm {
                if self.locked_ok(e.pm, e.lo, e.hi) {
                    return Some((e, pkg));
                }
                continue;
            }
            if let Some((_, flo, fhi)) = e.facades.iter().find(|(f, _, _)| *f == pkg) {
                if self.locked_ok(&pkg, *flo, *fhi) && self.locked_ok(e.pm, e.lo, e.hi) {
                    return Some((e, pkg));
                }
            }
        }
        None
    }

    /// Why nothing in this tree can be curated, if something forbids it (for the reach counter).
    pub(crate) fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
}

/// `[[package]]` rows of a Cargo.lock, by normalised name. Flushes on every table header (SOUNDNESS R327: a trailing
/// `[[patch.unused]]` must not clobber the last package).
fn parse_lock(text: &str) -> HashMap<String, Vec<LockRow>> {
    let mut out: HashMap<String, Vec<LockRow>> = HashMap::new();
    let mut cur: Option<(String, String, Option<String>, Option<String>)> = None;
    let mut in_pkg = false;
    let flush = |cur: &mut Option<(String, String, Option<String>, Option<String>)>, out: &mut HashMap<String, Vec<LockRow>>| {
        if let Some((n, v, s, c)) = cur.take() {
            if !n.is_empty() {
                out.entry(norm(&n)).or_default().push((v, s, c));
            }
        }
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            flush(&mut cur, &mut out);
            in_pkg = line == "[[package]]";
            if in_pkg {
                cur = Some(Default::default());
            }
            continue;
        }
        let Some(c) = cur.as_mut().filter(|_| in_pkg) else { continue };
        if let Some(v) = line.strip_prefix("name = ") {
            c.0 = v.trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("version = ") {
            c.1 = v.trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("source = ") {
            c.2 = Some(v.trim_matches('"').to_string());
        } else if let Some(v) = line.strip_prefix("checksum = ") {
            c.3 = Some(v.trim_matches('"').to_string());
        }
    }
    flush(&mut cur, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curator(lock: &str, specs: &[(&str, Option<&str>)]) -> Curator {
        Curator {
            blocked: None,
            overridden: None,
            shadowed: Default::default(),
            specs: specs.iter().map(|(a, p)| (a.to_string(), p.map(str::to_string))).collect(),
            lock: parse_lock(lock),
            impostors: Default::default(),
            memo: Default::default(),
        }
    }
    const CK: &str = "checksum = \"00\"";

    fn lock(rows: &[(&str, &str, Option<&str>)]) -> String {
        let mut s = String::from("version = 3\n");
        for (n, v, src) in rows {
            s.push_str(&format!("\n[[package]]\nname = \"{n}\"\nversion = \"{v}\"\n"));
            if let Some(src) = src {
                s.push_str(&format!("source = \"{src}\"\n{CK}\n"));
            }
        }
        s
    }
    const REG: Option<&str> = Some("registry+https://github.com/rust-lang/crates.io-index");

    /// ATTACK-MATRIX `t2p_id_range_hi_ctl` — the key function MODELS a version inside the entry's range and DECLINES one at the
    /// next major (no registry crate exists at `major+1`, so this is the only cell that is a unit test), below the audited floor,
    /// and a pre-release.
    #[test]
    fn t2p_id_range_hi_ctl() {
        for (v, want) in [("0.1.89", true), ("0.1.200", true), ("0.2.0", false), ("1.0.0", false), ("0.1.88", false), ("0.1.90-rc.1", false)] {
            let c = curator(&lock(&[("async-trait", v, REG)]), &[("async_trait", Some("async_trait"))]);
            assert_eq!(c.shape("attr=async_trait::async_trait~").is_some(), want, "async-trait {v}");
        }
    }

    /// A facade models only when BOTH the facade and the proc-macro package are crates.io entries in range; a path- or git-sourced
    /// proc-macro package (a `[patch]` leaves exactly that in the lock) declines; so do the occurrence flags the entry names.
    #[test]
    fn t2p_facade_needs_both_packages() {
        let ok = lock(&[("serde", "1.0.228", REG), ("serde_derive", "1.0.228", REG)]);
        let c = curator(&ok, &[("serde", Some("serde"))]);
        assert!(c.shape("derive=serde::Serialize~").is_some());
        assert!(c.shape("derive=serde::Serialize~c").is_none(), "#[serde(crate = ..)] re-paths the impl");
        assert!(c.shape("attr=serde::Serialize~").is_none(), "a derive entry never answers an attribute");
        let patched = lock(&[("serde", "1.0.228", REG), ("serde_derive", "1.0.228", None)]);
        assert!(curator(&patched, &[("serde", Some("serde"))]).shape("derive=serde::Serialize~").is_none());
        let git = lock(&[("serde", "1.0.228", REG), ("serde_derive", "1.0.228", Some("git+https://example.org/serde#abc"))]);
        assert!(curator(&git, &[("serde", Some("serde"))]).shape("derive=serde::Serialize~").is_none());
        let two = lock(&[("serde", "1.0.228", REG), ("serde_derive", "1.0.228", REG), ("serde_derive", "1.0.228", None)]);
        assert!(curator(&two, &[("serde", Some("serde"))]).shape("derive=serde::Serialize~").is_none(), "a stand-in beside the real one");
    }

    /// The key is the PACKAGE a spec names, not the spelling: `at = { package = "async-trait" }` models; an alias spelled
    /// `async_trait` naming another package (or a non-plain spec, `None`) declines.
    #[test]
    fn t2p_identity_not_spelling() {
        let l = lock(&[("async-trait", "0.1.89", REG), ("other", "0.1.89", REG)]);
        assert!(curator(&l, &[("at", Some("async_trait"))]).shape("attr=at::async_trait~").is_some());
        assert!(curator(&l, &[("async_trait", Some("other"))]).shape("attr=async_trait::async_trait~").is_none());
        assert!(curator(&l, &[("async_trait", None)]).shape("attr=async_trait::async_trait~").is_none());
        assert!(curator(&l, &[]).shape("attr=async_trait::async_trait~").is_none(), "not a dependency");
        assert!(curator(&l, &[("async_trait", Some("async_trait"))]).shape("attr=async_trait~").is_none(), "one segment: no identity");
    }

    /// pin_project keeps the attached ADT open-for-drop under `PinnedDrop`, and the module open under a named projection.
    #[test]
    fn t2p_pin_project_residuals() {
        let l = lock(&[("pin-project", "1.1.13", REG), ("pin-project-internal", "1.1.13", REG)]);
        let c = curator(&l, &[("pin_project", Some("pin_project"))]);
        assert_eq!(c.shape("attr=pin_project::pin_project~").map(|s| (s.drop, s.names)), Some((false, false)));
        assert_eq!(c.shape("attr=pin_project::pin_project~dn").map(|s| (s.drop, s.names)), Some((true, true)));
    }

    /// An override anywhere declines everything (`blocked`).
    #[test]
    fn t2p_blocked_declines() {
        let mut c = curator(&lock(&[("async-trait", "0.1.89", REG)]), &[("async_trait", Some("async_trait"))]);
        c.blocked = Some("x".into());
        assert!(c.shape("attr=async_trait::async_trait~").is_none());
    }

    #[test]
    fn t2p_plain_spec_rejects_sources() {
        let t: toml::Table = "a = \"1\"\nb = { version = \"1\", package = \"x-y\" }\nc = { path = \"p\" }\nd = { git = \"g\" }\ne = { version = \"1\", registry = \"r\" }\n".parse().unwrap();
        assert_eq!(plain_spec("a", &t["a"]), Some("a".into()));
        assert_eq!(plain_spec("b", &t["b"]), Some("x_y".into()));
        assert_eq!(plain_spec("c", &t["c"]), None);
        assert_eq!(plain_spec("d", &t["d"]), None);
        assert_eq!(plain_spec("e", &t["e"]), None);
    }
}
