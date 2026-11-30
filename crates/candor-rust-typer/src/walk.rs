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
use syntax::{AstNode, SyntaxNode, TextRange, ast, ast::HasAttrs};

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

    fn adt_open(&mut self, adt: hir::Adt) -> Option<String> {
        if let Some(v) = self.adt_open.get(&adt) {
            return v.clone();
        }
        let mut res = None;
        if let Some(src) = self.sema.source(adt) {
            for at in src.value.attrs() {
                if at.path().is_none_or(|p| p.syntax().text() != "derive") {
                    continue;
                }
                let names: Vec<String> = crate::cover::meta_split(&at).map(|x| x.1).unwrap_or_default()
                    .trim_matches(|c| c == '(' || c == ')').split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                let resolved = at.meta().and_then(|m| self.sema.resolve_derive_macro(&m));
                for (i, nm) in names.iter().enumerate() {
                    let kind = resolved.as_ref().and_then(|v| v.get(i).cloned().flatten()).map(|m| m.kind(self.db));
                    if !matches!(kind, Some(MacroKind::DeriveBuiltIn)) {
                        res = Some(format!("{}:{}", adt.name(self.db).as_str(), nm));
                        break;
                    }
                }
                if res.is_some() {
                    break;
                }
            }
        }
        if let Some(r) = &res {
            self.out.open_types.insert(r.clone());
        }
        self.adt_open.insert(adt, res.clone());
        res
    }

    fn open_of_expr(&mut self, e: &ast::Expr) -> Option<String> {
        let t = self.sema.type_of_expr(e)?.original.strip_references();
        let adt = t.as_adt()?;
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
    /// Builtins, tool attributes and derive helpers declared by a derive on the same item are not macros.
    fn scan_item_attrs(&mut self, item: &ast::Item) {
        let Some(h) = ast::AnyHasAttrs::cast(item.syntax().clone()) else { return };
        for at in h.attrs() {
            let Some(path) = at.path() else { continue };
            let res = self.sema.resolve_path(&path);
            let pm = match res {
                Some(PathResolution::BuiltinAttr(_)) | Some(PathResolution::ToolModule(_)) | Some(PathResolution::DeriveHelper(_)) => None,
                Some(PathResolution::Def(ModuleDef::Macro(m))) => match m.kind(self.db) {
                    MacroKind::Attr => Some(path.syntax().text().to_string()),
                    _ => None,
                },
                Some(_) => None,
                None => {
                    let t = path.syntax().text().to_string();
                    if self.sema.derive_helper(&at).is_some() { None } else { Some(format!("unresolved:{t}")) }
                }
            };
            if let Some(name) = pm {
                let r = self.sema.original_range(item.syntax());
                if Some(r.file_id.file_id(self.db)) == self.cur_file {
                    self.attr_pm.push((r.range, name.clone()));
                    tick(&mut self.out.tally, "attr_proc_macro_items");
                }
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
                    None => self.unresolved(&node, in_macro, "method"),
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
                                b = Some(self.resolved(f, gs, in_macro, if trait_ish { open.clone() } else { None }, None));
                            }
                            Some((PathResolution::Def(ModuleDef::Adt(_)), _)) | Some((PathResolution::Def(ModuleDef::EnumVariant(_)), _)) => {
                                b = Some(json!({"r": "compiled-no-reference", "what": "ctor"}));
                            }
                            _ => {}
                        }
                    }
                let b = match b {
                    Some(b) => b,
                    None => match self.sema.resolve_expr_as_callable(&callee).map(|c| c.kind()) {
                        Some(CallableKind::Function(f)) => self.resolved(f, None, in_macro, None, None),
                        Some(CallableKind::TupleStruct(_)) | Some(CallableKind::TupleEnumVariant(_)) => json!({"r": "compiled-no-reference", "what": "ctor"}),
                        Some(CallableKind::Closure(_)) => Self::not_typed("Unresolved", "indirect:closure"),
                        Some(CallableKind::FnPtr) => Self::not_typed("Unresolved", "indirect:fnptr"),
                        Some(CallableKind::FnImpl(_)) => Self::not_typed("Unresolved", "indirect:fn-trait"),
                        None => self.unresolved(&node, in_macro, "path"),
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
            ordinal: HashMap::new(),
            crate_atoms: BTreeSet::new(),
        };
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
                ctx.walk(&root, false, 0);
            }
        }
        ctx.out
    })
}
