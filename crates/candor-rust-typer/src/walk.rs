//! One configuration's walk: every call site in the MEMBER crates (macro_rules!/builtin expansions included) and
//! the three-valued answer rust-analyzer gives it, with candor's own detectors applied ON TOP of ra (rules 4–7 of
//! rust-real-typer-design §1.4). ra's silence is never read as an answer: a site ra types inside a proc-macro
//! attribute, beside an `{unknown}` type, or through an include candor cannot read is reported NotTyped with the
//! true reason, whatever ra said.
//!
//! Derived from the umbrella's tools/ra-shadow-arm (the R0 instrument); the walk order and the inactive-region
//! attribution (a site in a cfg-disabled fn is never charged to the previous fn) are kept.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hir::{
    AsAssocItem, AssocItemContainer, CallableKind, HasSource, HirDisplay, MacroKind, ModuleDef, ModuleSource,
    PathResolution, Semantics,
};
use ide_db::RootDatabase;
use serde_json::{Value, json};
use syntax::{AstNode, SyntaxNode, TextRange, ast, ast::HasAttrs, ast::HasModuleItem};

pub struct Paths {
    /// realpath of the scanned tree, and of the toolchain's rust-src library dir
    pub tree: String,
    pub sysroot_src: String,
}

impl Paths {
    /// A host-independent spelling of a file: `<rel>` inside the tree, `sysroot:<rel>` in rust-src,
    /// `dep:<name-version>/<rel>` in a registry checkout, else `ext:<path>` (should not occur; counted).
    pub fn norm(&self, p: &str) -> String {
        if let Some(r) = p.strip_prefix(&self.tree).and_then(|r| r.strip_prefix('/')) {
            return r.to_string();
        }
        if let Some(r) = p.strip_prefix(&self.sysroot_src).and_then(|r| r.strip_prefix('/')) {
            return format!("sysroot:{r}");
        }
        if let Some(i) = p.find("/registry/src/") {
            let rest = &p[i + "/registry/src/".len()..];
            if let Some(j) = rest.find('/') {
                return format!("dep:{}", &rest[j + 1..]);
            }
        }
        if let Some(i) = p.find("/git/checkouts/") {
            return format!("git:{}", &p[i + "/git/checkouts/".len()..]);
        }
        format!("ext:{p}")
    }
}

pub struct WalkOut {
    pub sites: Vec<Value>,
    pub decls: Vec<Value>,
    pub open_types: BTreeSet<String>,
    pub tally: BTreeMap<&'static str, u64>,
}

struct Ctx<'a> {
    sema: &'a Semantics<'a, RootDatabase>,
    db: &'a RootDatabase,
    vfs: &'a ra_ap_vfs::Vfs,
    paths: &'a Paths,
    dep_roots: &'a HashSet<ra_ap_vfs::FileId>,
    data_env: &'a BTreeSet<String>,
    cfg_names: &'a BTreeSet<String>,
    deps_full: bool,
    out: WalkOut,
    file: String,
    text: String,
    cur_file: Option<ra_ap_vfs::FileId>,
    fallback: String,
    /// rule 4: original-file ranges of expressions whose type contains `{unknown}` (outermost kept)
    quarantine: Vec<TextRange>,
    /// rule 5: original-file ranges of items under a proc-macro attribute, with the attribute's name
    attr_pm: Vec<(TextRange, String)>,
    adt_open: HashMap<hir::Adt, Option<String>>,
    /// SOUNDNESS R2157 — the member crates that hold an attribute macro on ANY item (`#[pm::x] const K: u8 = 1;`, an `impl`, a
    /// `trait`, a `mod`, an item in a fn body, a file's `#![pm::x]`) or an item-position fn-like proc-macro invocation, with the
    /// first such occurrence. Its expansion may add an `impl` (or an inherent method) for any type of the crate, so every such
    /// type is OPEN as a third-party derive opens its own (rule 5). Filled for every member crate before any site is walked.
    crate_open: HashMap<hir::Crate, String>,
    pm_modules: HashSet<hir::Module>,
    /// the cfg atoms of the crate being walked (from candor's own project file), to evaluate an enclosing cfg
    crate_atoms: BTreeSet<crate::cover::Atom>,
    ordinal: HashMap<(String, u32, u32, &'static str), u32>,
}

fn tick(t: &mut BTreeMap<&'static str, u64>, k: &'static str) {
    *t.entry(k).or_insert(0) += 1;
}

pub fn origin_of(db: &RootDatabase, dep_roots: &HashSet<ra_ap_vfs::FileId>, k: hir::Crate) -> &'static str {
    let o = k.origin(db);
    if o.is_lang() {
        "sysroot"
    } else if dep_roots.contains(&k.root_file(db)) || !o.is_local() {
        "dep"
    } else {
        "member"
    }
}

fn fn_path(db: &RootDatabase, f: hir::Function) -> (String, &'static str) {
    let m = f.module(db);
    let krate = m.krate(db);
    let dt = krate.to_display_target(db);
    let mut segs: Vec<String> = vec![krate.display_name(db).map(|n| n.to_string()).unwrap_or_else(|| "?".into())];
    let mut mods = m.path_to_root(db);
    mods.reverse();
    for md in mods.iter() {
        if let Some(n) = md.name(db) {
            segs.push(n.as_str().to_string());
        }
    }
    let kind = match f.as_assoc_item(db).map(|a| a.container(db)) {
        Some(AssocItemContainer::Trait(t)) => {
            segs.push(format!("<dyn {}>", t.name(db).as_str()));
            "trait_decl"
        }
        Some(AssocItemContainer::Impl(i)) => {
            let st = i.self_ty(db).display(db, dt).to_string();
            match i.trait_(db) {
                Some(tr) => {
                    segs.push(format!("<{} as {}>", st, tr.name(db).as_str()));
                    "trait_impl"
                }
                None => {
                    segs.push(format!("<{st}>"));
                    "inherent"
                }
            }
        }
        None => "free",
    };
    segs.push(f.name(db).as_str().to_string());
    (segs.join("::"), kind)
}

/// A type no caller can choose: no unknown part, no generic parameter (a trait body's `Self` is one), no `dyn` and no
/// `impl Trait`. Only such a Self makes a trait's provided method the body that runs.
fn concrete(db: &RootDatabase, t: &hir::Type<'_>) -> bool {
    let t = t.strip_references();
    !t.contains_unknown() && t.generic_params(db).is_empty() && t.as_dyn_trait().is_none() && t.as_impl_traits(db).is_none()
}

/// `krate::module::Name` of a type's definition.
fn adt_path(db: &RootDatabase, a: hir::Adt) -> String {
    let m = a.module(db);
    let mut segs: Vec<String> = vec![m.krate(db).display_name(db).map(|n| n.to_string()).unwrap_or_else(|| "?".into())];
    let mut mods = m.path_to_root(db);
    mods.reverse();
    for md in mods {
        if let Some(n) = md.name(db) {
            segs.push(n.as_str().to_string());
        }
    }
    segs.push(a.name(db).as_str().to_string());
    segs.join("::")
}

fn has_cfg_ancestor(n: &SyntaxNode) -> bool {
    n.ancestors().any(|a| {
        ast::AnyHasAttrs::cast(a).is_some_and(|h| h.attrs().any(|at| is_cfg_attr(&at)))
    })
}

/// `#[cfg(…)]`, by its text: in this syntax version a cfg attribute is a `CfgMeta` with a `cfg` KEYWORD and no
/// `Path`, so `attr.path()` is None for it (measured: a path test never matched).
fn is_cfg_attr(at: &ast::Attr) -> bool {
    crate::cover::meta_split(at).is_some_and(|(n, _)| n == "cfg")
}


impl<'a> Ctx<'a> {
    fn range_key(&self, node: &SyntaxNode) -> (String, TextRange, bool) {
        let r = self.sema.original_range(node);
        let here = Some(r.file_id.file_id(self.db)) == self.cur_file;
        let f = if here { self.file.clone() } else { self.paths.norm(&self.vfs.file_path(r.file_id.file_id(self.db)).to_string()) };
        (f, r.range, here)
    }

    fn at(&self, node: &SyntaxNode) -> String {
        let (f, r, _) = self.range_key(node);
        format!("{}:{}-{}", f, u32::from(r.start()), u32::from(r.end()))
    }

    fn caller_of(&self, node: &SyntaxNode) -> String {
        for a in node.ancestors() {
            if let Some(f) = ast::Fn::cast(a.clone()) {
                return match self.sema.to_fn_def(&f) {
                    Some(_) => self.at(f.syntax()),
                    None => "<inactive>".into(),
                };
            }
        }
        self.fallback.clone()
    }

    fn contained(v: &[TextRange], r: TextRange) -> bool {
        v.iter().any(|q| q.contains_range(r))
    }

    fn emit(&mut self, node: &SyntaxNode, form: &'static str, in_macro: bool, binding: Value) {
        let (f, r, here) = self.range_key(node);
        let caller = self.caller_of(node);
        let k = (f.clone(), u32::from(r.start()), u32::from(r.end()), form);
        let n = self.ordinal.entry(k).or_insert(0);
        let ord = *n;
        *n += 1;
        let mut b = binding;
        // rule 5 (attribute) and rule 4 (quarantine) override whatever ra answered, in that order
        if here && b["r"] != "not-typed" {
            if let Some((_, name)) = self.attr_pm.iter().find(|(q, _)| q.contains_range(r)) {
                b = json!({"r": "not-typed", "why": "ProcMacro", "kind": "Attr", "detail": name, "ra": b});
            } else if Self::contained(&self.quarantine, r) {
                b = json!({"r": "not-typed", "why": "InferenceError", "detail": format!("{}", u32::from(r.start())), "ra": b});
            }
        }
        tick(&mut self.out.tally, if b["r"] == "resolved" { "resolved" } else if b["r"] == "not-typed" { "not_typed" } else { "compiled_no_ref" });
        self.out.sites.push(json!({"file": f, "start": u32::from(r.start()), "end": u32::from(r.end()), "form": form, "n": ord,
            "macro": in_macro, "caller": caller, "b": b}));
    }

    fn not_typed(why: &str, detail: impl Into<String>) -> Value {
        json!({"r": "not-typed", "why": why, "detail": detail.into()})
    }

    fn callee_at(&self, f: hir::Function) -> String {
        match f.source(self.db) {
            Some(src) => {
                let fr = src.syntax().original_file_range_rooted(self.db);
                let p = self.vfs.file_path(fr.file_id.file_id(self.db)).to_string();
                format!("{}:{}-{}", self.paths.norm(&p), u32::from(fr.range.start()), u32::from(fr.range.end()))
            }
            None => "<no-source>".into(),
        }
    }

    fn callee_cfg(&self, f: hir::Function) -> bool {
        // rule 2(a), syntactic: the callee or an enclosing item (impl, mod, trait) carries a cfg attribute
        match self.sema.source(f) {
            Some(src) => has_cfg_ancestor(src.value.syntax()),
            None => false,
        }
    }

    /// rule 5, derive and attribute, on the ADT itself: an uncurated derive (anything ra does not resolve to a builtin derive), or
    /// an attribute macro, written on the type directly OR under `#[cfg_attr(pred, ..)]` at any depth (SOUNDNESS R2157: both were
    /// invisible here, the derive because only a literal `derive` path was read, the attribute because only derives were). A
    /// `cfg_attr` whose predicate is FALSE in this crate's configuration applies nothing; one it cannot evaluate counts. Then the
    /// crate-wide opening (`crate_open`). Curated macros are NOT exempted here: the answer names the macro and its defining
    /// crate, and the curated model (candor-scan `t2p_model`, keyed on the lock-resolved package) is the consumer's to apply.
    fn adt_open(&mut self, adt: hir::Adt) -> Option<String> {
        if let Some(v) = self.adt_open.get(&adt) {
            return v.clone();
        }
        let name = adt.name(self.db).as_str().to_string();
        let mut res = None;
        // the sysroot is written with no proc macro; its internal attributes (`#[rustc_pub_transparent]` on `Pin`) resolve to
        // nothing in ra and must not read as one (measured: the fh3b hand-off's `.await` on a `Pin`). Its derives are still read.
        let sysroot = origin_of(self.db, self.dep_roots, adt.module(self.db).krate(self.db)) == "sysroot";
        if let Some(src) = self.sema.source(adt) {
            for at in src.value.attrs() {
                let Some(m) = at.meta() else { continue };
                let r = if sysroot { self.meta_derive_only(&m) } else { self.meta_opens(&at, &m) };
                if let Some(r) = r {
                    res = Some(format!("{name}:{r}"));
                    break;
                }
            }
        }
        if res.is_none()
            && let Some(o) = self.crate_open.get(&adt.module(self.db).krate(self.db))
        {
            res = Some(format!("{name}:crate:{o}"));
        }
        if let Some(r) = &res {
            self.out.open_types.insert(r.clone());
        }
        self.adt_open.insert(adt, res.clone());
        res
    }

    /// One attribute body on an ADT: the reason it opens the type, if it does (`derive(pm::Loud)` → `pm::Loud`, an attribute
    /// macro → `attr:pm::loudify`), recursing through `cfg_attr`.
    fn meta_opens(&self, at: &ast::Attr, m: &ast::Meta) -> Option<String> {
        match m {
            ast::Meta::CfgAttrMeta(c) => {
                if !self.cfg_attr_applies(c) {
                    return None;
                }
                c.metas().find_map(|x| self.meta_opens(at, &x))
            }
            ast::Meta::TokenTreeMeta(t) if t.path().is_some_and(|p| p.syntax().text() == "derive") => {
                let tt = t.token_tree().map(|x| x.syntax().text().to_string()).unwrap_or_default();
                let names: Vec<String> = tt.trim_matches(|c| c == '(' || c == ')').split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                let resolved = self.sema.resolve_derive_macro(m);
                for (i, nm) in names.iter().enumerate() {
                    let kind = resolved.as_ref().and_then(|v| v.get(i).cloned().flatten()).map(|mc| mc.kind(self.db));
                    if !matches!(kind, Some(MacroKind::DeriveBuiltIn)) {
                        return Some(nm.clone());
                    }
                }
                None
            }
            _ => self.meta_attr_macro(at, m).map(|n| format!("attr:{n}")),
        }
    }

    /// `meta_opens` restricted to derives (direct or under `cfg_attr`): the reading for a sysroot type.
    fn meta_derive_only(&self, m: &ast::Meta) -> Option<String> {
        match m {
            ast::Meta::CfgAttrMeta(c) if self.cfg_attr_applies(c) => c.metas().find_map(|x| self.meta_derive_only(&x)),
            ast::Meta::TokenTreeMeta(t) if t.path().is_some_and(|p| p.syntax().text() == "derive") => {
                let at = m.syntax().ancestors().find_map(ast::Attr::cast)?;
                self.meta_opens(&at, m)
            }
            _ => None,
        }
    }

    /// Does `#[cfg_attr(pred, ..)]` apply in this crate's configuration? Unevaluable counts as applying (the safe direction).
    fn cfg_attr_applies(&self, c: &ast::CfgAttrMeta) -> bool {
        let pred = c.cfg_predicate().map(|p| p.syntax().text().to_string()).unwrap_or_default();
        !matches!(crate::cover::parse_pred(&pred), Some(p) if !p.eval(&self.crate_atoms))
    }

    /// rule 5's attribute classification of ONE attribute body (not a derive, which `meta_opens` reads): the macro's name when
    /// it resolves to an attribute proc macro, or to nothing at all (safe direction), unless it is a derive HELPER of the item;
    /// builtins and tool attributes are no macros. Under `cfg_attr` the inner bodies are classified the same way (R2157).
    fn meta_attr_macro(&self, at: &ast::Attr, m: &ast::Meta) -> Option<String> {
        let path = match m {
            ast::Meta::CfgAttrMeta(c) => {
                if !self.cfg_attr_applies(c) {
                    return None;
                }
                return c.metas().find_map(|x| self.meta_attr_macro(at, &x));
            }
            ast::Meta::PathMeta(p) => p.path()?,
            ast::Meta::TokenTreeMeta(t) => t.path()?,
            // `#[cfg(..)]`, `#[unsafe(..)]`, and a key-value attribute (rustc hands no proc macro a `#[x = y]`) are no macros
            _ => return None,
        };
        let text = path.syntax().text().to_string();
        if text == "derive" {
            return None;
        }
        let res = self.sema.resolve_path(&path).or_else(|| self.sema.scope(at.syntax()).and_then(|sc| sc.speculative_resolve(&path)));
        match res {
            Some(PathResolution::BuiltinAttr(_)) | Some(PathResolution::ToolModule(_)) | Some(PathResolution::DeriveHelper(_)) => None,
            Some(PathResolution::Def(ModuleDef::Macro(mc))) => match mc.kind(self.db) {
                MacroKind::Attr => Some(match mc.module(self.db).krate(self.db).display_name(self.db) {
                    Some(k) => format!("{text}@{k}"),
                    None => text,
                }),
                _ => None,
            },
            Some(_) => None,
            None => {
                // a compiler-internal `#[rustc_*]` attribute is no macro (the default arm's `t2p_attr_macro` excludes it too)
                if self.is_derive_helper(at, &path) || text.starts_with("rustc_") {
                    None
                } else {
                    Some(format!("unresolved:{text}"))
                }
            }
        }
    }

    /// A one-segment attribute a derive on the same ADT declares as its helper (ra's `derive_helper` reads only an attribute's
    /// own path, so a helper under `cfg_attr` is asked by name against the ADT's helpers in scope).
    fn is_derive_helper(&self, at: &ast::Attr, path: &ast::Path) -> bool {
        if self.sema.derive_helper(at).is_some() {
            return true;
        }
        let Some(nm) = path.as_single_name_ref().map(|n| n.text().to_string()) else { return false };
        let Some(adt) = at.syntax().parent().and_then(ast::Adt::cast) else { return false };
        self.sema.derive_helpers_in_scope(&adt).is_some_and(|v| v.iter().any(|(h, _)| h.as_str() == nm))
    }

    /// Every attribute macro on `h` (its own attributes; for a source file, its inner `#![..]` ones), by `meta_attr_macro`.
    fn attr_macros(&self, h: &impl ast::HasAttrs) -> Vec<String> {
        h.attrs().filter_map(|at| at.meta().and_then(|m| self.meta_attr_macro(&at, &m))).collect()
    }

    /// The attribute macros an ITEM receives: its own outer attributes, and the inner `#![..]` ones written inside an inline
    /// `mod { .. }` or a fn body, which decorate the same item (R2162's inline spelling, `t2p_encx_inbody_e`).
    fn item_attr_macros(&self, item: &ast::Item) -> Vec<String> {
        let mut v = ast::AnyHasAttrs::cast(item.syntax().clone()).map(|h| self.attr_macros(&h)).unwrap_or_default();
        match item {
            ast::Item::Module(m) => {
                if let Some(il) = m.item_list() {
                    v.extend(self.attr_macros(&il));
                }
            }
            ast::Item::Fn(f) => {
                if let Some(sl) = f.body().and_then(|b| b.stmt_list()) {
                    v.extend(self.attr_macros(&sl));
                }
            }
            _ => {}
        }
        v
    }

    /// Is module `m` (or a module enclosing it) declared under a `#[cfg(..)]` this configuration switches off? Read at each
    /// `mod` DECLARATION, which for an out-of-line module sits in its parent's file.
    fn module_cfg_off(&self, m: hir::Module) -> bool {
        let mut cur = Some(m);
        while let Some(x) = cur {
            if let Some(d) = x.declaration_source(self.db)
                && self.cfg_off(d.value.syntax())
            {
                return true;
            }
            cur = x.parent(self.db);
        }
        false
    }

    /// Is `n` switched off by an enclosing `#[cfg(..)]` that is FALSE in this crate's configuration?
    fn cfg_off(&self, n: &SyntaxNode) -> bool {
        n.ancestors().any(|a| {
            ast::AnyHasAttrs::cast(a).is_some_and(|h| {
                h.attrs().any(|at| {
                    if !is_cfg_attr(&at) {
                        return false;
                    }
                    let text = crate::cover::meta_split(&at).map(|x| x.1).unwrap_or_default();
                    let inner = text.trim().strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or("");
                    matches!(crate::cover::parse_pred(inner), Some(p) if !p.eval(&self.crate_atoms))
                })
            })
        })
    }

    /// SOUNDNESS R2157 — the pre-pass over one member file: the crate-wide opening's evidence (the first attribute macro on any
    /// item at any depth, or on the file itself, or item-position fn-like proc-macro invocation, that the configuration compiles)
    /// into `crate_open`, and every module whose NAMESPACE a proc macro may extend (`pm_modules`: the module of an item carrying an
    /// uncurated derive or an attribute macro, or of an item-position invocation; an attributed `mod` and its parent).
    fn prepass(&mut self, root: &SyntaxNode, krate: hir::Crate) {
        let mut first: Option<String> = None;
        if let Some(sf) = ast::SourceFile::cast(root.clone())
            && let Some(n) = self.attr_macros(&sf).into_iter().next()
        {
            first = Some(format!("#![{n}]"));
            if let Some(m) = self.sema.scope(root).map(|s| s.module()) {
                self.pm_modules.insert(m);
                if let Some(pm) = m.parent(self.db) {
                    self.pm_modules.insert(pm);
                }
            }
        }
        for node in root.descendants() {
            let Some(item) = ast::Item::cast(node.clone()) else { continue };
            if self.cfg_off(&node) {
                continue;
            }
            let mut hit: Option<String> = None;
            let mut opener = false;
            if let ast::Item::MacroCall(mc) = &item
                && self.sema.resolve_macro_call(mc).is_some_and(|m| m.kind(self.db) == MacroKind::ProcMacro)
            {
                hit = Some(format!("{}!", mc.path().map(|p| p.syntax().text().to_string()).unwrap_or_default()));
                opener = true;
            }
            if hit.is_none()
                && let Some(n) = self.item_attr_macros(&item).into_iter().next()
            {
                hit = Some(n);
                opener = true;
                if let ast::Item::Module(md) = &item
                    && let Some(m) = self.sema.to_module_def(md)
                {
                    self.pm_modules.insert(m);
                }
            }
            if hit.is_none()
                && let Some(adt) = ast::Adt::cast(node.clone())
            {
                hit = adt.attrs().find_map(|at| at.meta().and_then(|m| self.meta_opens(&at, &m)));
            }
            if let Some(h) = hit {
                if let Some(m) = self.sema.scope(&node).map(|s| s.module()) {
                    self.pm_modules.insert(m);
                }
                if opener && first.is_none() {
                    first = Some(h);
                }
            }
        }
        if let Some(f) = first {
            self.crate_open.entry(krate).or_insert_with(|| {
                tick(&mut self.out.tally, "crate_open");
                f
            });
        }
    }

    /// A path ra resolves to NOTHING whose namespace a proc macro may extend: the module it names (`m::f` with `m` attributed,
    /// `pclib::pc_boom` with an item-position invocation in that crate's root), the module the call sits in, a glob it is under, or
    /// a block holding a statement-position fn-like proc macro (whose expansion may define the name, `mkw_stmt!(); hidden()`). The
    /// true reason for the miss is the macro (R1805's shape; the typer said `Unresolved`).
    fn namespace_open(&self, node: &SyntaxNode, path: &ast::Path) -> Option<String> {
        if let Some(q) = path.qualifier() {
            return match self.sema.resolve_path(&q) {
                Some(PathResolution::Def(ModuleDef::Module(m))) if self.pm_modules.contains(&m) => Some(format!("module:{}", q.syntax().text())),
                _ => None,
            };
        }
        if let Some(m) = self.sema.scope(node).map(|s| s.module())
            && self.pm_modules.contains(&m)
        {
            return Some("module:self".into());
        }
        if let Some(g) = self.glob_open(node, path) {
            return Some(g);
        }
        for anc in node.ancestors() {
            let Some(sl) = ast::StmtList::cast(anc) else { continue };
            for d in sl.syntax().descendants().filter_map(ast::MacroCall::cast) {
                if self.sema.resolve_macro_call(&d).is_some_and(|m| m.kind(self.db) == MacroKind::ProcMacro) {
                    return Some(format!("block:{}!", d.path().map(|p| p.syntax().text().to_string()).unwrap_or_default()));
                }
            }
        }
        None
    }

    /// SOUNDNESS R2157 (R2146/R2150's shape in the typer) — a ONE-segment path under a glob import (`use crate::m::*;` in an
    /// enclosing block or the module) whose source module a proc macro may extend: the macro's item of that name would shadow
    /// whatever ra bound (an outer `use other::g;`, a prelude name), so ra's answer is not believed. Returns the glob.
    fn glob_open(&self, node: &SyntaxNode, path: &ast::Path) -> Option<String> {
        if path.qualifier().is_some() || self.pm_modules.is_empty() {
            return None;
        }
        for anc in node.ancestors() {
            let uses: Vec<ast::Use> = if let Some(b) = ast::StmtList::cast(anc.clone()) {
                b.statements().filter_map(|st| match st {
                    ast::Stmt::Item(ast::Item::Use(u)) => Some(u),
                    _ => None,
                }).collect()
            } else if let Some(il) = ast::ItemList::cast(anc.clone()) {
                il.items().filter_map(|it| if let ast::Item::Use(u) = it { Some(u) } else { None }).collect()
            } else if let Some(sf) = ast::SourceFile::cast(anc.clone()) {
                sf.items().filter_map(|it| if let ast::Item::Use(u) = it { Some(u) } else { None }).collect()
            } else {
                continue;
            };
            for u in uses {
                let Some(t) = u.use_tree() else { continue };
                for ut in t.syntax().descendants().filter_map(ast::UseTree::cast) {
                    if ut.star_token().is_none() {
                        continue;
                    }
                    let Some(p) = ut.path() else { continue };
                    let m = match self.sema.resolve_path(&p) {
                        Some(PathResolution::Def(ModuleDef::Module(m))) => m,
                        Some(PathResolution::Def(ModuleDef::Adt(a))) => a.module(self.db),
                        _ => continue,
                    };
                    if self.pm_modules.contains(&m) {
                        return Some(format!("glob:{}", ut.syntax().text()));
                    }
                }
            }
        }
        None
    }

    fn open_of_expr(&mut self, e: &ast::Expr) -> Option<String> {
        let t = self.sema.type_of_expr(e)?.original.strip_references();
        let adt = t.as_adt()?;
        self.adt_open(adt)
    }

    /// The open type a path call is QUALIFIED by (`A::go`, `<A as Go>::go`): the qualifier's own resolution to an ADT.
    fn qualifier_open(&mut self, p: &ast::Path) -> Option<String> {
        let q = p.qualifier()?;
        let adt = match self.sema.resolve_path(&q)? {
            PathResolution::Def(ModuleDef::Adt(a)) => a,
            PathResolution::SelfType(i) => i.self_ty(self.db).as_adt()?,
            _ => {
                // `<A as Go>`: the qualifier's type anchor
                let ty = q.segment()?.type_anchor()?.ty()?;
                self.sema.resolve_type(&ty)?.strip_references().as_adt()?
            }
        };
        self.adt_open(adt)
    }

    fn resolved(&mut self, f: hir::Function, gs: Option<hir::GenericSubstitution<'a>>, in_macro: bool, open: Option<String>, self_ty: Option<hir::Type<'a>>) -> Value {
        let (p, kind) = fn_path(self.db, f);
        let krate = f.module(self.db).krate(self.db);
        let origin = origin_of(self.db, self.dep_roots, krate);
        let dt = krate.to_display_target(self.db);
        let mut self_ty = self_ty;
        let subst = match gs {
            Some(g) => {
                let ts = g.types(self.db);
                if self_ty.is_none() {
                    self_ty = ts.iter().find(|(n, _)| n.as_str() == "Self").map(|(_, t)| t.clone());
                }
                Value::Array(ts.into_iter().map(|(n, t)| json!([n.as_str(), t.strip_references().display(self.db, dt).to_string()])).collect())
            }
            None => Value::Null,
        };
        let bodiless = !f.has_body(self.db);
        let target_kind = if bodiless { "Bodiless" } else if origin == "member" { "Local" } else { "DepSource" };
        let name = f.name(self.db).as_str().to_string();
        let cfgdep = self.callee_cfg(f) || self.cfg_names.contains(&name);
        if let Some(o) = open {
            // rule 5, derive: a receiver whose type an uncurated derive generated code for -> only a WRITTEN inherent
            // method is believed; a trait method or a method ra found in a macro expansion is not
            let written_inherent = kind == "inherent" && f.source(self.db).is_some_and(|s| !s.file_id.is_macro());
            if !written_inherent {
                return json!({"r": "not-typed", "why": "ProcMacro", "kind": "DeriveOpenType", "detail": o,
                    "ra": {"r": "resolved", "callee": p, "kind": kind}});
            }
        }
        let mut b = json!({"r": "resolved", "callee": p, "kind": kind, "callee_at": self.callee_at(f), "target_kind": target_kind,
            "origin": origin, "subst": subst, "in_expansion": in_macro, "impl_set_closed": kind != "trait_decl",
            "config_dependent": cfgdep});
        // T2a's join (candor-scan `typer.rs`): the impl's self type AS WRITTEN, for the dependency key candor's own
        // scan of that crate gives the unit (ra prints the canonical type: `NonZero<i16>` where the source says
        // `NonZeroI16`), and, for a trait member, whether the call's Self is a CONCRETE type, which is the only case
        // where the trait's provided body is the one that runs (a generic or `dyn` Self is dispatch, T4's)
        if let Some(st) = self.self_src(f) {
            b["self_src"] = json!(st);
        }
        if kind == "trait_decl" {
            b["self_concrete"] = json!(self_ty.as_ref().is_some_and(|t| concrete(self.db, t)));
        }
        // …and the DEFINING path of the type the member runs on (`std::process::ExitStatus`), which is how a classifier
        // names a method sink; ra's own path names the impl's module instead (`std::os::unix::process::<ExitStatus as
        // ExitStatusExt>::from_raw`), a spelling a module-prefix rule over-charges (measured: cfgtwin l3g_glob_process_q)
        let adt = match f.as_assoc_item(self.db).map(|a| a.container(self.db)) {
            Some(AssocItemContainer::Impl(i)) => i.self_ty(self.db).strip_references().as_adt(),
            Some(AssocItemContainer::Trait(_)) => self_ty.as_ref().filter(|t| concrete(self.db, t)).and_then(|t| t.strip_references().as_adt()),
            None => None,
        };
        if let Some(a) = adt {
            b["self_path"] = json!(adt_path(self.db, a));
        }
        b
    }

    fn self_src(&self, f: hir::Function) -> Option<String> {
        let src = self.sema.source(f)?;
        let imp = src.value.syntax().ancestors().find_map(ast::Impl::cast)?;
        Some(imp.self_ty()?.syntax().text().to_string())
    }

    /// A site whose enclosing fn has NO definition in ra. That is cfg-inactive only when a cfg attribute encloses it.
    /// ra also gives no def to a fn under an attribute proc macro it could not expand (measured: tokio's
    /// `#[tokio::test]` fns, 6,301 sites of tokio's tests read as inactive in every configuration): such a site is
    /// ProcMacro(Attr), and one with neither a cfg nor a recorded attribute is Unresolved, never InactiveCfg.
    fn no_def(&self, node: &SyntaxNode) -> Value {
        // InactiveCfg only when an enclosing cfg is FALSE in this crate's configuration; a cfg that holds (or no
        // cfg at all) means ra had another reason to give the fn no definition
        for a in node.ancestors() {
            let Some(h) = ast::AnyHasAttrs::cast(a) else { continue };
            for at in h.attrs() {
                // `#[test]` / `#[bench]` compile only under cfg(test): the builtin strips the item otherwise
                let name = crate::cover::meta_split(&at).map(|x| x.0).unwrap_or_default();
                if (name == "test" || name == "bench") && !self.crate_atoms.contains(&("test".to_string(), None)) {
                    return Self::not_typed("InactiveCfg", "(test) [#[test]]");
                }
                if !is_cfg_attr(&at) {
                    continue;
                }
                let text = crate::cover::meta_split(&at).map(|x| x.1).unwrap_or_default();
                let inner = text.trim().strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or("");
                match crate::cover::parse_pred(inner) {
                    Some(p) if p.eval(&self.crate_atoms) => {}
                    Some(_) => return Self::not_typed("InactiveCfg", text),
                    None => return Self::not_typed("InactiveCfg", format!("unevaluated:{text}")),
                }
            }
        }
        let (_, r, _) = self.range_key(node);
        if let Some((_, name)) = self.attr_pm.iter().find(|(q, _)| q.contains_range(r)) {
            return json!({"r": "not-typed", "why": "ProcMacro", "kind": "Attr", "detail": name});
        }
        Self::not_typed("Unresolved", "enclosing fn has no definition")
    }

    /// The text of the first `#[cfg(..)]` on an ancestor of `node` INSIDE its fn (a statement, expression, local item or
    /// block) that is false, or not evaluable, in this crate's configuration. The fn itself and everything outside it
    /// are `no_def`'s (an inactive fn has no definition at all).
    fn inactive_statement(&self, node: &SyntaxNode) -> Option<String> {
        // the node ITSELF first: an outer attribute on an expression statement attaches to its outermost expression
        // (`#[cfg(..)] f().unwrap();` puts the cfg on the method call)
        for a in node.ancestors() {
            if ast::Fn::can_cast(a.kind()) {
                return None;
            }
            let Some(h) = ast::AnyHasAttrs::cast(a) else { continue };
            for at in h.attrs() {
                if !is_cfg_attr(&at) {
                    continue;
                }
                let text = crate::cover::meta_split(&at).map(|x| x.1).unwrap_or_default();
                let inner = text.trim().strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or("");
                match crate::cover::parse_pred(inner) {
                    Some(p) if p.eval(&self.crate_atoms) => {}
                    Some(_) => return Some(text),
                    None => return Some(format!("unevaluated:{text}")),
                }
            }
        }
        None
    }

    fn unresolved(&self, node: &SyntaxNode, in_macro: bool, what: &str) -> Value {
        if !in_macro && self.caller_of(node) == "<inactive>" {
            return self.no_def(node);
        }
        if !self.deps_full {
            return Self::not_typed("DepMissing", format!("{what}; deps not full"));
        }
        Self::not_typed("Unresolved", what)
    }

    /// rule 5, attribute: an item carrying an attribute that resolves to a proc macro, or to nothing at all, is
    /// recorded (safe direction: an unresolved non-builtin attribute is disclosed as a proc-macro attribute).
    /// Builtins, tool attributes and derive helpers declared by a derive on the same item are not macros. An attribute under
    /// `#[cfg_attr(pred, ..)]` whose predicate holds (or cannot be evaluated) is read the same way (SOUNDNESS R2157).
    fn scan_item_attrs(&mut self, item: &ast::Item) {
        for name in self.item_attr_macros(item) {
            let r = self.sema.original_range(item.syntax());
            if Some(r.file_id.file_id(self.db)) == self.cur_file {
                self.attr_pm.push((r.range, name.clone()));
                tick(&mut self.out.tally, "attr_proc_macro_items");
            }
        }
    }

    fn check_quarantine(&mut self, e: &ast::Expr) {
        let Some(ti) = self.sema.type_of_expr(e) else { return };
        if ti.original.contains_unknown() || ti.adjusted.as_ref().is_some_and(|t| t.contains_unknown()) {
            let (_, r, here) = self.range_key(e.syntax());
            if here && !Self::contained(&self.quarantine, r) {
                self.quarantine.retain(|q| !r.contains_range(*q));
                self.quarantine.push(r);
            }
        }
    }

    fn macro_site(&mut self, node: &SyntaxNode, mac: &ast::MacroCall, in_macro: bool) -> bool {
        // rules 6 and 7, syntactic, BEFORE ra's expansion is believed
        let name = mac.path().and_then(|p| p.segment()).map(|s| s.syntax().text().to_string()).unwrap_or_default();
        let tt = mac.token_tree().map(|t| t.syntax().text().to_string()).unwrap_or_default();
        if tt.contains("OUT_DIR") {
            self.emit(node, "macro", in_macro, Self::not_typed("BuildScriptOutput", "OUT_DIR"));
            return true;
        }
        if matches!(name.as_str(), "env") {
            let var = tt.trim_matches(|c| c == '(' || c == ')').split(',').next().unwrap_or("").trim().trim_matches('"').to_string();
            if !var.is_empty() && !self.data_env.contains(&var) && !var.starts_with("CARGO_") {
                self.emit(node, "macro", in_macro, Self::not_typed("BuildScriptOutput", format!("env:{var}")));
                return true;
            }
        }
        if matches!(name.as_str(), "include" | "include_str" | "include_bytes") {
            let lit = tt.trim_matches(|c| c == '(' || c == ')').trim().trim_matches('"').to_string();
            // relative to the including file; outside the scanned tree (absolute, or `..` past the root) is unreadable
            let escapes = if lit.starts_with('/') || lit.starts_with('\\') || lit.contains(':') {
                true
            } else {
                let base = std::path::Path::new(&self.paths.tree).join(&self.file);
                let mut p = base.parent().map(|d| d.to_path_buf()).unwrap_or_default();
                for c in std::path::Path::new(&lit).components() {
                    match c {
                        std::path::Component::ParentDir => {
                            p.pop();
                        }
                        std::path::Component::Normal(x) => p.push(x),
                        _ => {}
                    }
                }
                !p.starts_with(&self.paths.tree) || self.file.starts_with("sysroot:") || self.file.starts_with("dep:")
            };
            if escapes {
                self.emit(node, "macro", in_macro, Self::not_typed("SourceUnreadable", lit));
                return true;
            }
        }
        false
    }

    fn walk(&mut self, root: &SyntaxNode, in_macro: bool, depth: u32) {
        let mut it = root.preorder();
        while let Some(ev) = it.next() {
            let syntax::WalkEvent::Enter(node) = ev else { continue };
            if let Some(item) = ast::Item::cast(node.clone()) {
                if !in_macro {
                    self.scan_item_attrs(&item);
                }
                if let ast::Item::Fn(f) = &item
                    && let Some(d) = self.sema.to_fn_def(f) {
                        let at = self.at(f.syntax());
                        let attr = self.attr_pm.iter().find(|(q, _)| q.contains_range(self.sema.original_range(f.syntax()).range)).map(|x| x.1.clone());
                        self.out.decls.push(json!({"at": at, "path": fn_path(self.db, d).0, "macro": in_macro, "attr_proc_macro": attr}));
                    }
            }
            if let Some(e) = ast::Expr::cast(node.clone())
                && !matches!(e, ast::Expr::MacroExpr(_)) {
                    self.check_quarantine(&e);
                }
            let callish = ast::MethodCallExpr::can_cast(node.kind()) || ast::CallExpr::can_cast(node.kind());
            if callish && self.caller_of(&node) == "<inactive>" {
                tick(&mut self.out.tally, "inactive");
                let b = self.no_def(&node);
                // the SAME form the active walk gives this node, or the site key differs between configurations
                // (measured: lru's 304 "residue" sites were method calls keyed `call` where inactive)
                let form = if ast::MethodCallExpr::can_cast(node.kind()) { "method" } else { "call" };
                self.emit(&node, form, in_macro, b);
                continue;
            }
            // SOUNDNESS R2117 — a site on a statement or expression a `#[cfg]` switches OFF in this configuration reads
            // InactiveCfg whatever its form. ra lowers no body for a cfg'd-out statement, so a METHOD call there
            // already failed to resolve, but a PATH call resolves by name alone and read `resolved` in every
            // configuration (measured: Fable's featseed, `std::fs::write` under `#[cfg(feature = "loud")]` resolved in
            // c00..c02 while the `.unwrap()` on the same statement did not), which charged the default build with it
            let site_form = if ast::MethodCallExpr::can_cast(node.kind()) {
                Some("method")
            } else if ast::CallExpr::can_cast(node.kind()) {
                Some("call")
            } else if ast::BinExpr::can_cast(node.kind()) {
                Some("op")
            } else if ast::AwaitExpr::can_cast(node.kind()) {
                Some("await")
            } else if ast::TryExpr::can_cast(node.kind()) {
                Some("try")
            } else if ast::IndexExpr::can_cast(node.kind()) {
                Some("index")
            } else if ast::MacroCall::can_cast(node.kind()) {
                Some("macro")
            } else {
                None
            };
            if let Some(form) = site_form
                && let Some(pred) = self.inactive_statement(&node)
            {
                tick(&mut self.out.tally, "inactive_statement");
                if form == "macro" {
                    it.skip_subtree();
                } else {
                    self.emit(&node, form, in_macro, Self::not_typed("InactiveCfg", pred));
                }
                continue;
            }
            if let Some(mc) = ast::MethodCallExpr::cast(node.clone()) {
                let open = mc.receiver().and_then(|r| self.open_of_expr(&r));
                let b = match self.sema.resolve_method_call_fallback(&mc) {
                    Some((either::Either::Left(f), gs)) => {
                        let rt = mc.receiver().and_then(|r| self.sema.type_of_expr(&r)).map(|t| t.original);
                        self.resolved(f, gs, in_macro, open, rt)
                    }
                    Some((either::Either::Right(_), _)) => Self::not_typed("Unresolved", "field-call"),
                    None => match open {
                        // rule 5: a method ra cannot find on an OPEN type may be exactly the one the macro generates; the true
                        // reason is the macro, not a missing dependency or an unresolved name
                        Some(o) if in_macro || self.caller_of(&node) != "<inactive>" => json!({"r": "not-typed", "why": "ProcMacro", "kind": "DeriveOpenType", "detail": o, "ra": {"r": "unresolved"}}),
                        _ => self.unresolved(&node, in_macro, "method"),
                    },
                };
                self.emit(&node, "method", in_macro, b);
            } else if let Some(ce) = ast::CallExpr::cast(node.clone()) {
                let Some(callee) = ce.expr() else { continue };
                let open = ast::HasArgList::arg_list(&ce).and_then(|al| al.args().find_map(|a| self.open_of_expr(&a)));
                let mut b = None;
                if let ast::Expr::PathExpr(pe) = &callee
                    && let Some(path) = pe.path() {
                        match self.sema.resolve_path_with_subst(&path) {
                            Some((PathResolution::Def(ModuleDef::Function(f)), gs)) => {
                                let trait_ish = matches!(f.as_assoc_item(self.db).map(|a| a.container(self.db)), Some(AssocItemContainer::Trait(_)))
                                    || f.as_assoc_item(self.db).is_some_and(|a| matches!(a.container(self.db), AssocItemContainer::Impl(i) if i.trait_(self.db).is_some()));
                                let o = if trait_ish { open.clone().or_else(|| self.qualifier_open(&path)) } else { None };
                                // R1804's chained `lib_gen_s(c)` shape: an OPEN type substituted into a generic fn's parameter, where
                                // the body's dispatch on it may select the macro's impl. The binding is right; what runs behind it is
                                // not answerable, so the site is not believed either (R2157)
                                let generic = gs.as_ref().is_some_and(|g| !g.types(self.db).is_empty());
                                b = Some(match (&open, trait_ish, generic) {
                                    (Some(op), false, true) => json!({"r": "not-typed", "why": "ProcMacro", "kind": "OpenSubst", "detail": op,
                                        "ra": {"r": "resolved", "callee": fn_path(self.db, f).0}}),
                                    _ => self.resolved(f, gs, in_macro, o, None),
                                });
                            }
                            Some((PathResolution::Def(ModuleDef::Adt(_)), _)) | Some((PathResolution::Def(ModuleDef::EnumVariant(_)), _)) => {
                                b = Some(json!({"r": "compiled-no-reference", "what": "ctor"}));
                            }
                            _ => {}
                        }
                    }
                // a path a glob of a macro-extended module may supply: not believed, whatever ra bound (R2157)
                if let (Some(_), ast::Expr::PathExpr(pe)) = (&b, &callee)
                    && let Some(path) = pe.path()
                    && let Some(g) = self.glob_open(&node, &path)
                {
                    b = Some(json!({"r": "not-typed", "why": "ProcMacro", "kind": "GlobOpen", "detail": g, "ra": b.take()}));
                }
                let b = match b {
                    Some(b) => b,
                    None => match self.sema.resolve_expr_as_callable(&callee).map(|c| c.kind()) {
                        Some(CallableKind::Function(f)) => self.resolved(f, None, in_macro, None, None),
                        Some(CallableKind::TupleStruct(_)) | Some(CallableKind::TupleEnumVariant(_)) => json!({"r": "compiled-no-reference", "what": "ctor"}),
                        Some(CallableKind::Closure(_)) => Self::not_typed("Unresolved", "indirect:closure"),
                        Some(CallableKind::FnPtr) => Self::not_typed("Unresolved", "indirect:fnptr"),
                        Some(CallableKind::FnImpl(_)) => Self::not_typed("Unresolved", "indirect:fn-trait"),
                        None => match (&open, &callee) {
                            // `A::go(&a)` / `<A as Go>::go(&a)` naming a member ra cannot find, with an OPEN type among the
                            // arguments or as the qualifier: the member may be the macro's (SOUNDNESS R2157, the path spelling)
                            (Some(o), _) if in_macro || self.caller_of(&node) != "<inactive>" => json!({"r": "not-typed", "why": "ProcMacro", "kind": "DeriveOpenType", "detail": o, "ra": {"r": "unresolved"}}),
                            (None, ast::Expr::PathExpr(pe)) => match pe.path().and_then(|p| self.qualifier_open(&p)) {
                                Some(o) if in_macro || self.caller_of(&node) != "<inactive>" => json!({"r": "not-typed", "why": "ProcMacro", "kind": "DeriveOpenType", "detail": o, "ra": {"r": "unresolved"}}),
                                _ => match pe.path().and_then(|p| self.namespace_open(&node, &p)) {
                                    Some(o) if in_macro || self.caller_of(&node) != "<inactive>" => json!({"r": "not-typed", "why": "ProcMacro", "kind": "ModuleOpen", "detail": o, "ra": {"r": "unresolved"}}),
                                    _ => self.unresolved(&node, in_macro, "path"),
                                },
                            },
                            _ => self.unresolved(&node, in_macro, "path"),
                        },
                    },
                };
                self.emit(&node, "call", in_macro, b);
            } else if let Some(be) = ast::BinExpr::cast(node.clone()) {
                if let Some(f) = self.sema.resolve_bin_expr(&be) {
                    let b = self.resolved(f, None, in_macro, None, None);
                    self.emit(&node, "op", in_macro, b);
                }
            } else if let Some(ae) = ast::AwaitExpr::cast(node.clone()) {
                if let Some(f) = self.sema.resolve_await_to_poll(&ae) {
                    let b = self.resolved(f, None, in_macro, None, None);
                    self.emit(&node, "await", in_macro, b);
                }
            } else if let Some(te) = ast::TryExpr::cast(node.clone()) {
                if let Some(f) = self.sema.resolve_try_expr(&te) {
                    let b = self.resolved(f, None, in_macro, None, None);
                    self.emit(&node, "try", in_macro, b);
                }
            } else if let Some(ie) = ast::IndexExpr::cast(node.clone()) {
                if let Some(f) = self.sema.resolve_index_expr(&ie) {
                    let b = self.resolved(f, None, in_macro, None, None);
                    self.emit(&node, "index", in_macro, b);
                }
            } else if let Some(mac) = ast::MacroCall::cast(node.clone()) {
                if !in_macro && self.caller_of(&node) == "<inactive>" {
                    it.skip_subtree();
                    continue;
                }
                if self.macro_site(&node, &mac, in_macro) {
                    it.skip_subtree();
                    continue;
                }
                if self.sema.resolve_macro_call(&mac).is_some_and(|m| m.kind(self.db) == MacroKind::ProcMacro) {
                    tick(&mut self.out.tally, "fn_like_proc_macro");
                    let name = mac.path().map(|p| p.syntax().text().to_string()).unwrap_or_default();
                    self.emit(&node, "macro", in_macro, json!({"r": "not-typed", "why": "ProcMacro", "kind": "FnLike", "detail": name}));
                    it.skip_subtree();
                    continue;
                }
                if depth >= 32 {
                    self.emit(&node, "macro", in_macro, Self::not_typed("DepthCut", "32"));
                    continue;
                }
                match self.sema.expand_macro_call(&mac) {
                    Some(exp) => {
                        let enc = self.caller_of(&node);
                        let saved = std::mem::replace(&mut self.fallback, enc);
                        self.walk(&exp.value, true, depth + 1);
                        self.fallback = saved;
                    }
                    None => {
                        let name = mac.path().map(|p| p.syntax().text().to_string()).unwrap_or_default();
                        self.emit(&node, "macro", in_macro, Self::not_typed("Unresolved", format!("unexpanded:{name}")));
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn walk_members(
    db: &RootDatabase,
    vfs: &ra_ap_vfs::Vfs,
    paths: &Paths,
    dep_roots: &HashSet<ra_ap_vfs::FileId>,
    data_env: &BTreeSet<String>,
    cfg_names: &BTreeSet<String>,
    deps_full: bool,
    crate_cfgs: &BTreeMap<String, Vec<String>>,
) -> WalkOut {
    hir::attach_db(db, || {
        let sema = Semantics::new(db);
        let mut ctx = Ctx {
            sema: &sema,
            db,
            vfs,
            paths,
            dep_roots,
            data_env,
            cfg_names,
            deps_full,
            out: WalkOut { sites: vec![], decls: vec![], open_types: BTreeSet::new(), tally: BTreeMap::new() },
            file: String::new(),
            text: String::new(),
            cur_file: None,
            fallback: String::new(),
            quarantine: vec![],
            attr_pm: vec![],
            adt_open: HashMap::new(),
            crate_open: HashMap::new(),
            pm_modules: HashSet::new(),
            ordinal: HashMap::new(),
            crate_atoms: BTreeSet::new(),
        };
        let mut krates0: Vec<hir::Crate> = hir::Crate::all(db).into_iter().filter(|k| origin_of(db, dep_roots, *k) == "member").collect();
        krates0.sort_by_key(|k| vfs.file_path(k.root_file(db)).to_string());
        // SOUNDNESS R2157 — the crate-wide opening is a fact about the WHOLE crate, decided before any of its (or another member
        // crate's) sites is answered: an attribute macro in a later file opens a type used in an earlier one
        for krate in &krates0 {
            let root = vfs.file_path(krate.root_file(db)).to_string();
            ctx.crate_atoms = crate_cfgs.get(&root).map(|v| v.iter().map(|a| crate::cover::parse_atom(a)).collect()).unwrap_or_default();
            let mut files: Vec<(String, hir::HirFileId, hir::Module)> = krate
                .modules(db)
                .into_iter()
                .filter_map(|m| {
                    let src = m.definition_source(db);
                    let f = src.file_id.file_id()?;
                    Some((vfs.file_path(f.file_id(db)).to_string(), src.file_id, m))
                })
                .collect();
            files.sort_by(|a, b| a.0.cmp(&b.0));
            files.dedup_by(|a, b| a.0 == b.0);
            for (_, fid, m) in files {
                // a module ra loads but this configuration compiles out (`#[cfg(test)] mod tests;`, whose file carries no cfg
                // of its own: ra itself enables `test` for a local crate) contributes nothing to the opening
                if ctx.module_cfg_off(m) {
                    continue;
                }
                let r = sema.parse_or_expand(fid);
                ctx.prepass(&r, *krate);
            }
        }
        let mut seen = HashSet::new();
        let mut krates: Vec<hir::Crate> = hir::Crate::all(db).into_iter().filter(|k| origin_of(db, dep_roots, *k) == "member").collect();
        krates.sort_by_key(|k| vfs.file_path(k.root_file(db)).to_string());
        for krate in krates {
            let root = vfs.file_path(krate.root_file(db)).to_string();
            ctx.crate_atoms = crate_cfgs.get(&root).map(|v| v.iter().map(|a| crate::cover::parse_atom(a)).collect()).unwrap_or_default();
            let mut mods: Vec<(String, hir::Module)> = krate
                .modules(db)
                .into_iter()
                .filter_map(|m| {
                    let src = m.definition_source(db);
                    if !matches!(src.value, ModuleSource::SourceFile(_)) {
                        return None;
                    }
                    let f = src.file_id.file_id()?;
                    Some((vfs.file_path(f.file_id(db)).to_string(), m))
                })
                .collect();
            mods.sort_by(|a, b| a.0.cmp(&b.0));
            for (p, m) in mods {
                let src = m.definition_source(db);
                let fid = src.file_id;
                if !seen.insert(fid) {
                    continue;
                }
                tick(&mut ctx.out.tally, "files");
                let root = sema.parse_or_expand(fid);
                ctx.file = paths.norm(&p);
                ctx.text = root.text().to_string();
                ctx.fallback.clear();
                ctx.quarantine.clear();
                ctx.attr_pm.clear();
                ctx.cur_file = fid.file_id().map(|e| e.file_id(db));
                // a file's `#![pm::x]` decorates the module the file is: every site in it is the macro's output (R2157, the
                // file spelling of an attribute on a `mod`)
                if let Some(sf) = ast::SourceFile::cast(root.clone()) {
                    for n in ctx.attr_macros(&sf) {
                        ctx.attr_pm.push((root.text_range(), n));
                        tick(&mut ctx.out.tally, "attr_proc_macro_items");
                    }
                }
                ctx.walk(&root, false, 0);
            }
        }
        ctx.out
    })
}
