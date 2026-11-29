//! The §3.2 covering configuration set: cover every ARM, not every atom.
//!
//! Atoms come in three classes:
//! - PLATFORM: a key some real triple's `rustc --print cfg --target T` sets (`target_os`, `unix`, `panic`, …),
//!   minus the debug keys. Only a real triple supplies these, so an inconsistent platform set is never typed.
//! - FEATURE: `feature = "…"`. Follows SPEC's default-features clarification (R140/R977/R982): the described build
//!   is the default one; a features-on and a no-default-features configuration exist only so feature-gated units
//!   are typed in their own rows, and their answers never enter a default-active site.
//! - FREE: everything else: `test`, `debug_assertions` (and its companions `overflow_checks`/`ub_checks`),
//!   `docsrs`, `miri`, an undeclared atom, an atom the tree DECLARES in `check-cfg`, an atom the tree SETS through
//!   `build.rustflags` or a build script. **Every free atom is ⟨0.38⟩-bound and both of its arms are covered**,
//!   whether or not the tree declared it (Fable's residual gap 1: a tree-declared-and-set atom must not choose which
//!   arm a later withdrawal is judged on). Free atoms are layered on a real triple.
//!
//! Every `#[cfg(P)]`, `#[cfg_attr(P, …)]` and `cfg!(P)` in a member's module tree contributes two arms: the
//! conjunction of its enclosing cfgs with P, and with not(P). A greedy set cover then adds, for the first
//! uncovered arm, the candidate configuration satisfying the most uncovered arms. An arm no candidate satisfies is
//! RESIDUE, classified as bound (contradictory or no real triple: the S-C question) or feature (needs a feature
//! combination none of the three feature modes gives: the operator's choice under R982).
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde_json::{Value, json};
use syntax::{AstNode, SourceFile, ast, ast::HasAttrs, ast::HasName};

use crate::toolchain::{self, Bin, Toolchain};

pub type Atom = (String, Option<String>);

pub const DEBUG_KEYS: &[&str] = &["debug_assertions", "overflow_checks", "ub_checks"];

pub fn is_debug_key(k: &str) -> bool {
    DEBUG_KEYS.contains(&k)
}

pub fn atom_key(a: &str) -> &str {
    a.split('=').next().unwrap_or(a).trim()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum FeatMode {
    Default,
    All,
    NoDefault,
}

impl FeatMode {
    pub fn as_str(self) -> &'static str {
        match self {
            FeatMode::Default => "default",
            FeatMode::All => "all",
            FeatMode::NoDefault => "no-default",
        }
    }
    pub fn cargo_flag(self) -> Option<&'static str> {
        match self {
            FeatMode::Default => None,
            FeatMode::All => Some("--all-features"),
            FeatMode::NoDefault => Some("--no-default-features"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Config {
    pub triple: String,
    pub feat: FeatMode,
    /// the free atoms SET in this configuration, rendered as cfg strings (`test`, `foo="bar"`), sorted
    pub free: Vec<String>,
    /// why it is in the set: `seed` or `cover`
    pub why: String,
}

impl Config {
    pub fn render(&self) -> String {
        format!("{} {} [{}]", self.triple, self.feat.as_str(), self.free.join(","))
    }
}

// ------------------------------------------------------------------------------------------------ predicates
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pred {
    Atom(String, Option<String>),
    All(Vec<Pred>),
    Any(Vec<Pred>),
    Not(Box<Pred>),
}

impl Pred {
    pub fn render(&self) -> String {
        match self {
            Pred::Atom(k, None) => k.clone(),
            Pred::Atom(k, Some(v)) => format!("{k}=\"{v}\""),
            Pred::All(v) => format!("all({})", v.iter().map(|p| p.render()).collect::<Vec<_>>().join(",")),
            Pred::Any(v) => format!("any({})", v.iter().map(|p| p.render()).collect::<Vec<_>>().join(",")),
            Pred::Not(p) => format!("not({})", p.render()),
        }
    }
    pub fn atoms(&self, out: &mut BTreeSet<Atom>) {
        match self {
            Pred::Atom(k, v) => {
                out.insert((k.clone(), v.clone()));
            }
            Pred::All(v) | Pred::Any(v) => v.iter().for_each(|p| p.atoms(out)),
            Pred::Not(p) => p.atoms(out),
        }
    }
    pub fn eval(&self, s: &BTreeSet<Atom>) -> bool {
        match self {
            Pred::Atom(k, v) => s.contains(&(k.clone(), v.clone())),
            Pred::All(v) => v.iter().all(|p| p.eval(s)),
            Pred::Any(v) => v.iter().any(|p| p.eval(s)),
            Pred::Not(p) => !p.eval(s),
        }
    }
}

/// Parse the inside of `cfg( … )`: `ident`, `ident = "lit"`, `all(…)`, `any(…)`, `not(…)`.
pub fn parse_pred(s: &str) -> Option<Pred> {
    let toks = tokenize(s);
    let mut i = 0;
    let p = parse_one(&toks, &mut i)?;
    Some(p)
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out = vec![];
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c.is_whitespace() {
            i += 1;
        } else if "(),=".contains(c) {
            out.push(c.to_string());
            i += 1;
        } else if c == '"' {
            let mut j = i + 1;
            let mut lit = String::new();
            while j < b.len() && b[j] != '"' {
                if b[j] == '\\' && j + 1 < b.len() {
                    j += 1;
                }
                lit.push(b[j]);
                j += 1;
            }
            out.push(format!("\"{lit}"));
            i = j + 1;
        } else {
            let mut j = i;
            let mut id = String::new();
            while j < b.len() && !b[j].is_whitespace() && !"(),=\"".contains(b[j]) {
                id.push(b[j]);
                j += 1;
            }
            out.push(id);
            i = j;
        }
    }
    out
}

fn parse_one(t: &[String], i: &mut usize) -> Option<Pred> {
    let id = t.get(*i)?.clone();
    *i += 1;
    let id = id.strip_prefix("r#").unwrap_or(&id).to_string();
    if t.get(*i).map(|s| s.as_str()) == Some("(") && matches!(id.as_str(), "all" | "any" | "not") {
        *i += 1;
        let mut args = vec![];
        while t.get(*i).map(|s| s.as_str()) != Some(")") {
            args.push(parse_one(t, i)?);
            if t.get(*i).map(|s| s.as_str()) == Some(",") {
                *i += 1;
            }
            if *i >= t.len() {
                return None;
            }
        }
        *i += 1;
        return Some(match id.as_str() {
            "all" => Pred::All(args),
            "any" => Pred::Any(args),
            _ => Pred::Not(Box::new(args.into_iter().next()?)),
        });
    }
    if t.get(*i).map(|s| s.as_str()) == Some("=") {
        *i += 1;
        let v = t.get(*i)?.strip_prefix('"')?.to_string();
        *i += 1;
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || id.is_empty() {
            return None;
        }
        return Some(Pred::Atom(id, Some(v)));
    }
    // an atom is an identifier; anything else (`...` in a doc comment's `cfg(...)`) is not a predicate
    let ok = |s: &str| s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok(&id) {
        return None;
    }
    Some(Pred::Atom(id, None))
}

// ------------------------------------------------------------------------------------------------ module tree
/// One arm: a package's predicate that some configuration must satisfy for that code to be typed.
#[derive(Clone, Debug)]
pub struct Arm {
    pub package: String,
    pub pred: Pred,
    pub at: String,
}

pub struct CrateCfg {
    pub arms: Vec<Arm>,
    /// names of fns/methods declared under any cfg (rule 2(b)'s name set), per package
    pub cfg_names: BTreeSet<String>,
    pub files: usize,
}

/// An attribute as (name, the text after the name): `cfg(unix)` -> ("cfg", "(unix)"), `path = "a.rs"` ->
/// ("path", "= \"a.rs\""). Text-level on purpose: the predicate grammar is tiny and this is version-stable.
pub fn meta_split(a: &ast::Attr) -> Option<(String, String)> {
    let t = a.meta()?.syntax().text().to_string();
    let t = t.trim();
    let i = t.find(|c: char| c == '(' || c == '=' || c.is_whitespace()).unwrap_or(t.len());
    Some((t[..i].trim().to_string(), t[i..].trim().to_string()))
}

fn attr_cfg(a: &ast::Attr) -> Option<(bool, Pred)> {
    let (p, rest) = meta_split(a)?;
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?.to_string();
    match p.as_str() {
        "cfg" => Some((true, parse_pred(&inner)?)),
        "cfg_attr" => {
            // the predicate is everything before the first top-level comma
            let mut depth = 0;
            let mut cut = inner.len();
            for (i, c) in inner.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    ',' if depth == 0 => {
                        cut = i;
                        break;
                    }
                    _ => {}
                }
            }
            Some((false, parse_pred(&inner[..cut])?))
        }
        _ => None,
    }
}

fn conj(ctx: &[Pred], p: Pred) -> Pred {
    if ctx.is_empty() {
        p
    } else {
        let mut v = ctx.to_vec();
        v.push(p);
        Pred::All(v)
    }
}

struct Walker<'a> {
    pkg: String,
    root: &'a Path,
    out: CrateCfg,
    seen: BTreeSet<PathBuf>,
}

impl Walker<'_> {
    fn file(&mut self, path: &Path, dir: &Path, ctx: Vec<Pred>) {
        let rp = std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
        if !self.seen.insert(rp.clone()) || !rp.starts_with(self.root) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&rp) else { return };
        self.out.files += 1;
        let sf = SourceFile::parse(&text, syntax::Edition::CURRENT).tree();
        let at = rp.strip_prefix(self.root).unwrap_or(&rp).display().to_string();
        // a file's own inner `#![cfg(P)]` gates the whole file (tokio's tests/*.rs are `#![cfg(feature = "full")]`)
        let mut ctx = ctx;
        for a in sf.attrs() {
            if let Some((is_cfg, p)) = attr_cfg(&a) {
                let w = format!("{at}:1");
                self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(&ctx, p.clone()), at: w.clone() });
                self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(&ctx, Pred::Not(Box::new(p.clone()))), at: w });
                if is_cfg {
                    ctx.push(p);
                }
            }
        }
        self.node(sf.syntax(), dir, &ctx, &at, &text);
    }

    /// Every `cfg(…)` predicate written in a token-tree text (a `macro_rules!` body, a macro call's input): the
    /// `#[cfg(P)]`, `#[cfg_attr(P, …)]` and `cfg!(P)` spellings. A predicate naming a macro metavariable does not
    /// parse and is skipped.
    fn tt_arms(&mut self, tt: &str, ctx: &[Pred], w: &str) {
        let b = tt.as_bytes();
        let mut i = 0;
        while let Some(off) = tt[i..].find("cfg") {
            let j = i + off;
            i = j + 3;
            let prev_ok = j == 0 || !(b[j - 1].is_ascii_alphanumeric() || b[j - 1] == b'_');
            let rest = &tt[i..];
            let rest = rest.strip_prefix("_attr").unwrap_or(rest);
            let rest = rest.strip_prefix('!').unwrap_or(rest).trim_start();
            if !prev_ok || !rest.starts_with('(') {
                continue;
            }
            let mut depth = 0;
            let mut end = None;
            for (k, c) in rest.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(k);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(e) = end else { continue };
            let inner = &rest[1..e];
            // cfg_attr(P, …): the predicate is up to the first top-level comma
            let mut d = 0;
            let mut cut = inner.len();
            for (k, c) in inner.char_indices() {
                match c {
                    '(' => d += 1,
                    ')' => d -= 1,
                    ',' if d == 0 => {
                        cut = k;
                        break;
                    }
                    _ => {}
                }
            }
            if inner[..cut].contains('$') {
                continue;
            }
            if let Some(p) = parse_pred(&inner[..cut]) {
                self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, p.clone()), at: w.to_string() });
                self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, Pred::Not(Box::new(p))), at: w.to_string() });
            }
        }
    }

    fn node(&mut self, n: &syntax::SyntaxNode, dir: &Path, ctx: &[Pred], at: &str, text: &str) {
        for ch in n.children() {
            let mut my = ctx.to_vec();
            let mut gated = false;
            // the node's own cfg attributes
            if let Some(h) = ast::AnyHasAttrs::cast(ch.clone()) {
                for a in h.attrs() {
                    // `#[test]`/`#[bench]` is cfg(test) for the item it marks
                    let test_attr = meta_split(&a).is_some_and(|(n, rest)| (n == "test" || n == "bench") && rest.is_empty());
                    let parsed = if test_attr { Some((true, Pred::Atom("test".into(), None))) } else { attr_cfg(&a) };
                    if let Some((is_cfg, p)) = parsed {
                        let off: usize = a.syntax().text_range().start().into();
                        let line = text[..off.min(text.len())].bytes().filter(|b| *b == b'\n').count() + 1;
                        let w = format!("{at}:{line}");
                        self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, p.clone()), at: w.clone() });
                        // a `#[test]` item has no "absent" arm worth typing (nothing else binds its name)
                        if !test_attr {
                            self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, Pred::Not(Box::new(p.clone()))), at: w });
                        }
                        if is_cfg {
                            my.push(p);
                            gated = true;
                        }
                    }
                }
            }
            if (gated || !ctx.is_empty())
                && let Some(f) = ast::Fn::cast(ch.clone())
                    && let Some(nm) = f.name() {
                        self.out.cfg_names.insert(nm.text().to_string());
                    }
            // cfg!(…) in expressions: both values are arms
            if let Some(mc) = ast::MacroCall::cast(ch.clone()) {
                let name = mc.path().map(|p| p.syntax().text().to_string()).unwrap_or_default();
                if name == "cfg_if" || name.ends_with("::cfg_if") {
                    // `cfg_if! { if #[cfg(A)] { … } else if #[cfg(B)] { … } else { … } }`: each block is an arm
                    // (A; not(A) and B; not(A) and not(B)), and its items are walked as source under that arm, so a
                    // `mod` declared inside one is followed (filetime, getrandom, mio declare their platform modules
                    // this way)
                    if let Some(tt) = mc.token_tree() {
                        let txt = tt.syntax().text().to_string();
                        let off: usize = mc.syntax().text_range().start().into();
                        let line = text[..off.min(text.len())].bytes().filter(|b| *b == b'\n').count() + 1;
                        let w = format!("{at}:{line}:cfg_if");
                        let mut prior: Vec<Pred> = vec![];
                        for (pred, body) in cfg_if_blocks(&txt) {
                            let mut arm: Vec<Pred> = prior.iter().map(|p| Pred::Not(Box::new(p.clone()))).collect();
                            if let Some(p) = &pred {
                                arm.push(p.clone());
                            }
                            let armp = Pred::All(arm.clone());
                            self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(&my, armp.clone()), at: w.clone() });
                            let mut sub = my.clone();
                            sub.push(armp);
                            let sf = SourceFile::parse(&body, syntax::Edition::CURRENT).tree();
                            self.node(sf.syntax(), dir, &sub, &w, &body);
                            match pred {
                                Some(p) => prior.push(p),
                                None => break,
                            }
                        }
                        if !prior.is_empty() {
                            // no `else`: the arm where every condition is false is an arm too
                            let arm = Pred::All(prior.iter().map(|p| Pred::Not(Box::new(p.clone()))).collect());
                            self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(&my, arm), at: w.clone() });
                        }
                    }
                    continue;
                }
                if name == "cfg"
                    && let Some(tt) = mc.token_tree() {
                        let inner = tt.syntax().text().to_string();
                        if let Some(p) = inner.trim().strip_prefix('(').and_then(|s| s.strip_suffix(')')).and_then(parse_pred) {
                            let w = format!("{at}:cfg!");
                            self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, p.clone()), at: w.clone() });
                            self.out.arms.push(Arm { package: self.pkg.clone(), pred: conj(ctx, Pred::Not(Box::new(p))), at: w });
                        }
                    }
            }
            // a macro_rules! body that writes `#[cfg(P)] $item` (tokio's `cfg_rt!`, `cfg_net!`, …): its predicates are
            // arms. An item-position macro CALL's input is walked as source, so a `mod` declared inside one is followed
            // and its own cfgs are collected (the gate the macro adds is the macro body's, already an arm).
            if let Some(mr) = ast::MacroRules::cast(ch.clone()) {
                if let Some(tt) = mr.token_tree() {
                    let w = format!("{at}:macro_rules");
                    self.tt_arms(&tt.syntax().text().to_string(), &my, &w);
                }
                continue;
            }
            if let Some(mc) = ast::MacroCall::cast(ch.clone()) {
                if matches!(n.kind(), syntax::SyntaxKind::SOURCE_FILE | syntax::SyntaxKind::ITEM_LIST | syntax::SyntaxKind::MACRO_ITEMS) {
                    if let Some(tt) = mc.token_tree() {
                        let txt = tt.syntax().text().to_string();
                        let inner = txt.get(1..txt.len().saturating_sub(1)).unwrap_or("").to_string();
                        let w = format!("{at}:macro-call");
                        self.tt_arms(&inner, &my, &w);
                        let sf = SourceFile::parse(&inner, syntax::Edition::CURRENT).tree();
                        self.node(sf.syntax(), dir, &my, &w, &inner);
                    }
                    continue;
                }
                if let Some(tt) = mc.token_tree().filter(|_| mc.path().is_none_or(|p| p.syntax().text() != "cfg")) {
                    let w = format!("{at}:macro-arg");
                    self.tt_arms(&tt.syntax().text().to_string(), &my, &w);
                }
            }
            if let Some(m) = ast::Module::cast(ch.clone()) {
                let name = m.name().map(|n| n.text().to_string()).unwrap_or_default();
                let path_attr = m.attrs().find_map(|a| {
                    let (n, rest) = meta_split(&a)?;
                    if n != "path" {
                        return None;
                    }
                    let v = rest.strip_prefix('=')?.trim();
                    Some(v.strip_prefix('"')?.strip_suffix('"')?.to_string())
                });
                match m.item_list() {
                    Some(il) => {
                        let sub = match &path_attr {
                            Some(p) => dir.join(p),
                            None => dir.join(&name),
                        };
                        self.node(il.syntax(), &sub, &my, at, text);
                    }
                    None => {
                        let cands: Vec<(PathBuf, PathBuf)> = match &path_attr {
                            Some(p) => {
                                let f = dir.join(p);
                                let d = f.parent().map(|x| x.to_path_buf()).unwrap_or(dir.to_path_buf());
                                vec![(f, d)]
                            }
                            None => vec![(dir.join(format!("{name}.rs")), dir.join(&name)), (dir.join(&name).join("mod.rs"), dir.join(&name))],
                        };
                        for (f, d) in cands {
                            if f.is_file() {
                                self.file(&f, &d, my.clone());
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            self.node(&ch, dir, &my, at, text);
        }
    }
}

/// The arms of one package: walk each target root's module tree, following every `mod` regardless of its cfg.
/// `tree` confines the walk: a module file whose realpath is outside the scanned tree is not read (the farm's
/// paths resolve into the tree through its symlinks).
pub fn package_arms(pkg: &str, tree: &Path, roots: &[PathBuf]) -> CrateCfg {
    let root = std::fs::canonicalize(tree).unwrap_or(tree.to_path_buf());
    let mut w = Walker { pkg: pkg.to_string(), root: &root, out: CrateCfg { arms: vec![], cfg_names: BTreeSet::new(), files: 0 }, seen: BTreeSet::new() };
    for r in roots {
        // a crate root's children live beside it (lib.rs, main.rs, mod.rs) -- the root is a "mod.rs-like" file
        let d = r.parent().unwrap_or(&root).to_path_buf();
        w.file(r, &d, vec![]);
    }
    w.out
}

/// Split a `cfg_if!` token tree into (condition, block text) pairs; the trailing `else` block has no condition.
/// When the final block is an `else`, the "all false" arm is that block's (the caller stops).
pub fn cfg_if_blocks(tt: &str) -> Vec<(Option<Pred>, String)> {
    let b: Vec<char> = tt.trim().chars().collect();
    let (mut i, end) = (1usize, b.len().saturating_sub(1)); // inside the outer delimiters
    let mut out = vec![];
    let skip_ws = |i: &mut usize| {
        while *i < end && b[*i].is_whitespace() {
            *i += 1;
        }
    };
    let balanced = |i: &mut usize, open: char, close: char| -> Option<String> {
        if *i >= end || b[*i] != open {
            return None;
        }
        let start = *i + 1;
        let mut depth = 0i32;
        let mut in_str = false;
        while *i < end {
            let c = b[*i];
            if in_str {
                if c == '\\' {
                    *i += 1;
                } else if c == '"' {
                    in_str = false;
                }
            } else if c == '"' {
                in_str = true;
            } else if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    let s: String = b[start..*i].iter().collect();
                    *i += 1;
                    return Some(s);
                }
            }
            *i += 1;
        }
        None
    };
    loop {
        skip_ws(&mut i);
        if i >= end {
            break;
        }
        let rest: String = b[i..end.min(i + 4)].iter().collect();
        if rest.starts_with("else") {
            i += 4;
            skip_ws(&mut i);
        }
        let rest: String = b[i..end.min(i + 2)].iter().collect();
        let mut pred = None;
        if rest == "if" {
            i += 2;
            skip_ws(&mut i);
            if i < end && b[i] == '#' {
                i += 1;
            }
            let Some(attr) = balanced(&mut i, '[', ']') else { break };
            let a = attr.trim();
            let inner = a.strip_prefix("cfg").map(|x| x.trim()).and_then(|x| x.strip_prefix('(')).and_then(|x| x.strip_suffix(')'));
            pred = inner.and_then(parse_pred);
            if pred.is_none() {
                break;
            }
            skip_ws(&mut i);
        }
        let Some(body) = balanced(&mut i, '{', '}') else { break };
        let last = pred.is_none();
        out.push((pred, body));
        if last {
            break;
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ triples
/// Every triple the pinned rustc knows, with its `--print cfg` atoms; cached per toolchain commit.
pub fn triple_table(tc: &Toolchain, cache: &Path) -> Result<Vec<(String, BTreeSet<Atom>)>> {
    let cf = cache.join(format!("targets-{}.json", tc.commit));
    if let Ok(s) = std::fs::read_to_string(&cf)
        && let Ok(v) = serde_json::from_str::<Vec<(String, Vec<String>)>>(&s) {
            return Ok(v.into_iter().map(|(t, a)| (t, a.iter().map(|x| parse_atom(x)).collect())).collect());
        }
    let env = toolchain::child_env(tc, &Default::default());
    let tmp = std::env::temp_dir();
    let tl = toolchain::run_ok(tc, Bin::Rustc, &["--print", "target-list"], &tmp, &env)?;
    let list: Vec<String> = String::from_utf8_lossy(&tl.stdout).lines().map(|l| l.trim().to_string()).filter(|l| toolchain::is_triple(l)).collect();
    let chunks: Vec<Vec<String>> = list.chunks(list.len().div_ceil(4).max(1)).map(|c| c.to_vec()).collect();
    let res: Vec<(String, Vec<String>)> = std::thread::scope(|s| {
        let hs: Vec<_> = chunks
            .iter()
            .map(|ch| {
                let env = env.clone();
                let tmp = tmp.clone();
                s.spawn(move || {
                    ch.iter()
                        .filter_map(|t| {
                            let o = toolchain::run(tc, Bin::Rustc, &["--print", "cfg", "--target", t], &tmp, &env).ok()?;
                            if !o.status.success() {
                                return None;
                            }
                            Some((t.clone(), String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let mut res = res;
    res.sort();
    std::fs::create_dir_all(cache)?;
    std::fs::write(&cf, serde_json::to_string(&res)?)?;
    Ok(res.into_iter().map(|(t, a)| (t, a.iter().map(|x| parse_atom(x)).collect())).collect())
}

pub fn parse_atom(s: &str) -> Atom {
    match s.split_once('=') {
        Some((k, v)) => (k.trim().to_string(), Some(v.trim().trim_matches('"').to_string())),
        None => (s.trim().to_string(), None),
    }
}

pub fn render_atom(a: &Atom) -> String {
    match &a.1 {
        None => a.0.clone(),
        Some(v) => format!("{}=\"{}\"", a.0, v),
    }
}

/// Tier-1 and common tier-2 triples first, so a cover prefers a triple people ship.
const PREFER: &[&str] = &[
    "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin", "i686-unknown-linux-gnu", "x86_64-pc-windows-gnu", "i686-pc-windows-msvc",
    "aarch64-pc-windows-msvc", "x86_64-unknown-linux-musl", "wasm32-unknown-unknown", "wasm32-wasip1",
    "x86_64-unknown-freebsd", "x86_64-unknown-netbsd", "x86_64-unknown-openbsd", "x86_64-unknown-illumos",
    "aarch64-linux-android", "x86_64-linux-android", "aarch64-apple-ios", "armv7-unknown-linux-gnueabihf",
    "riscv64gc-unknown-linux-gnu", "powerpc64le-unknown-linux-gnu", "s390x-unknown-linux-gnu",
    "x86_64-unknown-redox", "x86_64-fortanix-unknown-sgx", "wasm32-unknown-emscripten",
];

// ------------------------------------------------------------------------------------------------ features
/// The features a package has on under a mode, read from its metadata entry (`features` map) as data.
pub fn manifest_features(p: &Value, mode: FeatMode) -> BTreeSet<String> {
    let fm: BTreeMap<String, Vec<String>> = p["features"]
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default())).collect())
        .unwrap_or_default();
    let optional: BTreeSet<String> = p["dependencies"]
        .as_array()
        .map(|a| a.iter().filter(|d| d["optional"].as_bool() == Some(true)).filter_map(|d| d["rename"].as_str().or(d["name"].as_str()).map(String::from)).collect())
        .unwrap_or_default();
    match mode {
        FeatMode::All => {
            let mut s: BTreeSet<String> = fm.keys().cloned().collect();
            // an optional dependency is an implicit feature unless some feature names it with `dep:`
            let dep_named: BTreeSet<String> = fm.values().flatten().filter_map(|x| x.strip_prefix("dep:").map(String::from)).collect();
            s.extend(optional.iter().filter(|o| !dep_named.contains(*o)).cloned());
            s
        }
        FeatMode::NoDefault => BTreeSet::new(),
        FeatMode::Default => {
            let mut on = BTreeSet::new();
            let mut stack = vec!["default".to_string()];
            while let Some(f) = stack.pop() {
                if !fm.contains_key(&f) && !optional.contains(&f) {
                    continue;
                }
                if !on.insert(f.clone()) {
                    continue;
                }
                for x in fm.get(&f).cloned().unwrap_or_default() {
                    if x.starts_with("dep:") {
                        continue;
                    }
                    let head = x.split('/').next().unwrap_or(&x).trim_end_matches('?').to_string();
                    if x.contains('/') {
                        // `dep/feat` turns the optional dep (an implicit feature) on; `dep?/feat` does not
                        if !x.split('/').next().unwrap().ends_with('?') && optional.contains(&head) {
                            stack.push(head);
                        }
                    } else {
                        stack.push(head);
                    }
                }
            }
            on
        }
    }
}

// ------------------------------------------------------------------------------------------------ the cover
pub struct CoverInput<'a> {
    pub arms: &'a [Arm],
    /// package name -> metadata package entry (for its features)
    pub packages: &'a BTreeMap<String, Value>,
    pub table: &'a [(String, BTreeSet<Atom>)],
    pub seeds: &'a [String],
    /// free atoms the tree sets by default (`build.rustflags --cfg`): on in the seed configurations
    pub tree_free: &'a BTreeSet<Atom>,
}

pub struct Cover {
    pub configs: Vec<Config>,
    pub residue: Vec<(Arm, &'static str)>,
    pub arms_total: usize,
    pub arms_distinct: usize,
}

fn config_atoms(base: &BTreeSet<Atom>, free: &BTreeSet<Atom>, feats: &BTreeSet<String>) -> BTreeSet<Atom> {
    let mut s: BTreeSet<Atom> = base.iter().filter(|a| !is_debug_key(&a.0)).cloned().collect();
    s.extend(free.iter().cloned());
    if free.iter().any(|a| a.0 == "debug_assertions") {
        s.insert(("overflow_checks".into(), None));
        s.insert(("ub_checks".into(), None));
    }
    for f in feats {
        s.insert(("feature".into(), Some(f.clone())));
    }
    s
}

pub fn cover(inp: &CoverInput) -> Cover {
    // platform keys: every key any triple sets (minus the debug keys)
    let platform: BTreeSet<String> = inp.table.iter().flat_map(|(_, a)| a.iter().map(|x| x.0.clone())).filter(|k| !is_debug_key(k)).collect();
    // dedupe arms per package
    let mut arms: Vec<Arm> = inp.arms.to_vec();
    arms.sort_by(|a, b| (a.package.as_str(), a.pred.render(), a.at.as_str()).cmp(&(b.package.as_str(), b.pred.render(), b.at.as_str())));
    let mut distinct: Vec<Arm> = vec![];
    for a in arms {
        if distinct.last().is_none_or(|l: &Arm| l.package != a.package || l.pred != a.pred) {
            distinct.push(a);
        }
    }
    // the platform keys these arms mention -> equivalence classes of triples
    let mut mentioned: BTreeSet<String> = BTreeSet::new();
    for a in &distinct {
        let mut s = BTreeSet::new();
        a.pred.atoms(&mut s);
        mentioned.extend(s.into_iter().map(|x| x.0).filter(|k| platform.contains(k)));
    }
    let tmap: BTreeMap<&str, &BTreeSet<Atom>> = inp.table.iter().map(|(t, a)| (t.as_str(), a)).collect();
    let mut order: Vec<&str> = vec![];
    for s in inp.seeds.iter().map(|s| s.as_str()).chain(PREFER.iter().copied()) {
        if tmap.contains_key(s) && !order.contains(&s) {
            order.push(s);
        }
    }
    for (t, _) in inp.table {
        if !order.contains(&t.as_str()) {
            order.push(t);
        }
    }
    let mut classes: Vec<&str> = vec![];
    let mut seen_proj: BTreeSet<Vec<Atom>> = BTreeSet::new();
    for t in &order {
        let proj: Vec<Atom> = tmap[t].iter().filter(|a| mentioned.contains(&a.0)).cloned().collect();
        if seen_proj.insert(proj) || inp.seeds.iter().any(|s| s == t) {
            classes.push(t);
        }
    }
    let feats = |pkg: &str, m: FeatMode| -> BTreeSet<String> { inp.packages.get(pkg).map(|p| manifest_features(p, m)).unwrap_or_default() };
    let sat = |a: &Arm, c: &(String, FeatMode, BTreeSet<Atom>)| -> bool { a.pred.eval(&config_atoms(tmap[c.0.as_str()], &c.2, &feats(&a.package, c.1))) };
    let mut chosen: Vec<(String, FeatMode, BTreeSet<Atom>, &'static str)> = vec![];
    for s in inp.seeds {
        if tmap.contains_key(s.as_str()) && !chosen.iter().any(|c| &c.0 == s) {
            chosen.push((s.clone(), FeatMode::Default, inp.tree_free.clone(), "seed"));
        }
    }
    let mut covered: Vec<bool> = distinct.iter().map(|a| chosen.iter().any(|c| sat(a, &(c.0.clone(), c.1, c.2.clone())))).collect();
    let mut residue = vec![];
    for i in 0..distinct.len() {
        if covered[i] {
            continue;
        }
        let a = &distinct[i];
        let mut fa = BTreeSet::new();
        a.pred.atoms(&mut fa);
        let free_atoms: Vec<Atom> = fa.into_iter().filter(|x| !platform.contains(&x.0) && x.0 != "feature").collect();
        let n = free_atoms.len().min(10);
        let mut subsets: Vec<u32> = (0..(1u32 << n)).collect();
        subsets.sort_by_key(|m| m.count_ones());
        let mut best: Option<((String, FeatMode, BTreeSet<Atom>), usize)> = None;
        for t in &classes {
            for m in [FeatMode::Default, FeatMode::All, FeatMode::NoDefault] {
                for mask in &subsets {
                    let mut fr = inp.tree_free.clone();
                    for (j, at) in free_atoms.iter().take(n).enumerate() {
                        if mask & (1 << j) != 0 {
                            fr.insert(at.clone());
                        } else {
                            fr.remove(at);
                        }
                    }
                    let cand = (t.to_string(), m, fr);
                    if !sat(a, &cand) {
                        continue;
                    }
                    let gain = (i..distinct.len()).filter(|&j| !covered[j] && sat(&distinct[j], &cand)).count();
                    if best.as_ref().is_none_or(|b| gain > b.1) {
                        best = Some((cand, gain));
                    }
                }
            }
        }
        match best {
            Some((c, _)) => {
                for j in i..distinct.len() {
                    if !covered[j] && sat(&distinct[j], &c) {
                        covered[j] = true;
                    }
                }
                chosen.push((c.0, c.1, c.2, "cover"));
            }
            None => {
                // is it unsatisfiable even with every feature combination free? then it is a BOUND residue
                // classify: needs a feature combination no mode gives (R982, the operator's choice); needs a
                // target feature the triple does not enable by default (`-C target-feature`, the operator's
                // choice too, but platform-shaped: reported apart); otherwise BOUND (no real triple, or
                // contradictory) -- the S-C question
                let class = if !logically_sat(a) {
                    // no build of any kind compiles it (`all(test, not(test))`, two `target_arch` values at once):
                    // dead code, not a configuration arm
                    "contradictory"
                } else if feature_free_sat(a, &classes, &tmap, &platform, false) {
                    "feature"
                } else if feature_free_sat(a, &classes, &tmap, &platform, true) {
                    "target-feature"
                } else {
                    "bound"
                };
                residue.push((a.clone(), class));
            }
        }
    }
    let configs = chosen
        .into_iter()
        .map(|(t, m, fr, why)| Config { triple: t, feat: m, free: fr.iter().map(render_atom).collect(), why: why.into() })
        .collect();
    Cover { configs, residue, arms_total: inp.arms.len(), arms_distinct: distinct.len() }
}

/// Single-valued cfg keys: at most one value at a time on any real build.
const SINGLE: &[&str] = &["target_arch", "target_os", "target_env", "target_vendor", "target_endian", "target_pointer_width", "target_abi", "panic"];

/// Is the arm satisfiable by ANY assignment of its atoms (single-valued keys taking one value)?
fn logically_sat(a: &Arm) -> bool {
    let mut fa = BTreeSet::new();
    a.pred.atoms(&mut fa);
    let atoms: Vec<Atom> = fa.into_iter().collect();
    let n = atoms.len().min(18);
    'm: for mask in 0..(1u32 << n) {
        let mut s = BTreeSet::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (j, at) in atoms.iter().take(n).enumerate() {
            if mask & (1 << j) != 0 {
                if SINGLE.contains(&at.0.as_str()) && !seen.insert(at.0.as_str()) {
                    continue 'm;
                }
                s.insert(at.clone());
            }
        }
        if a.pred.eval(&s) {
            return true;
        }
    }
    false
}

/// Is the arm satisfiable when feature atoms are as free as the free atoms (any combination)?
fn feature_free_sat(a: &Arm, classes: &[&str], tmap: &BTreeMap<&str, &BTreeSet<Atom>>, platform: &BTreeSet<String>, tf_free: bool) -> bool {
    let mut fa = BTreeSet::new();
    a.pred.atoms(&mut fa);
    let free: Vec<Atom> = fa.into_iter().filter(|x| !platform.contains(&x.0) || (tf_free && x.0 == "target_feature")).collect();
    let n = free.len().min(14);
    for t in classes {
        for mask in 0..(1u32 << n) {
            let mut s: BTreeSet<Atom> = tmap[t].iter().filter(|x| !is_debug_key(&x.0)).cloned().collect();
            for (j, at) in free.iter().take(n).enumerate() {
                if mask & (1 << j) != 0 {
                    s.insert(at.clone());
                } else if tf_free {
                    s.remove(at);
                }
            }
            if a.pred.eval(&s) {
                return true;
            }
        }
    }
    false
}

pub fn residue_json(r: &[(Arm, &'static str)]) -> Value {
    Value::Array(r.iter().map(|(a, k)| json!({"package": a.package, "arm": a.pred.render(), "at": a.at, "class": k})).collect())
}
