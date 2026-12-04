//! Syntax-level helpers over `syn`: path/type reading, cfg evaluation, literal and
//! format-macro dissection. No scanner state — pure functions over the AST.

use crate::*;

pub(crate) fn path_to_string(p: &syn::Path) -> String {
    p.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::")
}

/// VEIN A — `path_to_string` KEEPING a leading `::`. `::smol::net::resolve` names the EXTERN crate
/// `smol` even where the writing module declares its own `mod smol` (redis-1.7.0's `aio` does exactly
/// that, behind a feature), and with the colon dropped the anchoring rule read it as the local module —
/// measured, 37 redis rows lost a real `Net`. `expand` strips the colon itself and answers such a path
/// with no vein-A anchoring and no glob reading, which is precisely today's answer for it. Used only at
/// the sites whose string goes straight into `expand`.
pub(crate) fn path_to_string_lc(p: &syn::Path) -> String {
    let s = path_to_string(p);
    if p.leading_colon.is_some() { format!("::{s}") } else { s }
}

/// The crate roots whose traits are the LANGUAGE's, not a project dependency's — the explicit carve-out
/// for the imported-trait CHA (R4, collector.rs) and the crate-qualified dispatch key it emits.
///
/// A local `impl` of a trait from one of these says nothing about who the receiver of a `dyn`/bound call
/// actually is: essentially every crate in the ecosystem also implements them, so CHA-ing `Iterator` over
/// a local `impl Iterator for RowIter` charges every `.next()` in the crate with RowIter's effects
/// (execution-verified) — a fabrication, and its wide arm floods `Unknown` besides. A DEPENDENCY's trait
/// is the opposite case: the impls in front of us are the ones the dependency was given.
///
/// The empty root is included because it is the unqualified spelling — a PRELUDE trait needs no `use`, so
/// `expand` leaves it bare, and a bare leaf carries no provenance evidence at all. This is the rust
/// analogue of candor-swift's `RAW_VALUE_BASE_TYPES` (`eae2de2`): an imported-supertype CHA is only safe
/// with an explicit carve-out naming the types whose "conformance" means nothing.
pub(crate) fn is_std_trait_root(root: &str) -> bool {
    matches!(root, "std" | "core" | "alloc" | "")
}

/// Is `root` the crate root of a genuine PROJECT DEPENDENCY — the provenance carve-out on the
/// imported-trait CHA (R4, collector.rs)? STRICTER than `!is_std_trait_root`: it also rejects the
/// crate-LOCAL roots.
///
/// `self`/`crate`/`super` reach this predicate at all because a `use` binding is stored with the text it
/// was written with, so `pub use self::error::Error;` puts `Error -> self::error::Error` in the file's
/// map and `expand` hands the `self::` prefix straight through. Measured, not hypothetical: value-bag's
/// `internal/error.rs` re-exports `Error` exactly that way, and treating `self::error::Error` as a
/// dependency trait CHA'd `Error`/`OwnedError`/`Unsupported` onto its `&dyn Error` receivers and put
/// **17 fresh `Unknown`s** on value-bag (`ValueBag::to_str`, every `try_from`, `internal_visit`). The
/// trait there is std's `error::Error` wearing a local re-export — precisely what the std carve-out
/// exists to exclude, sneaking past it under a different spelling.
/// SOUNDNESS R1319 (glob half) — a trait LEAF that names a std trait in some edition's prelude, or a std trait a
/// dependency's prelude commonly re-exports (`Future`, `Error`, the operator traits). `collector::glob_unkeyable_dispatch`
/// refuses these: a bare leaf of this name may be std's own, and std-trait dispatch is SPEC §4's separate question
/// (R1286 answers its I/O half). Kept as a closed list on purpose — a missing name over-discloses, it cannot silence.
pub(crate) fn is_std_prelude_trait_leaf(leaf: &str) -> bool {
    matches!(
        leaf,
        "Copy" | "Send" | "Sized" | "Sync" | "Unpin" | "Drop" | "Fn" | "FnMut" | "FnOnce" | "AsMut" | "AsRef" | "From"
            | "Into" | "DoubleEndedIterator" | "ExactSizeIterator" | "Extend" | "IntoIterator" | "Iterator" | "Clone"
            | "Default" | "Eq" | "Ord" | "PartialEq" | "PartialOrd" | "ToOwned" | "ToString" | "TryFrom" | "TryInto"
            | "FromIterator" | "Future" | "IntoFuture" | "Debug" | "Display" | "Hash" | "Hasher" | "Borrow" | "BorrowMut"
            | "Error" | "Any" | "Deref" | "DerefMut" | "Sum" | "Product" | "FromStr" | "Read" | "Write" | "BufRead"
            | "Seek" | "Add" | "Sub" | "Mul" | "Div" | "Rem" | "Neg" | "Not" | "BitAnd" | "BitOr" | "BitXor" | "Shl"
            | "Shr" | "AddAssign" | "SubAssign" | "MulAssign" | "DivAssign" | "RemAssign" | "Index" | "IndexMut"
            | "RangeBounds" | "Termination" | "Fused" | "FusedIterator"
    )
}

pub(crate) fn is_dependency_crate_root(root: &str) -> bool {
    !is_std_trait_root(root) && !matches!(root, "self" | "crate" | "super")
}

/// Every trait leaf a type spells in a `dyn` (TYPE-ERASED) position, at any depth — `&dyn T`,
/// `Box<dyn T>`, `Vec<Box<dyn T>>`, `Option<&dyn T>`, `(dyn T, u8)`. The SECOND carve-out on the
/// imported-trait CHA (R4, collector.rs), and the one provenance alone does not give.
///
/// A `dyn` receiver is ERASED: the author chose runtime dispatch, and the crate's own impls of the trait
/// are the candidate witnesses. A GENERIC BOUND (`fn to_string<T: Serialize>(v: &T)`) or an `impl Trait`
/// param is MONOMORPHIZED BY THE CALLER, so the crate's own impls say nothing about what actually runs —
/// they are a sample of one crate out of the whole ecosystem. That asymmetry is not academic: with
/// provenance as the only gate, `serde::Serialize`/`serde::Serializer` (a project dependency, so it
/// passes) CHA'd serde_json's own five `impl Serializer` types onto every generic serialization entry
/// point and put **32 fresh `Unknown`s** on serde_json — `to_string`, `to_vec`, `to_writer` — inherited
/// through edges to witnesses a caller's own `Serializer` would never run. serde_json spells
/// `dyn Serializer` nowhere, so requiring erasure takes that to zero and leaves R4's `&dyn` shape intact.
/// SOUNDNESS R562 — `collect_dyn_trait_leaves` as a VALUE, for the two positions whose erasure fact is
/// keyed per-DECLARATION rather than per-body (a struct field, a fn return). Deterministic order, so a
/// cached index and a fresh one hash the same.
/// SOUNDNESS R1321 — every trait-object / `impl` bound a field type WRITES with a qualified path (`fmt::Write`,
/// `std::io::Write`), as (leaf, written path). Bare leaves are not returned (the `use` map owns those).
pub(crate) fn written_bound_paths(ty: &syn::Type) -> Vec<(String, String)> {
    fn bounds(b: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>, out: &mut Vec<(String, String)>) {
        for x in b {
            if let syn::TypeParamBound::Trait(t) = x {
                if t.path.segments.len() >= 2 {
                    let p: Vec<String> = t.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    out.push((p[p.len() - 1].clone(), p.join("::")));
                }
            }
        }
    }
    fn walk(ty: &syn::Type, out: &mut Vec<(String, String)>) {
        match ty {
            syn::Type::TraitObject(t) => bounds(&t.bounds, out),
            syn::Type::ImplTrait(t) => bounds(&t.bounds, out),
            syn::Type::Reference(r) => walk(&r.elem, out),
            syn::Type::Paren(p) => walk(&p.elem, out),
            syn::Type::Group(g) => walk(&g.elem, out),
            syn::Type::Path(p) => {
                for seg in &p.path.segments {
                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                        for a in &args.args {
                            if let syn::GenericArgument::Type(t) = a {
                                walk(t, out);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(ty, &mut out);
    out
}

pub(crate) fn dyn_trait_leaves_of(ty: &syn::Type) -> Vec<String> {
    let mut set = std::collections::HashSet::new();
    collect_dyn_trait_leaves(ty, &mut set);
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort();
    v
}

pub(crate) fn collect_dyn_trait_leaves(ty: &syn::Type, out: &mut std::collections::HashSet<String>) {
    match ty {
        syn::Type::TraitObject(t) => out.extend(bound_leaves(&t.bounds)),
        syn::Type::Reference(r) => collect_dyn_trait_leaves(&r.elem, out),
        syn::Type::Paren(p) => collect_dyn_trait_leaves(&p.elem, out),
        syn::Type::Group(g) => collect_dyn_trait_leaves(&g.elem, out),
        syn::Type::Slice(s) => collect_dyn_trait_leaves(&s.elem, out),
        syn::Type::Array(a) => collect_dyn_trait_leaves(&a.elem, out),
        syn::Type::Ptr(p) => collect_dyn_trait_leaves(&p.elem, out),
        syn::Type::Tuple(t) => t.elems.iter().for_each(|e| collect_dyn_trait_leaves(e, out)),
        // Any generic container, at any nesting: `Vec<Box<dyn T>>`, `Arc<Mutex<Box<dyn T>>>`,
        // `HashMap<String, Box<dyn T>>`. `impl Trait` is deliberately NOT a case here.
        syn::Type::Path(p) => {
            // SOUNDNESS R1495 — a trait-object alias IS a `dyn` position (`DYN_ALIASES` records objects only).
            if p.qself.is_none() {
                if let Some(l) = dyn_alias_leaves_of(&p.path) {
                    out.extend(l);
                }
            }
            for seg in &p.path.segments {
                if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                    for a in &args.args {
                        if let syn::GenericArgument::Type(t) = a {
                            collect_dyn_trait_leaves(t, out);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// SOUNDNESS R571 — the COMPLEMENT of `dyn_trait_leaves_of` within `trait_leaves`: the trait leaves
/// this ONE declaration spells in a position the CALLER monomorphizes (`impl T`, `T` under `T: Bound`),
/// as opposed to a `dyn` position the callee erases.
///
/// Derived from the two existing authorities rather than by a third walk over `syn::Type`, because that
/// is precisely the drift §F1 Q3 names: `trait_leaves` and `collect_dyn_trait_leaves` already disagree
/// deliberately about wrappers (`Vec<Box<dyn T>>` is a `dyn` leaf and NOT a `trait_leaves` answer), and
/// a hand-written third arm set would have to re-decide every one of those cases. Set difference cannot.
///
/// Read as a DENYLIST and nothing else: a leaf here SUBTRACTS a receiver from the imported-trait CHA
/// (`collector.rs`, R4's erasure carve-out). A declaration shape this misses therefore keeps whatever
/// the CHA already did — the over-charge direction — and never turns one into a silent under-report.
pub(crate) fn mono_trait_leaves(
    ty: &syn::Type,
    generic_bounds: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let erased = dyn_trait_leaves_of(ty);
    trait_leaves(ty, generic_bounds).into_iter().filter(|l| !erased.contains(l)).collect()
}

/// The `dyn`-spelled trait leaves of a signature's PARAMETERS — the erased receivers in scope for the
/// body being walked. See `collect_dyn_trait_leaves`.
pub(crate) fn dyn_sig_trait_leaves(sig: &syn::Signature) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            collect_dyn_trait_leaves(&pt.ty, &mut out);
        }
    }
    out
}

/// Trait leaf -> the multi-segment path the bound was WRITTEN with, for a signature that spells its
/// bounds in full: `&dyn deplib::Handler`, `impl deplib::Handler`, `T: deplib::Handler`. R6.
///
/// `bound_leaves` keeps only `segments.last()`, because every downstream index (`trait_impls`,
/// `local_traits`, `trait_fields`) is keyed by leaf. That is fine for the IMPORTED spelling — the file's
/// `use deplib::Handler` lets `expand` put the crate back on — but a FULLY-QUALIFIED receiver has no
/// `use` to recover it from, so the crate identity was simply LOST and the consumer never formed the
/// crate-qualified key. That is the whole of R6: the same receiver reads pure written one way and
/// resolves written the other.
///
/// `crate`/`self`/`super`-rooted spellings are deliberately NOT recorded. They are crate-LOCAL, so if
/// the trait were ours it would already be in `local_traits` and never reach this path; recording them
/// would hand `expand` a path whose root it STRIPS, turning `crate::deplib::Handler` into a
/// dependency-looking `deplib::Handler` — the value-bag fabrication class arriving by another door.
/// PER-PARAMETER qualified bounds: param name -> (trait leaf -> the crate-qualified path THAT parameter
/// was declared with). `sig_trait_quals` is keyed by LEAF alone and therefore cannot represent
/// `fn handle(a: &dyn alpha::Handler, b: &dyn beta::Handler)`; tombstoning the collision there is safe
/// against fabrication but LOSES `b`'s genuine reach — a silent under-report, which is worse. The
/// declaration already carries the answer per parameter; only the leaf-keyed map throws it away.
pub(crate) fn sig_trait_quals_by_param(sig: &syn::Signature) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    // A generic bound belongs to ONE TYPE PARAM, and must be kept that way. Collecting every bound into a
    // single leaf-keyed map re-created the very collision this function exists to avoid:
    // `fn f<A: alpha::Handler, B: beta::Handler>(a: A, b: B)` tombstoned the shared `Handler` leaf and BOTH
    // receivers lost their dep key — a silent under-report, and the same defect as the last-wins map in a
    // different spelling. (The comment here previously said "collision inside a single parameter is
    // impossible", which is true of a parameter's own declared type and irrelevant to a SHARED map.)
    let mut by_tp: HashMap<String, HashMap<String, String>> = HashMap::new();
    for p in &sig.generics.params {
        if let syn::GenericParam::Type(tp) = p {
            quals_from_bounds(&tp.bounds, by_tp.entry(tp.ident.to_string()).or_default());
        }
    }
    if let Some(w) = &sig.generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                // `where A: alpha::Handler` — the bounded type is a plain ident for the shapes we model.
                let Some(name) = plain_type_ident(&pt.bounded_ty) else { continue };
                quals_from_bounds(&pt.bounds, by_tp.entry(name).or_default());
            }
        }
    }
    for arg in &sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { continue };
        let syn::Pat::Ident(id) = &*pt.pat else { continue };
        let mut per = HashMap::new();
        collect_trait_quals(&pt.ty, &mut per);
        // Attach ONLY the bounds of the type param this argument is actually declared with, peeling
        // references — `a: A` and `a: &A` both resolve to A's own bounds and to no other param's.
        if let Some(tp) = plain_type_ident(&pt.ty) {
            if let Some(g) = by_tp.get(&tp) {
                for (k, v) in g {
                    per.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        if !per.is_empty() {
            out.insert(id.ident.to_string(), per);
        }
    }
    out
}

/// RESOLVER STEP 1 (SOUNDNESS R1727) — A TRAIT BOUND WRITTEN THROUGH A CRATE-LOCAL PATH, RESOLVED BY THE NAMESPACE.
///
/// `quals_from_bounds` drops every `crate`/`self`/`super` spelling, because handing `expand` such a path from a leaf-keyed
/// map later strips its root and can mint a dependency-looking key (its own doc). But a crate-local spelling can name a
/// DEPENDENCY's trait through a local re-export (`pub mod io { pub use fio::AsyncBufRead as BufRead; }`, then `fn p<T:
/// crate::io::BufRead>(t: Pin<&mut T>, ..) { t.poll_fill_buf(cx) }`), and there the drop left `recv_trait_full` with the bare
/// leaf: no key, no `dispatchesOn`, no disclosure — ABSENT, while `use crate::io::BufRead;` + a bare bound keyed
/// `fio#AsyncBufRead::poll_fill_buf`. So the path is resolved HERE, in the declaring scope (`uses`), and recorded only when
/// the namespace's answer is OUTSIDE the crate (headed by a manifest dependency or `std`/`core`/`alloc`) and single-armed —
/// the same path the `use` spelling yields, never a stripped local one. A per-parameter entry the written spellings already
/// supply wins (`or_insert`).
pub(crate) fn merge_local_bound_quals(
    sig: &syn::Signature,
    uses: &HashMap<String, String>,
    out: &mut HashMap<String, HashMap<String, String>>,
) {
    if crate::decls::step1_bound_off() {
        return;
    }
    let deps = uses.get(DEPS_KEY).map(String::as_str).unwrap_or("");
    let resolve = |bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>, m: &mut HashMap<String, String>| {
        for b in bounds {
            let syn::TypeParamBound::Trait(t) = b else { continue };
            if t.path.segments.len() < 2 {
                continue;
            }
            let head = t.path.segments[0].ident.to_string();
            if !matches!(head.as_str(), "crate" | "self" | "super") {
                continue;
            }
            let Some(leaf) = t.path.segments.last().map(|s| s.ident.to_string()) else { continue };
            let e = expand(&path_to_string(&t.path), uses);
            let h = e.split("::").next().unwrap_or("");
            let outside = matches!(h, "std" | "core" | "alloc") || deps.split('\u{1}').any(|d| !d.is_empty() && d == h);
            if !outside || !e.contains("::") || e.contains(crate::decls::ALIAS_ALT_SEP) {
                continue;
            }
            if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                eprintln!("STEP1BOUND\t{}\t{e}", path_to_string(&t.path)); // §E1 REACH
            }
            m.entry(leaf).or_insert(e);
        }
    };
    let mut by_tp: HashMap<String, HashMap<String, String>> = HashMap::new();
    for p in &sig.generics.params {
        if let syn::GenericParam::Type(tp) = p {
            resolve(&tp.bounds, by_tp.entry(tp.ident.to_string()).or_default());
        }
    }
    if let Some(w) = &sig.generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                let Some(name) = plain_type_ident(&pt.bounded_ty) else { continue };
                resolve(&pt.bounds, by_tp.entry(name).or_default());
            }
        }
    }
    for arg in &sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { continue };
        let syn::Pat::Ident(id) = &*pt.pat else { continue };
        let mut per: HashMap<String, String> = HashMap::new();
        let mut ty: &syn::Type = &pt.ty;
        // `&dyn crate::x::Tr` / `impl crate::x::Tr` / `Pin<&mut T>` over a bounded `T`
        loop {
            match ty {
                syn::Type::Reference(r) => ty = &r.elem,
                syn::Type::Paren(p) => ty = &p.elem,
                syn::Type::Group(g) => ty = &g.elem,
                _ => break,
            }
        }
        match ty {
            syn::Type::TraitObject(t) => resolve(&t.bounds, &mut per),
            syn::Type::ImplTrait(t) => resolve(&t.bounds, &mut per),
            _ => {}
        }
        if let Some(tp) = plain_type_ident(&pt.ty).or_else(|| pinned_type_ident(&pt.ty)) {
            if let Some(g) = by_tp.get(&tp) {
                for (k, v) in g {
                    per.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        if per.is_empty() {
            continue;
        }
        let slot = out.entry(id.ident.to_string()).or_default();
        for (k, v) in per {
            slot.entry(k).or_insert(v);
        }
    }
}

/// RESOLVER STEP 1 — `Pin<&mut T>` / `Pin<&T>` / `Pin<Box<T>>` → `T`, the receiver shape of a poll method's bounded parameter.
fn pinned_type_ident(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(p) = ty else { return None };
    let seg = p.path.segments.last()?;
    if seg.ident != "Pin" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return None };
    let Some(syn::GenericArgument::Type(inner)) = a.args.first() else { return None };
    match inner {
        syn::Type::Path(bp) if bp.path.segments.last().is_some_and(|s| s.ident == "Box") => {
            let syn::PathArguments::AngleBracketed(b) = &bp.path.segments.last()?.arguments else { return None };
            let Some(syn::GenericArgument::Type(t)) = b.args.first() else { return None };
            plain_type_ident(t)
        }
        other => plain_type_ident(other),
    }
}

/// The bare identifier of a type, peeling references/parens/groups: `A`, `&A`, `&mut A` -> `A`.
/// Returns None for anything compound, which is exactly when a generic bound must not be attached.
fn plain_type_ident(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(r) => plain_type_ident(&r.elem),
        syn::Type::Paren(p) => plain_type_ident(&p.elem),
        syn::Type::Group(g) => plain_type_ident(&g.elem),
        syn::Type::Path(p) if p.qself.is_none() => p.path.get_ident().map(|i| i.to_string()),
        _ => None,
    }
}

/// SOUNDNESS R549 — THE NAMES THIS SCOPE BINDS AS TRAITS, bare leaves included.
///
/// `quals_from_bounds` deliberately SKIPS a bare-leaf bound (`T: Buffy`) because it carries no crate
/// identity and `expand` + the file's `use` map owns the qualification. That is right for building a
/// QUALIFIER map and wrong for answering a different question: *is this name a trait at all?* Without an
/// answer, `Buffy::chunk` in value position is indistinguishable from `SomeStruct::new`, and R549's
/// fn-ref dispatch cannot be recorded without also minting keys for inherent associated functions.
///
/// So this collects the LAST segment of every trait bound, qualified or not, and is consulted ONLY as a
/// predicate. It is additive: no existing resolver reads it, so it cannot change any effect already
/// inferred. Caller merges the enclosing `impl<T: Trait>` block's generics with the method's own —
/// `sig_trait_quals` sees only the signature, which is why `impl<T: Buf> BufList<T>` was invisible.
pub(crate) fn bound_trait_leaves(generics: &syn::Generics, out: &mut std::collections::HashSet<String>) {
    fn eat(
        bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>,
        out: &mut std::collections::HashSet<String>,
    ) {
        for b in bounds {
            if let syn::TypeParamBound::Trait(t) = b {
                if let Some(last) = t.path.segments.last() {
                    out.insert(last.ident.to_string());
                }
            }
        }
    }
    for p in &generics.params {
        if let syn::GenericParam::Type(tp) = p {
            eat(&tp.bounds, out);
        }
    }
    if let Some(w) = &generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                eat(&pt.bounds, out);
            }
        }
    }
}

/// SOUNDNESS R1711 (c) — the associated-type names a signature PROJECTS from a trait-bounded generic of the fn or its impl
/// (`D::Error`, `<D as Tr>::Error`), added to the `bound_trait_leaves` predicate: a path reference `dep::de::Error::custom`
/// in such a body names the member of the trait bounding that projection (serde's `D::Error: de::Error`), whose `Self` the
/// caller chooses. A predicate only — it can mint a key, never an edge or an effect; where the name is not in fact a trait
/// (an inherent `dep::Output::new` beside `T::Output`) the key is one nothing joins. `CANDOR_R1711C_OFF=1` disables it.
pub(crate) fn projection_assoc_leaves(
    sig: &syn::Signature,
    impl_generics: Option<&syn::Generics>,
    out: &mut std::collections::HashSet<String>,
) {
    use syn::visit::Visit;
    if candor_report::env::switch("CANDOR_R1711C_OFF") {
        return;
    }
    let mut bounded: std::collections::HashSet<String> = std::collections::HashSet::new();
    for g in std::iter::once(&sig.generics).chain(impl_generics) {
        for p in &g.params {
            if let syn::GenericParam::Type(tp) = p {
                if tp.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(_))) {
                    bounded.insert(tp.ident.to_string());
                }
            }
        }
        if let Some(w) = &g.where_clause {
            for pred in &w.predicates {
                if let syn::WherePredicate::Type(pt) = pred {
                    if let syn::Type::Path(tp) = &pt.bounded_ty {
                        if let Some(id) = tp.path.get_ident() {
                            bounded.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }
    if bounded.is_empty() {
        return;
    }
    struct V<'a> {
        bounded: &'a std::collections::HashSet<String>,
        out: &'a mut std::collections::HashSet<String>,
    }
    impl<'ast> Visit<'ast> for V<'_> {
        fn visit_type_path(&mut self, tp: &'ast syn::TypePath) {
            let segs = &tp.path.segments;
            match &tp.qself {
                Some(q) => {
                    if let syn::Type::Path(inner) = &*q.ty {
                        if inner.path.get_ident().is_some_and(|i| self.bounded.contains(&i.to_string())) {
                            if let Some(last) = segs.last() {
                                self.out.insert(last.ident.to_string());
                            }
                        }
                    }
                }
                None if segs.len() == 2 && self.bounded.contains(&segs[0].ident.to_string()) => {
                    self.out.insert(segs[1].ident.to_string());
                }
                None => {}
            }
            syn::visit::visit_type_path(self, tp);
        }
    }
    let mut v = V { bounded: &bounded, out };
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            v.visit_type(&pt.ty);
        }
    }
    if let syn::ReturnType::Type(_, t) = &sig.output {
        v.visit_type(t);
    }
}

pub(crate) fn sig_trait_quals(sig: &syn::Signature) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            collect_trait_quals(&pt.ty, &mut out);
        }
    }
    // `fn f<T: deplib::Handler>(t: T)` — the bound lives on the generics, not on the param type.
    for p in &sig.generics.params {
        if let syn::GenericParam::Type(tp) = p {
            quals_from_bounds(&tp.bounds, &mut out);
        }
    }
    if let Some(w) = &sig.generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                quals_from_bounds(&pt.bounds, &mut out);
            }
        }
    }
    out
}

/// SOUNDNESS R1286 — the written multi-segment trait bounds of a generics list (params and `where`), leaf-keyed under the
/// tombstone rule (`quals_from_bounds`). For an IMPL block's generics, which `sig_trait_quals` never reads: `impl<T> Write
/// for AllowStdIo<T> where T: io::Write` reaches `self.0.write(..)` with the bare leaf `Write`.
pub(crate) fn generics_trait_quals(g: &syn::Generics) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for p in &g.params {
        if let syn::GenericParam::Type(tp) = p {
            quals_from_bounds(&tp.bounds, &mut out);
        }
    }
    if let Some(w) = &g.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                quals_from_bounds(&pt.bounds, &mut out);
            }
        }
    }
    out
}

fn quals_from_bounds(
    bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>,
    out: &mut HashMap<String, String>,
) {
    for b in bounds {
        let syn::TypeParamBound::Trait(t) = b else { continue };
        if t.path.segments.len() < 2 {
            continue; // a bare leaf carries no crate identity — `expand` + the file's `use` owns it
        }
        let head = t.path.segments[0].ident.to_string();
        if matches!(head.as_str(), "crate" | "self" | "super") {
            continue; // crate-LOCAL spelling — see the doc comment above
        }
        let Some(leaf) = t.path.segments.last().map(|s| s.ident.to_string()) else { continue };
        let full = path_to_string(&t.path);
        // NEVER GUESS WHICH CRATE. This map is keyed by LEAF, and one signature may bind the same leaf to
        // two different crates — `fn handle(a: &dyn alpha::Handler, b: &dyn beta::Handler)`. Last-wins
        // made `a.go()` form `beta::Handler::go` and inherit BETA's reported effects onto a function that
        // only touches alpha: a fabrication, and the mirror of the sin this rung exists to close. A
        // colliding leaf is TOMBSTONED (empty value) and consumers treat it as absent, falling back to
        // the file's `use` map — the same "two candidates are dropped, never picked from" rule the
        // cross-package join already applies.
        merge_trait_qual(out, leaf, full);
    }
}

/// The TOMBSTONE RULE for a leaf-keyed qualification map, in ONE place. Two different qualified paths
/// for one leaf is not a choice to be made — it is a refusal, recorded as an empty value that every
/// consumer treats as absent and falls back from. Extracted because SOUNDNESS R586 adds a second
/// producer (the crate-wide written-qual index below) that must merge under exactly the same rule as
/// `quals_from_bounds`; two copies of a "never guess which crate" rule is the shape that produces a
/// guess.
pub(crate) fn merge_trait_qual(out: &mut HashMap<String, String>, leaf: String, full: String) {
    match out.get(&leaf) {
        Some(prev) if *prev != full => { out.insert(leaf, String::new()); }
        Some(_) => {}
        None => { out.insert(leaf, full); }
    }
}

/// SOUNDNESS R577 — EVERY CRATE-QUALIFIED TRAIT BOUND THIS FILE WRITES, wherever it writes it.
///
/// `sig_trait_quals` and `visit_local` record the QUALIFICATION a declaration was written with;
/// `trait_fields`, `rets` and the closure-parameter binder record only the BARE LEAF, because every
/// index downstream of them is leaf-keyed. The consumer then expands that leaf through the CONSUMING
/// FILE's `use` map — so the same field resolved in a scope that imported the trait and vanished in one
/// that did not. One question, four sites, three answering with less information than the fourth.
///
/// This is the shared answer for the three that cannot carry it themselves: a struct field and a fn
/// return are declared somewhere else entirely, so the fact has to survive to a crate-wide index.
///
/// NO ARM SET, DELIBERATELY. It is a `syn::visit` over every `syn::Type` in the file, so it cannot drift
/// from the declaration sites the way a hand-written field/return walker would (§F1 Q3 is exactly how
/// this defect was reached). The DERIVATION is `collect_trait_quals` — the same one `sig_trait_quals`
/// and `visit_local` use — so what counts as a qualification is decided in one place.
///
/// ONLY AN EXPLICITLY WRITTEN MULTI-SEGMENT PATH IS RECORDED (`quals_from_bounds` drops a bare leaf and
/// every `crate`/`self`/`super` spelling). A bare leaf is left to the consuming file's `use` map exactly
/// as before: this index answers only where that map has no answer at all. Conflicting spellings for one
/// leaf TOMBSTONE, so a crate binding `Handler` to two dependencies resolves it to neither.
pub(crate) fn collect_written_trait_quals(
    items: &[syn::Item],
    include_tests: bool,
    out: &mut HashMap<String, String>,
) {
    struct V<'a> {
        out: &'a mut HashMap<String, String>,
        include_tests: bool,
    }
    impl<'ast> syn::visit::Visit<'ast> for V<'_> {
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            if self.include_tests || !is_cfg_test(&m.attrs) {
                syn::visit::visit_item_mod(self, m);
            }
        }
        fn visit_type(&mut self, t: &'ast syn::Type) {
            collect_trait_quals(t, self.out);
            syn::visit::visit_type(self, t);
        }
    }
    let mut v = V { out, include_tests };
    for it in items {
        syn::visit::Visit::visit_item(&mut v, it);
    }
}

/// Walk a type for qualified trait bounds — mirrors `collect_dyn_trait_leaves`, but INCLUDES
/// `impl Trait`: a qualified bound is worth recording wherever it is spelled, and whether the receiver
/// may DISPATCH is the erasure carve-out's separate decision.
/// Public wrapper: a trait-typed LOCAL binding records its own qualified bounds, so it shadows the
/// parameter of the same name instead of inheriting that parameter's crate.
pub(crate) fn collect_trait_quals_pub(ty: &syn::Type, out: &mut HashMap<String, String>) {
    collect_trait_quals(ty, out)
}

fn collect_trait_quals(ty: &syn::Type, out: &mut HashMap<String, String>) {
    match ty {
        syn::Type::TraitObject(t) => quals_from_bounds(&t.bounds, out),
        syn::Type::ImplTrait(t) => quals_from_bounds(&t.bounds, out),
        syn::Type::Reference(r) => collect_trait_quals(&r.elem, out),
        syn::Type::Paren(p) => collect_trait_quals(&p.elem, out),
        syn::Type::Group(g) => collect_trait_quals(&g.elem, out),
        syn::Type::Slice(s) => collect_trait_quals(&s.elem, out),
        syn::Type::Array(a) => collect_trait_quals(&a.elem, out),
        syn::Type::Ptr(p) => collect_trait_quals(&p.elem, out),
        syn::Type::Tuple(t) => t.elems.iter().for_each(|e| collect_trait_quals(e, out)),
        syn::Type::Path(p) => {
            for seg in &p.path.segments {
                if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                    for a in &args.args {
                        if let syn::GenericArgument::Type(t) = a {
                            collect_trait_quals(t, out);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// SOUNDNESS R1069 — the primitive type a literal SPELLS: a suffixed number (`1u8`, `2.0f32`), a byte (`b'a'`)
/// or byte string element, a `char`, a `bool`. `None` for an unsuffixed number (inference decides it) and for
/// anything that is not a literal (a negation `-1i8` is peeled).
pub(crate) fn literal_prim_type(e: &syn::Expr) -> Option<String> {
    match e {
        syn::Expr::Paren(p) => literal_prim_type(&p.expr),
        syn::Expr::Group(g) => literal_prim_type(&g.expr),
        syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => literal_prim_type(&u.expr),
        syn::Expr::Lit(l) => match &l.lit {
            syn::Lit::Int(i) if !i.suffix().is_empty() => Some(i.suffix().to_string()),
            syn::Lit::Float(f) if !f.suffix().is_empty() => Some(f.suffix().to_string()),
            syn::Lit::Byte(_) => Some("u8".to_string()),
            syn::Lit::Char(_) => Some("char".to_string()),
            syn::Lit::Bool(_) => Some("bool".to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// SOUNDNESS R582 — THE ELEMENT EXPRESSIONS OF A COLLECTION LITERAL: `[a, b]`, `[a; n]`, `vec![a, b]`,
/// `vec![a; n]`. `None` for anything else.
///
/// The two element resolvers (`resolve_elem_type` and `resolve_elem_trait_leaves`) between them carry
/// thirteen arms and NEITHER had one for a collection written out in the source, so
/// `let v = vec![s]; for x in v { x.emit() }` lost the element entirely — no row, no `Unknown`, no
/// `invisible`, over a body that reads a file — while the ANNOTATED spelling of the same statement
/// charged. The defect is not in the `let` binder (it already asks both resolvers); it is that the
/// collection had no answer to give.
///
/// ONE helper for both resolvers, deliberately: they already disagree about arms (§F1 Q3, and R575 is
/// this codebase's open instance of exactly that), and the question "which expressions are the elements
/// of this literal" has one answer.
pub(crate) fn collection_literal_elems(expr: &syn::Expr) -> Option<Vec<syn::Expr>> {
    match expr {
        syn::Expr::Array(a) => Some(a.elems.iter().cloned().collect()),
        // `[x; n]` — every element IS `x`, so one expression answers for the whole collection.
        syn::Expr::Repeat(r) => Some(vec![(*r.expr).clone()]),
        syn::Expr::Macro(m) => {
            if m.mac.path.segments.last()?.ident != "vec" {
                return None;
            }
            // `respan_call_site` is REQUIRED, not hygiene — see `macro_reading`: these tokens were
            // parsed on another thread and syn's span JOIN aborts the parser without it.
            let tokens = crate::model::respan_call_site(m.mac.tokens.clone());
            let comma = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
            if let Ok(exprs) = syn::parse::Parser::parse2(comma, tokens.clone()) {
                return Some(exprs.into_iter().collect());
            }
            // `vec![x; n]`, which the comma parser cannot read. Same rule as `Expr::Repeat`.
            let semi = syn::punctuated::Punctuated::<syn::Expr, syn::Token![;]>::parse_terminated;
            let exprs = syn::parse::Parser::parse2(semi, tokens).ok()?;
            exprs.into_iter().next().map(|e| vec![e])
        }
        _ => None,
    }
}

/// The trait leaves of a type-param-bound list (`T: Store + Send` -> ["Store", "Send"]). Marker
/// bounds need no filtering here: a leaf only ever matters if it later matches a local trait or a
/// local impl, and nobody locally declares `trait Send`.
///
/// SOUNDNESS R483 — EXCEPT A `?Trait` RELAXATION, WHICH IS NOT A BOUND AND WAS BEING RECORDED AS ONE.
/// `T: ?Sized` REMOVES the implicit `Sized` bound; it guarantees nothing about `T` and no method is
/// reachable through it. The sentence above ("a leaf only matters if it matches a local trait") was
/// true when written and stopped being true the moment a leaf could DISPLACE something: a field's
/// dispatch leaves suppress its concrete `fields` entry, so `struct Mutex<T: ?Sized>(PhantomData<..>,
/// parking_lot::Mutex<T>)` reported `["Sized"]` — `trait_leaves` peels `Mutex` and finds the param —
/// and the entry naming the REAL `parking_lot::Mutex` went with it. Measured over 1,608 crates: of the
/// 19 rows the first A/B REMOVED, THIRTEEN were this — tokio's
/// `loom::std::parking_lot::Mutex::{lock,try_lock,get_mut}` (3), async-lock 2.8.0/3.4.2's
/// `MutexGuard::drop`/`MutexGuardArc::drop`/`Lock::poll`/`poll_with_strategy` family (8), and
/// regex-lite/fancy-regex's `ReplacerRef::replace_append` (2) — each losing a disclosed `invisible` or
/// `Unknown` and going ABSENT, the cardinal-sin direction. (The remaining 6 were diesel's and have a
/// different, benign cause; the CHANGELOG entry traces them.) The MODIFIER is the discriminator, not
/// the name: `T: Sized` is a real (if useless) bound, `T: ?Sized` is its removal.
/// SOUNDNESS R1495 — the crate's `type` aliases to a TRAIT OBJECT (`type B = Box<dyn Tw>;`, `type A<'a> = &'a dyn Tw;`,
/// `type D = dyn Tw;`, `Rc`/`Arc`/`Pin` wrappers): alias LEAF -> the object's trait leaves, and the crate's own module
/// names. A value typed through such an alias named no type and no trait, so `r.tw()` on `r: B` formed nothing and the
/// caller read ABSENT over the implementor's write, while the WRITTEN `r: Box<dyn Tw>` dispatched over `Tw`'s implementors
/// (EXECUTED rustagent-r1494 fx1 `a_*`; the previous lane's `sib/s9`, `s6`, `s10`). `trait_leaves` answers the alias exactly
/// as it answers the written type, so every position that asks it (parameter, `let`, element, return) agrees.
///
/// Only an alias leaf the WHOLE crate agrees on: a leaf that is also a struct / enum / union / trait, a non-object alias,
/// or a name a `use` brings in from outside the crate is withdrawn (Pass A's `file_decl_fact` conflict rule), so the
/// lookup can only ever answer for a name that, wherever it is written in this crate, is that alias. A multi-segment path
/// is asked only when it is rooted at `crate`/`self`/`super` or at one of the crate's own modules. `Fn*`-only objects are
/// R161's (`callable_aliases`) and are not recorded. Installed per crate, after the last decl merge and before Pass B;
/// EMPTY during Pass A, so a cached Pass A fact cannot depend on it. `CANDOR_R1495_OFF=1`.
/// SOUNDNESS R1495 — (alias leaf -> trait-object leaves, the crate's own module names).
pub(crate) type DynAliasMaps = (HashMap<String, Vec<String>>, std::collections::HashSet<String>);

pub(crate) static DYN_ALIASES: std::sync::OnceLock<std::sync::RwLock<DynAliasMaps>> =
    std::sync::OnceLock::new();

pub(crate) fn dyn_alias_cell() -> &'static std::sync::RwLock<DynAliasMaps> {
    DYN_ALIASES.get_or_init(|| std::sync::RwLock::new(Default::default()))
}

/// SOUNDNESS R1495 — `rets` key: alias leaf -> its trait-object leaves (`""` = this leaf names something else here).
pub(crate) const DYN_ALIAS_PREFIX: &str = "<dynalias>";
/// SOUNDNESS R1495 — `rets` key: a module this crate declares (value `"1"`).
pub(crate) const LOCAL_MOD_PREFIX: &str = "<localmod>";

thread_local! {
    /// SOUNDNESS R1495 — Pass A's view: THIS FILE's own trait-object aliases (`decls::seed_dyn_aliases`), set for the
    /// length of the file's decl walk. A fact from another file cannot enter a `FileDecls` (it is keyed on one file's
    /// content), the boundary R177 states for `callable_aliases`; the crate-wide map is Pass B's (`DYN_ALIASES`).
    static FILE_DYN_ALIASES: std::cell::RefCell<DynAliasMaps> =
        std::cell::RefCell::new(Default::default());
}

/// Install (or, with an empty map, clear) the current file's trait-object aliases for Pass A. See `FILE_DYN_ALIASES`.
pub(crate) fn set_file_dyn_aliases(m: DynAliasMaps) {
    FILE_DYN_ALIASES.with(|c| *c.borrow_mut() = m);
}

/// SOUNDNESS R1495 — `dyn_alias_leaves_of` over a RECORDED type path (`crate::al::B`, `B`), as Pass A filed it.
pub(crate) fn dyn_alias_leaves_str(t: &str) -> Option<Vec<String>> {
    if t.contains(crate::decls::ALIAS_ALT_SEP) || t.contains('<') || t.contains('\u{1}') {
        return None;
    }
    let p: syn::Path = syn::parse_str(t).ok()?;
    dyn_alias_leaves_of(&p)
}

fn dyn_alias_leaves_of(path: &syn::Path) -> Option<Vec<String>> {
    let leaf = path.segments.last()?.ident.to_string();
    let root = (path.segments.len() > 1).then(|| path.segments[0].ident.to_string());
    let pick = |map: &HashMap<String, Vec<String>>, mods: &std::collections::HashSet<String>| -> Option<Vec<String>> {
        let hit = map.get(&leaf)?;
        if let Some(r) = &root {
            if !matches!(r.as_str(), "crate" | "self" | "super") && !mods.contains(r) {
                return None;
            }
        }
        Some(hit.clone())
    };
    let hit = {
        let cell = dyn_alias_cell().read().ok()?;
        if cell.0.is_empty() {
            FILE_DYN_ALIASES.with(|c| {
                let c = c.borrow();
                pick(&c.0, &c.1)
            })
        } else {
            pick(&cell.0, &cell.1)
        }
    }?;
    if reach_debug() || candor_report::env::trace("CANDOR_R1495_INSTR") {
        eprintln!("R1495ALIAS\t{leaf}\t{}", hit.join(",")); // §E1 REACH COUNTER
    }
    Some(hit)
}

/// SOUNDNESS R1495 — the trait leaves of a `type` alias's right-hand side when it IS a trait object (bare, behind a
/// reference, or inside the wrappers `trait_leaves` peels); empty otherwise. Read with NO generic bounds, so an alias to
/// one of its own parameters (`type B<T> = Box<T>`) names nothing. `Fn*`-only objects are R161's.
pub(crate) fn alias_rhs_object_leaves(ty: &syn::Type) -> Vec<String> {
    fn object(t: &syn::Type) -> bool {
        match t {
            syn::Type::TraitObject(_) => true,
            syn::Type::Reference(r) => object(&r.elem),
            syn::Type::Paren(p) => object(&p.elem),
            syn::Type::Group(g) => object(&g.elem),
            syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().is_some_and(|seg| {
                matches!(seg.ident.to_string().as_str(), "Box" | "Rc" | "Arc" | "Pin")
                    && matches!(&seg.arguments, syn::PathArguments::AngleBracketed(a)
                        if a.args.iter().find_map(|g| match g { syn::GenericArgument::Type(t) => Some(t), _ => None })
                            .is_some_and(object))
            }),
            _ => false,
        }
    }
    if !object(ty) {
        // An alias to another trait-object alias (`type B = B0;`), when that one is known here.
        let mut t = ty;
        while let syn::Type::Paren(p) = t {
            t = &p.elem;
        }
        return match t {
            syn::Type::Path(p) if p.qself.is_none() => dyn_alias_leaves_of(&p.path)
                .filter(|l| !l.iter().all(|x| matches!(x.as_str(), "Fn" | "FnMut" | "FnOnce")))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
    }
    let l = trait_leaves(ty, &HashMap::new());
    if l.iter().all(|x| matches!(x.as_str(), "Fn" | "FnMut" | "FnOnce")) {
        return Vec::new();
    }
    l
}

pub(crate) fn bound_leaves(bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>) -> Vec<String> {
    bounds
        .iter()
        .filter_map(|b| match b {
            syn::TypeParamBound::Trait(t)
                if !matches!(t.modifier, syn::TraitBoundModifier::Maybe(_)) =>
            {
                t.path.segments.last().map(|s| s.ident.to_string())
            }
            _ => None,
        })
        .collect()
}

/// SOUNDNESS R535 — is this cast target an UNSIZING cast, i.e. does it name a trait object or an
/// opaque `impl Trait` (bare, behind a reference, or inside one wrapper)?
///
/// MEASURED, and the measurement is why this exists rather than calling `trait_leaves` directly on the
/// cast type. `trait_leaves` answers for a BARE IDENT out of `generic_bounds`, and a where-clause can
/// bind a CONCRETE type: moxcms-0.8.1 declares `where u32: AsPrimitive<T>`, so
/// `((src * max).round() as u32).min(max as u32)` resolved `min` to `num_traits#AsPrimitive::min` — a
/// trait that has no `min`. The effect set stayed `[]`, but the row gained a `dispatchesOn` edge to a
/// method that does not exist and an `invisible: ["num_traits"]` beside it. A numeric cast does not
/// change what a receiver dispatches to; only an unsizing cast does, and that is the whole of the case
/// R535 was written for (`(subscriber as &dyn Subscriber).is::<..>()`, which is real and is now
/// disclosed). Narrowing a widening of my OWN is not the denylist rule — there is no sound
/// over-approximation here to preserve, there is a fabricated dispatch target to not introduce.
pub(crate) fn is_unsizing_cast_target(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::TraitObject(_) | syn::Type::ImplTrait(_) => true,
        syn::Type::Reference(r) => is_unsizing_cast_target(&r.elem),
        syn::Type::Paren(p) => is_unsizing_cast_target(&p.elem),
        syn::Type::Group(g) => is_unsizing_cast_target(&g.elem),
        // `Box::new(x) as Box<dyn T>` / `Arc<dyn T>` — one wrapper level, the same wrapper question
        // `trait_leaves` answers below; this only decides WHETHER to ask it.
        syn::Type::Path(p) => p
            .path
            .segments
            .last()
            .and_then(|seg| match &seg.arguments {
                syn::PathArguments::AngleBracketed(a) => Some(a),
                _ => None,
            })
            .is_some_and(|a| {
                a.args.iter().any(|g| matches!(g, syn::GenericArgument::Type(t) if is_unsizing_cast_target(t)))
            }),
        _ => false,
    }
}

/// The trait bound leaves of a DISPATCH-typed `syn::Type`: `&dyn T`, `impl T`, `Box<dyn T>` (and the
/// other single-arg smart pointers), or a bare generic param `X` declared `X: T`. Returns empty for
/// a concrete type — `type_path` owns those.
pub(crate) fn trait_leaves(ty: &syn::Type, generic_bounds: &HashMap<String, Vec<String>>) -> Vec<String> {
    match ty {
        syn::Type::Reference(r) => trait_leaves(&r.elem, generic_bounds),
        syn::Type::Paren(p) => trait_leaves(&p.elem, generic_bounds),
        syn::Type::Group(g) => trait_leaves(&g.elem, generic_bounds),
        syn::Type::TraitObject(t) => bound_leaves(&t.bounds),
        syn::Type::ImplTrait(t) => bound_leaves(&t.bounds),
        syn::Type::Path(p) => {
            if let Some(id) = p.path.get_ident() {
                if let Some(b) = generic_bounds.get(&id.to_string()) {
                    return b.clone();
                }
                return dyn_alias_leaves_of(&p.path).unwrap_or_default();
            }
            if p.qself.is_none() {
                if let Some(l) = dyn_alias_leaves_of(&p.path) {
                    return l;
                }
            }
            // Box<dyn T> / Rc / Arc / RefCell / Mutex / RwLock — peel the wrapper, recurse on the arg.
            //
            // SOUNDNESS R380 — `Option` BELONGS HERE AND WAS MISSING, which is why an
            // `Option<Box<dyn Doer>>` field had no entry in `trait_fields` at all and every chain
            // through it resolved to nothing. The binder spelling `if let Some(h) = &self.opt { h.go() }`
            // charges correctly, but it does so through the Option-PAYLOAD binder route, not this index —
            // so it looked like a control proving the field was recorded when it proves something else.
            // A row's stated mechanism is a hypothesis too.
            //
            // Peeling `Option` is sound in the strict sense: the field can YIELD a `dyn Doer` and nothing
            // else, and `self.opt.go()` does not compile, so the only way to reach the method is through
            // an unwrap — which is exactly the chain the caller writes. `Result` is deliberately NOT added
            // with it: its `Err` arm is a different type, and R347 already priced the shape where a peel
            // hands a closure an error value it types as the payload (`async-process`'s
            // `unwrap_or_else(|x| x.into_inner())`, which fabricated `Exec`). One wrapper, measured.
            let Some(seg) = p.path.segments.last() else { return Vec::new() };
            // SOUNDNESS R401 — `Pin` and `ManuallyDrop` join the list, and the criterion is the one
            // `elem_trait_leaves` states below rather than a longer list of names: a wrapper belongs in
            // THIS resolver only when the receiver genuinely IS the inner type, because peeling one that
            // is not fabricates a receiver. Both qualify by Deref and nothing weaker —
            // `impl<P: Deref> Deref for Pin<P> { type Target = P::Target; }` and
            // `impl<T> Deref for ManuallyDrop<T> { type Target = T; }` — so `p.go()` on a
            // `Pin<Box<dyn Doer>>` COMPILES and dispatches to the trait object. `Pin<Box<dyn _>>` is the
            // dominant async spelling, and it read silent-pure.
            //
            // MEASURED ABSENT on HEAD with `Box`/`Arc`/`Vec[i]` charging in the same scan as controls.
            //
            // `Weak` and a `HashMap` VALUE are the other two R401 names and are deliberately NOT here:
            // neither Derefs, so `w.go()` does not compile and the method is reached through a named
            // accessor (`upgrade()`, `get()`). They belong to the ELEMENT route, which is where a
            // payload reached through an accessor is already modelled — putting them here would be the
            // `OnceLock` mistake that comment warns about, one row later.
            let wrapper = matches!(seg.ident.to_string().as_str(), "Box" | "Rc" | "Arc" | "RefCell" | "Mutex" | "RwLock" | "Cell" | "Option" | "Pin" | "ManuallyDrop");
            if !wrapper {
                return Vec::new();
            }
            let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return Vec::new() };
            args.args
                .iter()
                .find_map(|a| match a {
                    syn::GenericArgument::Type(inner) => Some(trait_leaves(inner, generic_bounds)),
                    _ => None,
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Whether a type is an INVOKABLE callback — a bare fn pointer (`fn()`), an `impl`/`dyn Fn[Mut/Once]`, a
/// generic param bound by `Fn*`, a `Box`/`Rc`/`Arc<dyn Fn*>`, or a `Box`/`Rc`/`Arc`/`Symbol<T>` wrapping
/// any of the above (peeled and re-checked recursively, `Symbol` being `libloading`'s opaque
/// runtime-resolved-FFI-symbol handle). A value of such a type called as `cb()` invokes a body the
/// syntactic scan cannot see, so the enclosing fn can't be certified pure — it MUST read `Unknown`, never
/// silently pure (SPEC §4). The non-bare forms are exactly where `trait_leaves` finds an
/// `Fn`/`FnMut`/`FnOnce` leaf; `Type::BareFn` carries no trait so it's matched explicitly.
///
/// SOUNDNESS R161 — `callable_aliases` is the crate-wide set of `type NAME = <callable>` LEAF names.
/// Without it a NOMINAL ALIAS was a hole in every position at once: `pub type AutoExtension =
/// fn(Connection) -> Result<()>` made `fn init(.., ax: AutoExtension)` read a bare `[]` with no
/// `unknownWhy` — an affirmative purity claim over an opaque caller-supplied body — on published
/// rusqlite 0.40.2, and the same alias in a `let` annotation or a closure param was equally silent.
/// A leaf-NAME match, like every other index in this file: this scanner is syntactic and cannot ask
/// rustc whether some other crate's same-named type is the one in scope. A collision can only ever turn
/// a call into an honest `Unknown` (it names no effect), which is the direction that cannot fabricate.
pub(crate) fn is_callable_type(
    ty: &syn::Type,
    generic_bounds: &HashMap<String, Vec<String>>,
    callable_aliases: &std::collections::HashSet<String>,
) -> bool {
    match ty {
        syn::Type::BareFn(_) => true,
        syn::Type::Reference(r) => is_callable_type(&r.elem, generic_bounds, callable_aliases),
        syn::Type::Paren(p) => is_callable_type(&p.elem, generic_bounds, callable_aliases),
        syn::Type::Group(g) => is_callable_type(&g.elem, generic_bounds, callable_aliases),
        syn::Type::Path(p) => {
            if trait_leaves(ty, generic_bounds).iter().any(|l| matches!(l.as_str(), "Fn" | "FnMut" | "FnOnce")) {
                return true;
            }
            // R161, the ALIAS arm. Checked before the wrapper peel so `Alias` and `Option<Alias>` and
            // `Box<Alias>` all answer the same way (the peel below recurses back into here).
            if p.path.segments.last().is_some_and(|s| callable_aliases.contains(&s.ident.to_string())) {
                // §E1 HIT COUNTER — an unchanged row is not evidence the new code ran. Same switch, same
                // shape as R160's `SELFALIAS` line; gated on the cheap set hit so the env lookup is off
                // the hot path.
                if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("R161ALIAS {}", path_to_string(&p.path));
                }
                return true;
            }
            // R161, the `Option`/`Result` arm. A PARAMETER position never peeled these — only
            // `record_return` did, for a fn's own RETURN type — so `f: Option<fn(&str)>` was not callable
            // here and the `if let Some(g) = f { g(p) }` / `match` / `.map(|g| g(p))` binders never hedged
            // `g` into `fn_typed_vars`: the fn vanished from `functions[]` entirely. `Option<Box<dyn Fn>>`
            // was never affected, which is why this was invisible — `trait_leaves` peels `Box`, and the
            // BARE fn pointer is the one payload that carries no trait to peel to.
            let inner = unwrap_result_option(ty);
            if !std::ptr::eq(inner, ty) && is_callable_type(inner, generic_bounds, callable_aliases) {
                if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("R161OPT {}", path_to_string(&p.path));
                }
                return true;
            }
            // An OPAQUE RUNTIME-RESOLVED-SYMBOL wrapper. `libloading::Symbol<T>` (and its
            // `os::unix`/`os::windows` twins, which share the leaf name) is a `Deref<Target = T>` handle
            // onto a dynamically-loaded symbol; invoking it runs T's body, which is exactly as opaque to
            // this syntactic scan as a bare `fn()` — a pointer resolved at runtime and then called through
            // this wrapper read silent-pure (SOUNDNESS.md) because `is_callable_type` matched a `fn()`/
            // `dyn Fn*` ANNOTATION directly but never a NAMED type wrapping one. `Box`/`Rc`/`Arc` are
            // peeled the same way, closing the identical (previously unnoticed) hole for a boxed/shared
            // bare fn pointer (`Box<fn()>`), which nothing here recognised either.
            //
            // This is a NAME match on the leaf segment, not a type-resolved one: rust-scan is syntactic
            // and has no way to ask rustc whether some OTHER crate's unrelated `Symbol<T>` is the one in
            // scope. That can only ever turn a call `sym()` into an honest `Unknown` (never fabricate a
            // specific effect) — and the call syntax `sym()` only compiles at all if T really is callable,
            // so a same-named non-callable `Symbol<T>` from an unrelated crate is not even reachable here.
            // rust-deep (rustc-typed) does not need this special case: it asks rustc what the type is.
            let Some(seg) = p.path.segments.last() else { return false };
            let wrapper = matches!(seg.ident.to_string().as_str(), "Box" | "Rc" | "Arc" | "Symbol");
            if !wrapper {
                return false;
            }
            let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return false };
            args.args
                .iter()
                .any(|a| matches!(a, syn::GenericArgument::Type(inner) if is_callable_type(inner, generic_bounds, callable_aliases)))
        }
        _ => trait_leaves(ty, generic_bounds)
            .iter()
            .any(|l| matches!(l.as_str(), "Fn" | "FnMut" | "FnOnce")),
    }
}

/// The tail (value) expression of a block, if it ends in one (`{ … ; expr }` with no trailing `;`).
pub(crate) fn block_tail_expr(b: &syn::Block) -> Option<&syn::Expr> {
    match b.stmts.last() {
        Some(syn::Stmt::Expr(e, None)) => Some(e),
        _ => None,
    }
}

/// SOUNDNESS R271 — the ONE authority for "which sub-expressions can this expression evaluate TO,
/// as a value". Peels the expression wrappers that pass a value through UNCHANGED and returns the
/// operand expressions at the leaves: a `match`/`if` yields one per arm/branch (both of them —
/// a value read from only the THEN branch is a dataflow merge judged by adjacency, §F1 question 1),
/// a block or `unsafe {}` yields its tail, `*`/`as`/`&`/`?`/`.await`/parens yield their operand,
/// and an INDEXED ARRAY LITERAL (`[cb][0]`) yields its elements.
///
/// Two consumers ask this question and they used to answer it separately, which is how it drifted:
/// `expr_is_fn_typed` peeled `&`/paren/group/`?`/`.await` and an `if`'s THEN branch, while the
/// named-fn-by-value edge for an invoking adapter peeled NOTHING and matched a bare `syn::Expr::Path`.
/// So `v.retain(match 0 { _ => local_eff })`, over a fn the scanner can read and KNOWS writes a file,
/// was ABSENT from `functions[]` — not a lost hedge, a lost KNOWN effect. Measured over a generated
/// 270-cell matrix: 8 of 10 wrappers x 7 access paths x {invoking adapter, bound-then-called} silent,
/// on `v0.35.0` and on HEAD alike.
///
/// DIRECTION IT FAILS IN. Toward SILENCE, unchanged, for every wrapper NOT listed: a `loop`/`while`
/// whose value arrives via `break`, a subscript of a real collection (`xs[i]` — the sound answer needs
/// element typing, and peeling to the BASE path would let an unrelated same-named leaf be resolved as
/// a callee, which is the leaf-collision fabrication class), and any wrapper reached through a call
/// this fn does not model. It never invents an operand: every expression returned is a real
/// sub-expression of the input, so a consumer that resolves nothing for it is exactly as silent as
/// before. Each sub-expression is visited at most once, so the output is linear in the AST.
pub(crate) fn callable_operands<'a>(expr: &'a syn::Expr, out: &mut Vec<&'a syn::Expr>) {
    match expr {
        syn::Expr::Paren(e) => callable_operands(&e.expr, out),
        syn::Expr::Group(e) => callable_operands(&e.expr, out),
        syn::Expr::Reference(e) => callable_operands(&e.expr, out),
        syn::Expr::Try(e) => callable_operands(&e.expr, out),
        syn::Expr::Await(e) => callable_operands(&e.base, out),
        syn::Expr::Cast(e) => callable_operands(&e.expr, out),
        // The CAST'S OWN TARGET TYPE is deliberately NOT consulted. `is_callable_type(&e.ty)` would
        // make `local_pure as Cb` opaque, degrading a provably pure, locally visible callee to
        // `Unknown` — the over-charge control this change must not worsen. `transmute::<_, F>` reads
        // its turbofish because there the OPERAND is a raw pointer and no other information exists.
        syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => callable_operands(&u.expr, out),
        syn::Expr::Block(b) => match block_tail_expr(&b.block) {
            Some(t) => callable_operands(t, out),
            None => out.push(expr),
        },
        syn::Expr::Unsafe(u) => match block_tail_expr(&u.block) {
            Some(t) => callable_operands(t, out),
            None => out.push(expr),
        },
        syn::Expr::If(e) => {
            if let Some(t) = block_tail_expr(&e.then_branch) {
                callable_operands(t, out);
            }
            if let Some((_, els)) = &e.else_branch {
                callable_operands(els, out);
            }
        }
        syn::Expr::Match(m) => {
            for arm in &m.arms {
                callable_operands(&arm.body, out);
            }
        }
        // `[cb][0]` — an ARRAY LITERAL subscripted. Only the literal: see the direction note above.
        syn::Expr::Index(i) => match &*i.expr {
            syn::Expr::Array(a) => {
                for e in &a.elems {
                    callable_operands(e, out);
                }
            }
            _ => out.push(expr),
        },
        _ => out.push(expr),
    }
}

/// [`callable_operands`] as an owned vector — the form both consumers use.
pub(crate) fn callable_operand_list(expr: &syn::Expr) -> Vec<&syn::Expr> {
    let mut v = Vec::new();
    callable_operands(expr, &mut v);
    v
}

/// The params of a signature that are invokable callbacks (`is_callable_type`) — so `cb()` on one reads
/// the honest `Unknown` instead of being silently dropped as a phantom call to a free fn `cb`.
pub(crate) fn seed_fn_typed_vars(
    sig: &syn::Signature,
    callable_aliases: &std::collections::HashSet<String>,
) -> std::collections::HashSet<String> {
    let gb = generic_bounds_of(sig);
    callable_param_names(sig, &gb, callable_aliases).into_iter().collect()
}

/// The names a signature binds to a CALLABLE: a plain `f: F` / `f: fn(..)` / `f: &dyn Fn(..)` parameter, and (SOUNDNESS
/// R1833) each name of a TUPLE-destructured parameter whose own component is callable (`(f, q): (F, &str)`), which
/// `seed_fn_typed_vars` read as nothing at all: `fn top((f, q): (F, &str)) { f(q) }` was silent over an executed write at
/// the top level and nested alike (Fable's R1832 merge review, fx/h3 `t8`, `n8`). The tuple half is behind
/// `CANDOR_R1833_OFF`. Shared by the top-level seed and the nested-fn hedge (`CallCollector::visit_item_fn`).
pub(crate) fn callable_param_names(
    sig: &syn::Signature,
    gb: &HashMap<String, Vec<String>>,
    callable_aliases: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for arg in &sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { continue };
        match (&*pt.pat, &*pt.ty) {
            (syn::Pat::Ident(id), ty) => {
                if is_callable_type(ty, gb, callable_aliases) {
                    out.push(id.ident.to_string());
                }
            }
            (syn::Pat::Tuple(tp), syn::Type::Tuple(tt))
                if tp.elems.len() == tt.elems.len() && !candor_report::env::switch("CANDOR_R1833_OFF") =>
            {
                for (p, t) in tp.elems.iter().zip(tt.elems.iter()) {
                    if let syn::Pat::Ident(id) = p {
                        if is_callable_type(t, gb, callable_aliases) {
                            out.push(id.ident.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// `X -> [trait leaves]` for a signature's generic params, from both inline bounds (`fn f<X: Store>`)
/// and where-clauses (`where X: Store`).
pub(crate) fn generic_bounds_of(sig: &syn::Signature) -> HashMap<String, Vec<String>> {
    generic_bounds_of_generics(&sig.generics)
}

/// SOUNDNESS R1140 — a `where` predicate whose bounded type is a bare name that is NOT a type parameter in
/// scope bounds a CONCRETE type (`fn f<T>(d: D, t: T) where D: Add<T>`), not a generic one. Rust resolves a
/// bare name in a `where` clause to a generic parameter only when one of that name is declared by the fn or
/// by its enclosing `impl` (a nested fn cannot name an outer fn's parameters, E0401); otherwise it is the
/// type. `generic_bounds_of_generics` files every predicate under its name, so `d: D` was read as
/// dispatch-typed over `Add`: `d + t` formed no edge to `D`'s own impl and `d.method()` none to `D::method`
/// (EXECUTED: both write; both ABSENT on 0.40.6).
///
/// Returns a copy of `sig` without those predicates, or `None` when there are none. The test is the
/// DECLARATION scope, which the syntax gives completely: the fn's own parameters, the enclosing impl's
/// (`impl_generics`), and `Self`. A trait's DEFAULT body is left alone (`in_trait_default`): its trait's own
/// generics are not passed here, so a predicate on one of them could not be told from a concrete type.
pub(crate) fn strip_concrete_where(
    sig: &syn::Signature,
    impl_generics: Option<&syn::Generics>,
    in_trait_default: bool,
) -> Option<syn::Signature> {
    if in_trait_default {
        return None;
    }
    let w = sig.generics.where_clause.as_ref()?;
    let declared = |id: &syn::Ident| {
        id == "Self"
            || sig.generics.type_params().any(|t| t.ident == *id)
            || impl_generics.is_some_and(|g| g.type_params().any(|t| t.ident == *id))
    };
    let concrete = |p: &syn::WherePredicate| match p {
        syn::WherePredicate::Type(pt) => match &pt.bounded_ty {
            // A PRIMITIVE or `str` is left alone: its values' methods resolve through the crate's own trait
            // impls only weakly (a `&str` receiver of `value.serialize_unsized(s)` reached nothing), so the
            // generic reading — dispatch over the bound's local implementors, with its `dispatchesOn` key —
            // is the better answer there (measured: rkyv `ArchivedString::serialize_from_str` under
            // `where str: SerializeUnsized<S>` lost its edge to `str::serialize_unsized` and its join key).
            syn::Type::Path(tp) if tp.qself.is_none() => tp.path.get_ident().is_some_and(|id| {
                !declared(id) && !crate::model::PRIMITIVE_LEAVES.contains(&id.to_string().as_str()) && id != "str"
            }),
            _ => false,
        },
        _ => false,
    };
    if !w.predicates.iter().any(concrete) {
        return None;
    }
    let mut out = sig.clone();
    if let Some(wc) = out.generics.where_clause.as_mut() {
        wc.predicates = std::mem::take(&mut wc.predicates).into_pairs().filter(|p| !concrete(p.value())).collect();
        if candor_report::env::trace("CANDOR_R1140_INSTR") {
            eprintln!("R1140WHERE\t{}", sig.ident); // §E1 REACH COUNTER, on the CHANGED branch only
        }
    }
    Some(out)
}

/// Generic `T -> [trait bounds]` for any `syn::Generics` — a fn signature's OR a TYPE's own generics
/// (`struct Pipe<T: Saver>`), covering both the inline `<T: P>` bound and the `where T: P` clause. Reused so
/// a struct field typed `T` resolves to its bound (else `self.item.save()` on such a field read silent-pure).
/// SOUNDNESS R1279 — the `where` predicates whose bounded type is an associated-type PROJECTION of a type parameter
/// (`T::Archived: Deserialize<T, D>`), keyed by the projection's path (`T::Archived`). `generic_bounds_of_generics`
/// files bare-identifier predicates only, and is left exactly as it is.
pub(crate) fn projection_bounds_of_generics(generics: &syn::Generics) -> HashMap<String, Vec<String>> {
    let mut m: HashMap<String, Vec<String>> = HashMap::new();
    let params: Vec<String> = generics.type_params().map(|t| t.ident.to_string()).collect();
    if let Some(w) = &generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                if let syn::Type::Path(p) = &pt.bounded_ty {
                    if p.qself.is_none() && p.path.segments.len() == 2
                        && p.path.segments.iter().all(|s| s.arguments.is_none())
                        && params.iter().any(|g| p.path.segments[0].ident == g.as_str())
                    {
                        let key = format!("{}::{}", p.path.segments[0].ident, p.path.segments[1].ident);
                        let leaves = bound_leaves(&pt.bounds);
                        if !leaves.is_empty() {
                            m.entry(key).or_default().extend(leaves);
                        }
                    }
                }
            }
        }
    }
    m
}

pub(crate) fn generic_bounds_of_generics(generics: &syn::Generics) -> HashMap<String, Vec<String>> {
    let mut m: HashMap<String, Vec<String>> = HashMap::new();
    for gp in &generics.params {
        if let syn::GenericParam::Type(tp) = gp {
            let leaves = bound_leaves(&tp.bounds);
            if !leaves.is_empty() {
                m.entry(tp.ident.to_string()).or_default().extend(leaves);
            }
        }
    }
    if let Some(w) = &generics.where_clause {
        for pred in &w.predicates {
            if let syn::WherePredicate::Type(pt) = pred {
                if let syn::Type::Path(p) = &pt.bounded_ty {
                    if let Some(id) = p.path.get_ident() {
                        let leaves = bound_leaves(&pt.bounds);
                        if !leaves.is_empty() {
                            m.entry(id.to_string()).or_default().extend(leaves);
                        }
                    }
                }
            }
        }
    }
    m
}

/// The (use-expanded) type path of a `syn::Type`, ignoring references and generic args:
/// `&reqwest::Client` -> `reqwest::Client`, `Pool<Postgres>` -> `sqlx::Pool` (via `uses`). `None` for
/// non-nameable types (impl Trait, tuples, …) where there's nothing to classify a method against.
/// SOUNDNESS R899 — the first written segment of a type's path under references (`&Backend`,
/// `&mut m::T` -> `Backend`, `m`): the name a `#[cfg]`-duplicated `use` binds.
pub(crate) fn type_written_head(ty: &syn::Type) -> Option<String> {
    let mut t = ty;
    while let syn::Type::Reference(r) = t {
        t = &r.elem;
    }
    match t {
        syn::Type::Path(tp) if tp.qself.is_none() => tp.path.segments.first().map(|s| s.ident.to_string()),
        _ => None,
    }
}

pub(crate) fn type_path(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<String> {
    type_path_b(ty, uses).map(|(t, _)| t)
}

/// SOUNDNESS R718, THE OWNED-WITH-A-BORROW HALF — `type_path` AND whether the leaf it answers was reached THROUGH a reference.
/// `type_path` is the ONE authority for which layers are peeled on the way to a field's type; the
/// ownership question has to be asked along that SAME walk, because it is a question about the leaf
/// this function returns and not about the declared type as a whole. `type_borrows(&f.ty)` asked the
/// whole type — "is there a `&` ANYWHERE?" — and so `t: TempFile<&'a Path>` read as borrowed although
/// the leaf, `TempFile`, is OWNED and its `Drop` runs in the constructing frame (EXECUTED: 1 drop, the
/// file really removed). A `&` inside a GENERIC ARGUMENT of the leaf is not on this walk and does not
/// make the leaf borrowed. Returning the flag from the walk itself rather than re-implementing the peel
/// list beside it is §G: two copies of one peel drift, and here the drift is a silence.
pub(crate) fn type_path_b(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<(String, bool)> {
    match ty {
        syn::Type::Reference(r) => type_path_b(&r.elem, uses).map(|(t, _)| (t, true)),
        syn::Type::Paren(p) => type_path_b(&p.elem, uses),
        syn::Type::Group(g) => type_path_b(&g.elem, uses),
        syn::Type::Path(p) => {
            // A transparent OWNED smart-pointer wrapper (`Box<T>`/`Arc<T>`/`Rc<T>`) auto-derefs:
            // `wrapper.method()` dispatches to `T`'s method. Peel to `T` so the method resolves against
            // the POINTEE — without this, a `.method()` on an `Arc<Inner>` field/local/param resolved to
            // "Arc" (no impl in crate) and the call was SILENTLY DROPPED, not even Unknown (a §4
            // under-report). Arc/Rc/Box receivers are ubiquitous in real Rust (found by corpus-testing
            // duct + crates: it dropped duct's whole public-API Exec). Mirrors elem_type's wrapper-peel.
            // Only these three (owned, Deref-to-T); Mutex/RefCell need an explicit .lock()/.borrow().
            if let Some(seg) = p.path.segments.last() {
                // SOUNDNESS R980 — and `Pin<P>`, which derefs to `P::Target`: a `p: Pin<&mut Req>`
                // parameter's `p.poll(cx)` is `Req::poll` (fixture `rustagent-rel/p1` `e_pin_param`).
                // SOUNDNESS R1036 — and a lock/borrow GUARD, which derefs to what it guards: `fn get() ->
                // MutexGuard<'static, Runtime>` then `get().write(..)` is `Runtime::write` (snapbox's
                // `Data::write_to`, a dropped edge in every arm). Only by its RESOLVED std path: a crate's own
                // `Ref<T>` is its own type.
                let guard = matches!(
                    seg.ident.to_string().as_str(),
                    "MutexGuard" | "RwLockReadGuard" | "RwLockWriteGuard" | "Ref" | "RefMut" | "MappedMutexGuard"
                        | "MappedRwLockReadGuard" | "MappedRwLockWriteGuard" | "ReentrantMutexGuard"
                ) && {
                    let full = expand(&path_to_string_lc(&p.path), uses);
                    // std's own only: a DEPENDENCY's guard (`parking_lot::MutexGuard`) derefs through the
                    // dependency's code, and peeling it hid that boundary (tokio's loom shim lost
                    // `invisible: [parking_lot]` on its `Deref` impls in the A/B).
                    matches!(full.split("::").next(), Some("std" | "core"))
                };
                if guard || matches!(seg.ident.to_string().as_str(), "Box" | "Arc" | "Rc" | "Pin") {
                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                        if let Some(inner) = args.args.iter().find_map(|a| match a {
                            syn::GenericArgument::Type(t) => Some(t),
                            _ => None,
                        }) {
                            // SOUNDNESS R1120 — a GUARD is a borrow of what it guards: dropping a
                            // `MutexGuard<'_, G>`/`Ref<'_, G>` releases a lock or a borrow count and never
                            // drops the `G`. The peel above is right for METHOD dispatch (R1036) and wrong
                            // for OWNERSHIP, so the leaf comes back marked borrowed. Executed: 0 drops for a
                            // guard returned (`let g = lock();`) and for a guard parameter, both charged
                            // `G::drop` before. `Box`/`Arc`/`Rc`/`Pin<Box<_>>` OWN the pointee and keep
                            // whatever the inner walk says (`Pin<&mut G>` is borrowed through its `&`).
                            let r = type_path_b(inner, uses).map(|(t, b)| (t, b || guard));
                            if guard && reach_debug() && r.as_ref().is_some_and(|(t, _)| local_type_leaf(t).is_some()) {
                                eprintln!("R1120GUARD {t}", t = r.as_ref().map_or("", |(t, _)| t.as_str())); // §E1 reach
                            }
                            return r;
                        }
                    }
                }
            }
            let written = path_to_string_lc(&p.path);
            let t = expand(&written, uses);
            // SOUNDNESS R1487 — a `type A = &'a T;` alias is the written `&'a T`: the pointee, reached through a borrow.
            // Asked only of a path with no TYPE arguments (`A<'a>` is the same alias with its lifetime written).
            if p.qself.is_none()
                && p.path.segments.last().is_some_and(|s| match &s.arguments {
                    syn::PathArguments::None => true,
                    syn::PathArguments::AngleBracketed(ab) => ab.args.iter().all(|a| matches!(a, syn::GenericArgument::Lifetime(_))),
                    _ => false,
                })
            {
                if let Some((joined, all_ref, _)) = ref_alias_union(&written, &t, uses) {
                    // OWNED wins for a mixed twin: the nominal arm's value is owned (the drop direction of R718).
                    return Some((joined, all_ref));
                }
            }
            // SOUNDNESS R978 — the same peel, through a `type A = Arc<T>;` alias. See `DEREF_ALIAS_SUF`.
            if is_deref_wrapper_leaf(&t)
                && p.path.segments.last().is_some_and(|s| matches!(s.arguments, syn::PathArguments::None))
            {
                if let Some(pointee) = deref_alias_target(&written, uses) {
                    if reach_debug() {
                        eprintln!("R978PEEL {written} -> {pointee}"); // §E1 reach, `CANDOR_R977_DEBUG=1`
                    }
                    return Some((pointee, false));
                }
            }
            // SOUNDNESS R1652/R1657 — a bare declared nominal name is qualified where it is minted (`anchor_origin`).
            if p.qself.is_none() && p.path.leading_colon.is_none() && p.path.segments.len() == 1 {
                if let Some(q) = anchor_origin(&t, uses) {
                    return Some((q, false));
                }
            }
            Some((t, false))
        }
        _ => None,
    }
}

/// SOUNDNESS R1477 — whether a DECLARED type proves that `.clone()` on a value of it runs a POINTER's own `clone`, where the
/// receiver typer (`type_path_b`) peels the pointer to its pointee: two or more references (`&&T` clones the `&T`), or —
/// under at most one — an `Arc`/`Rc`/`Weak` (written, or through an alias), or a `Box`/`Pin`/lock guard of one or of a
/// shared reference (they clone, or auto-deref, to what they hold). `Box<T>` and `Pin<Box<T>>` clone `T` and are NOT
/// peeled. `expand` names a written path's target; a `#[cfg]`-duplicated one arrives `ALIAS_ALT_SEP`-joined and is peeled
/// only if EVERY arm is. One authority for the collector's binders and Pass A's field record (`FieldBorrow::shared`).
pub(crate) fn clone_peeled_ty(ty: &syn::Type, expand: &dyn Fn(&syn::Path) -> String) -> bool {
    clone_peeled_ty_ra(ty, expand, &|_| None)
}

/// SOUNDNESS R1487 — `clone_peeled_ty` where a written path may name a `type` alias to a REFERENCE (`type A = &'static
/// R;`). `ref_alias` answers `Some(peeled)` for such a name: the alias is itself one `&`, so a written `&A` is `&&R`
/// (clones the `&R`, pure); `peeled` is the alias's own verdict (`&&R`, `&Arc<R>`). `None` = not a reference alias.
pub(crate) fn clone_peeled_ty_ra(
    ty: &syn::Type,
    expand: &dyn Fn(&syn::Path) -> String,
    ref_alias: &dyn Fn(&syn::Path) -> Option<bool>,
) -> bool {
    fn inner(t: &syn::Type, expand: &dyn Fn(&syn::Path) -> String, depth: u8) -> bool {
        if depth > 4 {
            return false;
        }
        let t = match t {
            syn::Type::Paren(p) => &*p.elem,
            syn::Type::Group(g) => &*g.elem,
            other => other,
        };
        let syn::Type::Path(tp) = t else { return false };
        if tp.qself.is_some() {
            return false;
        }
        let Some(seg) = tp.path.segments.last() else { return false };
        let arg = match &seg.arguments {
            syn::PathArguments::AngleBracketed(ab) => ab.args.iter().find_map(|a| match a {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            }),
            _ => None,
        };
        let full = expand(&tp.path);
        full.split(crate::decls::ALIAS_ALT_SEP).all(|arm| match arm.rsplit("::").next().unwrap_or(arm) {
            "Arc" | "Rc" | "Weak" => true,
            "Box" | "Pin" | "MutexGuard" | "RwLockReadGuard" | "RwLockWriteGuard" | "Ref" | "RefMut" => match arg {
                Some(syn::Type::Reference(r)) => r.mutability.is_none(),
                Some(a) => inner(a, expand, depth + 1),
                None => false,
            },
            _ => false,
        })
    }
    let mut refs = 0u8;
    let mut t = ty;
    loop {
        match t {
            syn::Type::Reference(r) => {
                refs += 1;
                t = &r.elem;
            }
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            _ => break,
        }
    }
    if let syn::Type::Path(tp) = t {
        if tp.qself.is_none() {
            if let Some(peeled) = ref_alias(&tp.path) {
                return peeled || refs >= 1;
            }
        }
    }
    refs >= 2 || inner(t, expand, 0)
}

/// SOUNDNESS R978 — the suffix of the TYPE-ONLY key under which a `type A = Box<T>|Arc<T>|Rc<T>;` alias
/// records its POINTEE `T`, beside the ordinary `A` -> wrapper entry. `\u{4}` cannot appear in a Rust path,
/// so the key collides with no name; it rides the module-alias map (`seed_mod_aliases`,
/// `alias_expand_decls`) under exactly the spellings the alias itself is seeded under, and only
/// `type_path` and `alias_expand_decls` ever read it — never a call path, so `A::new(..)` stays `Arc::new`.
pub(crate) const DEREF_ALIAS_SUF: &str = "\u{4}deref";

/// SOUNDNESS R1487 — the suffix of the TYPE-ONLY key under which a `type A = &'a T;` / `&'a mut T` alias records its
/// POINTEE, beside `DEREF_ALIAS_SUF`'s wrapper pointee. A reference type is NON-NOMINAL (`is_non_nominal_type`), so the
/// alias was never recorded at all, and a value typed `A` — a parameter, a `let`, a field, a return — named nothing: every
/// method, `.clone()`, `{}`, `to_string`, `==` and trait call on it was dropped with no edge and no disclosure, where the
/// identical WRITTEN `&'static R` charges (EXECUTED: `rustagent-alias2/fx` `*_a1ref_*`/`*_a2ref*`, `rustagent-aliasres/fx2`
/// `*_w1ref_*` the control). There is NO path key: `A::new()` names no item of a reference type, so a path call keeps its
/// pre-existing (empty) answer. The value is the pointee path, prefixed with `REF_ALIAS_PEELED` when `.clone()` on an `A`
/// does not reach the pointee (`&&T`, `&Arc<T>` — `clone_peeled_ty`'s rule applied to the alias's own target). Read only by
/// `type_path_b` (pointee, BORROWED), `ref_alias_target`, `chase_alias_chains` and `alias_expand_decls`.
pub(crate) const REF_ALIAS_SUF: &str = "\u{4}ref";
/// SOUNDNESS R1487 — see `REF_ALIAS_SUF`. Cannot begin a Rust path.
pub(crate) const REF_ALIAS_PEELED: char = '&';

/// SOUNDNESS R1487 — a `type` alias's target peeled of its REFERENCES (and parens): the inner type and how many `&`
/// were peeled, or `None` when the target is not a reference.
pub(crate) fn ref_alias_pointee(ty: &syn::Type) -> Option<(&syn::Type, usize)> {
    let mut t = ty;
    let mut refs = 0usize;
    loop {
        match t {
            syn::Type::Reference(r) => {
                refs += 1;
                t = &r.elem;
            }
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            _ => break,
        }
    }
    (refs >= 1 && matches!(t, syn::Type::Path(_))).then_some((t, refs))
}

/// SOUNDNESS R1487 — the kill switch (attribution only).
pub(crate) fn r1487_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1487_OFF"))
}

/// SOUNDNESS R1487 — the pointee (arms `ALIAS_ALT_SEP`-joined, a `#[cfg]` twin is the union) and the clone-peel verdict
/// (every arm peeled) recorded for the reference alias spelled `written`, under the keys `deref_alias_target` asks.
pub(crate) fn ref_alias_target(written: &str, uses: &HashMap<String, String>) -> Option<(String, bool)> {
    if r1487_off() {
        return None;
    }
    let mut bases: Vec<String> = vec![written.to_string()];
    if let Some(v) = uses.get(written).filter(|v| !v.contains(crate::decls::ALIAS_ALT_SEP)) {
        bases.push(v.clone());
    }
    let v = bases.iter().find_map(|b| {
        uses.get(&format!("{b}{REF_ALIAS_SUF}"))
            .or_else(|| if b.starts_with("crate::") { None } else { uses.get(&format!("crate::{b}{REF_ALIAS_SUF}")) })
    })?;
    let mut arms: Vec<&str> = Vec::new();
    let mut peeled = true;
    for a in v.split(crate::decls::ALIAS_ALT_SEP).filter(|a| !a.is_empty()) {
        let p = a.trim_start_matches(REF_ALIAS_PEELED);
        peeled &= p.len() != a.len();
        if !arms.contains(&p) {
            arms.push(p);
        }
    }
    if arms.is_empty() {
        return None;
    }
    arms.sort_unstable();
    if candor_report::env::trace("CANDOR_R1487_INSTR") {
        eprintln!("R1487REF\t{written}\t{}", arms.join("|")); // §E1 REACH
    }
    Some((arms.join(&crate::decls::ALIAS_ALT_SEP.to_string()), peeled))
}

/// SOUNDNESS R1487 — `ref_alias_target` joined with the alias's PATH arm when a `#[cfg]` twin mixes a reference alias with
/// a nominal one (`#[cfg(x)] type A = S<&'static str>; #[cfg(not(x))] type A = &'static str;` — env_logger's
/// `SubtleStyle`): the union, as for every other cfg twin. `t` is `written` expanded through the path entry; it is an arm
/// only when it is not the written name itself (no path entry) and not a chain intermediate that is itself a reference
/// alias. Returns (arms joined, every arm a reference, every arm clone-peeled).
pub(crate) fn ref_alias_union(written: &str, t: &str, uses: &HashMap<String, String>) -> Option<(String, bool, bool)> {
    let (pointee, peeled) = ref_alias_target(written, uses)?;
    let bare = |x: &str| x.trim_start_matches("crate::").to_string();
    let other = (bare(t) != bare(written) && ref_alias_target(t, uses).is_none()).then_some(t);
    let mut arms: Vec<&str> = pointee.split(crate::decls::ALIAS_ALT_SEP).collect();
    if let Some(o) = other {
        for a in o.split(crate::decls::ALIAS_ALT_SEP) {
            if !arms.contains(&a) {
                arms.push(a);
            }
        }
    }
    arms.sort_unstable();
    Some((arms.join(&crate::decls::ALIAS_ALT_SEP.to_string()), other.is_none(), peeled && other.is_none()))
}

/// The single type argument of a written `Box<T>` / `Arc<T>` / `Rc<T>` — the three wrappers `type_path_b`
/// peels (owned, `Deref<Target = T>`). `None` for anything else.
pub(crate) fn deref_wrapper_arg(p: &syn::Path) -> Option<&syn::Type> {
    let seg = p.segments.last()?;
    if !matches!(seg.ident.to_string().as_str(), "Box" | "Arc" | "Rc") {
        return None;
    }
    let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return None };
    args.args.iter().find_map(|a| match a {
        syn::GenericArgument::Type(t) => Some(t),
        _ => None,
    })
}

/// Does an EXPANDED type path name one of `deref_wrapper_arg`'s wrappers (by leaf, the same test the peel
/// applies to a written one)?
pub(crate) fn is_deref_wrapper_leaf(t: &str) -> bool {
    matches!(t.rsplit("::").next(), Some("Box" | "Arc" | "Rc"))
}

/// R978 — the pointee recorded for the wrapper alias spelled `written`, under the keys `seed_mod_aliases`
/// binds: the spelling itself (bare in the declaring module, relative from an ancestor), its `crate::`
/// form, and — for a name brought in by `use` — the import's target in both forms. A multi-arm (`#[cfg]`
/// twinned) value is refused, as `alias_expand_decls` refuses one: a decl type has no call site to
/// adjudicate at.
pub(crate) fn deref_alias_target(written: &str, uses: &HashMap<String, String>) -> Option<String> {
    let mut bases: Vec<String> = vec![written.to_string()];
    if let Some(v) = uses.get(written) {
        bases.push(v.clone());
    }
    let mut keys: Vec<String> = Vec::new();
    for b in &bases {
        keys.push(format!("{b}{DEREF_ALIAS_SUF}"));
        if !b.starts_with("crate::") {
            keys.push(format!("crate::{b}{DEREF_ALIAS_SUF}"));
        }
    }
    keys.iter()
        .find_map(|k| uses.get(k))
        .filter(|v| !v.contains(crate::decls::ALIAS_ALT_SEP))
        .cloned()
}

/// SOUNDNESS R454 — the SEQUENCE containers whose FIRST type argument is the element, and the MAP
/// containers whose SECOND is. ONE authority each, because `elem_type` (concrete elements) and
/// `elem_trait_leaves` (trait-object elements) each held their own copy and **the map list existed in
/// only one of them**: `HashMap<String, Box<dyn Doer>>` + `.values()` charged while the byte-identical
/// statement over `HashMap<String, G>` read silent-pure, and so did `m[k].run()` and
/// `m.get(k).unwrap().run()`. That is R347's §G shape one level up — R347 unified the ADAPTER list the
/// two resolvers peel with, and left the CONTAINER-SHAPE list they dispatch on as two copies.
///
/// WHAT IS **NOT** UNIFIED, AND DELIBERATELY. The two functions' remaining arms differ on purpose and
/// collapsing them would be the file-deletion mistake: `elem_type` answers for `IoResult` and
/// `elem_trait_leaves` does not; `elem_trait_leaves` peels the INTERIOR-MUTABILITY cells
/// (`Mutex`/`RwLock`/`RefCell`/`OnceLock`/`Weak`) and `elem_type` must not, which is R347's backed-out
/// half and is recorded at the arm itself. Only the two lists that should be IDENTICAL are shared.
pub(crate) fn is_sequence_container(name: &str) -> bool {
    matches!(
        name,
        "Vec" | "VecDeque" | "HashSet" | "BTreeSet" | "ContiguousArray" | "BinaryHeap" | "LinkedList"
    )
}

/// See `is_sequence_container`. The element is the SECOND type argument — a map's VALUE.
pub(crate) fn is_map_container(name: &str) -> bool {
    matches!(name, "HashMap" | "BTreeMap" | "IndexMap" | "DashMap" | "FxHashMap" | "AHashMap")
}

/// The ELEMENT type path of a COLLECTION `syn::Type`: `Vec<T>` / `&[T]` / `[T; N]` / `HashSet<T>` /
/// `BTreeSet<T>` / `VecDeque<T>` / `Box<[T]>` (and `Arc`/`Rc`-wrapped slices) -> the expanded type path
/// of `T` (via `uses`, like `type_path`). `None` for a non-collection type. Used to type a loop /
/// subscript / iterator-closure binding over a collection so the element's method calls classify —
/// without it, a very common Rust shape (`for c in xs { c.send() }`, `xs[0].send()`) dropped its
/// receiver to pure (a §4 under-report). Peels references/parens/groups around the collection.
pub(crate) fn elem_type(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<String> {
    elem_type_b(ty, uses).map(|(t, _)| t)
}

/// SOUNDNESS R718, THE OWNED-WITH-A-BORROW HALF — `elem_type` AND whether the ELEMENT it answers is reached through a reference,
/// either around the collection (`&mut Vec<G>`, `&[G]`) or around the element (`Vec<&G>`). The
/// question `type_path_b` asks for the field's own leaf, asked along THIS function's walk: a map's KEY
/// is not on the walk, so `HashMap<&'static str, Guard>` owns its `Guard` values (EXECUTED: 1 drop)
/// although the type contains a `&`.
pub(crate) fn elem_type_b(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<(String, bool)> {
    let plain = elem_type_b_plain(ty, uses);
    // SOUNDNESS R1495 — an element typed through a trait-object alias (`Vec<B>`, `type B = Box<dyn Tw>`) expands, through
    // the alias map, to the bare WRAPPER (`Box`), a type that names no method; the written `Vec<Box<dyn Tw>>` names no
    // element type at all and is answered by the element's dispatch leaves (`elem_trait_leaves`). Answer the alias the same.
    if plain.as_ref().is_some_and(|(t, _)| {
        matches!(t.rsplit("::").next().unwrap_or(t), "Box" | "Rc" | "Arc" | "Pin") && !t.contains('<')
    }) && !elem_trait_leaves(ty, &HashMap::new(), &std::collections::HashSet::new()).is_empty()
    {
        return None;
    }
    // SOUNDNESS R1023 — the one-level answer stands wherever it names a NOMINAL element (`Vec<G>` -> `G`,
    // `Mutex<G>` -> `G`): that is every entry the collector's one-level consumers were written for, and
    // it is unchanged. Where it names a std container/`Option` instead (`Option<Vec<G>>` -> `Vec`, one
    // level off) or nothing (`Mutex<Option<G>>`), a type two or more std layers above a nominal leaf is
    // recorded LAYERED (see `WRAPPED_CONTAINER_MARK`), so the binders can peel it a layer at a time.
    if plain.as_ref().is_some_and(|(t, _)| is_wrapped(t) || is_layer_leaf(t)) {
        return plain;
    }
    if let Some((ls, g, b)) = layer_walk(ty, uses) {
        if ls.len() >= 2 {
            if candor_report::env::trace("CANDOR_R1023_INSTR") {
                eprintln!("R1023LAYER\t{}", ls.iter().map(|l| l.0).collect::<String>());
            }
            return Some((encode_layers(&g, &ls), b));
        }
    }
    plain
}

fn elem_type_b_plain(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<(String, bool)> {
    match ty {
        syn::Type::Reference(r) => elem_type_b(&r.elem, uses).map(|(t, _)| (t, true)),
        syn::Type::Paren(p) => elem_type_b(&p.elem, uses),
        syn::Type::Group(g) => elem_type_b(&g.elem, uses),
        // `[T]` (slice) and `[T; N]` (array) — the element is the type directly.
        syn::Type::Slice(s) => type_path_b(&s.elem, uses),
        syn::Type::Array(a) => type_path_b(&a.elem, uses),
        syn::Type::Path(p) => {
            let seg = p.path.segments.last()?;
            let name = seg.ident.to_string();
            let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return None };
            let first_ty = args.args.iter().find_map(|a| match a {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            })?;
            match name.as_str() {
                // The single-type-arg sequence collections: their first generic arg IS the element.
                n if is_sequence_container(n) => type_path_b(first_ty, uses),
                // SOUNDNESS R454 — a MAP's VALUE (2nd type arg), the arm `elem_trait_leaves` has had
                // since R46 and this one never got. The consequence was an asymmetry nobody chose:
                // `HashMap<String, Box<dyn Doer>>` answered and `HashMap<String, G>` did not, so which
                // silence you got depended on whether the value happened to be a trait object — the
                // same shape R347 recorded for the adapter list, one level up.
                //
                // R347's NOTE SAID A MAP ARM "HITS THE FABRICATION ROUTE". IT DOES NOT — the route it
                // named cannot fire for a map, and that was measured before this shipped.
                // `iter`/`into_iter`/`drain` are on `is_element_preserving_adapter` and on a MAP they
                // yield `(&K, &V)` rather than `&V`, so `m.iter().for_each(|x| x.run())` would type `x`
                // as the VALUE. Two things close it: that spelling does not COMPILE (a tuple has no
                // `run`), and the spelling that DOES occur — `m.iter().for_each(|(k, v)| ..)`, and
                // `for (k, v) in &m` — goes through `resolve_elem_tuple`, which has NO map arm and so
                // contributes no binding at all rather than a wrong one. Those two tuple spellings stay
                // a STATED under-report (`a_maps_tuple_spellings_are_still_an_under_report` pins them),
                // because recovering them means answering with a PAIR and that is a different change.
                //
                // MEASURED over 1,561 registry crates: **ADDED 18 · REMOVED 0 · CHANGED 51** (4 on
                // `inferred`), reach **3,811** element resolutions across **307** crates, and 0 changed
                // rows lose an effect. The reach is large and the movement is small because a map's
                // VALUE is usually plain data; where it is not, the silence was total — all six
                // spellings (`m[k]`, `m.get(k).unwrap()`, `for v in m.values()`, `m.values()` HOF, and
                // both param/local forms) went ABSENT while the `Vec` controls beside them charged.
                //
                // THE ONE OVER-CHARGE, TRACED RATHER THAN EXPLAINED AWAY: 14 rows in lapin (3 versions)
                // gain a drop-glue edge and 2 of them gain `Log`, because `channels::Inner` owns a
                // `Channel` through a map and `owned_drops` is LEAF-KEYED, so the unrelated
                // `frames::Inner` inherits it. **That is R213, it is pre-existing, and the arms of the
                // fixture prove it: a `b::Inner` beside an `a::Inner { v: Vec<Closer> }` is charged
                // `Exec` on BOTH sides of this change** — the map arm only hands an already-broken
                // index a new and CORRECT fact. Over-charge, disclosed in `inferred`, one crate.
                n if is_map_container(n) => {
                    let v = args.args.iter().filter_map(|a| match a {
                        syn::GenericArgument::Type(t) => Some(t),
                        _ => None,
                    }).nth(1).and_then(|v| type_path_b(v, uses));
                    if v.is_some() && candor_report::env::trace("CANDOR_R454_INSTR") {
                        eprintln!("R454HIT\t{}\t{}", n, v.as_ref().map(|(t, _)| t.as_str()).unwrap_or(""));
                    }
                    v
                }
                // SOUNDNESS R185 — `Option<T>` yields `T` here too. It is not a collection in the
                // sense of the doc above, but every CONSUMER of this function asks the same question —
                // "if I bind a name out of this type, what is the name's type?" — and `Option` answers
                // it: `if let Some(h) = &self.o` binds `h: &T`, and `for h in &self.o` is legal Rust
                // that binds the same thing. Measured before the change: a field `Vec<Guard>` and a
                // bare field `Guard` both charge `Fs`, while `Option<Guard>` reads ABSENT — the same
                // value, the same call, silent on the one wrapper nobody added.
                // …and `Result<T, E>`, whose FIRST arg is the payload for exactly the same reason.
                // `if let Ok(h) = &self.r` binds `h: &T`, and `for h in &self.r` is legal Rust too.
                // The error type is deliberately not reachable here: nothing binds a name out of it
                // through any of this function's callers.
                "Option" | "Result" | "IoResult" | "Bound" => type_path_b(first_ty, uses),
                // VEIN B (R878, R568) — a std interior-mutability / lazy-init WRAPPER holds exactly one
                // value of its type argument, the same shape as `Option`. Recorded here so the wrapper
                // accessors (`is_wrapper_accessor`) can answer `self.db.borrow_mut()` with `T`.
                // NOT when the argument is itself a container, `Option`/`Result` or another wrapper
                // (`Mutex<Option<X>>`, `Mutex<Vec<G>>`): that value names nothing the chain goes on to call,
                // and recording it fed the element-preserving adapters (`lock`, `as_ref`) an `Option` where
                // they had nothing before — measured on the chained corpus, mongodb's
                // `inner.lock().await.as_ref()?.cache` lost its ⟨0.40⟩ `dispatch:` disclosure. R347's
                // guard-chain half (`Mutex<Vec<Guard>>`) stays open, as it was.
                n if is_value_wrapper(n) => type_path_b(first_ty, uses).filter(|(t, _)| is_held_nominal(t)),
                // SOUNDNESS R1098 — `Weak<T>` holds one `T`, reached only through `upgrade()` (an
                // element-yielding accessor already), so its element is `T` exactly as `elem_trait_leaves`
                // has answered for a `Weak<dyn _>` since R401. Without it a CONCRETE `Weak<G>` had no element
                // at all: `w.upgrade() == v.upgrade()` and `if let Some(g) = w.upgrade() { g.go() }` reached
                // nothing. Not `is_value_wrapper`: that list also drives the `lock`/`borrow` accessor kinds,
                // and `Weak` has none of them. Same nominal-only filter, so a `Weak<Vec<G>>` adds nothing.
                // The element is NOT OWNED — dropping a `Weak` never runs `T::drop` — so it is answered as
                // reached through a reference: R718's flag, which is what keeps it out of drop glue.
                // Measured without it: `struct HoldsWeak { w: Weak<Closer> }` charged `Closer::drop` (never
                // runs, EXECUTED) and futures-util's `FuturesUnordered::push` gained `ReadyToRunQueue::drop`.
                "Weak" => type_path_b(first_ty, uses).filter(|(t, _)| is_held_nominal(t)).map(|(t, _)| (t, true)),
                // SOUNDNESS R893 / R1023 — a wrapper of a container or of an `Option` (`Mutex<Vec<G>>`,
                // `Mutex<Option<G>>`) is TWO std layers deep and is recorded LAYERED by `elem_type_b`'s
                // fallback below, never here: the plain form means "the held value is G" to
                // `wrapper_accessor_type`, the payload binders and the HOF closure route.
                // Smart-pointer wrappers around a collection/slice (`Box<[T]>`, `Arc<Vec<T>>`,
                // `Rc<[T]>`) — peel one layer and recurse so the inner collection's element surfaces.
                //
                // SOUNDNESS R347 — the INTERIOR-MUTABILITY wrappers (`Mutex`, `RwLock`, `RefCell`,
                // `OnceLock`…) BELONG here and are deliberately ABSENT. Adding them closes a real
                // silence — `self.m.lock().unwrap().iter().for_each(|h| h.run())` over an
                // `Arc<Mutex<Vec<Guard>>>` reads ABSENT while the identical statement over
                // `Arc<Mutex<Vec<Box<dyn Doer>>>>` charges `Fs`, because the DISPATCH index peels them
                // and this one does not. It was written, measured working, and BACKED OUT.
                //
                // WHAT IT COST, measured on the corpus rather than reasoned about: peeling `Mutex` here
                // makes the HOF closure-typing route hand a container element to a closure whose
                // parameter is NOT one. `async-process-2.5.0`'s
                // `!self.zombies.lock().unwrap_or_else(|x| x.into_inner()).is_empty()` types `x` — a
                // `PoisonError` — as the map's `ChildGuard` element, so `x.into_inner()` resolves to
                // `ChildGuard::into_inner`, and `Reaper::has_zombies` is charged **Exec** for asking
                // whether a map is empty. A fabrication on a function that spawns nothing.
                //
                // So the type peel needs the closure route to know that `unwrap_or_else`'s parameter is
                // the ERROR and not the element, which is a separate fix in a separate place. The
                // silence is recorded rather than traded for an over-report.
                "Box" | "Arc" | "Rc" => elem_type_b(first_ty, uses),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The DISPATCH leaves of a COLLECTION's element type — the trait-object counterpart of `elem_type`.
/// `Vec<Box<dyn Doer>>` / `[&dyn Doer]` / `Arc<[Box<dyn Doer>]>` → the element's `trait_leaves`
/// (`["Doer"]`), so a `for it in items { it.go() }` over a collection of trait objects dispatches via
/// bounded CHA instead of dropping to pure (`elem_type` returns None for a `dyn`/`impl` element — it has
/// no nominal path, so the loop var was untyped). Empty for a concrete-element collection (`elem_type`
/// owns those) and for a non-collection type.
///
/// SOUNDNESS R177 — `callable_aliases` is threaded in for the same reason `is_callable_type` takes it: a
/// `type Cb = Box<dyn Fn()>` payload is a `Type::Path` like any other, so BOTH questions this function
/// asks of an element (is it a trait object? is it a further container?) answered no, and so did the
/// R161 bare-fn-pointer arm — `Option<Cb>` surfaced no element leaves at all while its one-alias-away
/// twin `Option<Box<dyn Fn()>>` surfaced `["Fn"]`. `is_callable_type` already knew the answer; this
/// function was a second implementation of the same question that had not been told (brief §F1-3).
pub(crate) fn elem_trait_leaves(
    ty: &syn::Type,
    generic_bounds: &HashMap<String, Vec<String>>,
    callable_aliases: &std::collections::HashSet<String>,
) -> Vec<String> {
    match ty {
        syn::Type::Reference(r) => elem_trait_leaves(&r.elem, generic_bounds, callable_aliases),
        syn::Type::Paren(p) => elem_trait_leaves(&p.elem, generic_bounds, callable_aliases),
        syn::Type::Group(g) => elem_trait_leaves(&g.elem, generic_bounds, callable_aliases),
        syn::Type::Slice(s) => trait_leaves(&s.elem, generic_bounds),
        syn::Type::Array(a) => trait_leaves(&a.elem, generic_bounds),
        syn::Type::Path(p) => {
            let Some(seg) = p.path.segments.last() else { return Vec::new() };
            let name = seg.ident.to_string();
            let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return Vec::new() };
            let type_args = || args.args.iter().filter_map(|a| match a {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            });
            let Some(first_ty) = type_args().next() else { return Vec::new() };
            // Peel one dispatch layer: a `dyn`/`Box<dyn>`/bound leaf (`trait_leaves`) OR a further container
            // (`elem_trait_leaves`), so ARBITRARY nesting composes — `Vec<Option<Box<dyn>>>`,
            // `Option<Vec<Box<dyn>>>`, `HashMap<K, Option<Box<dyn>>>` all surface the element's trait (R46).
            let dispatch = |t: &syn::Type| {
                let d = trait_leaves(t, generic_bounds);
                if !d.is_empty() {
                    return d;
                }
                let e = elem_trait_leaves(t, generic_bounds, callable_aliases);
                if !e.is_empty() {
                    return e;
                }
                // SOUNDNESS R161 — a BARE FN POINTER payload. Both questions above are TRAIT questions,
                // and `fn(&str)` carries no trait to answer with, so `Option<fn(&str)>` surfaced NO
                // element leaves while `Option<Box<dyn Fn(&str)>>` (one `Box` away) surfaced `["Fn"]`.
                // The consequence was not a precision loss but silence: `if let Some(g) = f { g(p) }`,
                // `match f { Some(g) => g(p), .. }` and `f.map(|g| g(p))` all bind `g` through
                // `resolve_elem_trait_leaves`, so with no leaves `g` was never hedged into
                // `fn_typed_vars`, `g(p)` resolved as a phantom free fn, and a function whose ONLY call
                // was that callback disappeared from `functions[]` entirely — an affirmative purity
                // claim (SPEC §2 rule 3) over an opaque caller-supplied body. Executed ground truth:
                // the fixture's callback really writes a file in that frame.
                //
                // The synthetic `"Fn"` leaf is the SAME one `static_holds_callable` and
                // `ret_dispatch_leaves` already produce. It can only turn silence into `Unknown` GIVEN
                // that no crate in scope defines its own `trait Fn` — see `leaves_are_callable`'s R272
                // note, which states that condition once and records what happens when it fails.
                if is_bare_fn(t) {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R161ELEMFN {name}");
                    }
                    return vec!["Fn".to_string()];
                }
                // SOUNDNESS R177 — …and the NOMINAL-ALIAS payload, which is the same silence one
                // spelling over. `pub type Cb = Box<dyn Fn()>; cb: Option<Cb>` with
                // `if let Some(c) = &self.cb { c() }` was ABSENT from `functions[]` on published 0.34.0
                // AND on the 0.35.0 candidate — an affirmative purity claim over a caller-installed
                // callback, executed ground truth. R161 closed the parameter position for this alias and
                // listed the container position as "not established"; it is established now.
                //
                // `is_callable_type` is the ONE authority for "is this value invokable" (it also peels
                // `Box`/`Rc`/`Arc`/`Symbol` and `Option`/`Result`), so this arm asks IT rather than
                // adding a third spelling of the question. The answer it contributes is the synthetic
                // `"Fn"` leaf every other callable site already produces: it turns a silent drop into
                // `Unknown` GIVEN no crate in scope defines its own `trait Fn` (R272 — the condition is
                // stated at `leaves_are_callable`, not re-asserted here).
                if is_callable_type(t, generic_bounds, callable_aliases) {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R177ELEMALIAS {name}");
                    }
                    return vec!["Fn".to_string()];
                }
                Vec::new()
            };
            match name.as_str() {
                n if is_sequence_container(n) => dispatch(first_ty),
                // Option<Box<dyn T>> / Result<Box<dyn T>, E> — the payload (Ok/Some) is a trait object; its
                // leaves let `o.map(|d| d.go())` / `for d in o` / `o.iter().for_each(..)` dispatch. (if-let /
                // `.unwrap()` are separate binding sites handled at their pattern.)
                "Option" | "Result" => dispatch(first_ty),
                // SOUNDNESS R1034 residue — `std::ops::Bound<&T>`, whose `Included`/`Excluded` payload is a `T`
                // (diesel's `ranges::to_sql` dispatches `value.to_sql(..)` on it, `T: ToSql`).
                "Bound" => dispatch(first_ty),
                // A MAP's VALUE (2nd type arg) — a `.values()`/`for v in m.values()` iteration of
                // trait-object values (`HashMap<String, Box<dyn Handler>>`, the keyed-registry shape).
                // R454 — the list is shared with `elem_type`, which did not have this arm at all.
                n if is_map_container(n) => type_args().nth(1).map(dispatch).unwrap_or_default(),
                // Smart-pointer / interior-mutability wrappers around a COLLECTION: peel one layer and
                // recurse so a `Arc<Mutex<Vec<Box<dyn>>>>` / `Rc<RefCell<Vec<Box<dyn>>>>` surfaces the element.
                //
                // R101 — the DEFERRED-INIT cells belong in this list and were missing: `OnceLock<T>` /
                // `OnceCell<T>` / `LazyLock<T>` / `LazyCell<T>` / `once_cell::Lazy<T>` are interior-mutability
                // wrappers exactly like `Mutex`/`RefCell`, and their contents are reached the same way (an
                // accessor yielding `Option<&T>`/`&T`). Without them `static CB: OnceLock<Box<dyn Fn()>>`
                // surfaced NO element leaves, so `if let Some(f) = CB.get() { f() }` never hedged `f` into
                // `fn_typed_vars` and the call resolved as a phantom free-fn and vanished (SOUNDNESS R101,
                // driver `pf_oncelock_cb` — a kernel-witnessed silent under-report). Only `elem_trait_leaves`
                // gains them, NOT `trait_leaves`: a `OnceLock<Box<dyn Doer>>` is not itself a `Doer` (it does
                // not `Deref`), so peeling it in the direct-dispatch resolver would fabricate a receiver type.
                // SOUNDNESS R401 — `Weak<T>` belongs on THIS list and on no other, by the criterion
                // the `OnceLock` note above already states. `Weak` does NOT `Deref`, so `w.go()` does
                // not compile and peeling it in `trait_leaves` would fabricate a receiver; its payload
                // is reached through the named accessor `upgrade()`, which is the ELEMENT route — the
                // same shape as `OnceLock::get`. Measured at HEAD with `p_box`/`p_arc`/`p_vec`/`p_opt`
                // charging `['Exec']` as the calibration and the guard opened by a `-> Box<dyn Doer>`
                // factory: `if let Some(s) = w.upgrade() { s.go() }` over a `Weak<dyn Doer>` was ABSENT.
                "Box" | "Arc" | "Rc" | "Weak" | "Mutex" | "RwLock" | "RefCell" | "Cell"
                | "OnceLock" | "OnceCell" | "LazyLock" | "LazyCell" | "Lazy" => dispatch(first_ty),
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// SOUNDNESS R161 — a BARE FN POINTER under the reference/paren/group wrappers `trait_leaves` peels.
/// Split out rather than inlined because it answers the one shape a TRAIT question cannot: `fn(&str)`
/// implements `Fn` but names no trait bound anywhere in its syntax, so every leaf-based test returns
/// empty for it and cannot tell it apart from an ordinary concrete payload.
fn is_bare_fn(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::BareFn(_) => true,
        syn::Type::Reference(r) => is_bare_fn(&r.elem),
        syn::Type::Paren(p) => is_bare_fn(&p.elem),
        syn::Type::Group(g) => is_bare_fn(&g.elem),
        _ => false,
    }
}

/// SOUNDNESS R272 — THE CONDITION THE SYNTHETIC `"Fn"` HEDGE RESTS ON, STATED ONCE AND AS AN
/// ASSUMPTION, BECAUSE THE UNCONDITIONAL READING IS FALSE.
///
/// Several sites write a synthetic `"Fn"` leaf for a value whose declared type is invokable but
/// carries no trait in its syntax (`cb: fn()`, a callable type ALIAS, `Option<fn(..)>`, a
/// `RET_FN_TYPED` return, a callable `static`). Each used to assert, in its own words, that this
/// "matches no local trait, so no CHA fan-out, no `Type::method` edge and no concrete effect can come
/// out of it — the only reachable outcome is `Unknown`".
///
/// **THAT HOLDS ONLY WHILE NO CRATE IN SCOPE DEFINES ITS OWN `trait Fn` / `FnMut` / `FnOnce`.** Where
/// one does, the hedge hands the bounded CHA what it reads as that trait's name and the caller is
/// charged an effect from an implementor its receiver can never be. EXECUTED: `call_it(h) { h.cb.go() }`
/// over `cb: fn()` provably creates no file and is reported `['Fs']`, with caller-scoped `deny Fs
/// call_it` exit 1. `Fn` is not a name real crates give a trait — 0 of 1,509 registry crates define
/// one — but that is an assumption about the ecosystem, not a property of this code, and it is written
/// here as one.
///
/// **WHY THE HEDGE IS NOT SIMPLY RE-SPELLED.** Bracketing it (`<callable>`, the family's own
/// `<dyn>`/`<elemdyn>`/`<fn>`/`<lazy>` convention) makes the claim true by construction, was built,
/// and was REJECTED on measurement: it removes the over-charge and introduces a SILENT UNDER-REPORT
/// one character away, where the `impl Fn for fn()` is itself effectful — the caller then resolves to
/// nothing and is certified pure over a file it really writes. An over-charge is disclosed as an
/// effect the caller may not perform; the silence is a purity claim over one it does, and this family
/// ranks those. Both fixtures are pinned in `r272_a_crate_that_defines_its_own_trait_fn`; read them
/// before narrowing this. A real fix has to keep the effect — a method call on a hedge-typed receiver
/// disclosing `Unknown` rather than resolving to nothing — and its over-charge surface is not
/// measurable on a corpus where neither shape occurs (that A/B is byte-identical, which says only
/// that, §E1).
///
/// Whether a set of dispatch leaves names an INVOKABLE callback rather than a user trait — the ONE
/// definition of that question, shared by `CallCollector::leaves_are_callable` (every binder site) and
/// by the Pass-A `callable_statics` index. Rust exposes no stable method on `Fn`/`FnMut`/`FnOnce`, so
/// such a binding is only ever reached with CALL syntax, which the `trait_vars` dispatch machinery
/// cannot see — every site that types these leaves must also hedge into `fn_typed_vars` (R71).
pub(crate) fn leaves_are_callable(leaves: &[String]) -> bool {
    leaves.iter().any(|l| matches!(l.as_str(), "Fn" | "FnMut" | "FnOnce"))
}

/// R101 — whether a `static`/`const` ITEM's declared type holds an INVOKABLE callback inside a
/// container/cell, so that unwrapping it (`if let Some(f) = CB.get()`, `let Some(f) = CB.get() else`,
/// `match CB.get()`, `while let`) binds a name whose `f()` calls a body this scan cannot see.
///
/// DELIBERATELY the ELEMENT question (`elem_trait_leaves`), not `is_callable_type`. The only consumer is
/// `resolve_elem_trait_leaves`, the unwrap/element resolver, so the index answers exactly what that
/// resolver asks. It therefore does NOT capture a DIRECTLY callable static (`static W: fn(&str) = writer;`
/// — `Type::BareFn` yields no element leaves): that shape is not unwrapped, it is CALLED, and R99(3)
/// already resolves `W(..)` to the concrete `writer` through the alias index. Widening this to
/// `is_callable_type` would put such a static in both, and the honest concrete resolution is the better
/// answer — so the narrower question is the deliberate one, not an oversight.
///
/// SOUNDNESS DIRECTION, AND THE CONDITION IT RESTS ON — worded as the assumption it is, because the
/// unconditional reading is FALSE. The index only ever produces the synthetic `"Fn"` leaf, the same one
/// `ret_dispatch_leaves` decodes `RET_FN_TYPED` into, which cannot contribute a CONCRETE effect GIVEN no
/// crate in scope defines its own `trait Fn` (R272, stated at `leaves_are_callable`). It CAN WITHDRAW one: the consuming arm in `resolve_elem_trait_leaves`
/// runs BEFORE the local `elem_trait_of`/`trait_vars` lookup, so a name that is a callable static
/// crate-wide AND a dispatch-typed local HERE would have its real leaves replaced by `["Fn"]` and lose
/// its dispatch. The `locally_bound` gate on that arm is the only thing preventing that, and it is
/// load-bearing rather than defensive: delete it and the cross-module shadow control in
/// `callback_installed_through_a_static_cell_reads_unknown_not_silent_pure` goes `["Env","Fs"]` ->
/// `["Env"]`, losing `D::go` outright. Measured, not argued. Read the property as ADDITIVE GIVEN THAT
/// GATE.
pub(crate) fn static_holds_callable(
    ty: &syn::Type,
    callable_aliases: &std::collections::HashSet<String>,
) -> bool {
    leaves_are_callable(&elem_trait_leaves(ty, &HashMap::new(), callable_aliases))
}

/// The per-position type paths of a TUPLE `syn::Type` (`(Sender, usize)` -> `[Some("Sender"),
/// Some("usize")]`), peeling references/parens/groups. `None` for a non-tuple type — its elements
/// are tracked so a later `let (s, _) = pair` (where `pair: (Sender, usize)`) types each binding.
/// SOUNDNESS R1111 — a declared type with its references/parens/groups peeled.
pub(crate) fn peel_ty_refs(ty: &syn::Type) -> &syn::Type {
    match ty {
        syn::Type::Reference(r) => peel_ty_refs(&r.elem),
        syn::Type::Paren(p) => peel_ty_refs(&p.elem),
        syn::Type::Group(g) => peel_ty_refs(&g.elem),
        other => other,
    }
}

/// SOUNDNESS R1111 — the element TYPE (as written) of a declared slice/array/`Vec`/`VecDeque`, for
/// `x[i]` over a parameter: `[T]`, `[T; N]`, `Vec<T>`, `VecDeque<T>` -> `T`.
pub(crate) fn seq_elem_ty(ty: &syn::Type) -> Option<&syn::Type> {
    match peel_ty_refs(ty) {
        syn::Type::Slice(s) => Some(&s.elem),
        syn::Type::Array(a) => Some(&a.elem),
        syn::Type::Path(p) => {
            let seg = p.path.segments.last()?;
            if !matches!(seg.ident.to_string().as_str(), "Vec" | "VecDeque") {
                return None;
            }
            let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return None };
            a.args.iter().find_map(|g| match g {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            })
        }
        _ => None,
    }
}

pub(crate) fn tuple_types(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<Vec<Option<String>>> {
    match ty {
        syn::Type::Reference(r) => tuple_types(&r.elem, uses),
        syn::Type::Paren(p) => tuple_types(&p.elem, uses),
        syn::Type::Group(g) => tuple_types(&g.elem, uses),
        syn::Type::Tuple(t) if t.elems.len() >= 2 => {
            Some(t.elems.iter().map(|e| type_path(e, uses)).collect())
        }
        _ => None,
    }
}

/// The per-position DISPATCH-trait leaves of a TUPLE type whose elements include a trait object /
/// bound param (`(Box<dyn Doer>, u32)` -> `[["Doer"], []]`). `Some` only when at least one position is a
/// dispatch element (else `tuple_types`' concrete route owns it), so a `let (d, _) = pair` binds `d` into
/// `trait_vars` for bounded-CHA dispatch (`type_path` yields nothing for a `dyn` element — R46 tuple).
pub(crate) fn tuple_trait_leaves(
    ty: &syn::Type,
    generic_bounds: &HashMap<String, Vec<String>>,
) -> Option<Vec<Vec<String>>> {
    match ty {
        syn::Type::Reference(r) => tuple_trait_leaves(&r.elem, generic_bounds),
        syn::Type::Paren(p) => tuple_trait_leaves(&p.elem, generic_bounds),
        syn::Type::Group(g) => tuple_trait_leaves(&g.elem, generic_bounds),
        syn::Type::Tuple(t) if t.elems.len() >= 2 => {
            let v: Vec<Vec<String>> = t.elems.iter().map(|e| trait_leaves(e, generic_bounds)).collect();
            v.iter().any(|l| !l.is_empty()).then_some(v)
        }
        _ => None,
    }
}

/// Constructor-style associated function names: `let x = Foo::new(..)` (or `::connect().await?`) means
/// `x: Foo`. Conservative set of names that return `Self` (or `Result<Self>`), so the inferred type is
/// reliable. A non-constructor assoc call (`Foo::parse`) is NOT treated as producing a `Foo`.
///
/// SOUNDNESS R807 — `bind` WAS ABSENT, AND IT IS THE ONLY CONSTRUCTOR A UDP SOCKET HAS. So
/// `let s = UdpSocket::bind("0.0.0.0:0")?; s.send_to(buf, dst)` left `s` untyped, the `send_to` never
/// became `UdpSocket::send_to`, and the caller-chosen destination reached no rule and no masking arm:
/// `allow Net in <fn> <benign literal>` exited 0 on the unit AND its caller, EXECUTED sending a real
/// datagram to the caller's address. The same function taking the socket as a PARAMETER was typed from
/// the signature and failed closed — the local bind was the single variable. (The row as filed blamed
/// `is_net_binding` withholding a collapsed record; measured, no such record exists — the `bind` record
/// is withheld correctly and the `send_to` was never classified at all.) `connect` sat here already,
/// so the asymmetry was one name. std, tokio, mio, async-std and smol all spell a UDP socket's and a
/// listener's constructor `bind`, returning `Self` (or `Result<Self>`, or a future of it).
///
/// SOUNDNESS R1623 — `connect_with`, `connect_lazy` and `connect_lazy_with` WERE ABSENT, AND `connect` WAS THE ONLY SPELLING OF A
/// POOL'S CONSTRUCTOR THIS LIST HAD. `let p = PgPool::connect_lazy(url).unwrap(); p.acquire().await` left `p` untyped, so the
/// `acquire` never became `PgPool::acquire` and a call that really opens a Postgres session (EXECUTED: 1 connect, 6 `getentropy`)
/// read ABSENT in both arms, while `PgPoolOptions::new().connect_lazy(url).unwrap()` (typed by the builder walk) and
/// `PgPool::connect(url).await.unwrap()` (this list) charged. The three names are sqlx's own (`Pool`/`PoolOptions`/`Connection`
/// all return `Self` or `Result<Self>`), and `connect` sat here already, so the asymmetry was one name each, as for R807's `bind`.
pub(crate) fn is_ctor(name: &str) -> bool {
    matches!(
        name,
        "new" | "default" | "builder" | "with_capacity" | "connect" | "open" | "init" | "from"
            | "from_path" | "from_str" | "with_config" | "create" | "bind"
            | "connect_with" | "connect_lazy" | "connect_lazy_with"
    )
}

/// The type a call expression produces (peeling `&`/`(..)`/`?`/`.await`), by two routes:
///
/// 1. a constructor `Path::ctor(..)` -> the `Path` type (`reqwest::Client::new()` -> `reqwest::Client`);
/// 2. a LOCAL free function whose return type the pre-pass recorded (`create_pool()` -> `sqlx::Pool`).
///
/// Returns the expanded type path. `returns` is the crate-wide fn-leaf -> return-type index.
pub(crate) fn ctor_type(expr: &syn::Expr, uses: &HashMap<String, String>, returns: &ReturnIndex) -> Option<String> {
    match expr {
        syn::Expr::Reference(r) => ctor_type(&r.expr, uses, returns),
        syn::Expr::Paren(p) => ctor_type(&p.expr, uses, returns),
        syn::Expr::Try(t) => ctor_type(&t.expr, uses, returns),
        syn::Expr::Await(a) => ctor_type(&a.base, uses, returns),
        // A BUILDER-terminated chain in a `let` binding: `let c = reqwest::Client::builder().build()?;`
        // The value's crate type is the CHAIN ROOT (`reqwest::Client::builder()` → `reqwest::Client`), so
        // a later `c.post(url).send()` resolves to `reqwest::Client::post`/`::send` and the URL is
        // captured (the dominant real-world reqwest idiom split across two statements — the fully-inline
        // form roots directly through `resolve_recv_type`'s MethodCall walk; this is its `let`-bound
        // sibling). Walk to the receiver's ctor type through builder steps. GUARDED with the SAME
        // type-CHANGE blocklist as `resolve_recv_type`: a method that yields a DIFFERENT (std) type
        // (`.iter()`/`.as_str()`/…) breaks the one-crate-type assumption → None (honest miss, never the
        // base crate's coarse rule fabricated onto a std value). The imprecision of a builder-vs-built
        // type name (`ClientBuilder` vs `Client`) is harmless: the reqwest rule matches the METHOD leaf
        // (`::post`/`::send`) regardless of the type segment, so either roots the same classification.
        syn::Expr::MethodCall(m) => {
            if matches!(
                m.method.to_string().as_str(),
                "iter" | "into_iter" | "iter_mut" | "drain" | "as_slice" | "as_mut_slice"
                    | "as_bytes" | "as_str" | "to_vec" | "keys" | "values" | "values_mut"
                    | "chars" | "bytes" | "get_argv" | "into_inner" | "lines"
            ) {
                return None;
            }
            ctor_type(&m.receiver, uses, returns)
        }
        syn::Expr::Call(c) => {
            let syn::Expr::Path(p) = &*c.func else { return None };
            let full = path_to_string(&p.path);
            let leaf = full.rsplit("::").next().unwrap_or(&full);
            if let Some((ty, last)) = full.rsplit_once("::") {
                // `Type::ctor(..)` yields `Type` — but ONLY when the receiver is a TYPE, not a module.
                // Require the receiver's last segment to be type-like (UpperCamel), so `Client::new` →
                // Client but `serde_json::from_str` (module path) does NOT infer the module as a type.
                let ty_leaf = ty.rsplit("::").next().unwrap_or(ty);
                let type_like = ty_leaf.chars().next().is_some_and(|c| c.is_uppercase());
                // A TRANSPARENT owned smart-pointer constructor (`Box::new(x)`/`Rc::new(x)`/`Arc::new(x)`)
                // yields a value that AUTO-DEREFS to its POINTEE for method dispatch — type it as the
                // pointee (the ctor arg's type) so `let w = Arc::new(Worker); w.run()` resolves
                // `Worker::run` rather than the impl-less "Arc" (a §4 under-report — `type_path` already
                // peels a `Arc<Worker>` FIELD/param, but `Arc::new` dropped the arg here). NOT Mutex/
                // RefCell/RwLock/Cell — their methods (`.lock()`/`.borrow()`) live on the wrapper, so the
                // wrapper layer must survive (`Arc::new(Mutex::new(x))` → "Mutex", not the inner type).
                if last == "new" && matches!(ty_leaf, "Box" | "Rc" | "Arc") {
                    if let Some(inner) = c.args.first().and_then(|a| ctor_type(a, uses, returns)) {
                        return Some(inner);
                    }
                }
                // SOUNDNESS R1426 — a TUPLE-VARIANT construction (`Kd::Bb(1)`) is a value of the enum, in a `let` and as a
                // receiver alike (both routes ask this function): it read untyped in both, so `Kd::Bb(1).act()` and
                // `let x = Kd::Bb(1); x.act()` were ABSENT where `Kd::Cc { f: 1 }.act()` charged (EXECUTED, calltarget
                // round 1). Only a variant this crate DECLARES with a payload (`model::unit_variant_key` = "0"), so a
                // same-shaped associated fn (`Type::Make(..)`) is never read as one.
                if type_like
                    && !candor_report::env::switch("CANDOR_R1426_OFF")
                    && returns.get(&crate::model::unit_variant_key(ty_leaf, last)).is_some_and(|v| v == "0")
                {
                    let owner = expand(ty, uses);
                    if !owner.contains(crate::decls::ALIAS_ALT_SEP) && !matches!(owner.split("::").next(), Some("std" | "core" | "alloc")) {
                        if candor_report::env::trace("CANDOR_R1426_INSTR") {
                            eprintln!("R1426VALUE\ttuple-variant\t{full}\t{owner}"); // §E1 REACH COUNTER, CHANGED branch only
                        }
                        return Some(owner);
                    }
                }
                // SOUNDNESS R1717 — THE BUILDER ENTRY NAME IS NOT A RETURN TYPE. `is_ctor` assumes `Type::builder()` yields `Type`, an
                // assumption written for a dependency's `Client::builder()`; a crate-local `impl Proc { fn builder() -> ProcBuilder }`
                // DECLARES otherwise, and typing the value as `Proc` made the terminal `.build()` form `Proc::build`, which no
                // unit declares — a typed call with no claimant is dropped with no disclosure, so the caller read ABSENT over
                // `ProcBuilder::build`'s `Clock` (EXECUTED; opentelemetry_sdk `with_batch_exporter`). The declaration the written
                // type carries wins (the R1289 route below), exactly as for any non-ctor name; the ctor reading stands where no
                // declaration speaks or the declaration says `Self`. `CANDOR_R1717_OFF=1` restores the ctor reading.
                let r1717_declared_other = !candor_report::env::switch("CANDOR_R1717_OFF") && type_like && {
                    let full_ty = expand(ty, uses);
                    let tl = full_ty.rsplit("::").next().unwrap_or(&full_ty);
                    // …and ONLY where the declared return is a nominal type THIS crate declares (`nominal_key`): a type alias is no
                    // type (`-> RedisResult<Client>` files `RedisResult`, and typing `let c = Client::open(..)?` as it REMOVED
                    // `Client::get_connection` from redis 1.7.1's sentinel units — the A/B's CONCRETE LOST rows).
                    // …and ONLY for the builder entry `builder` (the shape the rule's evidence is: a `-> XBuilder` that is a distinct type), not the
                    // value constructors (`new`/`open`/`connect`/`from`), whose declared returns are wrapped in `Result`/`Option`/aliases that the
                    // index files by the WRAPPER's leaf (`Result<Option<X>>` files `Option`, which x11rb-protocol also declares as a struct).
                    // …and ONLY for a type THIS crate declares: the index is keyed by the type's LEAF, so `hyper::Client::builder()` in a crate that
                    // declares its own `Client` (lambda_runtime_api_client) read the local `Client::builder -> ClientBuilder` and charged the local
                    // `ClientBuilder::build`'s `Env` to a call into the dependency (a fabrication, found by the final-binary bucket-1 audit). A path
                    // rooted at a declared dependency (`DEPS_KEY`) or at std is not this crate's.
                    last == "builder"
                        && full_ty.split_once("::").is_none_or(|(root, _)| {
                            !matches!(root, "std" | "core" | "alloc")
                                && !uses.get(DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == root))
                        })
                        && !full_ty.contains(crate::decls::ALIAS_ALT_SEP)
                        && !returns.contains_key(&crate::model::impl_self_ret_key(tl, last))
                        && returns.get(&crate::model::impl_ret_key(tl, last)).is_some_and(|r| {
                            let rl = r.split('<').next().unwrap_or(r);
                            let rl = rl.rsplit("::").next().unwrap_or(rl);
                            !r.contains(crate::decls::ALIAS_ALT_SEP) && rl != tl && returns.contains_key(&crate::model::nominal_key(rl))
                        })
                };
                if r1717_declared_other && candor_report::env::trace("CANDOR_R1717_INSTR") {
                    eprintln!("R1717CTOR\t{full}\t{:?}", returns.get(&crate::model::impl_ret_key(ty.rsplit("::").next().unwrap_or(ty), last))); // §E1 REACH COUNTER
                }
                if is_ctor(last) && type_like && !r1717_declared_other {
                    // R807 REACH PROBE — the one name R807 adds, so the A/B can count what it typed.
                    if last == "bind" && candor_report::env::trace("CANDOR_MASK_DEBUG") {
                        eprintln!("R807CTOR {}::bind", expand(ty, uses));
                    }
                    return Some(expand(ty, uses));
                }
                // SOUNDNESS R807 — THE PRECONDITION PROBE, diagnostic only. A `Type::f(..)` factory that
                // `classify` CHARGES but that is not a known constructor leaves the value it produces
                // untyped, so every later method on it (`s.send_to(buf, dst)` after
                // `let s = UdpSocket::bind(..).unwrap()`) reaches no rule and no masking arm — and so
                // prints none of the mask probes. `R807UNTYPED` (scan.rs) sees only the `?` and inline
                // spellings, because only those leave a `<untyped>` marker; `.unwrap()`/`.expect()`
                // leave NOTHING, which is the commonest spelling. This line fires wherever typing is
                // attempted and fails on such a factory, whatever the binder, so it is the census the
                // fix's reach is read against.
                if type_like && candor_report::env::trace("CANDOR_MASK_DEBUG") {
                    let full_ty = expand(ty, uses);
                    let cr = full_ty.split("::").next().unwrap_or("");
                    let p = format!("{full_ty}::{last}");
                    if let Some(eff) = candor_classify::classify(cr, &p) {
                        eprintln!("R807CTORMISS {eff} {p}");
                    }
                }
            }
            // a local factory function call — its recorded (unambiguous) return type. The fn-typed
            // sentinel is NOT a nominal type (it types no var / receiver) — `expr_is_fn_typed` owns it.
            // Neither sentinel is a NOMINAL type: `RET_FN_TYPED` types no var (a callback), and the
            // `RET_DYN_PREFIX` dispatch-object return is resolved by TRAIT (via `resolve_recv_traits`'s
            // Call arm), never as a concrete `Type::method`. Filter both out of concrete var-typing.
            //
            // VEIN B (R197) — A TURBOFISH NAMES A GENERIC RETURN. `net::mk::<net::Conn>()` over
            // `fn mk<T: Default>() -> T`: the plain recorded return below is the PARAMETER NAME (`T`), a
            // type no value has, so the binding typed to nothing and `c.send()` read ABSENT while the
            // annotated twin charged. `ret_generic_key` holds the parameter's position only when every
            // same-leaf contributor agrees, so a non-generic `mk` elsewhere withdraws it.
            if let Some(t) = turbofish_return(p, leaf, uses, returns) {
                return Some(t);
            }
            // SOUNDNESS R1289 — `Type::assoc(..)` returns what `impl Type { fn assoc(..) -> R }` DECLARES, keyed on
            // (type, fn) as R451 files it, BEFORE the leaf-keyed record: a leaf two types declare (`DS::from_key` and
            // `DNSKEY::from_key`, both `-> Self`, hickory-proto) is withdrawn as ambiguous there, so `let dnskey =
            // DNSKEY::from_key(k)` was untyped and `dnskey.to_digest(..)` lost its edge — the caller read `[]` over
            // the callee's `[Log, Unknown]`. The declaration the written type carries is not a guess. Both facts on one
            // (type, fn) (two same-leaf types disagree) refuse, as `impl_ret_key`'s method-chain reader does.
            if let Some((ty, last)) = full.rsplit_once("::") {
                let full_ty = expand(ty, uses);
                let ty_leaf = full_ty.rsplit("::").next().unwrap_or(&full_ty);
                if ty_leaf.chars().next().is_some_and(|c| c.is_uppercase()) {
                    let other = returns.get(&crate::model::impl_ret_key(ty_leaf, last));
                    let same = returns.contains_key(&crate::model::impl_self_ret_key(ty_leaf, last));
                    match (other, same) {
                        (Some(r), false) => return Some(r.clone()),
                        (None, true) => return Some(full_ty),
                        _ => {}
                    }
                }
            }
            // SOUNDNESS R1652/R1657 — the written path's OWN declaration first: with returns qualified at their origin, the
            // leaf-keyed record of two same-leaf constructors is their module-blind join (`decls::rets_leaf_join`, the bare
            // leaf), which would answer before the declaration `crate::b::make` carries and leave the owner unproven.
            if !candor_report::env::switch("CANDOR_R1657_OFF") {
                if let Some(q) = qual_recorded_return(&full, uses, returns)
                    .filter(|t| *t != RET_FN_TYPED && *t != RET_UNIT && ret_dyn_leaves(t).is_none()
                        && ret_elem_dyn_leaves(t).is_none() && ret_tuple_dyn_leaves(t).is_none())
                {
                    return Some(q);
                }
            }
            recorded_return_type(leaf, returns).or_else(|| qual_recorded_return(&full, uses, returns))
        }
        // `let s = S {..};` — a struct literal names its type directly.
        syn::Expr::Struct(s) => type_from_value_path(&path_to_string(&s.path), uses),
        // `let s = S;` — a UNIT-struct literal (or `let c = Color::Red;`, a unit enum variant, whose
        // value is typed as the ENUM). Gated by CamelCase so `let a = b;` (a variable copy) and
        // `let m = MAX_SIZE;` (a SCREAMING_SNAKE const) never mis-infer a type.
        syn::Expr::Path(p) => type_from_value_path(&path_to_string(&p.path), uses),
        _ => None,
    }
}

/// VEIN B (R197, R733) — the TYPE ARGUMENT a call-site turbofish supplies for the generic parameter the
/// callee's return names. `None` unless `ret_generic_key(leaf)` holds a position (every same-leaf
/// contributor agreed) and the last path segment carries a type argument there.
pub(crate) fn turbofish_return_ty<'e>(p: &'e syn::ExprPath, leaf: &str, returns: &ReturnIndex) -> Option<&'e syn::Type> {
    let pos: usize = returns.get(&crate::model::ret_generic_key(leaf))?.parse().ok()?;
    let syn::PathArguments::AngleBracketed(args) = &p.path.segments.last()?.arguments else { return None };
    turbofish_nth_param(args, pos)
}

/// SOUNDNESS R1609 — the turbofish argument at `pos` among the TYPE and CONST arguments (`ret_generic_key`'s counting): a
/// type, or `None` when that position holds a const (`{3}`, a literal) or nothing.
pub(crate) fn turbofish_nth_param(args: &syn::AngleBracketedGenericArguments, pos: usize) -> Option<&syn::Type> {
    match args.args.iter().filter(|a| matches!(a, syn::GenericArgument::Type(_) | syn::GenericArgument::Const(_))).nth(pos)? {
        syn::GenericArgument::Type(t) => Some(t),
        _ => None,
    }
}

/// `turbofish_return_ty` as a nominal type path (`type_path`, so `&`/`Box`/`Arc`/`Rc` peel as every
/// other binder peels them). `_` and a non-path type answer nothing.
pub(crate) fn turbofish_return(
    p: &syn::ExprPath,
    leaf: &str,
    uses: &HashMap<String, String>,
    returns: &ReturnIndex,
) -> Option<String> {
    let t = turbofish_return_ty(p, leaf, returns)?;
    let tp = type_path(t, uses)?;
    if tp == "_" {
        return None;
    }
    if candor_report::env::trace("CANDOR_VEINB_INSTR") {
        eprintln!("VEINB_TURBOFISH\t{leaf}\t{tp}");
    }
    Some(tp)
}

/// The recorded return type of a fn LEAF, as a NOMINAL type path — the one authority for "what concrete
/// type does calling this local factory produce". Filters out both of `record_return`'s sentinels: the
/// fn-typed one (a callback types no var — `expr_is_fn_typed` owns it) and the three `<dyn>` dispatch
/// shapes (resolved by TRAIT, never as a concrete `Type::method`).
///
/// R174(b): `RET_UNIT` is filtered here too — a leaf that is BOTH a factory and a `()`-returning fn
/// names no type at the call site, which is the same "no claim" answer the ambiguity rule gives.
///
/// Extracted so `ctor_type` (the `let`-binding type inference) and `ctor_leaf_from_call_returns` (the
/// R165 drop-glue route) cannot answer it differently. They HAD to, before: the drop marker's binder-keyed
/// predecessor consulted this index and the position-independent rewrite that replaced it did not, so a
/// free-function constructor stopped being a construction at all.
/// SOUNDNESS R893 — the declared return of the FREE fn a written call path names, by its crate-anchored
/// qual (`model::qual_ret_key`). Consulted only after the leaf-keyed answer declines (two same-named fns
/// withdrew it), and only for a path `expand` anchors in this crate: a dependency's `dep::mk()` has no
/// entry here by construction, and a bare `mk()` stays the leaf route's question.
pub(crate) fn qual_recorded_return(written: &str, uses: &HashMap<String, String>, returns: &ReturnIndex) -> Option<String> {
    let mut full = expand(written, uses);
    // SOUNDNESS R1290 — a BARE call nothing imported (`async_options()` written beside `pub fn async_options` at the
    // crate root) names this module's own free fn: a glob import cannot shadow a module's own item. `expand` leaves it
    // bare, so the crate-anchored qual Pass A filed (`free_qual`) was never asked — and where another type declares the
    // same leaf with a differently spelled return (`Validator::async_options`, jsonschema 0.52.0), the leaf record is
    // withdrawn too: `async_options().bundle(..)` lost its edge to `ValidationOptions::bundle`.
    if !full.contains("::") {
        if let Some(m) = uses.get(MODPATH_KEY) {
            full = if m.is_empty() { format!("crate::{full}") } else { format!("crate::{m}::{full}") };
        }
    }
    if !full.starts_with("crate::") {
        return None;
    }
    let t = returns.get(&crate::model::qual_ret_key(&full))?;
    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
        eprintln!("R893QUALRET {full}");
    }
    Some(t.clone())
}

pub(crate) fn recorded_return_type(leaf: &str, returns: &ReturnIndex) -> Option<String> {
    returns
        .get(leaf)
        .filter(|t| *t != RET_FN_TYPED && *t != RET_UNIT && ret_dyn_leaves(t).is_none()
            && ret_elem_dyn_leaves(t).is_none() && ret_tuple_dyn_leaves(t).is_none())
        .cloned()
}

/// SOUNDNESS R165 — the type LEAF a call RELEASES into this scope when the CALLEE PATH does not name it.
///
///     pub fn from_handle(p: &str) -> H { H { p: p.into() } }   // constructs and returns — no charge
///     pub fn holds(p: &str) -> usize { let h = from_handle(p); h.p.len() }   // H dies HERE
///
/// `ctor_leaf_from_call_path` recognises a tuple-struct/variant literal and a `Type::assoc()` call — both
/// spellings in which the callee path IS or CONTAINS the type. A bare `from_handle(p)` is neither: its
/// `rsplit_once("::")` returns `None` and the whole route declines, so `holds` was ABSENT while the
/// destructor really ran in its frame (executed: the file really is removed). The intermediate cannot
/// supply the answer either — `from_handle`'s OWN report is correctly empty, and it leaves no residual
/// edge for a caller to inherit.
///
/// The answer comes from the crate's own `ReturnIndex`, a DECLARED fact, not from a name heuristic. That
/// is what keeps this clear of R160's deliberate refusal to fall back to a bare LEAF: R160 refused to
/// let `Self::NAME` MATCH a same-named free fn, a resolution guess; this reads what the callee's
/// signature says it returns. `ReturnIndex` drops any leaf recorded with two CONFLICTING returns, and
/// `note_construction`'s `drop_relevant` gate means only a type with a local `impl Drop` survives — so a
/// cross-crate leaf collision has to hit a local `Drop` type of the same name to matter, and when it
/// does the direction is an over-charge, never silence.
///
/// SOUNDNESS R174(b) — "any leaf recorded with two different return types" is what that sentence said
/// before, and it was FALSE for the commonest conflict of all: `record_return` used to return early on
/// a UNIT return, so a `fn init()` twin left a `fn init() -> Repository` unambiguous. Measured on git2
/// (free `crate::init()` beside `Repository::init`): 76 functions per version gained a phantom
/// `Repository::drop` edge, invisible in `inferred` only because `git_repository_free` is unclassified,
/// while `path`/`callers`/`gains` were already wrong. A unit return is now recorded as a conflicting
/// shape like every other.
///
/// STATED LIMIT: leaf-keyed like the index itself, so `serde_json::from_str` and a local `from_str` are
/// one name to this route. Deliberate — the alternative (single-segment paths only) draws the boundary
/// around the one spelling the row was filed for, and a `use m::from_handle` import already expands to
/// a multi-segment path before it gets here.
///
/// SOUNDNESS R174(a) — IT HONOURS THE PATH ROUTE'S STD REFUSAL, and the paragraph above is why it has
/// to be repeated here rather than inherited. `ctor_leaf_from_call_path` declines a `std`/`core`/
/// `alloc`-rooted callee ON PURPOSE (`local_type_leaf`'s comment has the measured tokio `Acquire`
/// story); this route then keyed the SAME call on its bare leaf and undid the refusal. Measured: a
/// crate with a local `fn open(..) -> Conn` (Drop = Net) charged `Conn::drop` to every `File::open(p)?`
/// caller — `read_it` `['Fs']` -> `['Fs','Net']`, `count` (`HashMap::new()`) absent -> `['Net']`,
/// `is_dir` (`Path::new(p).is_dir()`) `['Fs']` -> `['Fs','Net']`; 3,896 std-rooted hits across 480
/// registry crates. `std::mem::size_of`, `Vec::with_capacity` and `ManuallyDrop::new` are all one
/// leaf collision away from a local factory of the same name, and none of them constructs anything a
/// local `impl Drop` describes.
pub(crate) fn ctor_leaf_from_call_returns(full: &str, returns: &ReturnIndex) -> Option<String> {
    if matches!(full.split("::").next(), Some("std") | Some("core") | Some("alloc")) {
        // §E1 HIT COUNTER — printed only when the refusal actually withdraws an answer this route
        // would otherwise have given, not on every std-rooted call.
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            let last = full.rsplit("::").next().unwrap_or(full);
            if last != "drop" && recorded_return_type(last, returns).is_some() {
                eprintln!("R174STD {full}");
            }
        }
        return None;
    }
    let last = full.rsplit("::").next().unwrap_or(full);
    if last == "drop" {
        return None;
    }
    // R174(b)/R188 — a UNIT-returning twin of this leaf makes the call an ambiguity FOR THIS ROUTE.
    // `c::init()` in statement position is exactly where git2's phantom `Repository::drop` came from,
    // and this route cannot tell which of the two same-named callees a leaf-keyed lookup answered for.
    // Read from its own key so the refusal reaches nothing else: R174(b) expressed it by ambiguating
    // the leaf in `rets` itself, which also withdrew `let`-typing and cost a real `Net` (R188).
    if returns.contains_key(&unit_twin_key(last)) {
        // §E1 HIT COUNTER — printed only when the refusal withdraws an answer this route would
        // otherwise have given, never on every unit fn.
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") && recorded_return_type(last, returns).is_some() {
            eprintln!("R174UNIT {last}");
        }
        return None;
    }
    // SOUNDNESS R1120 — A CALL THAT RETURNS A BORROW CONSTRUCTS NOTHING HERE. `fn globals() -> &'static G`
    // hands this frame a reference; the index's leaf entry still answers `G` (it must — that is what types
    // `g.method()`), and reading it as a construction charged `G::drop` to every `let g = globals();` —
    // tokio's `signal::registry::globals()`, a fabrication over a value nobody here owns. Executed: 0 drops
    // for `&G`, `&mut G`, `Option<&G>`, `Result<&G, E>`, a lifetime-threaded `mk_ref<'a>(&'a G) -> &'a G`
    // and a std lock/borrow guard, against 1 for `G`, `Box<G>`, `Rc<G>` and `Option<G>`. The key is filed
    // only when every same-leaf definition agrees the return is a borrow, so an owning twin keeps the charge.
    if returns.get(&crate::model::ret_borrow_key(last)).is_some_and(|v| v == crate::model::RET_BORROWED) {
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") && recorded_return_type(last, returns).is_some() {
            eprintln!("R1120BORROW {full}"); // §E1 HIT COUNTER — the changed branch only
        }
        return None;
    }
    local_type_leaf(&recorded_return_type(last, returns)?)
}

/// The type a VALUE path denotes, for `let` inference: `S` → `S`; `m::S` → `m::S`; `Color::Red`
/// (UpperCamel::UpperCamel = a unit enum variant) → `Color`. Only CamelCase leaves count as types —
/// a snake_case variable or SCREAMING_SNAKE const yields None (no inference; honest under-report).
pub(crate) fn type_from_value_path(full: &str, uses: &HashMap<String, String>) -> Option<String> {
    let segs: Vec<&str> = full.split("::").collect();
    let last = segs.last()?;
    // SOUNDNESS R722 — `is_type_ident`, NOT a second copy of it. This fn used to carry a local `camel`
    // closure that was the same two clauses written again, so widening one and not the other would have
    // reintroduced exactly the §G drift this row is about: `is_type_ident` gates the CALL-path route
    // while this gates `let` inference and hence receiver typing.
    if !is_type_ident(last) {
        return None;
    }
    // `u32::MAX` / `f64::EPSILON` / `f32::consts::PI` — an associated const of a PRIMITIVE. Reachable
    // only because R722's union admits an all-caps leaf, and unbounded in a way the rest of that
    // exposure is not: `u32::MAX` appears in ordinary code everywhere, so leaf-keying it as a local
    // `MAX` would fabricate wherever any crate happens to declare an all-caps `MAX` type. `mod u32 {}`
    // is legal Rust and would make this refuse a real local type — see `is_primitive_root`, where that
    // corner is measured rather than waved away.
    if segs.len() >= 2 && is_primitive_root(segs[0]) {
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            eprintln!("R722PRIM {full}");
        }
        return None;
    }
    // `Enum::Variant` — two trailing type-shaped segments: the VALUE's type is the enum (the
    // penultimate).
    if segs.len() >= 2 && is_type_ident(segs[segs.len() - 2]) {
        // ...UNLESS THE TRAILING SEGMENT IS ALL-CAPS, in which case it is an ASSOCIATED CONST and its
        // type is the CONST's declared type, NOT the enclosing one. FOUND BY THE A/B, not reasoned
        // about: `windows-core`'s `TearOff::WeakQueryInterface` compares `*iid == crate::IUnknown::IID`,
        // and `IUnknown` has an `impl Drop` — so the variant rule typed a `GUID` constant as an
        // `IUnknown` and charged the function `IUnknown::drop`. `IWeakReference::IID` and
        // `IAgileObject::IID` are the same shape one line over. This is [[R168]]'s `Ordering::Acquire`
        // measurement one level in: there the colliding const was module-level, here it is ASSOCIATED,
        // so `caps_leaf_shadowed_by_const` — which reads `collect_static_types`, a module-level index —
        // cannot see it.
        //
        // THE COST, stated: an ALL-CAPS ENUM VARIANT (`Color::RED`) is refused too, because nothing in
        // the path distinguishes it from `Color::MAX`. Variants are UpperCamel by convention and by
        // clippy, an associated const is SCREAMING by both, and the two errors are not symmetric — a
        // refused variant is an under-report of a charge that never shipped, while a mistyped assoc
        // const FABRICATES onto ordinary code.
        if caps_only_ident(last) {
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R722ASSOCCONST {full}");
            }
            return None;
        }
        return Some(expand(&segs[..segs.len() - 1].join("::"), uses));
    }
    // §E1 REACH COUNTER, on the CHANGED branch only — an all-caps leaf this fn now answers for and
    // previously refused. An unchanged row is not evidence the new code ran.
    if caps_only_ident(last) && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
        eprintln!("R722CAPS {full}");
    }
    Some(expand(full, uses))
}

/// SOUNDNESS R1426 — a BARE value that names an enum VARIANT through an import (`use Kd::Aa; Aa`) expands to `Kd::Aa`,
/// a path `type_from_value_path`'s variant rule never sees because it is asked of the WRITTEN path. The value's type is
/// the enum, as for the written `Kd::Aa`. Answered only when the expansion's penultimate segment is type-shaped and its
/// leaf is not an all-caps associated const (that rule's two tests), and never for a std/core/alloc root: there the
/// owner's leaf would be asked of this crate's leaf-keyed impl tables (a local `Ordering`). The caller must still prove
/// the variant is a UNIT variant (`model::unit_variant_key`). `CANDOR_R1426_OFF` restores the old answer.
pub(crate) fn imported_variant_owner(e: &str) -> Option<String> {
    if candor_report::env::switch("CANDOR_R1426_OFF") || e.contains(crate::decls::ALIAS_ALT_SEP) || e.contains('<') {
        return None;
    }
    if matches!(e.split("::").next(), Some("std" | "core" | "alloc")) {
        return None;
    }
    let segs: Vec<&str> = e.split("::").collect();
    if segs.len() < 2 || !is_type_ident(segs[segs.len() - 2]) || caps_only_ident(segs[segs.len() - 1]) {
        return None;
    }
    if candor_report::env::trace("CANDOR_R1426_INSTR") {
        eprintln!("R1426VALUE\timported-variant\t{e}"); // §E1 REACH COUNTER, on the CHANGED branch only
    }
    Some(segs[..segs.len() - 1].join("::"))
}

/// Peel `Result<T, _>` / `Option<T>` / `io::Result<T>` to the inner `T` — a fallible constructor's
/// useful type is what it yields after `?`. Returns the inner type, or the type unchanged.
pub(crate) fn unwrap_result_option(ty: &syn::Type) -> &syn::Type {
    let syn::Type::Path(p) = ty else { return ty };
    let Some(seg) = p.path.segments.last() else { return ty };
    if matches!(seg.ident.to_string().as_str(), "Result" | "Option" | "IoResult") {
        if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
            if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                return inner;
            }
        }
    }
    ty
}

/// The ERROR type LEAF of a fn's `Result<T, E>` / `io::Result<T>` return — the `?` operator's
/// `From::from` conversion TARGET. Returns the leaf of `E` when the output is a two-arg `Result<_, E>`
/// whose `E` is a concrete nominal path (a local error enum/struct). `None` for: a non-`Result` output,
/// a one-arg alias (`io::Result<T>`/`anyhow::Result<T>` carry no visible `E`), or a non-nominal/`Box<dyn
/// Error>` error (no single local type to convert to) — each the no-flood default for `?` (the edge is
/// only ever synthesized when `E` is also a LOCAL `impl From`, gated downstream in `charge_from`).
pub(crate) fn result_err_leaf(output: &syn::ReturnType, uses: &HashMap<String, String>) -> Option<String> {
    let syn::ReturnType::Type(_, ty) = output else { return None };
    let syn::Type::Path(p) = &**ty else { return None };
    let seg = p.path.segments.last()?;
    if seg.ident != "Result" {
        return None; // only the std two-arg Result exposes the error type positionally
    }
    let syn::PathArguments::AngleBracketed(args) = &seg.arguments else { return None };
    // The error is the SECOND generic arg. A one-arg `Result<T>` (an aliased Result) has no `E` here.
    let mut tys = args.args.iter().filter_map(|a| match a {
        syn::GenericArgument::Type(t) => Some(t),
        _ => None,
    });
    let _ok = tys.next()?;
    let err = tys.next()?;
    // The error type leaf — only a concrete nominal path (a local error type). `expand` then strips
    // module qualifiers; we keep just the leaf to match `trait_impls`/`by_tail2` keying.
    let expanded = type_path(err, uses)?;
    let leaf = expanded.rsplit("::").next().unwrap_or(&expanded).to_string();
    // VEIN A — and the UNFOLLOWED reading beside it, `\u{1}`-joined, when the error type is spelled through
    // a local type ALIAS: `impl From<X> for ConsumerInfoError` on `type ConsumerInfoError = Error<Kind>`
    // keys under the alias's name (async-nats), and once `use super::context::ConsumerInfoError` is
    // anchored the followed leaf is `Error`. `visit_expr_try` charges each leaf a `From` impl exists for.
    if let syn::Type::Path(tp) = err {
        if tp.qself.is_none() {
            let raw = expand_noalias(&path_to_string_lc(&tp.path), uses);
            let raw_leaf = raw.rsplit("::").next().unwrap_or(&raw).to_string();
            if raw_leaf != leaf && !raw_leaf.is_empty() {
                return Some(format!("{leaf}\u{1}{raw_leaf}"));
            }
        }
    }
    Some(leaf)
}

/// ⟨typeSurface.returns⟩ The nominal type a caller's BINDING holds for `let x = f()` — the type of the
/// VALUE, not the useful type hiding inside it. Expanded through `uses`; `Self` resolves to the impl
/// type. `None` for anything that is not a plain generic-free nominal path.
///
/// THE REFUSAL IS THE POINT, and it is defect 2 of the reverted attempt. `record_return` (the LOCAL type
/// index) applies `unwrap_result_option`, so `fn connect() -> Result<Conn, E>` records `Conn` — right for
/// local inference, where the consuming site is a `connect()?`. Published across the boundary it is a lie
/// about the binding: `let c = dep::connect();` holds a `Result`, whose `map`/`unwrap`/`is_ok` are the
/// Result's, and keying those against `Conn` charged `Conn::map`'s effects to a caller that never runs
/// them. The design note allows recording the wrapper OR refusing to key through it; this refuses.
///
/// Refusing costs nothing today, and the reason is worth writing down rather than assuming: the
/// consumer's trigger (`dep_bound_vars`) only fires on a DIRECT `let x = dep::f();` — a
/// `let x = dep::f()?;` is a `syn::Expr::Try` and records no provenance at all — so a wrapped return has
/// no consumer to serve. Extending to `?` needs a consumer trigger AND a wrapper encoding, and adding
/// either one alone is how the fabrication comes back.
/// The returned path is MODULE-QUALIFIED in the producing crate's own namespace — the same namespace the
/// report's entry hashes use — because a BARE type name is module-RELATIVE and treating it as "matches
/// any module" is defect 1 by another door. Caught on the second fixture: `mod mock { fn client() ->
/// Client }` published `deplib#sync::Client`, so a consumer's PURE `mock_client()` would have been
/// charged `sync::Client::send`'s `Fs`. `expand` alone cannot fix it — it leaves a bare name bare.
pub(crate) fn bound_return_type(
    ty: &syn::Type,
    uses: &HashMap<String, String>,
    self_ty: Option<&str>,
    modpath: &str,
) -> Option<String> {
    // Deliberately NOT peeling references / Box / Arc the way `type_path` does. That peel is right when
    // resolving a method against a receiver we can SEE; here the type crosses a scan boundary, where the
    // consumer's own peeling decides. Only a bare owned nominal path travels.
    let syn::Type::Path(p) = ty else { return None };
    if p.qself.is_some() {
        return None; // `<T as Trait>::Assoc` — an associated type, not a nameable nominal
    }
    // THE TYPE ARGUMENTS ARE IGNORED; THE OUTER PATH IS WHAT THE BINDING HOLDS.
    //
    // This used to refuse ANY path carrying a generic argument, because one "means a WRAPPER
    // (`Result<_>`/`Option<_>`/`Vec<_>`/`Box<_>`) or a generic instantiation (`Wrapper<T>` — the design
    // note's open question, deliberately left unanswered)". Those are two cases and only the first needed
    // refusing:
    //
    //   `Result<Conn, E>`   the binding holds a RESULT. Keying it to `Conn` is the lie the reverted
    //                       attempt published — `.map`/`.unwrap`/`.is_ok` are the Result's, and charging
    //                       `Conn::send`'s Fs to a caller that never ran it is a fabrication.
    //   `DateTime<Utc>`     the binding holds a DATETIME. `DateTime`'s methods ARE the binding's methods.
    //                       Nothing here was ever unsound; it fell through the same door.
    //
    // Keying on the OUTER path is right for BOTH, and it is the exact opposite of the reverted defect:
    // that one UNWRAPPED (`Result<Conn,E>` -> `Conn`); this never looks inside the angle brackets at all.
    // `Result<Conn,E>` -> `Result` is TRUE, and harmlessly unresolvable because a crate's own report
    // carries no methods under `Result`. `path_to_string` maps `s.ident` only, so the rest of this
    // function has always been argument-blind — this guard was the whole of it.
    //
    // ADDITIVE AT THIS FUNCTION, NOT NECESSARILY AT THE PUBLISHED SURFACE — the first version of this
    // comment said "STRICTLY ADDITIVE … it can only turn `None` into `Some`", and a self-review measured
    // that false. Here it IS additive: every path previously accepted had no arguments to ignore. But
    // `build_type_surface` applies the never-guess rule over the results, so binding MORE returns creates
    // collisions that did not exist, and a collision DROPS the key. Measured against this commit's parent
    // on a fn declared twice under mutually exclusive `#[cfg]`s, one arm returning `A` and the other
    // `W<A>`:
    //
    //     before   returns: {"ar#mk": "ar#A"}      published = 1
    //     after    returns: (absent)               published = 0
    //
    // AND THE NEW BEHAVIOUR IS THE CORRECT ONE, which is why the code stands and only the claim changed.
    // The two arms return genuinely different types, so `let x = mk();` holds an `A` or a `W<A>` depending
    // on target; publishing `ar#A` unconditionally was true on ONE target and asserted on both. Before the
    // fix the generic arm simply did not bind, so the collision was invisible and one arm's answer was
    // published as if it were the only one. Dropping it is never-guess working on evidence it could not
    // previously see. Pinned by `type_surface_drops_a_cfg_pair_that_returns_DIFFERENT_types`.
    //
    // MEASURED, and the queue's diagnosis was wrong. On the real `chrono`, `offset::utc::Utc::now` — whose
    // entry already carries `Clock` — published NO return type, because it returns `DateTime<Utc>`. The
    // work queue filed the cause as a SPURIOUS COLLISION: chrono declares `now()` twice under mutually
    // exclusive `#[cfg]`s, so "the return index sees two same-named defs and the never-guess rule drops
    // the entry even though both name the same type". It does not: a synthetic with a `#[cfg]`-duplicated
    // NON-generic return publishes fine, and chrono's entry never reaches the collision rule at all
    // (`bound_returns=0` for it — there is nothing to collide). Isolated on three one-line variants:
    // `Plain` binds, `DateTime<Utc>` does not, `DateTime<u8>` does not. The generic was the whole cause.
    if is_non_nominal_type(ty) {
        return None; // a bare primitive names no type a dep report carries methods under
    }
    let written = path_to_string(&p.path);
    // `Self` is the impl's own type, declared in THIS module.
    let written = if written == "Self" { self_ty?.to_string() } else { written };
    let mut segs: Vec<&str> = written.split("::").collect();
    let (path, relative) = match segs.first().copied()? {
        // `expand` STRIPS a `super::` root without walking up, so it would hand back a path rooted in
        // the WRONG module. Refuse: an under-emission is the safe direction, a wrong type is not.
        "super" => return None,
        "crate" => {
            segs.remove(0);
            (segs.join("::"), false)
        }
        "self" => {
            segs.remove(0);
            (segs.join("::"), true)
        }
        head => match uses.get(head) {
            // A `use` binding names an ABSOLUTE path — possibly `crate::`-rooted, possibly another
            // crate's, in which case nothing in this report will match it and it simply drops.
            Some(bound) => {
                let rest = &segs[1..];
                let joined = if rest.is_empty() { bound.clone() } else { format!("{bound}::{}", rest.join("::")) };
                // SOUNDNESS R1579 (R1657 stage 2) — NOT ALWAYS ABSOLUTE: `pub use context::Context;` in a NON-root module
                // binds a Rust 2018 uniform path relative to THAT module when its head is the module's own child, so it is
                // qualified by the module path exactly as `self::` is. Read as crate-rooted it named `context::Context`,
                // no type of the crate, and the chained consumer's join was refused (async-nats `jetstream::new`).
                let local_rel = !r1657s2_off()
                    && !joined.starts_with("crate::")
                    && !joined.starts_with("self::")
                    && joined.contains("::")
                    && module_declares(uses, joined.split("::").next().unwrap_or("")) == Some(true);
                let stripped = joined
                    .strip_prefix("crate::")
                    .or_else(|| joined.strip_prefix("self::"))
                    .unwrap_or(&joined)
                    .to_string();
                (stripped, local_rel)
            }
            // No `use` binding: the name is MODULE-RELATIVE. `Client` inside `mod mock` is
            // `mock::Client`, never some other module's `Client`.
            None => (written.clone(), true),
        },
    };
    if path.is_empty() {
        return None;
    }
    Some(if relative && !modpath.is_empty() { format!("{modpath}::{path}") } else { path })
}

/// Expand a call path against this file's `use` map: if the first segment is the last segment of some
/// `use a::b::Name`, replace it with the full `a::b::Name`. Turns `fs::read` → `std::fs::read`,
/// `Command::new` → `std::process::Command::new`. `crate`/`self`/`super` prefixes are stripped (local).
pub(crate) fn expand(path: &str, uses: &HashMap<String, String>) -> String {
    expand_with(path, uses, true, true)
}

/// VEIN A — `expand` without following a MODULE-QUALIFIED alias (`qualified_alias`): the path as the
/// source names it, made absolute. Asked only by the call site, for the one shape where the two
/// readings name different units: an `impl` written ON a local type alias (`impl TzifOwned { fn
/// parse32 }` in jiff) keys its methods under the ALIAS's name, so following `TzifOwned` to its target
/// `Tzif` finds no `Tzif::parse32` — measured, jiff-0.2.28's `TzifOwned::parse` lost a real `Log`
/// once `use super::TzifOwned` was anchored and became followable. The caller pushes this reading
/// BESIDE the followed one; whichever names no unit resolves to nothing.
/// SOUNDNESS R1483 — the kill switch for the relative use-target re-application in `expand_with` (attribution only).
fn r1483_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1483_OFF"))
}

pub(crate) fn expand_noalias(path: &str, uses: &HashMap<String, String>) -> String {
    expand_with(path, uses, true, false)
}

/// VEIN A — `expand` WITHOUT the two vein-A anchors (a written `crate::` head kept, a module-declared
/// relative head made absolute), for a MACRO path. A macro is not a value or a type: `crate::debug!` and
/// `crate::tracing::implementation::event!` name macros, which the engine resolves through its own
/// leaf-keyed template table (`local_macros`) or the classifier, and both were built against the
/// stripped spelling. Measured: anchoring macro paths took `Log` off 1,277 x11rb rows whose `crate::debug!`
/// expands to `$crate::tracing::implementation::event!` → `tracing::event!`. Macro resolution is not
/// this change's subject, so macro paths keep exactly today's answer.
pub(crate) fn expand_noanchor(path: &str, uses: &HashMap<String, String>) -> String {
    expand_with(path, uses, false, true)
}

fn expand_with(path: &str, uses: &HashMap<String, String>, anchor: bool, follow: bool) -> String {
    let prev = NS_CALLER.with(|c| c.replace(uses.get(MODPATH_KEY).cloned()));
    let r = expand_with_in(path, uses, anchor, follow);
    NS_CALLER.with(|c| *c.borrow_mut() = prev);
    r
}

fn expand_with_in(path: &str, uses: &HashMap<String, String>, anchor: bool, follow: bool) -> String {
    // A leading `::` (only `path_to_string_lc` produces one) is an EXTERN-crate path: no module anchor
    // applies to it. Everything else is answered exactly as before the colon was kept.
    if let Some(rest) = path.strip_prefix("::") {
        // SOUNDNESS R1697 — and no crate-local alias or glob answers one: `::hex::encode` in serde_with's `mod hex` (which
        // globs a prelude re-exporting `crate::hex`) is the `hex` CRATE. Once module globs resolved, following them read it
        // as `crate::hex::encode`, a path naming nothing, and the `invisible:[hex]` disclosure was lost (first A/B).
        return expand_with(rest, uses, false, follow && r1697_off());
    }
    let mut segs: Vec<&str> = path.split("::").collect();
    // SOUNDNESS R1710 — `self::ffi::f` where THIS module says `extern crate X as ffi;` is `X::f`: the module's own binding
    // (`collect_item_uses`), which the crate-local route below never consults. Only when the module names `ffi` as an extern
    // crate (`MODEXTERN_KEY`) and binds it to a renamed target; an unrenamed `self::spin::…` keeps its own route.
    if segs.len() >= 2 && segs[0] == "self" && !r1710_off()
        && uses.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == segs[1]))
    {
        if let Some(v) = uses.get(segs[1]).filter(|v| v.as_str() != segs[1]) {
            if candor_report::env::trace("CANDOR_R1710_INSTR") {
                eprintln!("R1710SELF\t{path}\t{v}"); // §E1 REACH COUNTER
            }
            return alias_join(v, &segs[2..]);
        }
    }
    // A path rooted at `crate`/`self`/`super` is EXPLICITLY crate-local — it is NOT subject to the file's
    // `use` aliases, so after stripping the prefix we return it as-is. (Re-applying `uses` here would let
    // a `use other::config;` import hijack a local `crate::config::load` call.)
    let rooted_local = matches!(segs.first().copied(), Some("crate" | "self" | "super"));
    // SOUNDNESS R751 — recover the module a `self::`/`super::` path is relative to BEFORE the collapse
    // below discards it. `abs` is the crate-root-absolute form; the only OUTPUT it changes is this
    // branch's literal fallthrough, which is returned `crate::`-rooted so downstream reads the
    // absoluteness assertion rather than a proxy for it. See `absolutise`.
    let abs = if !anchor && segs.first() == Some(&"crate") { None } else { absolutise(&segs, uses) };
    if let Some(a) = &abs {
        segs = a.split("::").collect();
        if candor_report::env::trace("CANDOR_R186_DEBUG") {
            eprintln!("R751ABS {path} -> crate::{a}"); // §E1 REACH COUNTER
        }
    }
    while matches!(segs.first().copied(), Some("crate" | "self" | "super")) {
        segs.remove(0);
    }
    if segs.is_empty() {
        return path.to_string();
    }
    if !rooted_local {
        // SOUNDNESS R982 — inside an item the default build does not have (a `CfgOffScope`), a name bound
        // only by a FEATURE-INACTIVE `use` of this module is bound in every build that compiles the item
        // (redis `create_rustls_config`'s `load_native_certs()` under `#[cfg(feature = "tls-rustls")]`).
        let off;
        let hit = match uses.get(segs[0]) {
            Some(v) => Some(v),
            // Only an EXTERNAL target: a crate-local one (`crate::sys::local_offset_at`, rustix's
            // `crate::backend::conv::ret`) lands in cfg-selected local modules this scanner resolves
            // poorly, and MEASURED it withdrew the `ambiguous:` hedge that stood over real FFI / clock
            // reads (time `UtcOffset::local_offset_at`, rustix `try_close`) for nothing in its place.
            // SOUNDNESS R982 (residual) — …EXCEPT a RENAMED one (`use crate::imp::deep::eff2 as renamed;`). The
            // exclusion above is about a crate-local name that ALSO resolves some other way — by its leaf, or
            // to an `ambiguous:` hedge when two modules define it (`call_bare` below) — so dropping the
            // binding left an answer standing. A rename has no leaf of its own: nothing else can name the
            // target, and `renamed()` read ABSENT under `#[cfg(feature = "x")]` (executed with the feature: it
            // writes a file). The measured losses (time `local_offset_at`, rustix `try_close`) are both
            // non-renamed and stay excluded.
            None if cfg_off_active() => {
                off = uses.get(&format!("{CFG_OFF_USE_PREFIX}{}", segs[0])).filter(|v| {
                    let local = v.starts_with("crate::") || v.starts_with("self::") || v.starts_with("super::");
                    let renamed = v.rsplit("::").next() != Some(segs[0]) && !v.contains(crate::decls::ALIAS_ALT_SEP);
                    if local && renamed && candor_report::env::trace("CANDOR_R982_INSTR") {
                        eprintln!("R982RENAMED\t{}", v);
                    }
                    !local || renamed
                });
                off
            }
            None => None,
        };
        if let Some(full) = hit {
            // R105 — `alias_join`, not `format!`: `full` may carry several `#[cfg]`-duplicated arms.
            let joined = alias_join(full, &segs[1..]);
            // SOUNDNESS R160's §E1 HIT COUNTER — an unchanged row is not evidence the new code ran, so the
            // A/B has to be able to prove the corpus REACHES the `Self` binding. Gated on the cheap `Self`
            // compare first, so the env lookup happens only on paths this change can possibly affect.
            if segs[0] == SELF_KEY && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("SELFALIAS {path} -> {joined}");
            }
            // R99 — a crate-LOCAL rebind of the MODULE (`use crate::facade;` then `facade::Command::new`)
            // rewrites to `crate::facade::Command::new`, which is the alias map's own key shape. Re-apply
            // the qualified lookup ONCE to the rewritten path: without it the SIBLING-module spelling of a
            // facade re-export stayed silent while the ancestor-module spelling resolved. Only the
            // `crate::`-rooted rewrite is re-applied — a rebind onto an EXTERNAL module
            // (`use somecrate::facade;`) must keep that crate's identity and is left alone.
            // R105 — skipped when `joined` carries several `#[cfg]`-duplicated arms, because
            // `strip_prefix("crate::")` is a question about ONE path and a joined form has no single
            // answer to it. STATED AS THE LIMIT IT IS RATHER THAN AS A GUARANTEE, because the obvious
            // justification ("a multi-arm value is by construction external") is FALSE: only the `pub use`
            // route checks its head against `crate`/`self`/`super`; the `type` and `const` routes expand
            // through the file's own `use` map and can yield a crate-local target. So a duplicated alias
            // with a crate-local arm does not get the sibling-module re-resolution a single-arm one would.
            // That is an under-resolution — the direction this file prefers — and nothing in the suite or
            // the 256-crate corpus reaches it.
            if !joined.contains(crate::decls::ALIAS_ALT_SEP) {
                if let Some(stripped) = joined.strip_prefix("crate::") {
                    let s2: Vec<&str> = stripped.split("::").collect();
                    if let Some(q) = qualified_alias(&s2, true, uses).filter(|_| follow) {
                        return q;
                    }
                } else if follow && !r1483_off() {
                    // SOUNDNESS R1483 — the same ONE re-application for a binding whose target is a RELATIVE
                    // module-qualified alias: `use m::A1;` with `mod m { pub type A1 = super::R; }` bound `A1` to
                    // `m::A1`, which was returned as-is, so a value typed `A1` named nothing (EXECUTED, silent even at
                    // one hop). `m::A1` is exactly the relative key `seed_mod_aliases` binds for an ancestor of `m`,
                    // so only an EXACT seeded key answers — never the glob fallback, never a one-segment name.
                    let s2: Vec<&str> = joined.split("::").collect();
                    if s2.len() >= 2 {
                        for n in (2..=s2.len()).rev() {
                            if let Some(full) = uses.get(&s2[..n].join("::")) {
                                if candor_report::env::trace("CANDOR_R1483_INSTR") {
                                    eprintln!("R1483USE\t{joined}\t{}", full.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
                                }
                                return alias_join(full, &s2[n..]);
                            }
                        }
                        // SOUNDNESS R1926 — …and, when no exact key answers, the same question `qualified_alias` answers for a path
                        // WRITTEN with this head (VEIN A below): a `use tw::g;` whose head module THIS module declares binds `g` to
                        // `tw::g` relative, and a cfg twin of that module (`#[cfg(unix)] mod tw { pub use crate::imp::eff as g; }` beside
                        // `#[cfg(not(unix))] mod tw { pub fn g() {} }`) has no exact `uses` key, only the module-qualified table. The
                        // written spelling `tw::g()` and the anchored `use crate::tw::g;` both unioned the arms; this one read the
                        // declared arm alone (cfgtwin `r6_body_e`, and a module-level `use tw::g as h;` the same).
                        if anchor && module_declares(uses, s2[0]) == Some(true) {
                            if let Some(modpath) = uses.get(MODPATH_KEY) {
                                let abs = if modpath.is_empty() { joined.clone() } else { format!("{modpath}::{joined}") };
                                let abs_segs: Vec<&str> = abs.split("::").collect();
                                if let Some(q) = qualified_alias(&abs_segs, true, uses) {
                                    if candor_report::env::trace("CANDOR_R1926_INSTR") {
                                        eprintln!("R1926USE\t{joined}\t{}", q.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
                                    }
                                    // a UNION, never a swap: the module's own declared arm (`joined`, resolved by its tail) stays beside the
                                    // table's targets (a `pub fn g` arm that writes, beside a re-export arm that is pure: fixture fa26).
                                    if q.split(crate::decls::ALIAS_ALT_SEP).any(|a| a == joined) {
                                        return q;
                                    }
                                    return format!("{joined}{}{q}", crate::decls::ALIAS_ALT_SEP);
                                }
                            }
                        }
                    }
                }
            }
            return joined;
        }
        // R99 — a MODULE-QUALIFIED alias (`facade::Command`, seeded by `seed_mod_aliases`) written from a
        // module where the qualifier IS in scope. AFTER the single-segment `use` lookup, never before: a
        // file that binds the head itself (`use somecrate::facade;`) means ITS `facade`, and answering
        // from the alias map there would attribute the call to the wrong origin. The head is unbound here,
        // so the only thing it can name is a module of this crate.
        if let Some(full) = qualified_alias(&segs, false, uses).filter(|_| follow) {
            return full;
        }
        // VEIN A — A RELATIVE PATH WHOSE HEAD THE CURRENT MODULE DECLARES NAMES THAT DECLARATION, AND
        // NOTHING ELSE. `a::Tx::grab` written in `mod x { pub mod a {..} }` is `x::a::Tx::grab` in
        // rustc: an item declared in the module shadows the extern prelude and every glob, and an
        // explicit `use` of the same name in the same module is E0255 — so once the `use` lookups above
        // have missed, a declared head is decisive. Returned crate-rooted, which is the absoluteness
        // assertion `arm_exact_target` ranks on (R748(i)); without it the path reached `tail2` as
        // `Tx::grab`, tied with the root's own `a::Tx::grab`, and R830's `x::f_rel` went ABSENT.
        //
        // MULTI-SEGMENT ONLY. A one-segment name keeps `by_leaf` (the R751 root rule's reason, and the
        // value namespace a bare call lives in is not the type namespace `MODDECL_KEY` lists). The head
        // of a multi-segment path is always a type-namespace name, which is what is seeded.
        if anchor && segs.len() >= 2 && module_declares(uses, segs[0]) == Some(true) {
            if let Some(modpath) = uses.get(MODPATH_KEY) {
                let abs = if modpath.is_empty() {
                    segs.join("::")
                } else {
                    format!("{modpath}::{}", segs.join("::"))
                };
                if candor_report::env::trace("CANDOR_R186_DEBUG") {
                    eprintln!("VEINAREL {path} -> crate::{abs}"); // §E1 REACH COUNTER
                }
                // The anchored form is the crate-rooted key a module-qualified alias is seeded under
                // (`seed_mod_aliases`), so ask it exactly as an explicitly written `crate::` path is.
                let abs_segs: Vec<&str> = abs.split("::").collect();
                if let Some(q) = qualified_alias(&abs_segs, true, uses).filter(|_| follow) {
                    return q;
                }
                return format!("crate::{abs}");
            }
        }
        // A BARE qualifier with no `use` binding is NOT glob-rewritten here: it could be a genuine external
        // crate call (`dotenvy::var`) whose crate identity the classifier still needs — rewriting it under a
        // prelude glob would HIJACK that (sqlx's `dotenvy::var` → lost `Env`). A glob-imported bare name is
        // instead resolved at COLLECT time (its `use crate::name` re-bind, `collect_use`/`rebound`); the
        // only glob path handled HERE is a `crate::`-ROOTED call (below), which is definitively crate-local
        // and so safe to attribute to a re-export glob (iso_C: `crate::net::connect_tcp`).
        if follow && (segs.len() >= 2 || (segs.len() == 1 && !crate::lang::r1657s2_off())) {
            if let Some(r) = local_glob_alias(&segs, uses) {
                return r;
            }
        }
        return segs.join("::");
    }
    // CRATE-ROOTED resolution via the crate-ROOT re-exports (seeded under `crate::<name>` / `crate::` +
    // GLOB_KEY, see `collect_root_reexports`). A `crate::net::foo`:
    //  1. If the root DIRECTLY re-exports `net` (`pub use x::net`, seeded `crate::net -> x::net`), use it.
    //  2. Else, if the root has EXACTLY ONE external re-export glob (`pub use x::prelude::*`), attribute
    //     `net` to it (`x::prelude::net::foo`) — the name was re-exported into the root by the glob.
    // Both DISCLOSE the origin crate in the κ ledger and let `--deps` chaining recover the effect, matching
    // a DIRECT `use`. ATTRIBUTION only: the tail2 (`net::foo`) is unchanged, so a genuinely-LOCAL `net`
    // module still resolves to its local def downstream (local wins) and stays pure — no fabrication. A
    // `crate::`-rooted path can never be a genuine external-crate call, so this can't hijack one (unlike a
    // bare qualifier). Two-plus globs are ambiguous → honest under-report.
    // R99 — the MULTI-segment form of exactly that lookup, tried FIRST because it is the more specific
    // key: `crate::facade::Command` names the re-exported item, `crate::facade` only names its module. A
    // `crate::`-rooted path can never be an external-crate call, so this cannot hijack one either.
    if let Some(full) = qualified_alias(&segs, true, uses).filter(|_| follow) {
        return full;
    }
    if let Some(full) = uses.get(&format!("crate::{}", segs[0])) {
        return alias_join(full, &segs[1..]); // R105 — may carry several `#[cfg]`-duplicated arms
    }
    // The crate's UNIQUE re-export glob: the seeded root glob (`crate::` + GLOB_KEY, the cross-file case) or,
    // failing that, a glob in THIS file's own `use` map (`GLOB_KEY` — the single-file/collect-time case,
    // iso_A/iso_C). Attribution only; a genuinely-local `net` module still resolves by tail2 downstream.
    //
    // SOUNDNESS R186 — **"ATTRIBUTION ONLY … LOCAL WINS … NO FABRICATION" IS TRUE FOR A CALL PATH AND
    // FALSE FOR A TYPE PATH, AND THAT ASYMMETRY IS THE WHOLE DEFECT.** A call keeps its 2-segment tail, so
    // a genuinely-local `net::foo` is rescued downstream by the tail2 index. A TYPE has no such rescue:
    // the receiver-typing route stores exactly this string, so one `use std::io::prelude::*` anywhere in
    // the file — or, through the seeded `crate::*`, anywhere in `lib.rs` — renamed `crate::stream::Stream`
    // to `std::io::prelude::stream::Stream`, matched no local definition, dropped the CALL EDGE from
    // `p.wibble()` entirely, and left the caller absent from `functions[]` with `deny Fs <mod>` at exit 0
    // while the body provably read a file. Measured on two byte-identical modules differing only in that
    // `use` line, both EXECUTED.
    //
    // TWO CLAIMS, AND EACH IS DRIVEN BY A TEST THAT FAILS WITHOUT IT — stated that way because the
    // sentence this replaced ("ATTRIBUTION only … local wins … no fabrication") read as considered and
    // was unfalsifiable in place, which is exactly what stopped it being measured for months.
    //
    //  (1) For a path whose head the crate ROOT declares, `crate::head` names that declaration in rustc
    //      and can name nothing else — an explicit item shadows a glob. Driven by `globshadow` in
    //      `r186_glob_attribution_survives_where_the_crate_does_not_declare_the_name`: the crate declares
    //      its own PURE `read` beside `pub use std::fs::*`, the fixture COMPILES AND RUNS and prints 0
    //      bytes, so the pre-fix `Fs` there was a fabrication. If (1) were false it would print 65.
    //  (2) This does not narrow the rescue the branch exists for. Driven by `globrescue` in the same test:
    //      the crate declares no `read`, `crate::read` really IS the root glob's name, the fixture reads
    //      65 real bytes and the row must keep `["Fs"]`. **A review proposed deleting this branch outright
    //      for rooted paths on the argument that "rustc never resolves a `crate::`-prefixed path through a
    //      glob at all". That argument is FALSE and `globrescue` is the refutation: a `pub use x::*` at the
    //      CRATE ROOT puts those names in the root module, so `crate::<name>` does resolve to them — which
    //      is the sqlx `PgStream::connect` cardinal-sin shape. A binary built with that rule reads
    //      `pg::slurp` ABSENT over a provably real filesystem read.**
    //
    // A THIRD CLAIM IS NOT MADE, BECAUSE IT IS FALSE: this guard is NOT asked of the right scope.
    // `expand` strips `crate`/`self`/`super` in ONE loop above and then runs crate-ROOT resolution on all
    // three, so a `self::stream::X` inside `mod m` — which in rustc means `m::stream::X`, the root's item
    // not being in scope in `m` at all — is asked whether the CRATE ROOT declares `stream`. That
    // conflation is PRE-EXISTING and this guard inherits it; it is not safe, and the only thing that makes
    // it affordable is the DIRECTION it fails in, which is measured rather than argued:
    //
    //   * a BARE relative path never reaches here — the `!rooted_local` branch above returns
    //     `segs.join("::")` first — so the case a reviewer worried about (a relative path resolved to the
    //     ROOT's item where rustc takes the glob's) cannot occur;
    //   * and this branch has only TWO possible outputs, the glob prefix or the literal, so a
    //     wrong-evidence refusal can only UNDER-RESOLVE. It can never emit a third, different prefix and
    //     so can never mis-attribute.
    //
    // `r186_a_wrong_scope_refusal_under_resolves_and_never_fabricates` pins exactly that, on a fixture
    // that COMPILES AND RUNS (`rel=10 slf=10 rooted=63` — m's pure method twice, the root's real file
    // read once). **The cost of the wrong scope is real and measured, not hypothetical:**
    // `filetime`'s `unix::macos::set_times` writes `super::utimes::set_times(..)`, whose head `utimes` is
    // not a ROOT declaration, so the guard does not fire, the file's glob still eats the path and a real
    // `Fs` stays lost. Closing that needs the enclosing module's declarations rather than the root's — a
    // different change with its own audit surface, not a tightening of this one.
    //
    // WHAT IT DOES NOT COVER, stated as the limit it is: `root_decls` is read off the root file's item
    // list, so a `mod`/type hidden behind an item-position macro (`cfg_rt! { pub mod net; }`, `include!`)
    // is not in it and the glob attribution still fires there. That is the PRE-EXISTING behaviour, not a
    // new hole, and the alternative — refusing whenever the root is macro-hidden — would withdraw the
    // rescue that closed the sqlx `PgStream::connect` cardinal sin on evidence we do not have. Under-fire
    // here, never over-fire.
    // VEIN A — a path `absolutise` made crate-rooted FROM `self::`/`super::` names a module chain that IS
    // this file's own module path (from the file layout) — a real local module, never something a glob
    // re-exported into the root. Measured: aes-0.8.4's `use super::intrinsics::vaeseq_u8;` in a file
    // with `use core::arch::aarch64::*;` became `core::arch::aarch64::armv8::intrinsics::vaeseq_u8` once
    // the `use` value was anchored, because the root's `mod armv8;` sits inside `cfg_if!` and so is not
    // in `root_decls` — the R186 limit, newly reachable — and the local call edge was lost.
    if abs.is_some() && matches!(path.split("::").next(), Some("self" | "super")) {
        return r751_literal(&segs, true);
    }
    // VEIN A — a file's OWN glob puts names at the crate ROOT only when the file IS the root. In any
    // other file, `crate::connection::worker::ConnectionWorker` written beside `pub(crate) use
    // sqlx_core::connection::*;` (sqlx-sqlite) was attributed to that glob — `sqlx_core::connection::
    // connection::…` — which no rustc reading allows; it went unnoticed while every consumer read the type
    // by its leaf, and R862's dependency-type check (rightly) refused a type rooted at a dependency.
    // Where the map knows its module and that module is not the root, only the seeded ROOT glob applies.
    let file_glob = match uses.get(MODPATH_KEY) {
        Some(m) if !m.is_empty() => None,
        _ => unique_glob(uses),
    };
    // RESOLVER STEP 1 (SOUNDNESS R653 / R753) — R186'S RULE IN PASS A TOO. `root_declares` reads the crate root's declarations
    // seeded at Pass B (`seed_root_decls`), which do not exist while Pass A walks the root file itself — so the root's own
    // glob (`use extdep::types::*;` in lib.rs) still claimed `use crate::sink::Sink;` there, and the trait's impls were keyed
    // `extdep#types::sink::Sink::emit`, a member minted into a dependency's namespace. But the only file whose own glob
    // reaches this branch is the root (`file_glob` above), and when this map IS the root's (`MODPATH_KEY` empty) its own
    // declaration list (`MODDECL_ALL_KEY`, seeded in both passes) is exactly the root's: an explicit item beats a glob.
    let root_map_declares = !step1_passa_off()
        && uses.get(MODPATH_KEY).is_some_and(|m| m.is_empty())
        && uses.get(MODDECL_ALL_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == segs[0]));
    if root_map_declares && candor_report::env::trace("CANDOR_STEP1_INSTR") && root_glob(uses).or(file_glob).is_some() {
        eprintln!("STEP1ROOTDECL\t{path}"); // §E1 REACH
    }
    match root_glob(uses).or(file_glob) {
        // R186 — THE REACH COUNTER (§E1), same shape and same reason as R160's `SELFALIAS` above: an
        // unchanged corpus row is not evidence this code ran, and "0 changed with 0 reaches" is a
        // different claim from "0 changed with 800 reaches". Gated on the cheap glob lookup having already
        // succeeded, so the env read happens only where the refusal is the thing being counted.
        Some(glob) if !root_declares(uses, segs[0]) && !root_map_declares => format!("{glob}::{}", segs.join("::")),
        Some(_) => {
            if candor_report::env::trace("CANDOR_R186_DEBUG") {
                eprintln!("R186REFUSE {path}");
            }
            r751_literal(&segs, abs.is_some())
        }
        None => r751_literal(&segs, abs.is_some()),
    }
}

/// SOUNDNESS R751 — the rooted branch's LITERAL fallthrough, carrying the absoluteness assertion when
/// `absolutise` supplied it. One helper rather than two call sites, so the two cannot drift.
fn r751_literal(segs: &[&str], absolutised: bool) -> String {
    let joined = segs.join("::");
    if absolutised {
        format!("crate::{joined}")
    } else {
        joined
    }
}

/// R99 — resolve a MULTI-SEGMENT prefix of `segs` against the module-qualified alias entries
/// `seed_mod_aliases` put in the `use` map (`facade::Command -> std::process::Command`). LONGEST prefix
/// first, so a nested `outer::inner::Command` is preferred over any shorter key that happens to exist.
/// Two segments minimum: a one-segment lookup is `expand`'s existing `use`-map route and must keep its
/// own precedence rules.
///
/// SOUNDNESS R1657 stage 2 — a ROOTED prefix this file's map does not bind is then asked of the crate-wide RE-EXPORT
/// TABLE (`reexport_lookup`) at the SAME length before any shorter prefix: `crate::plat::sys::fx` names `crate::tu::fx`
/// when `plat` says `pub use crate::tu as sys`. The `use` map keeps precedence at every length.
fn qualified_alias(segs: &[&str], rooted: bool, uses: &HashMap<String, String>) -> Option<String> {
    for n in (2..=segs.len()).rev() {
        let joined = segs[..n].join("::");
        let key = if rooted { format!("crate::{joined}") } else { joined };
        if let Some(full) = uses.get(&key) {
            return Some(alias_join(full, &segs[n..]));
        }
        if rooted {
            let prev = NS_WRITTEN_PATH.with(|c| c.replace(true));
            let hit = reexport_lookup_at(&segs[..n].join("::"), n < segs.len());
            NS_WRITTEN_PATH.with(|c| c.set(prev));
            if let Some(full) = hit {
                if candor_report::env::trace("CANDOR_R1657S2_INSTR") {
                    eprintln!("R1657S2PATH\t{}\t{}", segs.join("::"), full.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
                }
                return Some(alias_join(&full, &segs[n..]));
            }
        }
    }
    // A ONE-segment ROOTED name (`crate::Ident`, or a bare `Ident` a root glob re-bound to it) that the crate root
    // re-exports by a LOCAL named `use` (`pub use crate::ident::Ident;`) is the table's root key `Ident`, which the
    // table already chased to its end (`ident::Ident -> proc_macro2::Ident`). The loop above starts at two segments
    // because a one-segment UNROOTED name is the `use` map's own route; a rooted one names the crate root's binding,
    // which only the table holds. Without this, a field or parameter TYPED through such a chain named no type: the
    // receiver counted as typed (so the untyped-receiver floor stood down), the formed call named nothing, and no
    // `invisible` was recorded — a method call that writes a file read absent (EXECUTED, `rustagent-i1s2b/fx/fxre`,
    // `fxs3`; syn `item::printing::UseName::to_tokens` once the cross-file cfg lift typed its field).
    if rooted && segs.len() == 1 && !root_reexport1_off() {
        let prev = NS_WRITTEN_PATH.with(|c| c.replace(true));
        let hit = reexport_names_cell().read().ok().and_then(|t| t.get(segs[0]).cloned());
        NS_WRITTEN_PATH.with(|c| c.set(prev));
        // a whole name: a `REEXPORT_VALUE_ONLY` entry answers it too (`reexport_lookup_at(_, false)`), mark stripped
        if let Some(full) = hit.map(|v| v.strip_prefix(crate::decls::REEXPORT_VALUE_ONLY).map_or(v.clone(), str::to_string)) {
            if candor_report::env::trace("CANDOR_R1657S2_INSTR") {
                eprintln!("ROOTREEXP1\t{}\t{}", segs[0], full.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
            }
            return Some(full);
        }
    }
    module_glob_alias(segs, rooted, uses)
}

/// A type name the std prelude binds in every module (2021 edition), which a crate-root re-export of the same name does
/// not reach without an import: a bare one of these is never sent to the root's binding.
pub(crate) fn is_prelude_type_name(n: &str) -> bool {
    matches!(n, "Option" | "Result" | "String" | "Vec" | "Box" | "Self" | "ToString" | "ToOwned" | "Iterator" | "IntoIterator"
        | "Clone" | "Copy" | "Send" | "Sync" | "Sized" | "Unpin" | "Drop" | "Fn" | "FnMut" | "FnOnce" | "Default" | "Eq"
        | "PartialEq" | "Ord" | "PartialOrd" | "AsRef" | "AsMut" | "Into" | "From" | "Extend" | "DoubleEndedIterator"
        | "ExactSizeIterator" | "TryFrom" | "TryInto" | "FromIterator")
}

/// The kill switch for the one-segment rooted re-export lookup in `qualified_alias` and `cache::alias_expand_decls`.
pub(crate) fn root_reexport1_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_ROOT_REEXPORT1_OFF"))
}

/// SOUNDNESS R1657 stage 2 — THE CRATE-WIDE RE-EXPORT TABLE: a module-qualified name a LOCAL named `use` re-exports
/// (`pub`, `pub(crate)`, `pub(super)`, `pub(in ..)`; renamed or not; every `#[cfg]` arm) -> the definition(s) it denotes,
/// `ALIAS_ALT_SEP`-joined, crate-rooted, with every chain through another re-export or a `mod_aliases` entry followed
/// to its end (`decls::build_reexport_names`). Keys carry no `crate::` prefix, as `mod_aliases` keys do not.
///
/// THE DEFECT IT CLOSES (R1642, R1664, R1684 residuals, the R1657 class-A residue). A local named re-export reached
/// exactly two readers — `reexport_target`'s tail2 index for a FREE-fn call, and R959's synthetic unit — both through
/// `Reexport`. Every reader that asks `expand` (a type, a module path, a ctor path, a field or return type, a glob
/// candidate) saw the RE-EXPORT spelling, which names no definition: `use crate::plat::sys; sys::fx()` over
/// `pub mod plat { pub use crate::tu as sys; }` was ABSENT; a value typed `crate::cht::RenamedTbl` named no unit.
///
/// WHY A TABLE ASKED AFTER THE `use` MAP AND NOT SEEDED INTO IT. The answer is crate-wide, and `seed_mod_aliases`
/// copies every entry into EVERY file's map (a generated crate carries thousands of named re-exports, times hundreds
/// of files). Asked lazily, the `use` map's own bindings keep precedence and the cost is one lookup on a miss.
///
/// EMPTY DURING PASS A, so a cached Pass A fact cannot depend on it (the R1495 boundary); installed after the merge,
/// before `alias_expand_decls` and Pass B. `CANDOR_R1657S2_OFF=1` leaves it empty.
pub(crate) type ReexportNames = HashMap<String, String>;

pub(crate) static REEXPORT_NAMES: std::sync::OnceLock<std::sync::RwLock<ReexportNames>> = std::sync::OnceLock::new();

pub(crate) fn reexport_names_cell() -> &'static std::sync::RwLock<ReexportNames> {
    REEXPORT_NAMES.get_or_init(|| std::sync::RwLock::new(Default::default()))
}

/// SOUNDNESS R1980 (bound-dispatch L1b) — the crate names this scan's manifests declare as dependencies (`deps::cargo_deps`, the
/// in-source spelling: `-` read as `_`, a `package = ..` rename keyed by its local name). A written path's root is a DEPENDENCY only
/// when it is one of these; "any identifier that is not std" is not evidence (a local module reached through a glob reads the same).
/// Installed with the re-export table, before Pass B; empty during Pass A and wherever no scan installed it (unit collectors), where
/// every root reads as not-known and the callers keep their pre-L1b answer.
pub(crate) static DEP_CRATES: std::sync::OnceLock<std::sync::RwLock<std::collections::HashSet<String>>> = std::sync::OnceLock::new();

pub(crate) fn dep_crates_cell() -> &'static std::sync::RwLock<std::collections::HashSet<String>> {
    DEP_CRATES.get_or_init(|| std::sync::RwLock::new(Default::default()))
}

/// Does a LEADING `::` in a path name an extern crate (the package is proven edition 2018+)? In edition 2015 it names the crate ROOT,
/// so a `::m::Sup` there is the crate's own `m`. Installed beside `DEP_CRATES`; `false` (the 2015 reading) wherever no scan installed it.
static LEADING_COLON_EXTERN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_leading_colon_extern(v: bool) {
    LEADING_COLON_EXTERN.store(v, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn leading_colon_is_extern() -> bool {
    LEADING_COLON_EXTERN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Is `root` a crate this scan's manifests declare as a dependency (`DEP_CRATES`)?
pub(crate) fn is_known_dep_crate(root: &str) -> bool {
    dep_crates_cell().read().is_ok_and(|s| s.contains(root))
}

/// SOUNDNESS R1697/R1702 — the crate's module namespaces (`decls::NsIndex`), installed with the re-export table; `None`
/// during Pass A and under `CANDOR_R1697_OFF`.
pub(crate) static NS_INDEX: std::sync::OnceLock<std::sync::RwLock<Option<crate::decls::NsIndex>>> = std::sync::OnceLock::new();

pub(crate) fn ns_cell() -> &'static std::sync::RwLock<Option<crate::decls::NsIndex>> {
    NS_INDEX.get_or_init(|| std::sync::RwLock::new(None))
}

thread_local! {
    /// SOUNDNESS R1697 — the module whose path `expand_with` is resolving (its `MODPATH_KEY`), for the namespace's privacy
    /// rule: a private `use` binds a name for its module and that module's descendants only.
    pub(crate) static NS_CALLER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// SOUNDNESS R1746 — set only while `qualified_alias` asks the table about a path the crate WROTE through a module (the
    /// evidence an external glob of that module supplies the name); every other reader gets no external-glob answer.
    pub(crate) static NS_WRITTEN_PATH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// SOUNDNESS R1746 — attribution only: answer a bare name through an external glob as the first cut did.
pub(crate) fn r1746_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1746_OFF"))
}

/// SOUNDNESS R1697/R1702 — the kill switch for module-namespace resolution (glob chains, external re-bindings).
pub(crate) fn r1697_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1697_OFF"))
}

/// SOUNDNESS R1697/R1702 — a crate-rooted name (no `crate::`) the re-export table has no key for, resolved through the
/// module namespaces: a name a module binds only through a glob or an external named `use`. `None` when nothing moves.
pub(crate) fn ns_lookup(key: &str) -> Option<String> {
    if r1697_off() || r1657s2_off() {
        return None;
    }
    // a path a macro token stream produced can carry punctuation (`DeleteRowsEventV,crate`): never a name to resolve
    if !key.split("::").all(|s| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')) {
        return None;
    }
    let ns = ns_cell().read().ok()?;
    let ns = ns.as_ref()?;
    let table = reexport_names_cell().read().ok()?;
    let caller = NS_CALLER.with(|c| c.borrow().clone());
    let ext_ok = NS_WRITTEN_PATH.with(|c| c.get()) || r1746_off();
    let v = ns.resolve_memo(key, &table, caller.as_deref(), ext_ok)?;
    let own = format!("crate::{key}");
    if v.iter().all(|a| *a == own) {
        return None;
    }
    if candor_report::env::trace("CANDOR_R1697_INSTR") {
        eprintln!("R1697NS\t{key}\t{}", v.join("|")); // §E1 REACH COUNTER
    }
    Some(v.join(&crate::decls::ALIAS_ALT_SEP.to_string()))
}

/// SOUNDNESS R1657 stage 2 — the kill switch for the re-export table (and every reader of it).
pub(crate) fn r1657s2_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1657S2_OFF"))
}

/// SOUNDNESS R1657 stage 2b — the kill switch for refusing a table arm that ends behind an external / unplaced glob.
pub(crate) fn r1657s2b_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1657S2B_OFF"))
}

/// SOUNDNESS R1657 stage 2 — the table's answer for a module-qualified name (no `crate::` prefix) written AS A WHOLE NAME
/// (nothing written below it), if it has one.
pub(crate) fn reexport_lookup(key: &str) -> Option<String> {
    reexport_lookup_at(key, false)
}

/// …and for `key` used as a PREFIX (`below`: the path continues under it). A key that is also one of the crate's modules
/// answers only as a whole name (`decls::REEXPORT_VALUE_ONLY`): below it, the module is what the path names.
pub(crate) fn reexport_lookup_at(key: &str, below: bool) -> Option<String> {
    let cell = reexport_names_cell().read().ok()?;
    let Some(v) = cell.get(key) else {
        drop(cell);
        return ns_lookup(key);
    };
    match v.strip_prefix(crate::decls::REEXPORT_VALUE_ONLY) {
        Some(_) if below => None,
        Some(rest) => Some(rest.to_string()),
        None => Some(v.clone()),
    }
}

/// R99 (SHAPE 1) — resolve `glb::write` through a SUBMODULE's external GLOB re-export
/// (`mod glb { pub use std::fs::*; }`, recorded by `decls::collect_module_glob` under `glb::*glob`).
///
/// Tried only AFTER every exact alias key has missed, because a NAMED re-export of the same leaf is the
/// more specific answer and is also rustc's precedence (an explicit import shadows a glob). Longest module
/// prefix first, for the same reason `qualified_alias` searches that way.
///
/// The entry is `<target>` + `\u{2}`-separated names the module DECLARES ITSELF. A leaf among them is
/// shadowed and MUST NOT be rewritten — see `decls::GLOB_SHADOW_SEP`, where the fabrication this prevents
/// is measured. A `#[cfg]`-duplicated glob carries several arms (R105) and has no single answer, so it is
/// refused rather than picked; unlike a named alias it cannot be distributed over the arms, because the
/// shadow list is a property of one arm's module and joining them would apply one arm's shadows to the
/// other's target.
fn module_glob_alias(segs: &[&str], rooted: bool, uses: &HashMap<String, String>) -> Option<String> {
    for n in (1..segs.len()).rev() {
        let joined = segs[..n].join("::");
        let key = if rooted {
            format!("crate::{joined}::{}", crate::decls::MOD_GLOB_KEY)
        } else {
            format!("{joined}::{}", crate::decls::MOD_GLOB_KEY)
        };
        let Some(entry) = uses.get(&key) else { continue };
        if entry.contains(crate::decls::ALIAS_ALT_SEP) {
            continue;
        }
        let mut parts = entry.split(crate::decls::GLOB_SHADOW_SEP);
        let Some(target) = parts.next().filter(|t| !t.is_empty()) else { continue };
        if parts.any(|s| s == segs[n]) {
            continue; // the module declares this name — the glob is shadowed, and rewriting would fabricate
        }
        return Some(format!("{target}::{}", segs[n..].join("::")));
    }
    None
}

/// SOUNDNESS R1684 — a MODULE ALIAS brought into scope by a CRATE-LOCAL glob (`use crate::*;` / `use crate::plat::*;` /
/// `use super::*;`, then `sys::f()`). `glob_candidates_ext` leaves a local glob's names to `by_leaf`/`by_tail2`, which is
/// right for an item the module DECLARES and names nothing for an alias it IMPORTS: `sys::f` has no unit, so the call
/// formed no edge and no hedge (EXECUTED, both a one-armed and a `#[cfg]`-armed alias: ABSENT, `deny Fs` 0 over a file
/// write). The alias is looked up under the crate-rooted key the glob's module publishes it at (`crate::<m>::<head>`,
/// seeded from the root's `use` map and the module-qualified alias map), exactly as the written `crate::<m>::sys::f`
/// spelling resolves. Only when EXACTLY ONE distinct answer comes back across the module's local globs, and only for a
/// head this module neither binds nor declares (the caller's precondition, re-checked). `CANDOR_R1684_OFF`.
fn local_glob_alias(segs: &[&str], uses: &HashMap<String, String>) -> Option<String> {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1684_OFF")) {
        return None;
    }
    let head = segs[0];
    if uses.contains_key(head) || module_declares(uses, head) == Some(true) {
        return None;
    }
    // SOUNDNESS R1657 stage 2 — `extern crate libc;` binds `libc` in THIS module, ahead of any glob (pnet_sys `unix.rs`:
    // `libc::sendto(..)` beside `use self::public::*`, whose `public` privately imports `super::libc`; the first cut sent the
    // call through the glob to `crate::imp::libc::sendto` and the classifier's `Net` was lost).
    if uses.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == head)) {
        return None;
    }
    // SOUNDNESS R1657 stage 2 — a ONE-segment name is any namespace's: a module's own `fn split` shadows a glob's `split`
    // (rayon `str::split` beside `use crate::iter::*` re-exporting `splitter::split`; the first cut edged the glob's).
    if segs.len() == 1
        && uses.get(MODDECL_ALL_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == head))
    {
        return None;
    }
    let globs = uses.get(ALLGLOB_KEY)?;
    let mut hits: Vec<String> = Vec::new();
    // SOUNDNESS R1702 — hits the re-export TABLE itself answered (a LOCAL named `use` chain the table followed to a
    // dependency item: `pub(crate) use crate::go;` over the root's `pub use dep::go`). Not the extern-prelude question the
    // refusal below is about: the chain was written by this crate, binding by binding.
    let mut table_hits: Vec<String> = Vec::new();
    for g in globs.split('\u{1}').filter(|g| !g.is_empty()) {
        let gs: Vec<&str> = g.split("::").collect();
        let module: String = match gs[0] {
            "crate" => gs[1..].join("::"),
            "self" | "super" => {
                let mut probe = gs.clone();
                probe.push("_");
                match absolutise(&probe, uses) {
                    Some(a) => a.strip_suffix("::_").or_else(|| a.strip_suffix('_')).unwrap_or(&a).trim_end_matches("::").to_string(),
                    None => continue,
                }
            }
            _ => continue,
        };
        let key = if module.is_empty() { format!("crate::{head}") } else { format!("crate::{module}::{head}") };
        // A ONE-segment name (`use crate::plat::*; gx()`) is answered by the re-export table only: a bare name a glob
        // module merely DECLARES stays the leaf index's (`by_leaf`), as before.
        if let Some(v) = uses.get(&key).filter(|v| !v.is_empty() && segs.len() >= 2) {
            if !hits.iter().any(|h| h == v) {
                hits.push(v.clone());
            }
        } else if let Some(v) = reexport_lookup_at(&key["crate::".len()..], segs.len() >= 2).filter(|v| !v.is_empty()) {
            // SOUNDNESS R1657 stage 2 — a name the glob's module re-exports by a LOCAL named `use` (`pub mod plat
            // { pub use crate::tu as sys; }`, `use crate::plat::*; sys::fx()`): the R1684 residual.
            let in_table = reexport_names_cell().read().is_ok_and(|t| t.contains_key(&key["crate::".len()..]));
            if in_table && !r1697_off() && !table_hits.contains(&v) {
                table_hits.push(v.clone());
            }
            if !hits.contains(&v) {
                hits.push(v);
            }
        }
    }
    if hits.len() != 1 {
        return None;
    }
    // A LOCAL alias only (a module or item of this crate). A glob-imported EXTERNAL binding (`use crate::*;` over the root's
    // `use core::fmt;`, then `W: fmt::Write`) is the extern-prelude question `glob_candidates_ext` owns, and resolving it here
    // moved a measured disclosure (writeable 0.5.5 `CoreWriteAsPartsWrite::write_char`'s `dispatch:Write.write_char`) without
    // that route's precedence rules.
    let deps = uses.get(DEPS_KEY).map(String::as_str).unwrap_or("");
    let external = |a: &str| {
        let h = a.split("::").next().unwrap_or(a);
        h != "crate" && (matches!(h, "std" | "core" | "alloc") || deps.split('\u{1}').any(|d| d == h) || !a.contains("::") && h.is_empty())
    };
    // RESOLVER STEP 1 (SOUNDNESS R1711 (b)) — …EXCEPT where the module namespace itself answers with a DEPENDENCY item the glob's
    // source binds by an explicit `use` (`mod n { pub use libc as sys; }`, `use crate::n::*; sys::unlink(p)`). A crate-local glob
    // is ENUMERABLE (DESIGN §2.4 rule 1a), so rustc's answer is exactly that binding, and the refusal left the call naming
    // nothing: ABSENT over an executed `unlink`. A std/core/alloc answer keeps the refusal: there the resolution moves a
    // generic-bound disclosure (writeable `fmt::Write`) whose removal is a (c″) question, not a namespace one.
    let ns_dep_answer = !step1_glob_off()
        && hits[0].split(crate::decls::ALIAS_ALT_SEP).all(|a| {
            let h = a.split("::").next().unwrap_or(a);
            !matches!(h, "std" | "core" | "alloc" | "crate") && deps.split('\u{1}').any(|d| d == h)
        });
    if ns_dep_answer && candor_report::env::trace("CANDOR_STEP1_INSTR") {
        eprintln!("STEP1GLOBDEP\t{}\t{}", segs.join("::"), hits[0].replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
    }
    if hits[0].split(crate::decls::ALIAS_ALT_SEP).any(external) && !table_hits.contains(&hits[0]) && !ns_dep_answer {
        return None;
    }
    let r = alias_join(&hits[0], &segs[1..]);
    if candor_report::env::trace("CANDOR_R1684_INSTR") {
        eprintln!("R1684GLOB\t{}\t{}", segs.join("::"), r.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH COUNTER
    }
    Some(r)
}

/// RESOLVER STEP 1 (SOUNDNESS R1426, open half) — the crate-rooted path (no `crate::`) of every CRATE-LOCAL glob base in this
/// scope (`use crate::Kd::*`, `use super::*`, `use self::m::*`), in `ALLGLOB_KEY` order. A base whose module this map cannot
/// place is skipped.
pub(crate) fn local_glob_bases(uses: &HashMap<String, String>) -> Vec<String> {
    let Some(globs) = uses.get(ALLGLOB_KEY) else { return Vec::new() };
    let mut out = Vec::new();
    for g in globs.split('\u{1}').filter(|g| !g.is_empty()) {
        let gs: Vec<&str> = g.split("::").collect();
        let module: String = match gs[0] {
            "crate" => gs[1..].join("::"),
            "self" | "super" => {
                let mut probe = gs.clone();
                probe.push("_");
                match absolutise(&probe, uses) {
                    Some(a) => a.strip_suffix("::_").or_else(|| a.strip_suffix('_')).unwrap_or(&a).trim_end_matches("::").to_string(),
                    None => continue,
                }
            }
            _ => continue,
        };
        if !out.contains(&module) {
            out.push(module);
        }
    }
    out
}

/// RESOLVER STEP 1 (SOUNDNESS R1426, open half) — a BARE value `x` no `use` binds and this module does not declare, written
/// where a crate-local glob of an ENUM is in scope (`use crate::Kd::*; Aa.go()`, at module or block scope): rustc's module
/// namespace puts the enum's variants in scope through that glob, so `x` is `<enum>::x` when the enum declares it. Returns
/// the enum's crate-rooted path (no `crate::`). `is_variant(enum_path, x)` is the caller's own declaration fact (a UNIT
/// variant of exactly that enum); `is_module(path)` excludes a glob base that is a module of this crate. Exactly ONE glob
/// may answer: two enum globs both supplying `x` would be E0659, so more than one answer means this reading is wrong and
/// nothing is returned. A generic parameter, a dependency, a prelude name or a std root is never asked (`glob_candidates`'s
/// exclusions).
pub(crate) fn glob_enum_variant_owner(
    x: &str,
    uses: &HashMap<String, String>,
    is_variant: &dyn Fn(&str, &str) -> bool,
    is_module: &dyn Fn(&str) -> bool,
) -> Option<String> {
    if step1_variant_off() || x.contains("::") || uses.contains_key(x) {
        return None;
    }
    if uses.get(MODDECL_ALL_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == x)) {
        return None;
    }
    if PRELUDE_AND_PRIMS.contains(&x) || PRIMS_MORE.contains(&x) {
        return None;
    }
    let owners: Vec<String> =
        local_glob_bases(uses).into_iter().filter(|b| !b.is_empty() && !is_module(b) && is_variant(b, x)).collect();
    if owners.len() != 1 {
        return None;
    }
    if candor_report::env::trace("CANDOR_STEP1_INSTR") {
        eprintln!("STEP1VARIANT\t{x}\t{}", owners[0]); // §E1 REACH
    }
    owners.into_iter().next()
}

/// RESOLVER STEP 1 — is `path` (crate-rooted, no `crate::`) one of this crate's modules, per the installed namespace index?
/// `true` when no index is installed (Pass A, `CANDOR_R1697_OFF`): the caller then cannot tell, and refuses.
pub(crate) fn ns_is_module(path: &str) -> bool {
    match ns_cell().read() {
        Ok(g) => g.as_ref().is_none_or(|ns| ns.mods.contains(path)),
        Err(_) => true,
    }
}

/// RESOLVER STEP 1 — the kill switch for a glob-imported enum variant's type (`glob_enum_variant_owner`). Part `variant`.
pub(crate) fn step1_variant_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("variant"))
}

/// R105 — append a caller's trailing segments to an alias target that may carry SEVERAL `#[cfg]`-duplicated
/// alternatives (`decls::record_alias`). The suffix DISTRIBUTES over the arms, so `sys::put` with arms
/// `{std::env::set_var, std::fs::write}` becomes both full callee paths, still joined by `ALIAS_ALT_SEP` —
/// scan.rs's call loop then classifies each and either charges their agreed effect or discloses `Unknown`.
/// A single-arm target — every alias that is not duplicated, which is all but 31 sites in a 256-crate
/// corpus — takes the identical `format!` this replaced, so nothing changes for it.
pub(crate) fn alias_join(full: &str, rest: &[&str]) -> String {
    if rest.is_empty() {
        return full.to_string();
    }
    let tail = rest.join("::");
    if !full.contains(crate::decls::ALIAS_ALT_SEP) {
        return format!("{full}::{tail}");
    }
    full.split(crate::decls::ALIAS_ALT_SEP)
        .map(|a| format!("{a}::{tail}"))
        .collect::<Vec<_>>()
        .join(&crate::decls::ALIAS_ALT_SEP.to_string())
}

/// R99 — seed the crate's MODULE-QUALIFIED external aliases into ONE file's `use` map, under the keys a
/// call written in THAT file can actually spell. `modpath` is the file's own module path.
///
/// Three keys per entry, and the scoping rule behind each is the one `seed_root_reexports` established:
/// never bind a BARE name crate-wide, because a submodule that declares its own `Client` would then have
/// its local type hijacked by a root `pub type Client = reqwest::Client` — the misattribution direction.
///
///  * `crate::<qualified>` — always. `crate::facade::Command` / `crate::Cmd` name the item from anywhere,
///    and a `crate::`-rooted path always names THIS crate, so it cannot hijack an external call — the
///    same property `expand`'s existing crate-rooted branch already rests on, not a new claim.
///  * `<qualified>` relative to THIS file's module — the spelling an ANCESTOR module writes
///    (`facade::Command` from the crate root; `inner::Command` from inside `outer`). Two-plus segments,
///    so it is only reachable through `qualified_alias`.
///  * the BARE name, and only when this file IS the declaring module — where the name is genuinely in
///    scope. (Usually redundant with the file's own `use`/`type` item; not redundant when the declaration
///    is an inline submodule of the same file, or the item appears after its first use.)
pub(crate) fn seed_mod_aliases(
    aliases: &HashMap<String, String>,
    modpath: &str,
    uses: &mut HashMap<String, String>,
) {
    for (qualified, target) in aliases {
        uses.insert(format!("crate::{qualified}"), target.clone());
        let (module, name) = match qualified.rsplit_once("::") {
            Some((m, n)) => (m, n),
            None => ("", qualified.as_str()),
        };
        if module == modpath {
            uses.insert(name.to_string(), target.clone());
        } else if modpath.is_empty() {
            uses.insert(qualified.clone(), target.clone());
        } else if let Some(rel) = module.strip_prefix(&format!("{modpath}::")) {
            uses.insert(format!("{rel}::{name}"), target.clone());
        }
    }
}

/// SOUNDNESS R751 — the sentinel key under which THIS FILE'S OWN MODULE PATH is seeded. Same
/// escape-free argument as `GLOB_KEY`: `*` cannot appear in a Rust path segment, so it can collide with
/// no import, and `expand` matches whole `::`-separated segments so it can never be matched as one.
pub(crate) const MODPATH_KEY: &str = "*modpath";

/// SOUNDNESS R751 — seed this file's module path, so `expand` can recover the module a `self::`/`super::`
/// path is relative TO instead of discarding it.
pub(crate) fn seed_modpath(modpath: &str, uses: &mut HashMap<String, String>) {
    uses.insert(MODPATH_KEY.to_string(), modpath.to_string());
}

/// VEIN A — the sentinel key under which the TYPE-NAMESPACE names the CURRENT module declares are seeded
/// (`mod`, `struct`, `enum`, `union`, `type`, `trait`), `\u{1}`-separated. Same escape-free argument as
/// `MODPATH_KEY`. It is the second half of "which module is this path written in": `MODPATH_KEY` says
/// WHERE the module is, this says WHAT a relative path's head can name there.
///
/// It travels with `MODPATH_KEY` and is only ever read beside it. Both are REMOVED by
/// `decls::submodule_uses`, because an inline module's map is cloned from its parent's and a parent's
/// module path or declaration list in a child's map is wrong by one level — the R400 shape. A site that
/// knows the child's path re-seeds both; a site that does not leaves them absent, and every reader then
/// refuses exactly as `absolutise` refused an inline module before.
pub(crate) const MODDECL_KEY: &str = "*moddecls";

/// VEIN A — seed the TYPE-namespace names this module declares (see `MODDECL_KEY`). An item-position
/// macro invocation declares nothing candor can read, so a name it would declare is absent here and a
/// path headed by it keeps today's unanchored handling — an under-resolution, never a mis-anchoring.
pub(crate) fn seed_moddecls(items: &[syn::Item], include_tests: bool, uses: &mut HashMap<String, String>) {
    let names: Vec<String> = items
        .iter()
        .filter(|it| {
            matches!(
                it,
                syn::Item::Mod(_)
                    | syn::Item::Struct(_)
                    | syn::Item::Enum(_)
                    | syn::Item::Union(_)
                    | syn::Item::Type(_)
                    | syn::Item::Trait(_)
                    | syn::Item::TraitAlias(_)
            )
        })
        .filter_map(|it| crate::decls::declared_item_name(it, include_tests))
        .collect();
    uses.insert(MODDECL_KEY.to_string(), names.join("\u{1}"));
    // Every namespace, for the glob question: a module's own `fn read` shadows a glob's `read` exactly
    // as its own `struct File` shadows a glob's `File`.
    let all: Vec<String> =
        items.iter().filter_map(|it| crate::decls::declared_item_name(it, include_tests)).collect();
    uses.insert(MODDECL_ALL_KEY.to_string(), all.join("\u{1}"));
    // SOUNDNESS R1153 (g2) — the names EVERY declaration of which carries a `#[cfg(...)]` (see `glob_candidates_ext`).
    let mut gated: std::collections::BTreeMap<String, bool> = std::collections::BTreeMap::new();
    for it in items {
        if let Some(n) = crate::decls::declared_item_name(it, include_tests) {
            let cfgd = item_attrs(it).iter().any(|a| a.path().is_ident("cfg"));
            *gated.entry(n).or_insert(true) &= cfgd;
        }
    }
    let cfg_only: Vec<&str> = gated.iter().filter(|(_, g)| **g).map(|(n, _)| n.as_str()).collect();
    uses.insert(MODDECL_CFGONLY_KEY.to_string(), cfg_only.join("\u{1}"));
    // SOUNDNESS R1652/R1657 — the NOMINAL names (`struct`/`enum`/`union`) this module declares: the only names a bare type
    // is qualified at its origin by (`anchor_origin`). A `type` alias, a trait and a module are not.
    let nominal: Vec<String> = items
        .iter()
        .filter(|it| matches!(it, syn::Item::Struct(_) | syn::Item::Enum(_) | syn::Item::Union(_)))
        .filter_map(|it| crate::decls::declared_item_name(it, include_tests))
        .collect();
    uses.insert(MODDECL_NOMINAL_KEY.to_string(), nominal.join("\u{1}"));
    // `extern crate X;` written IN this module binds `X` here to the EXTERN crate (log-0.4.20's
    // `kv/value.rs`: `extern crate value_bag; use self::value_bag::ValueBag;`) — a `self::X::…` path names
    // that crate, not a child module, and must not be anchored (`absolutise`).
    let externs: Vec<String> = items
        .iter()
        .filter(|it| matches!(it, syn::Item::ExternCrate(_)))
        .filter_map(|it| crate::decls::declared_item_name(it, include_tests))
        .collect();
    uses.insert(MODEXTERN_KEY.to_string(), externs.join("\u{1}"));
    // An item-position macro invocation can declare any name, so the module's declaration list is not
    // complete and a glob cannot be said to be the only possible origin of an undeclared name.
    let hidden = items.iter().any(|it| matches!(it, syn::Item::Macro(m) if m.mac.path.segments.last()
        .is_some_and(|s| s.ident != "macro_rules") && m.ident.is_none()));
    if hidden {
        uses.insert(MODMACRO_KEY.to_string(), String::new());
    } else {
        uses.remove(MODMACRO_KEY);
    }
}

/// VEIN A — the names this module binds with `extern crate` (see `seed_moddecls`); same lifecycle.
pub(crate) const MODEXTERN_KEY: &str = "*modextern";
/// SOUNDNESS R1153 — the declared names whose every declaration is `#[cfg]`-gated (see `seed_moddecls`).
pub(crate) const MODDECL_CFGONLY_KEY: &str = "*moddeclscfg";
/// SOUNDNESS R1652/R1657 — the `struct`/`enum`/`union` names this module declares (see `seed_moddecls`); same lifecycle.
pub(crate) const MODDECL_NOMINAL_KEY: &str = "*moddeclsnom";
/// SOUNDNESS R1652/R1657 — the in-scope GENERIC type parameters that SHADOW a nominal name this module declares
/// (`struct State; impl<State> X<State>`), `\u{1}`-joined. Seeded only where such a collision exists (`shadow_generics`),
/// so the map is cloned only for those items; `anchor_origin` never qualifies a name listed here.
pub(crate) const MODGENERIC_KEY: &str = "*modgenerics";

/// SOUNDNESS R1652/R1657 — `uses` with `MODGENERIC_KEY` naming every one of `generics` that this module also declares as a
/// nominal type, or `None` when there is none (the common case: no clone). A generic parameter shadows the module's item of
/// the same name inside its scope, so a type written with that name is the PARAMETER, not the declaration.
pub(crate) fn shadow_generics<'g>(
    uses: &HashMap<String, String>,
    generics: impl IntoIterator<Item = &'g syn::Generics>,
) -> Option<HashMap<String, String>> {
    let nominal = uses.get(MODDECL_NOMINAL_KEY)?;
    let mut hit: Vec<String> = uses
        .get(MODGENERIC_KEY)
        .map(|l| l.split('\u{1}').filter(|n| !n.is_empty()).map(String::from).collect())
        .unwrap_or_default();
    let before = hit.len();
    for g in generics {
        for t in g.type_params() {
            let n = t.ident.to_string();
            if nominal.split('\u{1}').any(|d| d == n) && !hit.contains(&n) {
                hit.push(n);
            }
        }
    }
    if hit.len() == before {
        return None;
    }
    if candor_report::env::trace("CANDOR_R1657_INSTR") {
        eprintln!("R1657GENSHADOW\t{}\t{}", uses.get(MODPATH_KEY).map_or("-", String::as_str), hit.join(",")); // §E1 REACH
    }
    let mut m = uses.clone();
    m.insert(MODGENERIC_KEY.to_string(), hit.join("\u{1}"));
    Some(m)
}

/// SOUNDNESS R1652/R1657 — QUALIFY A BARE TYPE NAME AT ITS ORIGIN. A one-segment type name this module declares as a
/// `struct`/`enum`/`union` is that declaration (a declared name cannot also be a non-glob import, E0255, and a glob loses
/// to it), so it is spelled `crate::<module>::<Name>` where it is minted, not left as a bare leaf that a same-leaf twin
/// in another module also answers to. `None` (keep the bare spelling, exactly as before) when:
///   * the module is not known (`MODPATH_KEY` absent: a pass that does not know which module it is in);
///   * the name is declared ONLY under `#[cfg(...)]` (`MODDECL_CFGONLY_KEY`, R1153 g2): where the cfg is off, a glob or
///     another arm supplies it, so the declaration is one candidate, not the answer (SPEC ⟨0.36⟩: never a pick);
///   * an in-scope generic parameter shadows it (`MODGENERIC_KEY`);
///   * it is a `type` alias, a trait or a module (only nominal types carry a field declaration to prove an owner by).
///
/// A name an item-position macro declares is not in the list, so it stays bare (by design, `seed_moddecls`). Kill switch
/// `CANDOR_R1657_OFF`.
pub(crate) fn anchor_origin(t: &str, uses: &HashMap<String, String>) -> Option<String> {
    if t.contains("::") || t.contains(crate::decls::ALIAS_ALT_SEP) || t.contains(crate::decls::ITEM_SENTINEL) {
        return None;
    }
    let listed = |k: &str| uses.get(k).is_some_and(|l| l.split('\u{1}').any(|n| n == t));
    if !listed(MODDECL_NOMINAL_KEY) {
        return None;
    }
    let mp = uses.get(MODPATH_KEY)?;
    if listed(MODDECL_CFGONLY_KEY) {
        if candor_report::env::trace("CANDOR_R1657_INSTR") {
            eprintln!("R1657CFG\t{mp}\t{t}"); // §E1 — a cfg-only declaration: left bare (R1153 g2)
        }
        return None;
    }
    if listed(MODGENERIC_KEY) {
        if candor_report::env::trace("CANDOR_R1657_INSTR") {
            eprintln!("R1657GEN\t{mp}\t{t}"); // §E1 — a generic parameter shadows the declaration: left bare
        }
        return None;
    }
    if candor_report::env::switch("CANDOR_R1657_OFF") {
        return None;
    }
    if candor_report::env::trace("CANDOR_R1657_INSTR") {
        eprintln!("R1657ANCHOR\t{mp}\t{t}"); // §E1 REACH
    }
    Some(if mp.is_empty() { format!("crate::{t}") } else { format!("crate::{mp}::{t}") })
}
/// VEIN A — every-namespace declaration list (see `seed_moddecls`); same lifecycle as `MODDECL_KEY`.
pub(crate) const MODDECL_ALL_KEY: &str = "*moddeclsall";
/// VEIN A — present when the module holds an item-position macro invocation (see `seed_moddecls`).
pub(crate) const MODMACRO_KEY: &str = "*modmacro";
/// VEIN A — EVERY glob import in scope, as written (`std::fs`, `libc`, `super`, `crate::x`), `\u{1}`-joined.
/// `GLOB_KEY` records only the external ones and is inherited by inline children for R186's crate-rooted
/// attribution; this one is the SCOPE's own, so `submodule_uses` strips it and a body's own globs are
/// appended to its module's (`decls::fninfo`).
pub(crate) const ALLGLOB_KEY: &str = "*globs";
/// VEIN A — the manifest's dependency crate names (post `-`→`_`), `\u{1}`-joined, seeded for Pass B.
pub(crate) const DEPS_KEY: &str = "*deps";

/// VEIN A — seed the manifest dependency names into a file's map (see `DEPS_KEY`).
pub(crate) fn seed_deps(deps: &std::collections::HashSet<String>, uses: &mut HashMap<String, String>) {
    let mut v: Vec<&str> = deps.iter().map(String::as_str).collect();
    v.sort_unstable();
    uses.insert(DEPS_KEY.to_string(), v.join("\u{1}"));
}

/// The std prelude's names and the primitive types: a name a glob does NOT supply resolves here, so a
/// head in this list is never attributed to a glob (an under-resolution if the glob really does shadow
/// it, which is the status quo).
const PRELUDE_AND_PRIMS: [&str; 52] = [
    "Option", "Some", "None", "Result", "Ok", "Err", "Box", "String", "Vec", "ToString", "ToOwned",
    "Clone", "Copy", "Default", "Drop", "Eq", "PartialEq", "Ord", "PartialOrd", "Iterator",
    "IntoIterator", "Extend", "FromIterator", "DoubleEndedIterator", "ExactSizeIterator", "AsRef",
    "AsMut", "From", "Into", "TryFrom", "TryInto", "Fn", "FnMut", "FnOnce", "Send", "Sync", "Sized",
    "Unpin", "drop", "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16",
    "i32", "i64",
];
const PRIMS_MORE: [&str; 5] = ["i128", "isize", "f32", "f64", "Self"];

/// The public names of the two std modules the classifier charges by PREFIX (`std::fs::` → `Fs`,
/// `std::env::` → `Env`). Attributing a name to one of those globs is a CHARGE, so it is taken only for a
/// name the module really exports; a name missing here keeps today's unresolved answer (an
/// under-resolution, never a fabrication). Every other std/core/alloc glob is classified by exact or
/// type-anchored rules, where a wrong attribution names nothing and charges nothing.
pub(crate) const STD_FS_NAMES: [&str; 29] = [
    "File", "OpenOptions", "Metadata", "DirEntry", "ReadDir", "Permissions", "FileType", "DirBuilder",
    "FileTimes", "canonicalize", "copy", "create_dir", "create_dir_all", "exists", "hard_link",
    "metadata", "read", "read_dir", "read_link", "read_to_string", "remove_dir", "remove_dir_all",
    "remove_file", "rename", "set_permissions", "soft_link", "symlink_metadata", "write", "TryLockError",
];
pub(crate) const STD_ENV_NAMES: [&str; 22] = [
    "args", "args_os", "current_dir", "current_exe", "home_dir", "join_paths", "remove_var",
    "set_current_dir", "set_var", "split_paths", "temp_dir", "var", "var_os", "vars", "vars_os",
    "consts", "Args", "ArgsOs", "JoinPathsError", "SplitPaths", "VarError", "Vars",
];

/// VEIN A — R193(a), R863, R830's `libc::*` cell: WHERE A NAME NO DECLARATION OR NAMED IMPORT SUPPLIES
/// CAN COME FROM.
///
/// `use std::fs::*; File::open(p)` and `use ratescore::*; carrier()` reached resolution as the bare
/// `File::open` / `carrier`, which names no rule, no local definition and no dependency, so the caller went
/// ABSENT — while the named-import spelling of the same call charged. rustc's rule decides it: a name is
/// looked up in the module's own items and explicit imports, then its GLOB imports, then the preludes. So
/// when (1) the map knows its module's declarations and they are complete (no item-position macro),
/// (2) no `use` binds the head, and (3) the head is not a dependency crate, a std root, a prelude name, a
/// primitive or a generic parameter — the name can only come from a glob in scope, and each external glob
/// is a CANDIDATE origin: `G::<path>`, byte-identical to what `use G::Head;` would have produced.
///
/// Returns the candidates and whether they are EXCLUSIVE. Exclusive means exactly one glob is in scope
/// and it is not crate-local: the candidate IS the name's origin, and the caller may rewrite the path
/// to it. Otherwise (two external globs; a crate-local glob such as `use super::*` beside an external
/// one) rustc still resolves the name to exactly ONE of them — a name two globs both supply is E0659 —
/// but which is not decidable here, so the caller keeps the written path for local resolution and ADDS
/// each candidate beside it. A candidate the glob does not really export joins nothing and classifies
/// as nothing, except under the two std modules the classifier charges by PREFIX, which take a name only
/// from their real export list.
///
/// `is_generic` is the caller's own knowledge of the generic parameters in scope (a `T::new()` head).
pub(crate) fn glob_candidates(
    segs: &[&str],
    uses: &HashMap<String, String>,
    is_generic: &dyn Fn(&str) -> bool,
) -> Option<(Vec<String>, bool)> {
    glob_candidates_ext(segs, uses, is_generic, false)
}

/// SOUNDNESS R1153 — the std prelude's TYPE names a glob import SHADOWS (rustc: a glob outranks the prelude).
pub(crate) const PRELUDE_SHADOWABLE_TYPES: [&str; 5] = ["String", "Vec", "Option", "Result", "Box"];

/// `glob_candidates`, and with `prelude` set also for a prelude TYPE name (`PRELUDE_SHADOWABLE_TYPES`), whose
/// glob candidates are never exclusive: the prelude is still a possible origin.
pub(crate) fn glob_candidates_ext(
    segs: &[&str],
    uses: &HashMap<String, String>,
    is_generic: &dyn Fn(&str) -> bool,
    prelude: bool,
) -> Option<(Vec<String>, bool)> {
    let head = *segs.first()?;
    let all = uses.get(MODDECL_ALL_KEY)?;
    // SOUNDNESS R989 — an item-position macro may declare `head` locally, so the module's declaration list
    // is not complete and a glob cannot be the EXCLUSIVE origin. It is still a CANDIDATE origin: refusing
    // outright left security-framework's `SecKeychainCreate(..)` (from `use security_framework_sys::
    // keychain::*;`, beside `declare_TCFType!`) with no edge and no disclosure, while the qualified
    // spelling disclosed. Non-exclusive candidates are ADDED beside the written path, never instead of it.
    let macro_hidden = uses.contains_key(MODMACRO_KEY);
    // SOUNDNESS R1153 (g2) — a name this module declares ONLY under `#[cfg(...)]` (`#[cfg(windows)] struct Tool;`
    // beside `use cdep4::*;`) is not declared in every build: where the cfg is off, the glob supplies it. The
    // declaration is still a possible origin, so the glob is a CANDIDATE, never the exclusive answer.
    let cfg_only = uses.get(MODDECL_CFGONLY_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == head));
    if (all.split('\u{1}').any(|n| n == head) && !cfg_only) || uses.contains_key(head) {
        return None;
    }
    let prelude_ty = prelude && PRELUDE_SHADOWABLE_TYPES.contains(&head);
    if matches!(head, "std" | "core" | "alloc" | "proc_macro" | "crate" | "self" | "super")
        || (PRELUDE_AND_PRIMS.contains(&head) && !prelude_ty)
        || PRIMS_MORE.contains(&head)
        || is_generic(head)
        || uses.get(DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == head))
    {
        return None;
    }
    let globs = uses.get(ALLGLOB_KEY)?;
    let mut local = usize::from(cfg_only || prelude_ty);
    let mut external: Vec<String> = Vec::new();
    for g in globs.split('\u{1}').filter(|g| !g.is_empty()) {
        let groot = g.split("::").next().unwrap_or(g);
        // I1 stage 2 — `use ::dep::x::*;` names the extern crate `dep` even beside a module `dep` (`collect_use_item`).
        let extern_lc = uses.get(LCGLOB_KEY).is_some_and(|l| l.split('\u{1}').any(|x| x == g));
        if !extern_lc && (matches!(groot, "crate" | "self" | "super")
            || module_declares(uses, groot) == Some(true)
            || uses.get(groot).is_some_and(|v| {
                v.starts_with("crate::") || v.starts_with("self::") || v.starts_with("super::")
            }))
        {
            local += 1; // a crate-local glob: its names are local, and `by_leaf`/`by_tail2` own them
            continue;
        }
        // A glob whose head is bound by a `use` (`use x::prelude; use prelude::*;`) is spelled through it.
        let g = match uses.get(groot).filter(|_| !extern_lc) {
            Some(v) if !v.is_empty() => alias_join(v, &g.split("::").skip(1).collect::<Vec<_>>()),
            _ => g.to_string(),
        };
        if g.contains(crate::decls::ALIAS_ALT_SEP) {
            continue;
        }
        let charged = match g.as_str() {
            "std::fs" => Some(&STD_FS_NAMES[..]),
            "std::env" => Some(&STD_ENV_NAMES[..]),
            _ => None,
        };
        if charged.is_some_and(|names| !names.contains(&head)) {
            local += 1; // not this glob's name: it cannot be the origin, and it is not exclusive either
            continue;
        }
        if !external.contains(&g) {
            external.push(g);
        }
    }
    if external.is_empty() {
        return None;
    }
    let exclusive = external.len() == 1 && local == 0 && !macro_hidden;
    let cands: Vec<String> = external.iter().map(|g| format!("{g}::{}", segs.join("::"))).collect();
    if candor_report::env::trace("CANDOR_R186_DEBUG") {
        eprintln!("VEINAGLOB {} -> {} exclusive={exclusive}", segs.join("::"), cands.join(" | ")); // §E1
    }
    Some((cands, exclusive))
}


/// SOUNDNESS R1850 — the written module path `segs` names nothing this module declares or imports, no dependency or std root,
/// and the only globs in scope that could supply its head are CRATE-LOCAL (`use crate::reexp::*;`, whose own globs this map
/// does not follow): `glob_candidates` has no candidate, so the path resolves to nothing, yet rustc resolves it through that
/// glob. The caller discloses at the site instead of reading it pure.
pub(crate) fn only_local_glob_supplies(segs: &[&str], uses: &HashMap<String, String>) -> bool {
    let Some(head) = segs.first().copied() else { return false };
    if segs.len() < 2 || glob_candidates(segs, uses, &|_| false).is_some() {
        return false;
    }
    let Some(all) = uses.get(MODDECL_ALL_KEY) else { return false };
    if all.split('\u{1}').any(|n| n == head)
        || uses.contains_key(head)
        || matches!(head, "std" | "core" | "alloc" | "proc_macro" | "crate" | "self" | "super")
        || PRELUDE_AND_PRIMS.contains(&head)
        || PRIMS_MORE.contains(&head)
        || uses.get(DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == head))
    {
        return false;
    }
    let Some(globs) = uses.get(ALLGLOB_KEY) else { return false };
    globs.split('\u{1}').filter(|g| !g.is_empty()).any(|g| {
        let groot = g.split("::").next().unwrap_or(g);
        matches!(groot, "crate" | "self" | "super")
            || module_declares(uses, groot) == Some(true)
            || uses.get(groot).is_some_and(|v| v.starts_with("crate::") || v.starts_with("self::") || v.starts_with("super::"))
    })
}

/// SOUNDNESS R1915 — is `name` bound by ANY module of this crate as an explicit item or a named import (per the installed
/// namespace index)? `true` when no index is installed: the caller cannot tell, and refuses to hedge on a guess.
pub(crate) fn ns_name_bound_anywhere(name: &str) -> bool {
    match ns_cell().read() {
        Ok(g) => g.as_ref().is_none_or(|ns| ns.names.values().any(|s| s.contains(name)) || ns.types.values().any(|s| s.contains(name))),
        Err(_) => true,
    }
}

/// VEIN A — does the module this map describes declare `name` in the TYPE namespace? `None` when the
/// map carries no declaration list (a pass that does not know which module it is in), which every
/// caller reads as "cannot say" and answers exactly as before this existed.
pub(crate) fn module_declares(uses: &HashMap<String, String>, name: &str) -> Option<bool> {
    uses.get(MODDECL_KEY).map(|list| list.split('\u{1}').any(|n| n == name))
}

/// SOUNDNESS R1253 — a BARE type name this module itself declares, qualified by the module (`Guard` inside `mod m2` is
/// `m2::Guard`): `expand` leaves such a name bare, which cannot tell same-leaf twins apart. A declared name cannot also be
/// a non-glob import (E0255), and a glob loses to it, so the declaration is what it names. Any other spelling is returned
/// unchanged; `modpath` must be the module `uses` was seeded for.
pub(crate) fn anchor_declared_type(path: &str, uses: &HashMap<String, String>, modpath: &str) -> String {
    if !path.contains("::") && module_declares(uses, path) == Some(true) {
        return crate::decls::qualify(modpath, path);
    }
    path.to_string()
}

/// SOUNDNESS R751 — **THE CONFLATION ITSELF, NOT A THIRD GUARD OVER ITS SYMPTOMS.**
///
/// `expand` strips `crate`/`self`/`super` in ONE loop and then resolves all three as if crate-rooted, so
/// the module a RELATIVE path is relative to is thrown away. Three separate rules were added over that
/// loss before anyone said what the loss was; this recovers the fact instead. `self::X` in module M is
/// `M::X`; each `super::` pops one segment off M.
///
/// **THE SENTENCE THAT DECIDES THIS WHOLE AREA, and neither R186's row nor the brief that commissioned
/// the alternative had it: A GUARD CAN SUPPRESS BUT IT CANNOT SUPPLY.** The remedy proposed for this was a
/// per-MODULE version of `root_decls` — ask whether the path's own parent declares the head, rather than
/// whether the crate root does. Measured on x11rb, that is WORSE than doing nothing: `protocol::present`
/// really does declare `pixmap`, so the guard fires on `self::pixmap(..)`, correctly suppresses the glob —
/// and the glob was the only thing SUPPLYING the module qualifier that stripping `self::` had discarded.
/// The path collapses to the one-segment `pixmap`, whose LEAF is claimed by both
/// `protocol::present::pixmap` and `protocol::xproto::PixmapWrapper::pixmap`, so it is refused and a real
/// `Log` is lost. A guard over this branch can only ever withhold an attribution; nothing it can do
/// produces a module name. That is why the fix is here and not there.
///
/// **IT EMITS A `crate::`-ROOTED PATH ON PURPOSE, AND THAT IS THE WHOLE PLUMBING.** A surviving `crate::`
/// head already means "absolute from the crate root" everywhere downstream, so returning one turns what
/// was a PROXY into the assertion itself — `arm_exact_target`'s exact-qual preference was gated on
/// `starts_with("crate::")` precisely as a stand-in for absoluteness, and now that gate is reading the
/// real thing. Three readers consult that head and all three want exactly root-absoluteness, so none has
/// to be taught a second spelling and none can drift from the others:
///   * `arm_exact_target` — the exact-qual preference (and `bare`);
///   * `macro_hidden_owner` — R128's "which module owns this path", whose own note recorded the
///     relative spellings as a STATED under-report; they are now answerable, so that hedge reaches them;
///   * `scan.rs`'s R270 module-relative `by_leaf` check, which strips the head to get the target.
///
/// **DIRECTION — AND IT IS A WEAKER BOUND THAN THE GUARD-ONLY CHANGES, WHICH MUST NEVER BE QUOTED FOR IT.**
/// R186's guard could only ever UNDER-resolve, because its branch emits the glob prefix or the literal and
/// nothing else (`r186_the_rooted_glob_branch_emits_only_the_glob_prefix_or_the_literal` pins that). This
/// REWRITES the path, so that argument does not carry. The bound that does:
///
/// > `module_path()` does not have to agree with rustc. It has to agree with the ENGINE'S OWN QUAL SPACE,
/// > and it does BY CONSTRUCTION, because the quals this scan mints and the `modpath` seeded here both
/// > come from that one function.
///
/// So a `#[path = "elsewhere.rs"]` module whose real path is `real::inner` is called `elsewhere` by both,
/// and `self::sibling` resolves to `elsewhere::sibling` — the qual the scan actually emitted. Pinned by
/// `r751_a_path_attribute_module_stays_consistent_with_the_engines_own_quals`.
///
/// **REFUSED INSIDE AN INLINE MODULE, and that refusal is load-bearing rather than tidy.** `modpath` is
/// the FILE's, while an inline `mod inner { … super::X … }` sits one level deeper, so using it there is
/// wrong by exactly one level — the R400 shape this file already records a REVERT for. `submodule_uses`
/// plants `SUPER_SCOPE_MARKER` for precisely this question and `rebound` already consults it; so does
/// this, and `r751_an_inline_module_is_refused_rather_than_answered_one_level_off` drives it.
fn absolutise(segs: &[&str], uses: &HashMap<String, String>) -> Option<String> {
    // VEIN A — THE INLINE-MODULE REFUSAL IS GONE BECAUSE ITS PREMISE IS. It refused because `modpath`
    // was the FILE's inside an inline `mod`, one level stale. `decls::submodule_uses` now REMOVES
    // `MODPATH_KEY` from every child map, and only a site that knows the child's own path
    // (`scan_items`, `collect_reexports`, `typesurf::walk_items`) puts it back — so a `modpath` present
    // here is the CURRENT module's, inline or file, and an absent one refuses below exactly as before.
    let modpath = uses.get(MODPATH_KEY)?;
    let mut ups = 0usize;
    let mut i = 0usize;
    while let Some(h) = segs.get(i) {
        match *h {
            "self" => {}
            "super" => ups += 1,
            // VEIN A — an explicitly written `crate::` head IS absolute, and stripping it (what `expand`
            // did) made `crate::b::Rx::grab` byte-identical to a module-RELATIVE `b::Rx::grab`, so
            // `arm_exact_target`'s exact-qual preference — which is licensed by a surviving `crate::`
            // head and nothing else — could not run on the one spelling that most plainly names its
            // target. R830's `z::g_crate` was exactly that: the root's `b::Rx::grab` (the exact qual)
            // tied with `z::b::Rx::grab` (a suffix) and the caller went ABSENT. Returned as the path
            // after the head; the root-one-segment rule below still applies to it.
            "crate" if i == 0 => {
                let rest = &segs[1..];
                if rest.is_empty() || rest.len() == 1 || root_extern_crate(uses, rest[0]) {
                    return None;
                }
                return Some(rest.join("::"));
            }
            "crate" => return None,
            // The first non-prefix segment ENDS the prefix run — `break`, never `return`. Writing
            // `return None` here made the whole function inert (`self::pixmap` bails on `pixmap`), and it
            // was caught by the §E1 reach counter reading 0 where the prototype read 62 on the same crate,
            // not by any test: every fixture simply kept its pre-fix answer, which is what an inert change
            // and a safe one look like from the outside.
            _ => break,
        }
        i += 1;
    }
    if i == 0 {
        return None; // not a relative rooted path
    }
    let mut base: Vec<&str> =
        if modpath.is_empty() { Vec::new() } else { modpath.split("::").collect() };
    for _ in 0..ups {
        // `?` rather than an `if`: walking above the crate root refuses rather than guessing. Written as
        // the explicit `if` first, which `cargo +stable clippy` rejects (`question_mark`) while the pinned
        // nightly accepts — the third time this session the two toolchains have disagreed.
        base.pop()?;
    }
    let rest = &segs[i..];
    if rest.is_empty() {
        return None;
    }
    // `self::X` where this module says `extern crate X;` names the extern crate (see `MODEXTERN_KEY`).
    if ups == 0
        && uses.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == rest[0]))
    {
        return None;
    }
    // A target that lands at the CRATE ROOT with a ONE-segment name gets no prefix, because the prefix
    // would break the very key it has to be looked up by: `tail2("crate::pick")` is `crate::pick`, which
    // no definition qual can ever equal, so the path would resolve to nothing at all. A root free fn has
    // a one-segment qual and is reached through `by_leaf` — `scan.rs`'s R270 note records exactly that
    // shape. Emitting the bare leaf here leaves it on that route, which is what it was on before, so this
    // case is a NO-OP against HEAD rather than an improvement. Found by an inline-module test that kept
    // passing with its own subject disabled.
    if base.is_empty() && rest.len() == 1 {
        return None;
    }
    base.extend_from_slice(rest);
    Some(base.join("::"))
}

/// SOUNDNESS R186 — the sentinel key under which the CRATE ROOT's own declared item names are seeded
/// into every file's `use` map, as a `\u{1}`-separated list (`seed_root_decls`). Same escape-free
/// reasoning as `GLOB_KEY`: `*` cannot appear in a Rust path segment, so the key can collide with no
/// real import, and the seeded form is `crate::`-prefixed so no bare lookup can reach it either.
pub(crate) const ROOT_DECL_KEY: &str = "*rootdecls";

/// SOUNDNESS R186 — does the crate ROOT declare an item called `name`? Consulted before `expand`
/// attributes a `crate::`-rooted path to a re-export glob; see the call site for why a positive answer
/// makes the attribution provably wrong rather than merely doubtful.
pub(crate) fn root_declares(uses: &HashMap<String, String>, name: &str) -> bool {
    uses.get(&format!("crate::{ROOT_DECL_KEY}"))
        .is_some_and(|list| list.split('\u{1}').any(|n| n == name))
}

/// SOUNDNESS R186 — seed the crate ROOT's declared item names into ONE file's `use` map under
/// `crate::` + `ROOT_DECL_KEY`. Crate-rooted key only, for the reason `seed_root_reexports` states: a
/// bare lookup must never reach a crate-wide fact.
pub(crate) fn seed_root_decls(names: &std::collections::BTreeSet<String>, uses: &mut HashMap<String, String>) {
    if names.is_empty() {
        return;
    }
    let joined = names.iter().cloned().collect::<Vec<_>>().join("\u{1}");
    uses.insert(format!("crate::{ROOT_DECL_KEY}"), joined);
}

/// SOUNDNESS R186 — the item names the crate ROOT declares ITSELF (`mod net;`, `struct Stream`, `fn f`),
/// read from the root file's TOP-LEVEL item list only, because `crate::<head>` resolves at the root and
/// nowhere else. Uses `decls::declared_item_name`, the one authority for "does this item bind a name",
/// so a `#[cfg(test)]` item is included exactly when the scan includes tests.
pub(crate) fn collect_root_decls(
    items: &[syn::Item],
    include_tests: bool,
) -> std::collections::BTreeSet<String> {
    let mut out: std::collections::BTreeSet<String> = items
        .iter()
        .filter_map(|it| crate::decls::declared_item_name(it, include_tests))
        .collect();
    // VEIN A — and, MARKED, the names the root binds with `extern crate` (`extern crate alloc;`): a
    // written `crate::alloc::…` names that EXTERN crate, not a module of this one, so `absolutise` must
    // not anchor it (see `ROOT_EXTERN_MARK`). The mark keeps these out of `root_declares`' plain-name test.
    for it in items {
        if let syn::Item::ExternCrate(e) = it {
            if let Some(name) = crate::decls::declared_item_name(it, include_tests) {
                let _ = e;
                out.insert(format!("{ROOT_EXTERN_MARK}{name}"));
            }
        }
    }
    // VEIN A — and a root `use` that binds a name to ANOTHER CRATE (`pub use bson3 as bson;`, mongodb,
    // `#[cfg]`-duplicated with `bson2`): `crate::bson::RawDocumentBuf` is that crate's type exactly as an
    // `extern crate` binding's would be. Measured: anchored as a local path it named no body and no
    // dependency, so the typed `dispatch:RawDocumentBuf.append` hedge — and, chained, the join — vanished
    // with nothing in its place (35 mongodb rows C3). Only a single-ident target whose head is not a
    // root-declared name and not `crate`/`self`/`super` qualifies; a path through a local module does not.
    let declared: std::collections::BTreeSet<String> =
        out.iter().filter(|n| !n.starts_with(ROOT_EXTERN_MARK)).cloned().collect();
    for it in items {
        let syn::Item::Use(u) = it else { continue };
        if !include_tests && is_cfg_test(&u.attrs) {
            continue;
        }
        let (target, bound) = match &u.tree {
            syn::UseTree::Rename(r) => (r.ident.to_string(), r.rename.to_string()),
            syn::UseTree::Name(n) => (n.ident.to_string(), n.ident.to_string()),
            _ => continue,
        };
        if matches!(target.as_str(), "crate" | "self" | "super") || declared.contains(&target) {
            continue;
        }
        out.insert(format!("{ROOT_EXTERN_MARK}{bound}"));
    }
    out
}

/// VEIN A — the prefix `collect_root_decls` marks an `extern crate` binding with. `\u{2}` cannot appear in
/// an identifier, so a marked entry never equals a plain declared name.
pub(crate) const ROOT_EXTERN_MARK: &str = "\u{2}";

/// VEIN A — does the crate root bind `name` with `extern crate`? Measured: hashbrown's `extern crate
/// alloc;` makes `crate::alloc::alloc::Layout` the STD `Layout`; anchored as a crate path it read as a
/// local type named `Layout` — harmless there, a fabricated `Drop` wherever a local `Layout` exists.
pub(crate) fn root_extern_crate(uses: &HashMap<String, String>, name: &str) -> bool {
    uses.get(&format!("crate::{ROOT_DECL_KEY}"))
        .is_some_and(|list| list.split('\u{1}').any(|n| n.strip_prefix(ROOT_EXTERN_MARK) == Some(name)))
}

/// The single crate-ROOT re-export glob (seeded under `crate::` + `GLOB_KEY`), if unambiguous — see
/// `collect_root_reexports` and `expand`'s crate-rooted branch.
fn root_glob(uses: &HashMap<String, String>) -> Option<&str> {
    let list = uses.get(&format!("crate::{GLOB_KEY}"))?;
    let mut it = list.split('\u{1}');
    let first = it.next()?;
    if it.next().is_some() {
        return None;
    }
    Some(first)
}

/// SOUNDNESS R334 — does any ARGUMENT of this call name the OS entropy source as a VALUE?
///
/// The counterpart to `positional_str_lit` above, and deliberately its opposite in one respect: that
/// helper reads a KNOWN position because a literal anywhere in the list was the wrong answer for a
/// security gate. Here the whole list is read, because the entropy source has no fixed position —
/// `StdRng::try_from_rng(&mut SysRng)` puts it at 0 and `ReseedingRng::new(1024, OsRng)` at 1 — and
/// unlike a path literal, its presence ANYWHERE in the arguments is the fact worth recording. The
/// hazard `positional_str_lit` exists to stop does not apply: no argument here can be mistaken for a
/// different argument's meaning, since the only thing being asked is "is the OS RNG in this list".
///
/// Recursive on purpose: the source arrives wrapped. `&mut SysRng` is a `Reference`, `&mut *r` adds a
/// `Unary`, a fully-qualified `rand::rngs::OsRng` is a longer `Path`, and `SysRng::default()` is a
/// `Call` whose own callee path names it. A match on the bare `Expr::Path` arm alone would see the
/// first of those and miss the rest — which is the shape of defect this register keeps recording as
/// "correct code on a path the failing case never takes".
pub(crate) fn args_name_entropy_source(
    args: &syn::punctuated::Punctuated<syn::Expr, syn::token::Comma>,
) -> bool {
    struct Seek(bool);
    impl<'ast> syn::visit::Visit<'ast> for Seek {
        fn visit_path(&mut self, p: &'ast syn::Path) {
            if p.segments.iter().any(|seg| {
                candor_classify::is_entropy_source_ident(&seg.ident.to_string())
            }) {
                self.0 = true;
            }
            syn::visit::visit_path(self, p);
        }
    }
    let mut seek = Seek(false);
    for a in args {
        syn::visit::Visit::visit_expr(&mut seek, a);
        if seek.0 {
            // §E1 HIT COUNTER (`CANDOR_ALIAS_DEBUG`) for `bin/corpus-ab.py --mark`.
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R334ENTROPYARG");
            }
            return true;
        }
    }
    false
}

/// ⟨0.29⟩ The string literal at ARGUMENT POSITION `idx`, or None when that argument is anything else.
///
/// It REPLACES `first_str_lit`, which scanned the whole list and returned the first literal it found —
/// the right answer for nothing, and the wrong answer for a security gate: `fs::write(user_path,
/// "/tmp/lit")` yielded the CONTENTS as the path surface, so an allowlist certified a write to a runtime
/// destination. A call's meaningful literal is at a KNOWN position — the path, the host, the command, the
/// query are all argument 0 — so read that position and let the absence of a literal there mean what it
/// should. The old helper is DELETED rather than left unused: a `first literal anywhere` sitting in scope
/// is how this class comes back at the next call site somebody adds.
pub(crate) fn positional_str_lit(
    args: &syn::punctuated::Punctuated<syn::Expr, syn::token::Comma>,
    idx: usize,
) -> Option<String> {
    match args.iter().nth(idx) {
        Some(syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. })) => {
            let v = s.value();
            if v.trim().is_empty() { None } else { Some(v) }
        }
        _ => None,
    }
}

/// The LITERAL string VALUE of a `const NAME: &str = "…";` / `static NAME: … = "…";` initializer — the
/// input to const-string propagation (SPEC §1: a STATICALLY-KNOWN host, even when the call builds the URL
/// with `format!`/a `const`, classifies Llm — candor-java gets this free because javac inlines a `static
/// final String`; the syntactic scanner must inline it itself). Returns `Some(value)` ONLY when the
/// initializer is a PLAIN string literal, or a `concat!(…)` of plain string literals (the trivial compile-
/// time concatenation `concat!("https://", "api.openai.com")`). Any RUNTIME initializer — a fn call, an
/// env read, a field, another identifier, an interpolation — returns `None`: we NEVER resolve a const to a
/// non-literal value (the no-fabrication invariant; an unknown-valued const must leave the call exactly as
/// it is today, bare Net with the host masked).
pub(crate) fn const_str_value(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => {
            let v = s.value();
            (!v.trim().is_empty()).then_some(v)
        }
        // `concat!("a", "b", …)` of PLAIN string literals only — a trivial compile-time concat. A
        // non-literal token inside (an ident, a nested macro) aborts the whole thing → None (never a
        // partial/guessed value).
        syn::Expr::Macro(m) if m.mac.path.segments.last().is_some_and(|s| s.ident == "concat") => {
            let parsed: syn::punctuated::Punctuated<syn::Expr, syn::Token![,]> =
                m.mac.parse_body_with(syn::punctuated::Punctuated::parse_terminated).ok()?;
            let mut out = String::new();
            for part in &parsed {
                match part {
                    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => out.push_str(&s.value()),
                    _ => return None, // a non-string-literal part — not a trivial literal concat
                }
            }
            (!out.trim().is_empty()).then_some(out)
        }
        _ => None,
    }
}

/// The single leaf identifier of a bare-path expression (`API_BASE`, `crate::foo::API_BASE` → "API_BASE"),
/// for looking a reference up in the crate-wide const-string index. `None` for anything that isn't a plain
/// path (a method call, an index, a literal, …). We key the const index by LEAF only — a module-qualified
/// reference and its declaration share the leaf, and a genuine leaf collision at worst resolves to another
/// const's LITERAL string, which still runs through the same sound host refinement (no fabrication: a
/// non-model literal stays bare Net).
pub(crate) fn path_leaf_ident(expr: &syn::Expr) -> Option<String> {
    if let syn::Expr::Path(p) = expr {
        if p.qself.is_none() {
            return p.path.segments.last().map(|s| s.ident.to_string());
        }
    }
    None
}

/// The `format!` argument shape that anchors a host to a `const`: a `format!(FMT, ARGS…)` whose format
/// string BEGINS with `{}` (the interpolated value is the URL PREFIX) and whose FIRST value arg is the
/// given expr. Returns that first value expr when the shape matches, so the caller can resolve it against
/// the const index. Returns `None` when the format string has ANY literal prefix before the first hole
/// (`format!("https://{}/x", h)` — the host is the LITERAL, not the arg; already captured elsewhere) or
/// the first hole isn't a bare positional `{}` — in either case the first arg is NOT the host prefix and
/// must NOT be resolved (soundness: only a leading-`{}` prefix makes the const the host anchor).
pub(crate) fn format_const_prefix_arg(
    m: &syn::Macro,
) -> Option<syn::Expr> {
    if !is_format_macro(m.path.segments.last()?.ident.to_string().as_str()) {
        return None;
    }
    let parsed: syn::punctuated::Punctuated<syn::Expr, syn::Token![,]> =
        m.parse_body_with(syn::punctuated::Punctuated::parse_terminated).ok()?;
    let mut it = parsed.iter();
    // The format string must be the FIRST token and a plain literal that starts with a bare `{}` hole.
    let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(fmt), .. }) = it.next()? else {
        return None;
    };
    let fmt = fmt.value();
    // Must LEAD with `{}` (not `{{`, not a literal prefix, not `{0}`/`{named}`): the first interpolated
    // value is the URL prefix. `{{` is an escaped brace, not a hole.
    if !fmt.starts_with("{}") {
        return None;
    }
    // Skip any leading NAMED args (`format!("{}", url = x)` is unusual, but a `name = expr` is not the
    // first POSITIONAL value); the first positional value arg is the `{}` prefix.
    it.find(|e| !matches!(e, syn::Expr::Assign(_))).cloned()
}

/// LITERAL-HEAD HOST EXTRACTION (SPEC §1 static-host): the host from a `format!(FMT, args…)` whose FORMAT
/// STRING literal already SPELLS OUT a complete authority BEFORE its first interpolation hole — the most
/// common real-world URL shape `format!("https://api.openai.com/v1/{}", path)`, where the host is fully
/// present in the literal and only the PATH is interpolated. Returns the host (`api.openai.com`, `:port`
/// stripped) ONLY when the static prefix — the text before the first `{}`/`{name}` hole — contains a
/// COMPLETE authority: a `<scheme>://<authority>/…` with a `/` AFTER the `://` and WITHIN the prefix. That
/// trailing `/` is the proof the authority is TERMINATED in the literal (no hole can have leaked into the
/// host). Returns `None` — leaving the call bare Net with the host masked, exactly as today — when:
///   • there is no `://` in the prefix, or no `/` after it (`format!("https://{}/v1/y", h)`,
///     `format!("https://api.{}.com/y", x)`, `format!("https://api.openai{}/v1", x)`,
///     `format!("https://api.openai.com:{}/v1", port)` — the authority is NOT terminated before a hole);
///   • the format string has no leading static text before the first hole (that is the const-anchored
///     `{}`-at-head case, resolved separately by `format_const_prefix_arg` — this helper defers to it).
/// NO FABRICATION: the returned host is a substring of the LITERAL format string, never a resolved value.
/// The host still runs through the caller's `is_model_host` refinement, so a non-model literal (a CDN)
/// captures the host but stays bare Net.
pub(crate) fn format_literal_head_host(m: &syn::Macro) -> Option<String> {
    if !is_format_macro(m.path.segments.last()?.ident.to_string().as_str()) {
        return None;
    }
    let parsed: syn::punctuated::Punctuated<syn::Expr, syn::Token![,]> =
        m.parse_body_with(syn::punctuated::Punctuated::parse_terminated).ok()?;
    let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(fmt), .. }) = parsed.iter().next()? else {
        return None;
    };
    literal_head_host(&fmt.value())
}

/// The host in a format-string's STATIC PREFIX — the text before its first interpolation hole — when that
/// prefix already contains a COMPLETE `<scheme>://<authority>/…` authority. Shared by the `format!` head
/// extraction; factored out so it is unit-testable in isolation. `{{`/`}}` are ESCAPED braces (literal
/// text, not holes); the first UNESCAPED `{` ends the static prefix.
pub(crate) fn literal_head_host(fmt: &str) -> Option<String> {
    // The static prefix = text up to the first UNESCAPED `{`. `{{` is a literal brace, so consume it and
    // keep going; a lone `{` opens a hole and terminates the prefix.
    let mut prefix = String::new();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next(); // an escaped `{{` → one literal `{`
                prefix.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next(); // an escaped `}}` → one literal `}`
                prefix.push('}');
            }
            '{' => break, // a real hole opens here — the static prefix ends
            _ => prefix.push(c),
        }
    }
    // The authority is complete ONLY when there is a `/` AFTER the `://` WITHIN the prefix — that `/`
    // proves the authority is terminated in the literal (no hole leaked into the host). Absent it, a hole
    // could sit inside the authority (`https://api.{}.com/`, `https://{}/`, `https://host:{}/`) → bail.
    let after_scheme = prefix.split_once("://")?.1;
    let authority = after_scheme.split_once('/')?.0;
    // Strip `:port` and any `user@` — the routable host, matching `host_part`. Reject an empty authority.
    let host = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    let host = host.split_once(':').map(|(h, _)| h).unwrap_or(host);
    (!host.trim().is_empty()).then(|| host.to_string())
}

/// SOUNDNESS R535 — THE VALUE POSITIONS OF A CONTROL-FLOW MERGE, as ONE authority for every resolver
/// that asks what an expression evaluates to.
///
/// A receiver spelled `(if c { a } else { b })`, `(match c { .. })`, `{ a }` or `unsafe { a }` matched
/// no arm in EITHER receiver resolver, so it resolved to nothing and its caller read ABSENT from
/// `functions[]` — a §4 purity claim over a body that spawns a process, with `deny Net` and `pure` both
/// exiting 0 on the minimal case. That is §F1 question 1 at the receiver position: the answer was read
/// from syntactic ADJACENCY (a `match` over expression shapes) where the question is a control-flow
/// MERGE. It lives here, not inside one resolver, because four resolvers ask this same question about
/// the same expression and this family's bugs recur wherever one question has two implementations
/// (R347, R380, R446, §G).
///
/// WHAT THE CALLER DOES WITH THE LIST IS THE CALLER'S RULE, and the two differ on purpose: in
/// well-typed Rust every branch of an `if`/`match` has ONE type, so a CONCRETE resolver may take any
/// branch that answers and must DECLINE when two answer differently (its resolver is then wrong about
/// at least one of them); a DISPATCH resolver unions the branches' leaves, the direction bounded CHA
/// already over-approximates in.
///
/// TWO REFUSALS, both about NAME SHADOWING, because the resolvers read `vars`/`trait_vars` by BARE NAME
/// and a branch can rebind one:
///   · a block containing a `let` contributes nothing — `({ let a = P; a }).go()` must not resolve the
///     OUTER `a`. (R101's arm in `resolve_elem_trait_leaves` refused any block with statements at all
///     for this reason; this is the same refusal keyed on the statement that can actually shadow.)
///   · a `match` arm whose pattern BINDS a name contributes nothing, and an `if let`'s then-branch
///     likewise — its `else` still counts, which is what makes `(if let Some(x) = o { x } else { b })`
///     resolve from `b` rather than guess.
/// `None` for everything else, including a LABELLED block and a `loop { break v }` — their value can
/// arrive at a `break`, which this does not walk. Measured ABSENT and left so, deliberately.
pub(crate) fn merge_value_exprs(expr: &syn::Expr) -> Option<Vec<&syn::Expr>> {
    match expr {
        syn::Expr::If(i) => {
            let mut out: Vec<&syn::Expr> = Vec::new();
            if !matches!(&*i.cond, syn::Expr::Let(_)) {
                if let Some(e) = block_tail_value(&i.then_branch) {
                    out.push(e);
                }
            }
            // The `else` is itself an expression — a block, or the next `if` of a chain. Handed back
            // whole, so the caller's own recursion walks it through THIS function again.
            if let Some((_, e)) = &i.else_branch {
                out.push(e);
            }
            (!out.is_empty()).then_some(out)
        }
        syn::Expr::Match(m) => {
            let out: Vec<&syn::Expr> = m
                .arms
                .iter()
                .filter(|a| !pat_binds_ident(&a.pat))
                .map(|a| &*a.body)
                .collect();
            (!out.is_empty()).then_some(out)
        }
        // A LABELLED block is excluded: `'l: { break 'l v; }` carries its value to the `break`.
        syn::Expr::Block(b) if b.label.is_none() => block_tail_value(&b.block).map(|e| vec![e]),
        syn::Expr::Unsafe(u) => block_tail_value(&u.block).map(|e| vec![e]),
        _ => None,
    }
}

/// SOUNDNESS R1155 — every expression a block (or, with `is_loop`, a `loop` body) can evaluate to: its tail (not for a
/// loop) and each `break` that targets it — a `break 'label v` with its label, or for a loop an unlabelled `break v`
/// not nested in an inner loop. `None` when a value names an identifier any pattern INSIDE the block binds (the
/// resolvers key on bare names, so it would be read as an outer binding), when a targeting `break` carries no value
/// or sits inside a macro (which this walk cannot see into), or when there is no value at all.
pub(crate) fn block_values<'b>(block: &'b syn::Block, label: Option<&str>, is_loop: bool) -> Option<Vec<&'b syn::Expr>> {
    use syn::visit::Visit;
    struct Bound(std::collections::HashSet<String>);
    impl<'ast> Visit<'ast> for Bound {
        fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
            self.0.insert(p.ident.to_string());
            syn::visit::visit_pat_ident(self, p);
        }
    }
    struct Brk<'b, 'l> {
        label: Option<&'l str>,
        is_loop: bool,
        depth: usize, // nested loops (an unlabelled break inside one targets it)
        out: Vec<&'b syn::Expr>,
        bad: bool,
    }
    impl<'b> Visit<'b> for Brk<'b, '_> {
        fn visit_expr_break(&mut self, e: &'b syn::ExprBreak) {
            let targets = match (&e.label, self.label) {
                (Some(l), Some(want)) => l.ident == want,
                (None, _) => self.is_loop && self.depth == 0,
                _ => false,
            };
            if targets {
                match &e.expr {
                    Some(v) => self.out.push(v),
                    None => self.bad = true,
                }
            }
            syn::visit::visit_expr_break(self, e);
        }
        fn visit_expr_loop(&mut self, e: &'b syn::ExprLoop) {
            self.depth += 1;
            syn::visit::visit_expr_loop(self, e);
            self.depth -= 1;
        }
        fn visit_expr_while(&mut self, e: &'b syn::ExprWhile) {
            self.depth += 1;
            syn::visit::visit_expr_while(self, e);
            self.depth -= 1;
        }
        fn visit_expr_for_loop(&mut self, e: &'b syn::ExprForLoop) {
            self.depth += 1;
            syn::visit::visit_expr_for_loop(self, e);
            self.depth -= 1;
        }
        fn visit_expr_closure(&mut self, _: &'b syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'b syn::ExprAsync) {}
        fn visit_item(&mut self, _: &'b syn::Item) {}
        fn visit_macro(&mut self, m: &'b syn::Macro) {
            // a `break` inside a macro's tokens is invisible to this walk
            fn has_break(ts: proc_macro2::TokenStream) -> bool {
                ts.into_iter().any(|t| match t {
                    proc_macro2::TokenTree::Ident(i) => i == "break",
                    proc_macro2::TokenTree::Group(g) => has_break(g.stream()),
                    _ => false,
                })
            }
            if has_break(m.tokens.clone()) {
                self.bad = true;
            }
        }
    }
    struct Names(std::collections::HashSet<String>);
    impl<'ast> Visit<'ast> for Names {
        fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
            if let Some(i) = p.path.get_ident() {
                self.0.insert(i.to_string());
            }
            syn::visit::visit_expr_path(self, p);
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            fn walk(ts: proc_macro2::TokenStream, out: &mut std::collections::HashSet<String>) {
                for t in ts {
                    match t {
                        proc_macro2::TokenTree::Ident(i) => {
                            out.insert(i.to_string());
                        }
                        proc_macro2::TokenTree::Group(g) => walk(g.stream(), out),
                        _ => {}
                    }
                }
            }
            walk(m.tokens.clone(), &mut self.0);
        }
    }
    let mut bound = Bound(Default::default());
    bound.visit_block(block);
    let mut brk = Brk { label, is_loop, depth: 0, out: Vec::new(), bad: false };
    brk.visit_block(block);
    if brk.bad {
        return None;
    }
    let mut vals = brk.out;
    if !is_loop {
        if let Some(syn::Stmt::Expr(e, None)) = block.stmts.last() {
            vals.push(e);
        }
    }
    if vals.is_empty() {
        return None;
    }
    for v in &vals {
        let mut n = Names(Default::default());
        n.visit_expr(v);
        if n.0.iter().any(|x| bound.0.contains(x)) {
            return None;
        }
    }
    Some(vals)
}

/// The expression a BLOCK evaluates to — its trailing expression with no semicolon — but only when no
/// statement in it is a `let`. See `merge_value_exprs` for why the `let` is the disqualifier: the
/// resolvers key on bare names, so a block-local binding would be read through as the outer one.
fn block_tail_value(b: &syn::Block) -> Option<&syn::Expr> {
    if b.stmts.iter().any(|s| matches!(s, syn::Stmt::Local(_))) {
        return None;
    }
    match b.stmts.last() {
        Some(syn::Stmt::Expr(e, None)) => Some(e),
        _ => None,
    }
}

/// Does this pattern bind ANY identifier? The shadow test `merge_value_exprs` uses on a `match` arm.
/// Deliberately coarse — a pattern that binds a name it does not use still disqualifies the arm — and
/// coarse in the direction that declines rather than resolves.
///
/// EXCEPT FOR ONE SHAPE, AND IT IS THE COMMON ONE. **syn parses a bare `None` as `Pat::Ident`**, not as
/// `Pat::Path` — measured, not assumed — so a first draft that answered `true` for every `Pat::Ident`
/// disqualified the `None` arm of `(match o { Some(x) => x, None => b }).go()` and left that receiver
/// resolving to nothing, which is the single most ordinary spelling of an optional receiver in Rust.
/// An UPPER-INITIAL ident with no subpattern and no `ref`/`mut` is a unit variant or a const, never a
/// binding (a binding spelled that way is `non_snake_case` and warns), so it cannot shadow anything.
/// This is the same Upper-initial convention `resolve_recv_type`'s unit-struct arm already uses. A
/// SCREAMING_SNAKE const is still treated as a binding here, which only declines.
pub(crate) fn pat_binds_ident(pat: &syn::Pat) -> bool {
    use syn::Pat;
    match pat {
        Pat::Ident(id) => {
            let unit_variant_or_const = id.subpat.is_none()
                && id.by_ref.is_none()
                && id.mutability.is_none()
                && id.ident.to_string().chars().next().is_some_and(|c| c.is_uppercase());
            !unit_variant_or_const
        }
        Pat::Reference(r) => pat_binds_ident(&r.pat),
        Pat::Paren(p) => pat_binds_ident(&p.pat),
        Pat::Type(t) => pat_binds_ident(&t.pat),
        Pat::Or(o) => o.cases.iter().any(pat_binds_ident),
        Pat::Tuple(t) => t.elems.iter().any(pat_binds_ident),
        Pat::TupleStruct(t) => t.elems.iter().any(pat_binds_ident),
        Pat::Slice(s) => s.elems.iter().any(pat_binds_ident),
        Pat::Struct(s) => !s.fields.is_empty(),
        _ => false,
    }
}

/// The bound identifier of a simple binding pattern: `c` / `mut c` / `&c` / `(c)` -> "c". `None` for a
/// destructuring/wildcard pattern (no single name to bind an element type to). Used for loop vars and
/// closure params.
pub(crate) fn single_pat_ident(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Ident(id) => Some(id.ident.to_string()),
        syn::Pat::Reference(r) => single_pat_ident(&r.pat),
        syn::Pat::Paren(p) => single_pat_ident(&p.pat),
        // `|c: T|` — a type-annotated closure param; the inner pattern carries the name.
        syn::Pat::Type(t) => single_pat_ident(&t.pat),
        _ => None,
    }
}

/// The (bound name, variant leaf) of a single-field tuple-variant pattern `Variant(x)` /
/// `Enum::Variant(x)` — generalises `some_ok_binding` beyond `Some`/`Ok` to ANY tuple-variant leaf (R77),
/// so a caller can look the leaf up in EITHER `EnumVariantIndex` (a plain payload type) or
/// `EnumVariantTraitIndex` (a `dyn`/`impl`/bounded-generic payload's dispatch leaves) without this parser
/// needing to know which. `None` when the pattern isn't a single-field tuple-struct with a single-ident
/// binding — a multi-field or destructuring payload has no single receiver to type, an honest
/// under-report. Peels a reference/paren wrapper first (`Some(Variant(x))`-style nesting is rare).
/// VEIN A — the ENUM segment a single-field tuple-variant pattern names (`Self` in `Self::Cmd(x)`, `E4`
/// in `E4::Cmd(x)`, the enum in `m::E4::Cmd(x)`); `None` for a bare `Cmd(x)`. Same peeling as
/// `tuple_variant_binding`.
pub(crate) fn tuple_variant_enum(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Reference(r) => tuple_variant_enum(&r.pat),
        syn::Pat::Paren(p) => tuple_variant_enum(&p.pat),
        syn::Pat::TupleStruct(ts) if ts.elems.len() == 1 => {
            let n = ts.path.segments.len();
            (n >= 2).then(|| ts.path.segments[n - 2].ident.to_string())
        }
        _ => None,
    }
}

pub(crate) fn tuple_variant_binding(pat: &syn::Pat) -> Option<(String, String)> {
    match pat {
        syn::Pat::Reference(r) => tuple_variant_binding(&r.pat),
        syn::Pat::Paren(p) => tuple_variant_binding(&p.pat),
        syn::Pat::TupleStruct(ts) if ts.elems.len() == 1 => {
            let name = single_pat_ident(ts.elems.first()?)?;
            let leaf = ts.path.segments.last()?.ident.to_string();
            Some((name, leaf))
        }
        _ => None,
    }
}

/// The (bound name, `"VariantLeaf::field"` composite key) pairs of a STRUCT-VARIANT pattern
/// (`Msg::CbField { f }`, `Msg::CbField { f: renamed }`, `Msg::CbField { f, .. }`, `Msg::Both { f, g }`)
/// — the struct-variant counterpart of `tuple_variant_binding`, generalised to MULTIPLE simultaneous
/// bindings since a struct-variant pattern can name several fields at once (R77 residual: no
/// struct-variant binder existed at all before this, for any payload type).
///
/// One pair per field the pattern actually binds to a single ident; a `..` rest is simply not iterated
/// (Rust's own partial-destructure semantics — the omitted fields bind nothing, an honest under-report
/// unchanged from before). A field bound to a non-single-ident sub-pattern (`Msg::CbField { f: (a, b) }`)
/// contributes nothing for that field — same discipline as `tuple_variant_binding`'s `None` result for a
/// multi-field/destructuring payload. `ref`/`@` bindings resolve through `single_pat_ident`, which reads
/// only the `Pat::Ident`'s own bound name, ignoring `by_ref`/`subpat`.
///
/// The composite key is deliberate reuse, not a new index: Rust identifiers never contain `::`, so
/// `"Leaf::field"` can never collide with a bare tuple-variant leaf already stored in
/// `EnumVariantIndex`/`EnumVariantTraitIndex` — see `enum_struct_variant_bindings` in `collector.rs` and
/// the matching Pass-A write site in `decls.rs`'s enum branch. Peels reference/paren wrappers first, like
/// `tuple_variant_binding`.
pub(crate) fn struct_variant_field_bindings(pat: &syn::Pat) -> Vec<(String, String)> {
    match pat {
        syn::Pat::Reference(r) => struct_variant_field_bindings(&r.pat),
        syn::Pat::Paren(p) => struct_variant_field_bindings(&p.pat),
        syn::Pat::Struct(ps) => {
            let Some(leaf) = ps.path.segments.last().map(|s| s.ident.to_string()) else {
                return Vec::new();
            };
            ps.fields
                .iter()
                .filter_map(|fp| {
                    let field = match &fp.member {
                        syn::Member::Named(id) => id.to_string(),
                        syn::Member::Unnamed(idx) => idx.index.to_string(),
                    };
                    single_pat_ident(&fp.pat).map(|name| (name, format!("{leaf}::{field}")))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// SOUNDNESS R946 — whether `pat` is std's `Some(x)`/`Ok(x)`: bare, or qualified through `Option`/`Result`
/// (`Option::Some`, `std::result::Result::Ok`). A LOCAL enum's variant that happens to be named `Some`/`Ok`
/// (`ArchivedRcWeak::Some(r)`) is not, and its payload type is the variant's, not the scrutinee's.
pub(crate) fn std_some_ok_pat(pat: &syn::Pat) -> bool {
    match pat {
        syn::Pat::Reference(r) => std_some_ok_pat(&r.pat),
        syn::Pat::Paren(p) => std_some_ok_pat(&p.pat),
        // An or-pattern of payload variants (`Bound::Included(v) | Bound::Excluded(v)`).
        syn::Pat::Or(o) => !o.cases.is_empty() && o.cases.iter().all(std_some_ok_pat),
        syn::Pat::TupleStruct(ts) => {
            let segs: Vec<String> = ts.path.segments.iter().map(|s| s.ident.to_string()).collect();
            match segs.as_slice() {
                [v] => v == "Some" || v == "Ok",
                [.., o, v] => {
                    let head_ok = segs[..segs.len() - 2]
                        .iter()
                        .all(|s| matches!(s.as_str(), "std" | "core" | "option" | "result" | "ops"));
                    head_ok
                        && ((o == "Option" && v == "Some")
                            || (o == "Result" && v == "Ok")
                            // R1034 residue — `std::ops::Bound`'s two payload variants, spelled through
                            // the enum (bare `Included` names nothing std exports).
                            || (o == "Bound" && (v == "Included" || v == "Excluded")))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// The single-ident binding of a `Some(x)` / `Ok(x)` pattern (the payload of an `if let`/`let-else`
/// unwrap of an `Option`/`Result`) — so `if let Some(d) = o { d.go() }` over an `Option<Box<dyn T>>`
/// types `d` for dispatch. `None` for any other pattern (a `None`/`Err` arm, a multi-field or
/// non-single-ident payload — an honest under-report). Peels reference/paren wrappers.
pub(crate) fn some_ok_binding(pat: &syn::Pat) -> Option<String> {
    // SOUNDNESS R946 (second fixture) — std's `Some`/`Ok` ONLY. This matched the LAST SEGMENT, so a local
    // enum's `W::Some(r)` was claimed as an Option payload and never reached the R77 enum-variant route:
    // `if let W::Some(r) = self { r.go() }` read the caller ABSENT (measured, before this change too), and
    // with R946's construction fallback `match self { W::Some(r) => r.go() }` typed `r` as `W` itself.
    if !std_some_ok_pat(pat) {
        return None;
    }
    match pat {
        syn::Pat::Reference(r) => some_ok_binding(&r.pat),
        syn::Pat::Paren(p) => some_ok_binding(&p.pat),
        syn::Pat::TupleStruct(ts) if ts.elems.len() == 1 => {
            let variant = ts.path.segments.last()?.ident.to_string();
            if matches!(variant.as_str(), "Some" | "Ok" | "Included" | "Excluded") {
                single_pat_ident(ts.elems.first()?)
            } else {
                None
            }
        }
        // Every case binds the SAME single name, or none is taken.
        syn::Pat::Or(o) => {
            let mut names = o.cases.iter().map(some_ok_binding);
            let first = names.next()??;
            names.all(|n| n.as_deref() == Some(first.as_str())).then_some(first)
        }
        _ => None,
    }
}

/// SOUNDNESS R1323 (rustagent-0415) — std's `Some(x)`/`Ok(x)` and nothing wider: the patterns whose payload is exactly
/// the value `.unwrap()` on the scrutinee yields. `Bound::Included`/`Excluded` (which `std_some_ok_pat` admits) are
/// not, so they are refused here.
pub(crate) fn some_ok_unwrap_pat(pat: &syn::Pat) -> bool {
    if !std_some_ok_pat(pat) {
        return false;
    }
    match pat {
        syn::Pat::Reference(r) => some_ok_unwrap_pat(&r.pat),
        syn::Pat::Paren(p) => some_ok_unwrap_pat(&p.pat),
        syn::Pat::Or(o) => o.cases.iter().all(some_ok_unwrap_pat),
        syn::Pat::TupleStruct(ts) => ts.path.segments.last().is_some_and(|s| s.ident == "Some" || s.ident == "Ok"),
        _ => false,
    }
}

/// SOUNDNESS R1323 (rustagent-0415) — an arm body that never yields a value to the enclosing expression: `return`,
/// `continue`, `break`, a `panic!`-family macro, or a block whose LAST statement is one of those. Conservative: anything
/// else (including a call to a `-> !` fn, which this cannot see) is a value arm, which only declines.
pub(crate) fn arm_body_diverges(e: &syn::Expr) -> bool {
    let mac_diverges = |m: &syn::Macro| {
        m.path.segments.last().is_some_and(|s| matches!(s.ident.to_string().as_str(), "panic" | "unreachable" | "todo" | "unimplemented"))
    };
    match e {
        syn::Expr::Return(_) | syn::Expr::Continue(_) | syn::Expr::Break(_) => true,
        syn::Expr::Paren(p) => arm_body_diverges(&p.expr),
        syn::Expr::Group(g) => arm_body_diverges(&g.expr),
        syn::Expr::Macro(m) => mac_diverges(&m.mac),
        syn::Expr::Block(b) if b.label.is_none() => match b.block.stmts.last() {
            Some(syn::Stmt::Expr(e, _)) => arm_body_diverges(e),
            Some(syn::Stmt::Macro(m)) => mac_diverges(&m.mac),
            _ => false,
        },
        _ => false,
    }
}

/// True if the item carries any `#[cfg(...)]` attribute (conditionally compiled).
pub(crate) fn has_cfg(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("cfg"))
}

/// True if a file stem names a CONVENTIONAL test-module file (`tests.rs`, `foo_tests.rs`, `foo_test.rs`).
///
/// R457 — this is a CANDIDATE filter, not a verdict. It used to be the whole rule, and `regex-cli`'s
/// `cmd/compile_test.rs` (the real source of that binary) was dropped for matching it. The verdict is
/// `decls::test_stem_file_is_test_module`, which goes and reads the declaring `mod`. Measured over 1,608
/// registry crates: 365 files match this stem and 17 of them are production source.
pub(crate) fn is_test_file_stem(stem: &str) -> bool {
    stem == "tests" || stem == "test" || stem.ends_with("_tests") || stem.ends_with("_test")
}

/// True if a crate-root-RELATIVE path is the Cargo BUILD SCRIPT — i.e. exactly `build.rs` at the root.
/// It runs at COMPILE time, never the crate's runtime behaviour, so it's skipped. A nested `src/build.rs`
/// is NOT the build script — it's an ordinary source module that merely shares the name (git2's
/// `src/build.rs` is `RepoBuilder`, the clone/fetch NETWORK surface) and must be scanned.
pub(crate) fn is_build_script(rel: &std::path::Path) -> bool {
    rel == std::path::Path::new("build.rs")
}

/// `test` is FALSE and every other predicate is UNKNOWN — the leaf rule that decides whether a cfg
/// predicate can hold in the non-test build the default scan describes. Fed to [`cfg_fold`].
///
/// Non-`test` leaves stay UNKNOWN on purpose, including `miri`, `doc` and `doctest`: they are not
/// decidable here, and the failure direction of guessing them false is a SILENT UNDER-REPORT, which is
/// the sin this rule exists to prevent (R122). `any(test, miri)` is therefore SCANNED — over-reporting
/// a genuinely test-only item is the affordable half of the trade. Feature predicates are likewise
/// unknown to this rule; `is_cfg_inactive` resolves those separately, against the same attrs.
fn cfg_leaf_test_off(m: &syn::meta::ParseNestedMeta) -> Option<bool> {
    // CONSUME a `= …` tail before returning. `parse_nested_meta` raises its error AFTER this callback
    // returns, and an unconsumed tail aborts the whole sibling iteration — so a leaf that ignores the
    // value silently truncates the predicate at the first name-value child, and `all(feature = "x",
    // test)` was read as NOT test-only purely because `test` was typed second. The `feature` leaf in
    // `cfg_eval` consumes it for the same reason; this one does not care what the value IS.
    //
    // Stepped over as raw token trees rather than `parse::<syn::Lit>()`: syn's negative-literal path
    // BUILDS a new literal token, and this AST may have been parsed on another thread — the fixture
    // `a_cfg_attribute_reparse_survives_the_ast_crossing_a_thread_boundary` (`feature = -1`) panics on
    // that, and it panicked here first. Moving the cursor touches no source map.
    if m.input.peek(syn::Token![=]) {
        let _ = m.input.parse::<syn::Token![=]>();
        while !m.input.is_empty() && !m.input.peek(syn::Token![,]) {
            if m.input.parse::<proc_macro2::TokenTree>().is_err() {
                break;
            }
        }
        return None;
    }
    if m.path.is_ident("test") { Some(false) } else { None }
}

/// The 3-valued (Kleene) fold over a `#[cfg(...)]` predicate tree: `not`/`all`/`any` to any depth, with
/// `leaf` deciding everything else. `Some(true)`/`Some(false)` are DEFINITE; `None` is "unresolvable",
/// and every caller must read `None` as *keep the item*.
///
/// ONE fold, two leaf rules ([`cfg_leaf_test_off`] and the feature rule in [`cfg_eval`]), because the
/// two used to be written out separately and DRIFTED: the `test` copy treated `any` and `all` alike,
/// so `#[cfg(any(test, feature = "x"))]` — production code whenever `x` is on — was classified test-only
/// and erased from the report (SOUNDNESS R122, a published cardinal sin). `any` and `all` differ, and
/// the only way they cannot drift apart again is for there to be one of them.
///
/// (a `parse_nested_meta` on a child may error on a non-meta tail; the error is swallowed exactly as
/// before, so a partially-parsed group folds over the children it did see.)
fn cfg_fold(m: &syn::meta::ParseNestedMeta,
            leaf: &dyn Fn(&syn::meta::ParseNestedMeta) -> Option<bool>) -> Option<bool> {
    if m.path.is_ident("not") {
        let mut inner: Option<bool> = None;
        let _ = m.parse_nested_meta(|n| { inner = cfg_fold(&n, leaf); Ok(()) });
        return inner.map(|b| !b);
    }
    if m.path.is_ident("all") {
        // false if ANY child false; true only if ALL true; else None.
        let (mut any_false, mut all_true, mut saw) = (false, true, false);
        let _ = m.parse_nested_meta(|n| { saw = true; match cfg_fold(&n, leaf) { Some(false) => any_false = true, Some(true) => {}, None => all_true = false }; Ok(()) });
        if any_false { return Some(false); }
        if saw && all_true { return Some(true); }
        return None;
    }
    if m.path.is_ident("any") {
        // true if ANY child true; false only if ALL false; else None.
        let (mut any_true, mut all_false, mut saw) = (false, true, false);
        let _ = m.parse_nested_meta(|n| { saw = true; match cfg_fold(&n, leaf) { Some(true) => any_true = true, Some(false) => {}, None => all_false = false }; Ok(()) });
        if any_true { return Some(true); }
        if saw && all_false { return Some(false); }
        return None;
    }
    leaf(m)
}

/// TEST-ONLY: `Some(false)` from folding the predicate with `test = false` — i.e. this `#[cfg(...)]`
/// CANNOT be satisfied in a non-test build, whatever the features and target are.
pub(crate) fn cfg_meta_is_test_only(m: &syn::meta::ParseNestedMeta) -> bool {
    cfg_fold(m, &cfg_leaf_test_off) == Some(false)
}

/// True if an item carries a `#[cfg(...)]` under which the item cannot exist in a NON-TEST build — a
/// test-only item the default scan skips, since its effects describe the crate's TESTS, not the crate.
///
/// `#[cfg(test)]` and `#[cfg(all(test, unix))]` are test-only. `#[cfg(not(test))]`,
/// `#[cfg(all(unix, not(test)))]` and — R122 — `#[cfg(any(test, feature = "x"))]` are NOT: the last one
/// compiles into an ordinary build whenever `x` is on, and `std`/`alloc`/`derive` usually are.
pub(crate) fn is_cfg_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg") && {
            let mut found = false;
            let _ = a.parse_nested_meta(|m| {
                if cfg_meta_is_test_only(&m) {
                    found = true;
                }
                Ok(())
            });
            found
        }
    })
}

/// SOUNDNESS R167 — a fn carrying a `#[test]`-FAMILY attribute is test-only, and this is not a policy
/// choice: **the function does not exist in a non-test build.** Measured with rustc, not argued — a
/// `#[test] pub fn bare_test_fn()` called from `main` in the same crate fails to compile with
/// `E0425: cannot find function 'bare_test_fn' in this scope`, and `#[bench]` fails the same way. The
/// builtin `test` macro strips the item outside `--test`, so nothing a consumer builds can reach its
/// effects. `is_cfg_test` answers only for `#[cfg(test)]`, so a `#[test] fn` written directly at module
/// scope — sqlx-postgres does this in `options/parse.rs` — was scanned as PRODUCTION and its
/// `['Env','Fs','Log']` FABRICATED into the crate's report (46 of R160's 2,621 added rows were this).
///
/// The match is deliberately TIGHT — the LAST path segment being exactly `test` or `bench` — because the
/// two error directions do not cost the same: excluding a PRODUCTION fn is a silent under-report, the
/// cardinal sin, while failing to exclude a harness fn is only the fabrication this closes. So `#[test]`,
/// `#[bench]`, `#[tokio::test]`, `#[async_std::test]` and `#[actix_rt::test]` are matched — all of them
/// expand to the builtin `test` and are stripped identically — and `#[test_case(..)]`, `#[rstest]`,
/// `#[quickcheck]` and every other third-party harness spelling is NOT: those keep their current
/// over-charge rather than risk the other direction. `#[should_panic]` needs no arm of its own; it only
/// ever accompanies `#[test]`.
///
/// Applied at the fn-emitting sites of `scan_items` AND the matching sites of `fn_locs`, which consume
/// positions in LOCKSTEP — one predicate, both walks, for the same reason `is_cfg_test` is one function
/// rather than two conditions (§G: the two walks must not answer one question two ways).
/// SOUNDNESS R167 — is this source file a NON-LIBRARY TARGET (`tests/`, `benches/`, `examples/`)?
///
/// This is the exact SCOPE of `is_test_attr_fn`'s justification, and it is load-bearing rather than
/// tidy. `is_test_attr_fn` is sound because rustc STRIPS a `#[test]` item outside `--test` — true of a
/// LIBRARY file, and FALSE of these three, which are only ever compiled as a test/bench/example binary,
/// harness included. Applying the skip to them anyway produced a gate flip in the cardinal direction,
/// measured on a two-file fixture and caught by this repo's own
/// `peek_scope_attribution_reaches_the_dispatching_caller_and_never_double_reports`: over a crate whose
/// `tests/it.rs` holds `#[test] fn direct_net() { TcpStream::connect("evil.example.com:80") }`,
/// `deny Net` went from exit **2** with the function named in `outOfScope` to exit **0** with
/// `outOfScope: []` — a clean pass over an integration test that really opens a socket. The ⟨0.29⟩ peek
/// exists precisely to look INTO excluded targets, so a rule premised on the ordinary build must not
/// reach it.
///
/// Keyed on the FIRST segment, taken from the file's path relative to the scan root — one authority, fed
/// from `rel` at both the `fn_locs` and `scan_items` call sites, because those two walks are consumed in
/// lockstep and a predicate they could answer differently would desynchronise every later `loc`.
///
/// The known FALSE NEGATIVE, named rather than folded in: a LIBRARY module that happens to be called
/// `tests` (`src/tests.rs`, or `src/tests/`) is read as non-library here, so a `#[test] fn` inside it
/// keeps its (fabricated) charge. That is the over-report direction. R457 is the standing warning about
/// deciding test-ness from a filename; this use of the filename can only ever FAIL TO EXCLUDE, never
/// exclude something real, which is the direction that warning asks for.
pub(crate) fn is_nonlib_target_file(rel: &str) -> bool {
    matches!(
        rel.split(['/', '\\']).next(),
        Some("tests" | "benches" | "examples")
    )
}

pub(crate) fn is_test_attr_fn(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        matches!(
            a.path().segments.last().map(|s| s.ident.to_string()).as_deref(),
            Some("test" | "bench")
        )
    })
}

/// The crate's CFG-FEATURE picture, from Cargo.toml `[features]`: `active` = the transitive closure of
/// `default` (features enabling features); `declared` = every feature name that appears. A
/// `#[cfg(feature = "X")]` is KNOWN-FALSE when X is declared but not active (compiled out under a default
/// build), KNOWN-TRUE when active, and UNKNOWN when X isn't declared (a dependent could enable it). Read
/// once per scan from a OnceLock; empty ⇒ no feature info ⇒ nothing is skipped (no behaviour change).
pub(crate) type FeatureSets = (std::collections::HashSet<String>, std::collections::HashSet<String>);

pub(crate) static CFG_FEATURES: std::sync::OnceLock<std::sync::RwLock<FeatureSets>> = std::sync::OnceLock::new();

pub(crate) fn cfg_cell() -> &'static std::sync::RwLock<FeatureSets> {
    CFG_FEATURES.get_or_init(|| std::sync::RwLock::new((Default::default(), Default::default())))
}

/// SOUNDNESS R1056 — the `{key}::{method}` tails of the crate's impls on a SLICE / ARRAY / TUPLE self type
/// (`[u8]::enc`, `[u8;_]::ar`, `(u8,u8)::pr`), installed once per `scan_one` before Pass B, which reads it
/// to type a receiver the collector otherwise leaves untyped (see `CallCollector::nonpath_recv_calls`).
/// Crate-wide on purpose, the same way `CFG_FEATURES` is: it is read deep inside the collector, and the
/// decl-index digest already folds `nonpath_receivers` in, so a warm Pass B cannot replay a stale answer.
pub(crate) static NONPATH_RECV_TAILS: std::sync::OnceLock<std::sync::RwLock<std::collections::HashSet<String>>> =
    std::sync::OnceLock::new();

pub(crate) fn nonpath_recv_cell() -> &'static std::sync::RwLock<std::collections::HashSet<String>> {
    NONPATH_RECV_TAILS.get_or_init(|| std::sync::RwLock::new(Default::default()))
}

/// SOUNDNESS R1056 (residual) — the std wrapper a typed receiver AUTODEREFS through to a non-path impl's
/// referent: `Vec<T>` → `[T]`, `String` → `str`. `None` for anything else, and for a bare `Vec` / `String`
/// the scope rebinds (`use x::Vec`), which is not std's.
pub(crate) fn std_deref_owner(ty: &str, uses: &HashMap<String, String>) -> Option<&'static str> {
    match ty {
        "Vec" if !uses.contains_key("Vec") => Some("Vec"),
        "String" if !uses.contains_key("String") => Some("String"),
        "std::vec::Vec" | "alloc::vec::Vec" => Some("Vec"),
        "std::string::String" | "alloc::string::String" => Some("String"),
        _ => None,
    }
}

/// SOUNDNESS R1056 (residual) — the `NONPATH_RECV_TAILS` entry recording that this crate's own `impl Tr for
/// Vec<..>` / `for String` writes member `m` (`*`: a block whose members cannot be read). Such a member
/// wins method lookup at the wrapper's own step, before the deref to `[T]` / `str` is tried. `\u{1}` cannot
/// begin a `{key}::{method}` tail, so the two kinds of entry never collide.
pub(crate) fn deref_owner_marker(owner: &str, m: &str) -> String {
    format!("\u{1}{owner}::{m}")
}

/// SOUNDNESS R1056 (residual) — what a `Vec<T>` receiver finds at its OWN autoderef steps (`Vec<T>`,
/// `&Vec<T>`, `&mut Vec<T>`) before it reaches `[T]`: `Vec`'s inherent methods and the methods of the std
/// traits `Vec` implements. A DENYLIST over a resolution (see `CallCollector::nonpath_recv_calls`).
pub(crate) const VEC_SURFACE: &[&str] = &[
    "new", "with_capacity", "capacity", "reserve", "reserve_exact", "try_reserve", "try_reserve_exact",
    "shrink_to_fit", "shrink_to", "into_boxed_slice", "truncate", "as_slice", "as_mut_slice", "as_ptr",
    "as_mut_ptr", "set_len", "swap_remove", "insert", "remove", "retain", "retain_mut", "dedup_by_key",
    "dedup_by", "dedup", "push", "pop", "pop_if", "append", "drain", "clear", "len", "is_empty", "split_off",
    "resize_with", "resize", "leak", "spare_capacity_mut", "extend_from_slice", "extend_from_within",
    "splice", "extract_if", "into_raw_parts", "allocator", "push_within_capacity", "into_flattened",
    "into_parts", "as_non_null",
    // std traits implemented for `Vec<T>`
    "clone", "clone_from", "extend", "extend_one", "extend_reserve", "into_iter", "deref", "deref_mut",
    "as_ref", "as_mut", "borrow", "borrow_mut", "hash", "eq", "ne", "cmp", "partial_cmp", "lt", "le", "gt",
    "ge", "max", "min", "clamp", "fmt", "index", "index_mut", "drop", "into", "try_into", "to_owned",
    "clone_into", "write", "write_all", "write_vectored", "write_fmt", "flush", "by_ref", "type_id",
    "is_write_vectored", "write_all_vectored", "from_iter", "default",
];

/// SOUNDNESS R1056 (residual) — what a `String` receiver finds before `str`'s trait impls: `String`'s inherent
/// methods, the std traits it implements, and `str`'s own INHERENT surface (which wins at the deref step,
/// as it does for a direct `&str` receiver). A DENYLIST over a resolution.
pub(crate) const STR_SURFACE: &[&str] = &[
    // String inherent
    "new", "with_capacity", "from_utf8", "from_utf8_lossy", "from_utf16", "into_bytes", "as_str",
    "as_mut_str", "push_str", "extend_from_within", "capacity", "reserve", "reserve_exact", "try_reserve",
    "try_reserve_exact", "shrink_to_fit", "shrink_to", "push", "as_bytes", "truncate", "pop", "remove",
    "retain", "insert", "insert_str", "as_mut_vec", "len", "is_empty", "split_off", "clear", "drain",
    "replace_range", "into_boxed_str", "leak", "into_chars",
    // std traits implemented for `String`
    "clone", "clone_from", "extend", "extend_one", "extend_reserve", "deref", "deref_mut", "as_ref",
    "as_mut", "borrow", "borrow_mut", "hash", "eq", "ne", "cmp", "partial_cmp", "lt", "le", "gt", "ge", "max",
    "min", "clamp", "fmt", "index", "index_mut", "drop", "into", "try_into", "to_owned", "clone_into",
    "to_string", "write_str", "write_char", "write_fmt", "add", "add_assign", "type_id", "from_iter",
    "default", "from_str", "into_iter",
    // str inherent
    "is_char_boundary", "as_bytes_mut", "as_ptr", "as_mut_ptr", "get", "get_mut", "get_unchecked",
    "get_unchecked_mut", "slice_unchecked", "split_at", "split_at_mut", "split_at_checked", "chars",
    "char_indices", "bytes", "split_whitespace", "split_ascii_whitespace", "lines", "lines_any",
    "encode_utf16", "contains", "starts_with", "ends_with", "find", "rfind", "split", "split_inclusive",
    "rsplit", "split_terminator", "rsplit_terminator", "splitn", "rsplitn", "split_once", "rsplit_once",
    "matches", "rmatches", "match_indices", "rmatch_indices", "trim", "trim_start", "trim_end", "trim_left",
    "trim_right", "trim_matches", "trim_start_matches", "strip_prefix", "strip_suffix", "trim_end_matches",
    "trim_left_matches", "trim_right_matches", "parse", "is_ascii", "eq_ignore_ascii_case",
    "make_ascii_uppercase", "make_ascii_lowercase", "trim_ascii", "trim_ascii_start", "trim_ascii_end",
    "escape_debug", "escape_default", "escape_unicode", "replace", "replacen", "to_lowercase",
    "to_uppercase", "into_string", "repeat", "to_ascii_uppercase", "to_ascii_lowercase", "floor_char_boundary",
    "ceil_char_boundary", "char_count",
];

/// Install the active/declared feature sets for the crate about to be scanned (called once per `scan_one`,
/// which runs sequentially per workspace member, before its parallel Pass B reads them).
pub(crate) fn set_cfg_features(f: FeatureSets) {
    *cfg_cell().write().unwrap() = f;
}

/// A snapshot of the active feature set, sorted — folded into the decl-index digest so the Pass-B cache
/// invalidates if the crate's enabled features change.
pub(crate) fn active_features_sorted() -> Vec<String> {
    let mut v: Vec<String> = cfg_cell().read().unwrap().0.iter().cloned().collect();
    v.sort();
    v
}

/// Pull every double-quoted token out of `s` into `out` (a manifest array's string entries).
pub(crate) fn push_quoted(s: &str, out: &mut Vec<String>) {
    let mut rest = s;
    while let Some(i) = rest.find('"') {
        rest = &rest[i + 1..];
        if let Some(j) = rest.find('"') {
            out.push(rest[..j].to_string());
            rest = &rest[j + 1..];
        } else {
            break;
        }
    }
}

/// Parse a Cargo.toml's `[features]` → (active, declared). `active` = closure of `default` over LOCAL feature
/// names (entries that are themselves feature keys); `dep:`/`?`/`crate/feat` entries enable dependencies,
/// not local features, so they don't expand the active SET (but they ARE recorded as declared if they name
/// a key). Line-based (no toml dep), tolerating multi-line arrays via bracket-depth tracking.
///
/// PURE — takes the manifest TEXT, not a path: the filesystem read is the caller's (the scan I/O layer),
/// so this syntax-analysis pass stays effect-free (candor's own `deny Fs lang` fix, dogfooded 2026-07-11).
/// An absent manifest is the caller's empty string → no `[features]` section → empty sets, as before.
pub(crate) fn parse_features(cargo_toml: &str) -> (std::collections::HashSet<String>, std::collections::HashSet<String>) {
    use std::collections::{HashMap, HashSet};
    let mut feats: HashMap<String, Vec<String>> = HashMap::new();
    let mut in_features = false;
    let mut cur: Option<(String, Vec<String>)> = None; // (key, accumulating entries) for an open `[ … ]`
    for line in cargo_toml.lines() {
        if let Some((k, vals)) = cur.as_mut() {
            push_quoted(line, vals);
            if line.contains(']') {
                feats.insert(std::mem::take(k), std::mem::take(vals));
                cur = None;
            }
            continue;
        }
        let t = line.trim();
        if let Some(sec) = toml_section(line) {
            in_features = sec == "features";
            continue;
        }
        if !in_features || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(eq) = t.find('=') {
            let key = t[..eq].trim().trim_matches('"').to_string();
            let rhs = t[eq + 1..].trim();
            if let Some(arr) = rhs.strip_prefix('[') {
                let mut vals = Vec::new();
                push_quoted(arr, &mut vals);
                if rhs.contains(']') {
                    feats.insert(key, vals); // single-line array
                } else {
                    cur = Some((key, vals)); // multi-line — keep accumulating
                }
            }
        }
    }
    let declared: HashSet<String> = feats.keys().cloned().collect();
    // active = transitive closure of `default` over entries that are themselves local feature keys.
    let mut active: HashSet<String> = HashSet::new();
    let mut stack: Vec<String> = feats.get("default").cloned().unwrap_or_default();
    while let Some(f) = stack.pop() {
        // a `dep:x` / `x/y` / `x?/y` entry enables a dependency, not a local feature — ignore for the SET.
        if f.contains(':') || f.contains('/') {
            continue;
        }
        if active.insert(f.clone()) {
            if let Some(next) = feats.get(&f) {
                stack.extend(next.iter().cloned());
            }
        }
    }
    (active, declared)
}

/// 3-valued cfg evaluation under the active feature set: `Some(true)` definitely compiled, `Some(false)`
/// definitely compiled OUT, `None` unknown (a predicate we can't resolve — target_os, an undeclared
/// feature, `test` left to is_cfg_test). Only `Some(false)` lets a caller SKIP. Conservative throughout:
/// anything unrecognised is `None` (kept). `feature = "X"`: active⇒true, declared-but-inactive⇒false,
/// undeclared⇒None. `not/all/any` fold with Kleene logic.
pub(crate) fn cfg_eval(m: &syn::meta::ParseNestedMeta, active: &std::collections::HashSet<String>,
            declared: &std::collections::HashSet<String>) -> Option<bool> {
    // Same `not`/`all`/`any` Kleene fold as the test-only rule (see `cfg_fold`); only the LEAF differs.
    cfg_fold(m, &|n| {
        if n.path.is_ident("feature") {
            // `feature = "X"` → active⇒Some(true), declared-but-inactive⇒Some(false), undeclared⇒None.
            let v = n.value().ok().and_then(|v| v.parse::<syn::LitStr>().ok());
            return v.and_then(|lit| {
                let name = lit.value();
                if active.contains(&name) {
                    Some(true)
                } else if declared.contains(&name) {
                    Some(false)
                } else {
                    None
                }
            });
        }
        None // target_os/unix/windows/test/… — unknown to a default-feature scan; keep the item.
    })
}

thread_local! {
    /// SOUNDNESS R977 — how many enclosing items/modules of the code being walked are themselves
    /// compiled OUT of the default build. Non-zero ⇒ `is_cfg_inactive` answers `false`. See `CfgOffScope`.
    static CFG_OFF_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// SOUNDNESS R977 — THE DEFAULT-BUILD FILTER HAS NO MEANING INSIDE CODE THE DEFAULT BUILD DOES NOT HAVE.
///
/// `is_cfg_inactive` drops a `use` (`use_item_applies`) or a statement (`stmt_cfg_inactive`) whose
/// `#[cfg(feature = "x")]` is declared-but-inactive, on the argument that its effects "are not the crate's
/// default behaviour". ITEMS are never dropped that way — a `#[cfg(feature = "aio")] mod aio;` or a
/// `#[cfg(feature = "outer")] fn` is scanned and reported. So inside such an item the engine described a
/// build that cannot exist: the item ON, and every nested feature arm OFF. redis 0.27.6:
///
///     #[cfg(feature = "aio")] pub mod aio;                       // lib.rs — not default, still scanned
///     #[cfg(feature = "tokio-comp")] use ::tokio::net::lookup_host;      // aio/connection.rs
///     async fn get_socket_addrs(..) {
///         #[cfg(feature = "tokio-comp")] let socket_addrs = lookup_host((host, port)).await?;
///         #[cfg(all(not(feature = "tokio-comp"), feature = "async-std-comp"))]
///         let socket_addrs = (host, port).to_socket_addrs().await?;
///
/// Both arms were dropped, so `get_socket_addrs` — which resolves a host name in EVERY build that compiles
/// it — read PURE (ABSENT, `deny Net` 0), and with it `connect_simple` and `ClusterClientBuilder::open`.
/// v0.39.3 hid the silence behind an unrelated `ambiguous:same-name` `Unknown` that ⟨0.40⟩ vein A resolved.
///
/// Inside an item whose own cfg is known-false, every feature is a free variable of the build being
/// described, so a nested feature cfg is UNDECIDABLE, exactly as `unix`/`windows` are — and the engine's
/// rule for an undecidable cfg is to keep every arm (the union; R287/R369). Entering such an item opens a
/// scope in which `is_cfg_inactive` answers `false`. Outside one, nothing changes: the default-build filter
/// keeps its R140 / winnow meaning for code that really is in the default build.
///
/// A thread-local depth rather than a parameter: `is_cfg_inactive` is reached from five call sites in
/// three passes, and threading a flag through every one is the shape that left R373's sixth and seventh
/// site unasked. Every walk that can enter an item is single-threaded per file (Pass A in the merge loop,
/// Pass B in its sequential loop), and the guard is RAII, so an unwind out of `catch_unwind` restores it.
pub(crate) struct CfgOffScope(bool);

/// SOUNDNESS R982 — the key prefix under which a module's FEATURE-INACTIVE `use` bindings are kept beside
/// the active ones (`collect_item_uses`), consulted by `expand` only inside a `CfgOffScope`. `\u{5}` cannot
/// appear in a Rust path.
pub(crate) const CFG_OFF_USE_PREFIX: &str = "\u{5}";

/// Is a `CfgOffScope` open on this thread (and the R982 fallback not suppressed)?
pub(crate) fn cfg_off_active() -> bool {
    CFG_OFF_DEPTH.with(|c| c.get() > 0) && !NO_OFF_FALLBACK.with(|c| c.get())
}

thread_local! {
    static NO_OFF_FALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `expand_noanchor` without R982's inactive-`use` fallback — for a MACRO name, whose other definitions
/// are `macro_rules!` items (not `use`s) the fallback cannot see: taking the inactive `use` arm alone
/// replaced sea-orm's `debug_print!` twin set (a `log::debug` arm and a local no-op arm) with one arm and
/// withdrew the `ambiguous:same-name macro_rules!` disclosure (measured).
pub(crate) fn expand_noanchor_macro(path: &str, uses: &HashMap<String, String>) -> String {
    NO_OFF_FALLBACK.with(|c| c.set(true));
    let r = expand_noanchor(path, uses);
    NO_OFF_FALLBACK.with(|c| c.set(false));
    r
}

/// `CANDOR_R977_DEBUG` set? Read once — the R977/R978 reach markers sit on hot paths.
pub(crate) fn reach_debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| candor_report::env::trace("CANDOR_R977_DEBUG"))
}

impl CfgOffScope {
    /// Open a scope iff `attrs` carry a cfg that is KNOWN-FALSE in the default build. Inside an already
    /// open scope `is_cfg_inactive` answers `false`, so nesting opens nothing — which is right: the outer
    /// scope already suspended the filter.
    pub(crate) fn enter_if(attrs: &[syn::Attribute]) -> Self {
        let on = is_cfg_inactive(attrs);
        if on && reach_debug() {
            eprintln!("R977ITEM"); // §E1 reach, `CANDOR_R977_DEBUG=1` — an item-level scope opened
        }
        Self::enter(on)
    }
    /// Open a scope iff `on` — the FILE-level entry, where the evidence is the declaring `mod`'s cfg (or
    /// an ancestor's), found by `decls::file_module_cfg_off`.
    pub(crate) fn enter(on: bool) -> Self {
        if on {
            CFG_OFF_DEPTH.with(|c| c.set(c.get() + 1));
        }
        CfgOffScope(on)
    }
}

impl Drop for CfgOffScope {
    fn drop(&mut self) {
        if self.0 {
            CFG_OFF_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
}

/// True if an item/stmt's `#[cfg(...)]` is KNOWN-FALSE under the active feature set (compiled out, so its
/// effects are not the crate's default behaviour). Multiple cfg attrs are AND-ed (any false ⇒ skip).
/// Always `false` inside a `CfgOffScope` (SOUNDNESS R977).
pub(crate) fn is_cfg_inactive(attrs: &[syn::Attribute]) -> bool {
    if !attrs.iter().any(|a| a.path().is_ident("cfg")) {
        return false; // fast path: no cfg attrs (the overwhelming majority of items/stmts)
    }
    if CFG_OFF_DEPTH.with(|c| c.get()) > 0 {
        return false; // R977 — inside an item the default build does not have: every arm is kept
    }
    let guard = cfg_cell().read().unwrap();
    let (active, declared) = &*guard;
    if declared.is_empty() {
        return false; // no [features] info — never skip
    }
    attrs.iter().any(|a| {
        a.path().is_ident("cfg") && {
            let mut verdict: Option<bool> = None;
            let _ = a.parse_nested_meta(|m| { verdict = cfg_eval(&m, active, declared); Ok(()) });
            verdict == Some(false)
        }
    })
}

/// The outer attributes of an expression that can appear in STATEMENT position carrying a `#[cfg(...)]`
/// (e.g. `#[cfg(feature="debug")] { … }`). Variants that can't front a cfg in a body return `&[]`.
pub(crate) fn expr_attrs(e: &syn::Expr) -> &[syn::Attribute] {
    match e {
        syn::Expr::Block(x) => &x.attrs,
        syn::Expr::If(x) => &x.attrs,
        syn::Expr::Match(x) => &x.attrs,
        syn::Expr::Unsafe(x) => &x.attrs,
        syn::Expr::ForLoop(x) => &x.attrs,
        syn::Expr::While(x) => &x.attrs,
        syn::Expr::Loop(x) => &x.attrs,
        syn::Expr::Call(x) => &x.attrs,
        syn::Expr::MethodCall(x) => &x.attrs,
        syn::Expr::Macro(x) => &x.attrs,
        syn::Expr::Async(x) => &x.attrs,
        syn::Expr::Const(x) => &x.attrs,
        _ => &[],
    }
}

/// True if a statement is compiled out under the active feature set — a `#[cfg(feature="X")]`-gated block
/// or stmt whose effects are NOT the crate's default behaviour, so the call-collector must not walk into it
/// (winnow's `trace_result` reaches `std::env::var("COLUMNS")` only through a `#[cfg(feature="debug")]` block).
pub(crate) fn stmt_cfg_inactive(stmt: &syn::Stmt) -> bool {
    match stmt {
        syn::Stmt::Local(l) => is_cfg_inactive(&l.attrs),
        syn::Stmt::Macro(m) => is_cfg_inactive(&m.attrs),
        syn::Stmt::Expr(e, _) => is_cfg_inactive(expr_attrs(e)),
        syn::Stmt::Item(_) => false, // a local item carries its own effects, not the enclosing fn's
    }
}

/// SOUNDNESS R1034 — the key an impl's methods are filed under, NARROWED to the defect: a non-path self type
/// keeps the module-level qual it always had (`{modpath}::{m}`) UNLESS that qual is a free fn this module
/// declares — the merge R1034 is. Keying every non-path impl (the first cut) renamed thousands of units and
/// moved CHA fan-outs past their cap (jni lost `Log` on 34 rows to a `dispatch:` hedge, bstr/bumpalo traded
/// hedges for resolutions); keying only the colliding ones changes exactly the units that were wrong.
pub(crate) fn impl_key_avoiding_free_fns(
    im: &syn::ItemImpl,
    items: &[syn::Item],
    uses: &HashMap<String, String>,
) -> Option<String> {
    if let Some(t) = impl_type_name(&im.self_ty) {
        return Some(t);
    }
    // SOUNDNESS R1131 — an OPERATOR impl on a reference to a nominal type is keyed `&Name` too, whether or not
    // its method collides with a free fn (see `operator_ref_self`).
    if let Some((_, referent)) = operator_ref_self(im, uses) {
        // SOUNDNESS R1162 — `impl_unit_type_name` answers a reference to a primitive with the bare primitive (`u16`),
        // which would merge the `&u16` impl into a by-value `impl Rem<X> for u16`'s unit; the R1131 scheme is `&Name`.
        if crate::model::PRIMITIVE_LEAVES.contains(&referent.as_str()) {
            return Some(format!("&{referent}"));
        }
        return impl_unit_type_name(&im.self_ty, &im.generics);
    }
    let methods: Vec<String> = im
        .items
        .iter()
        .filter_map(|ii| match ii {
            syn::ImplItem::Fn(m) => Some(m.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    let collides = items.iter().any(|it| matches!(it, syn::Item::Fn(f) if methods.contains(&f.sig.ident.to_string())));
    if collides {
        if candor_report::env::trace("CANDOR_R1034_INSTR") {
            eprintln!("R1034KEY\t{}", methods.join(","));
        }
        impl_unit_type_name(&im.self_ty, &im.generics)
    } else {
        None
    }
}

/// SOUNDNESS R1034 — the type KEY an impl block's methods are filed under, for the unit qual and the CHA
/// edge. `impl_type_name` answers only a PATH self type, so `impl Encode for &'a [u8]` / `&'a str` had no
/// key and its `encode` was filed as the FREE fn `encode::encode` — the same qual as wasm-bindgen-backend's
/// `pub fn encode(program)`, which reads the environment and the filesystem. The two bodies merged into one
/// unit (three rows at the free fn's location) and every `Encode::encode` dispatch charged Env/Fs, while a
/// real `impl Encode for &str` that writes a file was reached by no call at all.
///
/// A non-path self type now gets a key no identifier can spell and no free fn can share: a reference to a
/// primitive/`str`/slice keys as its referent (`&str` → `str`, so `s.encode()` on a `&str` — typed `str` —
/// reaches it), a reference to a nominal type as `&Name` (never `Name`, which would collide with `impl Tr
/// for Name`, the `IntoIterator for &Coll` + `for Coll` pair), a slice/array as `[T]`, a tuple as `(A,B)`.
/// A self type built from the impl's OWN parameters (`&W`, `(C, M)`) is keyed the same way (`&W`, `(C,M)`), as a
/// blanket `impl<T> Tr for T` already is (`T::m`): jni's `impl<C, M> Desc for (C, M)` performs effects of its
/// own (`Log`), and it reached the CHA only by colliding with the `&str` impl's free-fn qual — keying the
/// `&str` impl alone dropped it (measured: 34 jni rows lost `Log`).
pub(crate) fn impl_unit_type_name(ty: &syn::Type, generics: &syn::Generics) -> Option<String> {
    if let Some(t) = impl_type_name(ty) {
        return Some(t);
    }
    let own = |id: &syn::Ident| generics.type_params().any(|tp| tp.ident == *id);
    fn prim(n: &str) -> bool {
        matches!(n, "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64" | "i128"
            | "isize" | "f32" | "f64" | "bool" | "char" | "str")
    }
    fn elem(t: &syn::Type, own: &dyn Fn(&syn::Ident) -> bool) -> Option<String> {
        match t {
            syn::Type::Paren(p) => elem(&p.elem, own),
            syn::Type::Group(g) => elem(&g.elem, own),
            syn::Type::Path(p) if p.qself.is_none() => {
                let seg = p.path.segments.last()?;
                let _ = own(&seg.ident);
                Some(seg.ident.to_string())
            }
            syn::Type::Slice(s) => elem(&s.elem, own).map(|e| format!("[{e}]")),
            syn::Type::Array(a) => elem(&a.elem, own).map(|e| format!("[{e};_]")),
            syn::Type::Tuple(t) if !t.elems.is_empty() => {
                let parts: Option<Vec<String>> = t.elems.iter().map(|e| elem(e, own)).collect();
                parts.map(|v| format!("({})", v.join(",")))
            }
            syn::Type::Reference(r) => elem(&r.elem, own).map(|e| format!("&{e}")),
            _ => None,
        }
    }
    match ty {
        syn::Type::Reference(r) => {
            let inner = elem(&r.elem, &own)?;
            let bare = inner.trim_start_matches('&');
            if inner.starts_with('[') || prim(bare) && !inner.starts_with('&') {
                Some(inner)
            } else {
                Some(format!("&{inner}"))
            }
        }
        _ => elem(ty, &own),
    }
}

/// The operator traits whose method an operator expression runs (`binop_trait`, plus unary `-`/`!`).
pub(crate) const OPERATOR_TRAITS: &[&str] = &[
    "PartialEq", "PartialOrd", "Add", "Sub", "Mul", "Div", "Rem", "BitAnd", "BitOr", "BitXor", "Shl", "Shr", "Neg", "Not",
    // SOUNDNESS R1177 — the compound-assignment family (`binop_trait`).
    "AddAssign", "SubAssign", "MulAssign", "DivAssign", "RemAssign", "BitAndAssign", "BitOrAssign", "BitXorAssign",
    "ShlAssign", "ShrAssign",
];

/// SOUNDNESS R1177 — the compound-assignment operator traits (a subset of `OPERATOR_TRAITS`).
pub(crate) fn is_assign_operator_trait(tr: &str) -> bool {
    tr.ends_with("Assign") && OPERATOR_TRAITS.contains(&tr)
}

/// SOUNDNESS R1131 — `impl Rem<&B> for &B` (and `&'a B`, `&mut B`): an OPERATOR trait implemented for a
/// REFERENCE to a nominal type the crate names. Returns `(trait leaf as written, the referent's leaf)`.
///
/// `impl_type_name` answers only a path self type, so such an impl's methods were filed under the bare
/// module-level qual (`rem`), and `a % b` over `a: &B` — typed `B`, references collapsed — edged to `B::rem`
/// (a by-value impl, or nothing). EXECUTED: the reference impl's write runs and the caller read ABSENT
/// (num-bigint writes all its arithmetic this way). Keyed `&B` by R1034's existing scheme (`&Name`, never
/// `Name`, which would merge it into the by-value impl's unit), and reached ADDITIVELY from the operator
/// site (`model::impl_ref_self_key`): the edge to `B::op` is kept, so a value that is not a reference still
/// reaches the by-value body. A self type built from the impl's OWN parameter (`impl<T> Add for &T`) is a
/// forwarder, not this, and keeps its old key.
///
/// SOUNDNESS R1142 — the trait is recognised by its WRITTEN leaf or by the leaf the module's `use` map resolves
/// it to (`impl_trait_leaf`, the resolution Pass A already files the `&Name` return key under): `use std::ops::Add
/// as Plus; impl Plus<&T2> for &T2` is the `&T2 + &T2` impl, and reading only `Plus` left it bare-keyed, so
/// `x.0 + y.0` reached neither it nor (the by-value `T2::add` being claimed) the referent fallback — ABSENT over
/// a write (auditagent-v051/fxv `v2`, EXECUTED). Either spelling suffices, so no impl recognised before stops
/// being recognised: the change only re-keys impls the written-leaf test missed.
pub(crate) fn operator_ref_self(im: &syn::ItemImpl, uses: &HashMap<String, String>) -> Option<(String, String)> {
    let (None, tr, _) = im.trait_.as_ref()? else { return None };
    let tr_leaf = tr.segments.last()?.ident.to_string();
    if !OPERATOR_TRAITS.contains(&tr_leaf.as_str())
        && !impl_trait_leaf(tr, uses).is_some_and(|l| OPERATOR_TRAITS.contains(&l.as_str()))
    {
        return None;
    }
    let syn::Type::Reference(r) = &*im.self_ty else { return None };
    let syn::Type::Path(p) = &*r.elem else { return None };
    if p.qself.is_some() {
        return None;
    }
    let leaf = p.path.segments.last()?.ident.to_string();
    if p.path.segments.len() == 1 && im.generics.type_params().any(|t| t.ident == leaf) {
        return None;
    }
    // SOUNDNESS R1162 — a HAND-WRITTEN impl on a reference to a PRIMITIVE (`impl Rem<&D> for &u16`) is the same shape:
    // its unit was the bare module-level `rem`, which no operator site names, so `a % d` over `a: &u16` read ABSENT
    // over its executed write. It is keyed `&u16::rem` like a nominal referent. A MACRO-MADE one (`MBE_PRIM_ATTR`) is
    // not: R1157 gives it its own `<prim>::<mbe>::m` unit and discloses at the operator site instead.
    if p.path.segments.len() == 1
        && matches!(p.path.segments[0].arguments, syn::PathArguments::None)
        && crate::model::PRIMITIVE_LEAVES.contains(&leaf.as_str())
    {
        let mbe = im.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_PRIM_ATTR));
        return (!mbe).then_some((tr_leaf, leaf));
    }
    if is_non_nominal_type(&r.elem) {
        return None;
    }
    Some((tr_leaf, leaf))
}

pub(crate) fn impl_type_name(ty: &syn::Type) -> Option<String> {
    if let syn::Type::Path(p) = ty {
        return p.path.segments.last().map(|s| s.ident.to_string());
    }
    None
}

/// SOUNDNESS R1832 — what `Self` names inside an impl, for the `use` map's `SELF_KEY` (R160, R175).
///
/// R160 bound `Self` to `expand(<the self type's LEAF>)`. That is the written type only when the leaf is how the
/// module names it (`use dep::d::Lone; impl Go for Lone`). An impl written ON A PATH (`impl Go for dep::d::Lone`,
/// `impl Go for d::Lone`) has a leaf no `use` binds, so `Self` expanded to the bare `Lone`, and `Self::tally_zz(self,
/// p)` became `Lone::tally_zz`: a path naming no unit and no dependency, which reached neither the in-crate
/// resolver nor the dependency-call block. The call vanished, and so did the unit when nothing else charged it
/// (EXECUTED, fable-r1814merge f3 and rustagent-r1832 g2: every `Self::` position read `[]` on 0.42.0 and main,
/// while the same body written `dep::d::Lone::tally_zz(..)` read `Env,Fs`).
///
/// So a multi-segment written path is expanded AS WRITTEN — exactly what the `use`-import spelling of the same
/// impl already produced, which is R160's own stated rule (`Self::…` resolves "byte-identically to the same code
/// written `<Type>::…`"). A one-segment self type, a qualified self type, a non-path self type and a std/core/alloc
/// path keep the leaf reading `leaf` (the caller's). `follow` selects `expand` or `expand_noalias`, matching each caller's existing
/// choice. Switch `CANDOR_R1832_OFF=1`.
pub(crate) fn impl_self_binding(
    ty: &syn::Type,
    leaf: &str,
    uses: &HashMap<String, String>,
    follow: bool,
) -> String {
    let ex = |s: &str| if follow { expand(s, uses) } else { expand_noalias(s, uses) };
    if let syn::Type::Path(tp) = ty {
        if tp.qself.is_none()
            && tp.path.segments.len() >= 2
            && tp.path.segments.last().is_some_and(|s| s.ident == leaf)
            && !r1832_off()
        {
            let raw = path_to_string_lc(&tp.path);
            let mut written = ex(&raw);
            // A module path whose head only a GLOB supplies (`use dep::*; impl Tr for d::Lone`) is left as written by
            // `expand`, naming nothing; the exclusive glob candidate is the origin, as at a call site (`glob_candidates`).
            // Silent on every arm before (Fable's R1832 merge review, fx/h1 `p19`).
            if written == raw {
                let segs: Vec<&str> = raw.split("::").collect();
                if let Some((c, true)) = glob_candidates(&segs, uses, &|_| false) {
                    if let [one] = c.as_slice() {
                        written = one.clone();
                    }
                }
            }
            // NOT a std/core/alloc path. The impl's own units are keyed under its LEAF, and a std-rooted path is never
            // resolved to a crate unit, so `impl R for core::ops::Range<u8> { fn a() { Self::b() } }` lost its edge to
            // the sibling `Range::b`, in every position (`Self::b()`, `<Self>::b()`, `let f = Self::b`, `map(Self::b)`):
            // `Fs` on 0.42.0 and main, ABSENT on the first cut (EXECUTED rustagent-r1832 fx/g5 `core_*`). A dependency or
            // crate-local root keeps the sibling edge (g5 `dep_*`, `loc_*`). The std root keeps the leaf reading, as before.
            let root = written.trim_start_matches("::").split("::").next().unwrap_or("");
            if matches!(root, "std" | "core" | "alloc") {
                // …unless a `use` binds the LEAF to something else (`use dep::d::Lone as Range; impl Tr for
                // std::ops::Range<u8>`): the leaf reading then names that other type, and `Self::sibling()` reached
                // nothing on every arm (fx/h1 `s11`). The bare leaf is the impl's own unit key, which is what the leaf
                // reading is kept for.
                let by_leaf = ex(leaf);
                let leaf_root = by_leaf.trim_start_matches("::").split("::").next().unwrap_or("");
                if by_leaf != leaf && !matches!(leaf_root, "std" | "core" | "alloc") {
                    return leaf.to_string();
                }
                return by_leaf;
            }
            if candor_report::env::trace("CANDOR_R1832_INSTR") {
                let old = ex(leaf);
                if old != written {
                    eprintln!("R1832SELF\t{old}\t{written}"); // §E1 REACH COUNTER — only where the binding moved
                }
            }
            return written;
        }
    }
    ex(leaf)
}

/// SOUNDNESS R1832 — THE SECOND READING OF `Self` FOR A STD-ROOTED SELF TYPE, decided by Rust's own rule.
///
/// For an impl of a local trait on a std type, `Self::m` has two possible meanings: a std INHERENT associated fn of the
/// type (`File::create`) or a member of a trait impl the crate wrote for it (this impl's own `a8_sib`, or another
/// trait's). Rust resolves a path `Ty::m` to the inherent FIRST: an inherent `m` of the type wins over every trait
/// member, the impl's own included (fx/h6a: the impl's own trait fn is named `create`, `Self::create(String)` runs the
/// inherent). Only a name with no inherent reaches a trait member. One `Self` binding cannot carry both meanings, so the
/// binding keeps one and the other is kept beside it at every `Self::` position, chosen by that rule, per NAME:
///
/// * `L` — `Self` binds the impl's LEAF (a multi-segment written std path, `impl Tr for std::fs::File`): the std reading
///   `std::fs::File::m` is added exactly where std has an inherent `m` for that type (`std_assoc::has_inherent`, the
///   table generated from rust-src). A first cut decided it from a crate-wide, leaf-keyed index of members the crate
///   declares, which withheld a std inherent that really runs whenever ANY type of that leaf, ANY other trait impl of
///   the type, or a macro-hidden member list declared the name (Fable's RE-CHECK 2, fx/h6a/b/e/f/g: `deny Fs` 1 → 0 or
///   never 1). A name that is not an inherent is never given the std reading, so a pure own sibling cannot be charged
///   by the classifier's `std::fs`/`std::process`/`std::net` prefix rules (fx/g7 `pz_*`).
/// * `S` — `Self` binds the std PATH (the self type is its leaf, bound by a `use` of the std type: `use core::ops::Range;
///   impl Tr for Range<u32>`): the leaf reading `Range::m` is added for a member THIS impl declares that std has no
///   inherent of, which is the impl's own sibling (fx/g5 `usecore_sib`, h4 `sh6`: ABSENT on every arm before).
///
/// Encoded `"<L|S>\u{3}<path or leaf>\u{2}<this impl's fn names, \u{1}-joined>"` under `decls::IMPL_SELF_STD_KEY`;
/// `None` for anything else. Switch `CANDOR_R1832B_OFF`.
pub(crate) fn impl_self_extra(
    ty: &syn::Type,
    leaf: &str,
    uses: &HashMap<String, String>,
    follow: bool,
    items: &[syn::ImplItem],
) -> Option<String> {
    if r1832_off() || candor_report::env::switch("CANDOR_R1832B_OFF") {
        return None;
    }
    let ex = |s: &str| if follow { expand(s, uses) } else { expand_noalias(s, uses) };
    let syn::Type::Path(tp) = ty else { return None };
    if tp.qself.is_some() || tp.path.segments.last().is_none_or(|s| s.ident != leaf) {
        return None;
    }
    let std_root = |p: &str| matches!(p.trim_start_matches("::").split("::").next().unwrap_or(""), "std" | "core" | "alloc");
    let own: Vec<String> = items
        .iter()
        .filter_map(|ii| match ii {
            syn::ImplItem::Fn(m) => Some(m.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    let own = own.join("\u{1}");
    let bound = impl_self_binding(ty, leaf, uses, follow);
    if std_root(&bound) {
        return Some(format!("S\u{3}{leaf}\u{2}{own}"));
    }
    if tp.path.segments.len() >= 2 {
        let written = ex(&path_to_string_lc(&tp.path));
        if std_root(&written) && bound != written {
            return Some(format!("L\u{3}{written}\u{2}{own}"));
        }
    }
    None
}

fn r1832_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1832_OFF"))
}

/// A NON-NOMINAL type: one with no user-definable inherent/trait impl that a local `Alias::method()` call
/// could resolve to — an array/slice/tuple/pointer/reference/fn type, or a bare built-in primitive path
/// (`u8`/`usize`/`bool`/…). A `type Alias = <non-nominal>` therefore can't legitimately link a
/// `Alias::assoc()` call to a same-named local STRUCT's associated fn (see the `prim_aliases` use).
pub(crate) fn is_non_nominal_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Array(_) | syn::Type::Slice(_) | syn::Type::Tuple(_)
        | syn::Type::Ptr(_) | syn::Type::Reference(_) | syn::Type::BareFn(_) => true,
        syn::Type::Path(p) if p.qself.is_none() && p.path.segments.len() == 1 => {
            const PRIMS: &[&str] = &[
                "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128",
                "isize", "f32", "f64", "bool", "char", "str",
            ];
            let seg = &p.path.segments[0];
            matches!(seg.arguments, syn::PathArguments::None)
                && PRIMS.contains(&seg.ident.to_string().as_str())
        }
        _ => false,
    }
}

/// SOUNDNESS R160 — the key under which `scan_items` binds `Self` to the ENCLOSING impl's type (or, in a
/// trait's default body, to the trait) for the length of that block. It is the literal token `Self`, which
/// is a Rust KEYWORD and therefore can never be introduced by a `use`, a `type` alias or a declaration, so
/// it cannot collide with a real imported name and needs no sentinel escape the way `GLOB_KEY` does. It
/// lives in the ordinary `use` map on purpose: `expand` is the single place a written path becomes a
/// resolved one, so every position — assoc-fn call, assoc const, enum variant, struct literal, a
/// `Self::f` passed as a value — is answered by that one authority rather than by a second arm per
/// position.
pub(crate) const SELF_KEY: &str = "Self";

/// Reserved key under which `collect_use` records GLOB re-export PATHs (`use x::y::*`) in the `use` map.
/// `*` can never be a Rust identifier, so it never collides with a real imported name. The value is a
/// `\u{1}`-separated list of the glob PATHs whose ROOT is an external crate (not `crate`/`self`/`super`) —
/// the ones that let `expand` attribute an otherwise-unresolved qualifier to its ORIGIN crate. See
/// `expand`'s glob-fallback: a call `net::foo` where `net` was brought in by `use mycore::prelude::*`
/// resolves to `mycore::prelude::net::foo` (tail2 `net::foo`, crate `mycore`), so the origin crate is
/// disclosed in the ledger and `--deps` chaining recovers the effect — parity with a DIRECT `use`.
pub(crate) const GLOB_KEY: &str = "*";

/// SOUNDNESS R140, the UNDECIDABLE half — DELIBERATELY STILL ORDER-DEPENDENT HERE, and the reason is a
/// SPEC clause, not a difficulty.
///
/// Two same-name module-level `use` items under mutually-exclusive NON-TEST cfgs resolve by SOURCE
/// ORDER. Reproduced with the order of two lines as the only variable:
/// `#[cfg(unix)] use std::process::Command as Runner;` followed by
/// `#[cfg(windows)] use crate::mockproc::Runner;` reads ABSENT — a purity claim over a real
/// `Command::new(..).status()` — and swapped reads `['Exec']`. Prevalence over 1490 crates: 221 crates
/// (14.8%), 451 sites.
///
/// **The DECIDABLE half is fixed, in `use_item_applies`:** a `#[cfg(feature = "x")]` on a declared-but-
/// inactive feature binds nothing in this build, so the arm is dropped and the remaining one answers
/// precisely. Measured on that pair: ABSENT -> `['Exec']`, and `deny Exec`, `deny Exec Unknown` and
/// `pure run_it` all move 0 -> 1 on the losing order with no policy losing its catch.
///
/// **The UNDECIDABLE half — `unix`/`windows`/`target_os`, which `cfg_eval` returns `None` for because a
/// source scan does not assume a target — is NOT fixed here, and the obvious fix was BUILT AND BACKED
/// OUT.** Routing these three inserts through `decls::record_alias` (R105's join, which keeps both arms
/// and defers to scan.rs) does make the answer order-independent: measured, both orders come back
/// `['Unknown']` instead of one reading ABSENT. But scan.rs adjudicates a joined arm set to
/// `Unknown` + `ambiguous:cfg-duplicated alias`, and **SPEC §4's 2026-09-05 clarification says that is
/// the wrong answer twice over**: the effects "are the union of the arms", picking is fabrication,
/// dropping is a ⟨0.21⟩ purity claim, and `ambiguous:` is reserved for two separately-written
/// definitions rather than a conditional-compilation arm set. That is R287, which is OPEN and owed a
/// ruling plus a four-way rung because the union is a behaviour change candor-rust does not own.
///
/// So the join would have made a known-NONCONFORMANT behaviour more prevalent, and R287's own remedy
/// names that move: "acting on half of it — the kind without the union — is precisely the
/// boundary-drawn-around-the-trigger error". The measured cost of backing it out is stated rather than
/// implied: on the platform pair, `deny Exec` and `pure run_it` still exit 0 over a real `Command`
/// under one arm order. **This is a live cardinal sin held open on purpose, waiting on R287's ruling,
/// not an oversight.**
/// SOUNDNESS R347 — DOES THIS METHOD YIELD THE SAME ELEMENT AS ITS RECEIVER? ONE authority, for both
/// element resolvers.
///
/// **THE DEFECT THIS CLOSES IS THE DUPLICATION ITSELF.** `resolve_elem_type` (concrete element types)
/// and `resolve_elem_trait_leaves` (trait-object elements) each carried their own copy of this list,
/// and the second one's doc said it peels *"exactly like `resolve_elem_type`"* — a sentence that was
/// already false before either was touched. They diverged in BOTH directions and each divergence was a
/// live silence, measured with the other resolver as its own control:
///
/// * The CONCRETE list had no GUARD CHAIN. `self.m.lock().unwrap().iter().for_each(|h| h.run())` over
///   an `Arc<Mutex<Vec<Guard>>>` — one of the most common shapes in real Rust — read ABSENT, while the
///   identical statement over `Arc<Mutex<Vec<Box<dyn Doer>>>>` charged `Fs`. Same for `RefCell::borrow`
///   and `RwLock::read`.
/// * The DISPATCH list had none of the iterator adapters R346 added. `self.vd.iter().rev()
///   .for_each(|d| d.go())` read ABSENT while the same chain without `.rev()` charged.
///
/// So a name being on one list and not the other decided whether an effect was seen, and which way it
/// fell depended on whether the element happened to be a trait object. Neither list was wrong about
/// its own entries; the defect was that there were two.
///
/// **The union is sound because every entry answers the same question for both resolvers** — a
/// `Mutex` guard yields the wrapped collection whatever its element is, and `.rev()` preserves the
/// element whatever it is. The EXCLUSIONS carry over unchanged and are the half worth guarding:
/// `map`/`flat_map`/`flatten`/`zip`/`enumerate` change the element, and `windows`/`chunks` yield a
/// SLICE of it (R346's pinned residual).
pub(crate) fn is_element_preserving_adapter(method: &str) -> bool {
    matches!(
        method,
        // collection adapters and map value views
        "iter" | "into_iter" | "iter_mut" | "clone" | "drain" | "as_slice" | "as_mut_slice"
            | "to_vec" | "values" | "values_mut"
        // R345 — the `as_*` family: `Option::as_ref` gives `Option<&T>`, `Vec::as_ref` gives `&[T]`
            | "as_ref" | "as_mut" | "as_deref" | "as_deref_mut"
        // R346 — the element-preserving ITERATOR adapters
            | "rev" | "take" | "skip" | "step_by" | "peekable" | "by_ref" | "fuse"
            | "chain" | "filter" | "take_while" | "skip_while" | "inspect"
            | "cloned" | "copied"
        // the interior-mutability / smart-pointer GUARD chain, which peels back to the wrapped
        // collection: `reg.lock().unwrap().iter()`, `cell.borrow().iter()`, `rw.read().unwrap().iter()`
            | "lock" | "expect" | "borrow" | "borrow_mut" | "read" | "write"
        // R101 — the deferred-init CELL accessors, which yield the cell's contents exactly as
        // `lock`/`borrow`/`read` yield a `Mutex`/`RefCell`'s …
            | "get_or_init" | "get_mut"
        // … and the Option-returning ELEMENT accessors, whose payload IS the receiver's element, so
        // `if let Some(h) = v.last()` and `for h in v.last()` both want what this returns (R346).
            | "first" | "last" | "get"
        // R401 — `Weak::upgrade` is one of those: it returns `Option<Arc<T>>`, whose payload is the
        // `Weak`'s own element. It is the accessor that makes `Weak` reachable at all, since `Weak`
        // does not `Deref` (see `elem_trait_leaves`).
            | "upgrade"
        // SOUNDNESS R536 — THE REST OF THE `first`/`last`/`get`/`upgrade` FAMILY. Those four arrived
        // one row at a time (R346, R401) and the twenty siblings that answer the SAME question were
        // never added, so `if let Some(g) = v.pop()` read silent-pure while `if let Some(g) =
        // v.first()` beside it charged. Every name here satisfies the list's contract — the ELEMENT
        // of what it returns is the element of its receiver — because each returns `Option<Elem>`
        // and `elem_type`/`elem_trait_leaves` both peel `Option`.
        //   * the iterator terminals that yield ONE item
            | "next" | "next_back" | "nth" | "nth_back" | "find" | "rfind"
            | "min" | "max" | "min_by" | "max_by" | "min_by_key" | "max_by_key" | "reduce"
            | "peek" | "peek_mut" | "next_if" | "next_if_eq"
        //   * the sequence / deque / heap END accessors
            | "pop" | "pop_if" | "pop_front" | "pop_back" | "pop_first" | "pop_last"
            | "front" | "back" | "front_mut" | "back_mut" | "first_mut" | "last_mut"
        //   * the REMOVAL accessors. A map's `remove` is `Option<V>` and satisfies the contract
        //     exactly; a `Vec`'s is a bare `T`, which satisfies it only when `T` is itself a
        //     container. That residual is PINNED (`a_vec_remove_is_one_level_off`) rather than left
        //     to be rediscovered: it is the same one-level-off shape as `unwrap` two comments down,
        //     and it needs `Vec<X>` where `X: IntoIterator` AND the `for y in v.remove(i)` spelling.
            | "remove" | "swap_remove"
        //   * the `Option`/`Result` payload accessors. `Result::ok` is `Option<T>` and
        //     `Option::replace` returns the OLD `Option<T>`; both keep the payload they were given.
            | "ok" | "replace"
        //   * a map's VALUE view, the by-value twin of `values`/`values_mut` already above.
            | "into_values"
        // DELIBERATELY ABSENT, each because it breaks the contract rather than because nobody
        // thought of it — the half R346 says is worth guarding:
        //   * `keys`/`into_keys` yield the KEY, and this list's map arm is about the VALUE.
        //   * `position`/`rposition`/`count`/`len` yield a `usize`, not the element.
        //   * `find_map`/`filter_map`/`flat_map` CHANGE the element (R346's exclusion).
        //   * `split_first`/`split_last`/`first_key_value`/`last_key_value` yield a TUPLE or an
        //     (element, rest) pair — one index deep, exactly like `windows`/`chunks` (R346).
        //     `pop_first`/`pop_last` are IN rather than out, and the split is R454's argument rather
        //     than a preference: on a `BTreeSet` they are `Option<T>` and satisfy the contract, and on
        //     a `BTreeMap` the `Option<(K, V)>` spelling that would mistype cannot reach a consumer —
        //     `if let Some(g) = m.pop_first() { g.run() }` does not COMPILE (a tuple has no method),
        //     and `for (k, v) in m.pop_first()` goes through `resolve_elem_tuple`, which has no map
        //     arm and contributes no binding at all rather than a wrong one.
        //   * `into_inner`/`try_lock`/`try_borrow` are the guard chain's siblings and were swept
        //     with this family, but `into_inner` already carries a CONFLICTING role in
        //     `collector::is_recv_type_changing`, so moving it is a different change with a
        //     different risk and is left stated rather than smuggled in here.
        // `unwrap` is here for the guard chain (`lock().unwrap()`) and is the one entry that is a
        // judgement rather than a fact.
        //
        // SOUNDNESS R536 — THE SENTENCE THAT STOOD HERE WAS WRONG IN BOTH HALVES, AND MEASURED SO.
        // It read: *"it also unwraps an `Option<T>`/`Result<T, _>` whose `T` is NOT a collection,
        // where both resolvers then find no element and return nothing. Harmless in that direction."*
        //
        //   * They do NOT return nothing. `elem_type` has had an `Option`/`Result` arm since R185, so
        //     peeling `unwrap` answers with the PAYLOAD — and the payload of `o.unwrap()` is the value
        //     itself, not its element. The answer is one level off, not absent.
        //   * It is NOT harmless. Built as a two-arm fixture, both arms compiling, one variable:
        //     `struct Holder` whose `go()` spawns and whose `IntoIterator::Item` is an `Item2` whose
        //     `go()` is PURE. `fn ctrl(h: Holder) { for y in h { y.go() } }` reads ABSENT (correct);
        //     `fn f(o: Option<Holder>) { for y in o.unwrap() { y.go() } }` is charged **`['Exec']`**
        //     over a loop whose real item spawns nothing. Held constant: the same `Holder`, the same
        //     body, the same crate — the only difference is the `Option` wrapper and the `.unwrap()`.
        //
        // The entry STAYS, because removing it costs the guard chain R347 measured (`self.m.lock()
        // .unwrap().iter()` over an `Arc<Mutex<Vec<Box<dyn Doer>>>>`), and a fabrication is disclosed
        // where a silence is not. But it is a KNOWN over-charge with a reproduction, not a safe entry:
        // the shape needs `Option<X>`/`Result<X, _>` where `X: IntoIterator` and `X` and its `Item`
        // share a method name. `expect` and the `unwrap_or*` family have the identical shape. Closing
        // it means splitting "the result CONTAINS the same element" from "the result IS the element",
        // which is the distinction `is_element_yielding_accessor` states — a separate change, owed its
        // own row and its own A/B, and named here rather than left as a claim of safety.
            | "unwrap"
    )
}

/// SOUNDNESS R1782 — the ITEM of a std iterator SOURCE whose item is a PATH, for the element resolver. A std free fn or
/// std method that RETURNS an iterator is not a collection the scanner has a declaration for, so `resolve_elem_type_raw`
/// had no answer and every binder over it (`for p in ..`, `.any(|p| ..)`, `.find_map(..)`) bound the name to nothing:
/// `env::split_paths(..).find_map(|p| p.join(..).exists())` read SILENT for `Fs` (EXECUTED by replica; cc 1.4.7
/// `find_working_gnu_prefix`), as did `p.ancestors().any(|a| a.join(..).exists())`.
///
/// THE BOUNDARY, and why it stops here. The question is "which std iterator sources yield an item whose members perform
/// an effect", and the answer is the path-yielding ones: `Path`/`PathBuf` carry `exists`/`metadata`/`read_dir`/… . The
/// other std sources are excluded on stated grounds, not by omission: `env::args`/`args_os`/`vars`/`vars_os` yield
/// `String`/`OsString` (tuples of them for `vars`), which have no effect-bearing member; `fs::read_dir`/`Path::read_dir`
/// yield `io::Result<DirEntry>`, and the source call itself (`std::fs::read_dir(..)`, `p.read_dir()`) is charged `Fs`, so
/// the unit is never silent there; `Path::components`/`iter` yield `Component`/`&OsStr`, likewise effect-free. A generic source
/// (`iter::once(x)`, `repeat`) takes its item from an argument and is not a fixed table entry.
pub(crate) fn std_iter_source_item_fn(full: &str) -> Option<&'static str> {
    match full {
        "std::env::split_paths" => Some("std::path::PathBuf"),
        _ => None,
    }
}

/// SOUNDNESS R1782 — the method twin of `std_iter_source_item_fn`, keyed on the receiver's resolved std type. `ancestors`
/// yields `&Path` on both `Path` and (by `Deref`) `PathBuf`.
pub(crate) fn std_iter_source_item_method(recv: &str, method: &str) -> Option<&'static str> {
    match (recv, method) {
        ("std::path::Path" | "std::path::PathBuf", "ancestors") => Some("std::path::Path"),
        _ => None,
    }
}

/// SOUNDNESS R349 — THE HOFs WHOSE ELEMENT PARAMETER IS **NOT** PARAMETER 0.
///
/// The adapter list in `collector.rs` types parameter 0 of a SINGLE-parameter closure from the
/// receiver's element, and its comment said *"`fold`'s accumulator is its first param so it is NOT a
/// single-param closure and is skipped (would mis-type the accumulator)"*. **That sentence is correct
/// and it is the defect**: it settles parameter 0 and reads as a ruling on `fold`, so parameter 1 —
/// which IS the element — was never typed by anything, and `v.iter().fold(0, |a, g| a + g.run())` over
/// a `Vec<Guard>` whose `run()` writes a file left the CALLER absent from `functions[]`: a §4 purity
/// claim over a file write, on one of the most common HOFs in the language. The swift engine had the
/// same hole in the same place for the same reason (`reduce`), which is what the row is about.
///
/// Two categories, because arity alone does not say WHICH parameter is the element:
///
/// * **LAST parameter** — the FOLD family. `fold`/`rfold`/`try_fold`/`try_rfold` take `(Acc, Item)`
///   and `scan` takes `(&mut State, Item)`: parameter 0 is the accumulator/state and must NOT be typed
///   from the element — that is exactly the mis-typing the old comment was right to refuse, and the
///   `trap_acc` control in the fixture is what holds this half honest.
/// * **EVERY parameter** — the COMPARATOR family, `(&Item, &Item)`; `reduce` is `(Item, Item)`.
///
/// Both lists are `Iterator`/slice inherent methods, so the element is the receiver's element by
/// definition — the same warrant every entry on the single-parameter list already has. A user type
/// with its own `fold` carries the same (pre-existing) risk as one with its own `map`, and the binding
/// fires at all only once the receiver already resolved to a known collection.
/// SOUNDNESS R446 — THE ACCESSORS WHOSE RESULT IS THE RECEIVER'S ELEMENT, asked at a RECEIVER
/// position. `is_element_preserving_adapter` beside this one answers "does this adapter keep the
/// element the same", which is the question the element RESOLVERS ask as they peel a chain; this one
/// answers "is this expression the element of the thing it was called on", which is what the two
/// RECEIVER resolvers need in order to type `c.get(k).unwrap().run()` at all.
///
/// MEASURED AT HEAD, over a `Vec<G>` / `HashMap<String, Box<dyn Doer>>` whose method spawns a process,
/// with `v[0].run()` and `if let Some(g) = v.get(0) { g.run() }` both charging as the calibration:
/// `v.get(0).unwrap().run()`, `v.first().unwrap().run()`, `m.get(k).unwrap().go()` and
/// `w.upgrade().unwrap().go()` were ALL ABSENT — on the concrete route and the dispatch route alike.
/// **That is a wider class than R401's "a `HashMap` VALUE" framing, and the framing is what hid it:
/// `v.get(0).unwrap()` over a `Vec` is absent too, so the axis is not the container's shape, it is the
/// BINDING SITE.** The `if let` / `for` / index sites resolve an element and the receiver position did
/// not, so the same container answered or stayed silent according to how the caller spelled the reach.
///
/// SOUNDNESS R536 — AND IT WAS FIVE NAMES OF A FAMILY OF TWENTY-FIVE. The paragraph above is about
/// the BINDING SITE and it is right; what it did not say is that the five names it shipped with were
/// simply the ones R346 and R401 had already put on `is_element_preserving_adapter` for a different
/// reason. So `v.get(0).unwrap().emit()` charged and `v.pop().unwrap().emit()` — the same container,
/// the same call, one accessor over — was ABSENT, on the concrete route and the dispatch route alike.
/// Measured over `Vec<Box<dyn Sink>>` / `VecDeque` / `BinaryHeap` / `HashMap` / `BTreeSet` /
/// `Option` / `Result`, **38 of 52 arms silent** against `first()`/`last()`/`get(0)`/`v[0]`/
/// `Option::take()` as the charging calibration. The BINDING SITE was swept as its own axis and is
/// not the variable: `if let` / `while let` / `match` / `let`-else / `?` / `for g in` / `.map(|g|..)`
/// and a FIELD receiver all read the same, before and after.
///
/// THE TWO LISTS ARE NOT THE SAME QUESTION and the difference decides membership:
/// `is_element_preserving_adapter` asks *does the result CONTAIN the same element* (so `take(2)`,
/// `rev()`, `filter(..)` belong and are deliberately absent from here — `v.take(2)` is still a
/// container, and typing it as the element would fabricate one level in). THIS list asks *is the
/// result the element itself*, which is why the `Option`-returning accessors are on both: at a
/// receiver position they are always spelled through an `.unwrap()`/`.expect()`, and those two walk
/// to their own receiver rather than needing an entry here.
/// VEIN B — the std single-value wrappers whose type argument `elem_type_b` records as their element.
/// SOUNDNESS R1023 — A LAYERED ELEMENT ENTRY. An element index entry (`elem_of`, `field_elem`, the
/// static and return element keys) is either PLAIN — `G`, meaning "one std layer (a sequence, a map's
/// values, an `Option`/`Result` payload, a wrapper's held value) and then `G`", the semantics every
/// one-level consumer in the collector was written for — or LAYERED: `G` + this mark + the LIST of std
/// layers between the value and `G`, outermost first (`m: Mutex<Option<G>>` records `G\u{1c}MO`).
///
/// WHY A LIST AND NOT THE ONE-BIT MARK IT REPLACES. R893 recorded `Mutex<Vec<G>>` as `G` + a bare mark
/// meaning "a container of G held by a wrapper", and then had to hand-encode, consumer by consumer, which
/// layer each adapter and binder was looking at: `get`/`get_mut`/`ok` were "ambiguous", `for v in
/// m.lock()` needed a thirteen-name exception, the payload binders and the HOF route refused outright.
/// None of those ambiguities is in Rust — they are what a one-bit encoding of a two-layer type cannot
/// say. And the bit could not express a second level at all, which is R1023: `Mutex<Option<G>>`,
/// `Option<Vec<G>>`, `&Mutex<Option<G>>` recorded nothing and their callers read ABSENT (executed). The
/// list states which layer is on top, so each adapter is ONE transition on the top layer
/// (`layer_step`) and each binder ONE pop of a layer of its own kind (`layer_bind`). A method or binder
/// the table does not name REFUSES — the answer is `None`, never a guess — so the failure direction of an
/// incomplete table is the silence this replaces, not a fabrication.
///
/// The codes: `M` a lock cell (`Mutex`/`RwLock`/`ReentrantMutex`), `R` a `RefCell`, `L` a `OnceLock`/
/// `OnceCell`, `Q` what a lock accessor returned (std's `LockResult`, or another crate's guard — see
/// `layer_step`), `O` `Option`, `E` `Result`, `C` a sequence (or slice/array), `K` a map (its VALUES), `I`
/// an iterator. Transparent layers (`&`, `Box`/`Arc`/`Rc`/`Pin`, a guard's `Deref`, `LazyLock`) are not
/// recorded. A list of ONE layer is always written PLAIN — that is exactly the one-level semantics — and a
/// list of ZERO is the value `G` itself, which is not an element entry at all (`Layered::Val`).
///
/// A SUFFIX so every leaf taken by `rsplit("::")` keeps it (a twin leaf, an alias re-expansion), behind a
/// control character no identifier can contain.
pub(crate) const WRAPPED_CONTAINER_MARK: char = '\u{1c}';
/// After the codes, the WRITTEN path of each layer whose type is not std's own (`ahash::HashMap`, a
/// crate's `type Map = …`), one per code and empty for std's — so a binder that peels to that layer types
/// the binding with the path the source named, as the one-level route did (redis's `Vec<HashMap<..>>`
/// over an `ahash` map: typing `row` as std's `HashMap` lost `row.into_iter()`'s `invisible: [ahash]`).
/// `::` is re-spelled so a leaf taken by `rsplit("::")` still ends at `G`'s suffix.
const LAYER_PATH_SEP: char = '\u{1b}';
const LAYER_PATH_COLONS: char = '\u{1a}';

/// One std layer: its code and the written path of its type when that is not std's own (else empty).
pub(crate) type Layer = (char, String);

/// `G` with the layer list `codes` (outermost first, std's own types), normalised: one layer is plain `G`.
#[cfg(test)]
pub(crate) fn with_layers(g: &str, codes: &str) -> String {
    encode_layers(g, &codes.chars().map(|c| (c, String::new())).collect::<Vec<_>>())
}
fn encode_layers(g: &str, ls: &[Layer]) -> String {
    if ls.len() <= 1 {
        return g.to_string();
    }
    let codes: String = ls.iter().map(|(c, _)| *c).collect();
    if ls.iter().all(|(_, p)| p.is_empty()) {
        return format!("{g}{WRAPPED_CONTAINER_MARK}{codes}");
    }
    let paths: Vec<String> = ls.iter().map(|(_, p)| p.replace("::", &LAYER_PATH_COLONS.to_string())).collect();
    format!("{g}{WRAPPED_CONTAINER_MARK}{codes}{LAYER_PATH_SEP}{}", paths.join(&LAYER_PATH_SEP.to_string()))
}
fn decode_layers(t: &str) -> (&str, Vec<Layer>) {
    let Some((g, rest)) = t.split_once(WRAPPED_CONTAINER_MARK) else { return (t, Vec::new()) };
    let mut parts = rest.split(LAYER_PATH_SEP);
    let codes = parts.next().unwrap_or("");
    let paths: Vec<String> = parts.map(|p| p.replace(LAYER_PATH_COLONS, "::")).collect();
    let ls = codes.chars().enumerate().map(|(i, c)| (c, paths.get(i).cloned().unwrap_or_default())).collect();
    (g, ls)
}
pub(crate) fn is_wrapped(t: &str) -> bool {
    t.contains(WRAPPED_CONTAINER_MARK)
}
/// The `G` of an entry, plain or layered.
pub(crate) fn strip_wrapped(t: &str) -> &str {
    t.split(WRAPPED_CONTAINER_MARK).next().unwrap_or(t)
}
/// The layer CODES of a LAYERED entry (`""` for a plain one).
pub(crate) fn wrapped_layers(t: &str) -> &str {
    t.split_once(WRAPPED_CONTAINER_MARK).map(|(_, c)| c.split(LAYER_PATH_SEP).next().unwrap_or("")).unwrap_or("")
}
/// The same layers over a different `G` (an alias re-expansion of the leaf).
pub(crate) fn rewrap(t: &str, g: &str) -> String {
    match t.split_once(WRAPPED_CONTAINER_MARK) {
        Some((_, rest)) => format!("{g}{WRAPPED_CONTAINER_MARK}{rest}"),
        None => g.to_string(),
    }
}
/// `e` (plain = one layer `inner`, or layered) under one more std layer `code` on top.
pub(crate) fn prefix_layer(code: char, inner: char, e: &str) -> String {
    let (g, mut ls) = decode_layers(e);
    if ls.is_empty() {
        ls.push((inner, String::new()));
    }
    ls.insert(0, (code, String::new()));
    encode_layers(g, &ls)
}

/// What a step or a binder over a LAYERED entry leaves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Layered {
    /// No layer left: the value IS `G`.
    Val(String),
    /// Layers left: the element entry (plain when one is left) and the type of the new OUTER layer, which
    /// is what a binder installs as the binding's own type — the same string the one-level route gave it
    /// before this existed (`for row in grid` bound `row: Vec`).
    Elem { entry: String, outer: Option<String> },
}

/// The std type a binding whose outermost layer is `code` has, for `vars`. `None` for `Q`/`I`, which
/// name no single type.
pub(crate) fn layer_outer_type(code: char) -> Option<&'static str> {
    Some(match code {
        'C' => "Vec",
        'K' => "std::collections::HashMap",
        'O' => "Option",
        'E' => "Result",
        'M' => "std::sync::Mutex",
        'R' => "std::cell::RefCell",
        'L' => "std::sync::OnceLock",
        _ => return None,
    })
}

fn layered_from(g: &str, ls: &[Layer]) -> Layered {
    match ls.first() {
        None => Layered::Val(g.to_string()),
        Some((c, p)) => Layered::Elem {
            entry: encode_layers(g, ls),
            outer: if p.is_empty() { layer_outer_type(*c).map(str::to_string) } else { Some(p.clone()) },
        },
    }
}

/// The layer code a std type's LAST segment names, for the layer walk. `None` for anything else.
fn layer_code_of(leaf: &str) -> Option<char> {
    if is_sequence_container(leaf) {
        return Some('C');
    }
    if is_map_container(leaf) {
        return Some('K');
    }
    Some(match leaf {
        "Option" => 'O',
        "Result" | "IoResult" => 'E',
        "Mutex" | "RwLock" | "ReentrantMutex" => 'M',
        "RefCell" => 'R',
        "OnceLock" | "OnceCell" => 'L',
        _ => return None,
    })
}

/// VEIN B — what a std wrapper's held value must be for `elem_type_b` to record it plain: not a std
/// container/wrapper/`Option`, and not a std type other than an effect handle.
pub(crate) fn is_held_nominal(t: &str) -> bool {
    let leaf = t.rsplit("::").next().unwrap_or(t);
    !(is_sequence_container(leaf)
        || is_map_container(leaf)
        || is_value_wrapper(leaf)
        || matches!(leaf, "Option" | "Result" | "IoResult" | "String" | "Box" | "Arc" | "Rc" | "Cow" | "Pin")
        || (matches!(t.split("::").next(), Some("std" | "core" | "alloc"))
            && !candor_classify::is_std_effect_handle(t)))
}

/// The NOMINAL leaf a layer walk may end on: a type the crate can give methods to (or a std effect
/// handle) or a primitive, never a std container/wrapper or a `String`.
pub(crate) fn is_layer_leaf(t: &str) -> bool {
    let leaf = t.rsplit("::").next().unwrap_or(t);
    // SOUNDNESS R1069 — a PRIMITIVE may end the walk: a crate CAN give one methods (`impl En for [u8]`,
    // `impl Tr for u8`), and refusing it left `for x in &vv { x.en() }` over `Vec<Vec<u8>>` untyped while the
    // one-level `Vec<u8>` already records `u8` (EXECUTED, scratchpad `rustagent-v044/fxvlit`: it wrote).
    is_held_nominal(t) && leaf != "Self"
}

/// SOUNDNESS R1023 — the std layers of `ty` down to a nominal leaf: `(codes, leaf, borrowed)`. `None` when
/// the walk meets anything but a std layer, a transparent pointer, or a nominal leaf. `borrowed` is
/// R718's question asked along this walk (a map's KEY is not on it).
pub(crate) fn layer_walk(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<(Vec<Layer>, String, bool)> {
    let push = |code: char, path: String, (mut ls, g, b): (Vec<Layer>, String, bool)| {
        ls.insert(0, (code, path));
        (ls, g, b)
    };
    match ty {
        syn::Type::Reference(r) => layer_walk(&r.elem, uses).map(|(c, g, _)| (c, g, true)),
        syn::Type::Paren(p) => layer_walk(&p.elem, uses),
        syn::Type::Group(g) => layer_walk(&g.elem, uses),
        syn::Type::Slice(s) => layer_walk(&s.elem, uses).map(|w| push('C', String::new(), w)),
        syn::Type::Array(a) => layer_walk(&a.elem, uses).map(|w| push('C', String::new(), w)),
        syn::Type::Path(p) => {
            let seg = p.path.segments.last()?;
            let name = seg.ident.to_string();
            let tys: Vec<&syn::Type> = match &seg.arguments {
                syn::PathArguments::AngleBracketed(a) => a
                    .args
                    .iter()
                    .filter_map(|x| match x {
                        syn::GenericArgument::Type(t) => Some(t),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            if !layer_path_is_std(&p.path, uses) {
                let (t, b) = type_path_b(ty, uses)?;
                return is_layer_leaf(&t).then_some((Vec::new(), t, b));
            }
            if matches!(name.as_str(), "Box" | "Arc" | "Rc" | "Pin" | "LazyLock" | "LazyCell") {
                return layer_walk(tys.first()?, uses);
            }
            if let Some(code) = layer_code_of(&name) {
                let inner = if code == 'K' { tys.get(1)? } else { tys.first()? };
                // The written path, kept only when it is not std's own type (see `LAYER_PATH_SEP`).
                let full = expand(&path_to_string_lc(&p.path), uses);
                let root = full.split("::").next().unwrap_or("");
                let path = if matches!(root, "std" | "core" | "alloc") || !full.contains("::") {
                    String::new()
                } else {
                    full
                };
                return layer_walk(inner, uses).map(|w| push(code, path, w));
            }
            let (t, b) = type_path_b(ty, uses)?;
            is_layer_leaf(&t).then_some((Vec::new(), t, b))
        }
        _ => None,
    }
}

/// SOUNDNESS R1023 — whether a written type path may be read as the std layer its LEAF names. Refused only
/// where the evidence says the name is the crate's OWN type: the written path is one segment and this
/// module declares it (R482's `Vec<Mutex<T>>` regression control has a local `struct Mutex<T>` whose
/// `read()` is effectful — reading it as a lock layer typed `self.hs[0]` as `std::sync::Mutex` and dropped
/// the edge). Every other spelling is read by its leaf, the rule the one-level route has always applied
/// (`Mutex<G>` records `G` by the segment name): a `use crate::sync::Mutex` over a crate-root `use
/// std::sync;` (rayon-core) is std's, and refusing it lost R893's element — measured, `inject_broadcast`'s
/// `invisible: [crossbeam_deque]` disappeared.
fn layer_path_is_std(path: &syn::Path, uses: &HashMap<String, String>) -> bool {
    if path.leading_colon.is_some() || path.segments.len() != 1 {
        return true;
    }
    module_declares(uses, &path.segments[0].ident.to_string()) != Some(true)
}

/// SOUNDNESS R1023 — ONE adapter `method` applied to a LAYERED entry `t`: the transition on its top layer.
/// `None` for a method this table does not name on that layer (refused, never guessed).
///
/// `Q` is the one layer whose identity is not known from the type: std's `lock()` returns a `LockResult`,
/// `parking_lot`'s and `tokio`'s a guard. `unwrap`/`expect`/`unwrap_or_else`/`ok`/`?` exist only on the
/// `LockResult` reading (a guard over a non-`Copy` payload cannot be unwrapped by value) and are answered
/// that way; any other method is the guard's `Deref` target's, so `Q` is popped and the method applied to
/// what it guards.
pub(crate) fn layer_step(t: &str, method: &str) -> Option<Layered> {
    let (g, ls) = decode_layers(t);
    layer_step_ls(g, &ls, method)
}
fn layer_step_ls(g: &str, ls: &[Layer], method: &str) -> Option<Layered> {
    let top = ls.first()?.0;
    let rest = &ls[1..];
    let out = |r: &[Layer]| Some(layered_from(g, r));
    let same = || Some(layered_from(g, ls));
    let swap = |c: char| {
        let mut v = vec![(c, String::new())];
        v.extend_from_slice(rest);
        Some(layered_from(g, &v))
    };
    let rest_top = rest.first().map(|l| l.0);
    match top {
        'M' => match method {
            "lock" | "read" | "write" | "try_lock" | "try_read" | "try_write" | "blocking_lock" | "blocking_read"
            | "blocking_write" | "get_mut" | "into_inner" => swap('Q'),
            _ => None,
        },
        'R' => match method {
            "borrow" | "borrow_mut" | "get_mut" | "into_inner" | "take" => out(rest),
            "try_borrow" | "try_borrow_mut" => swap('E'),
            _ => None,
        },
        'L' => match method {
            "get" | "get_mut" | "into_inner" | "take" => swap('O'),
            "get_or_init" | "wait" | "force" => out(rest),
            "get_or_try_init" => swap('E'),
            _ => None,
        },
        'Q' => match method {
            "unwrap" | "expect" | "unwrap_or_else" | "unwrap_unchecked" => out(rest),
            "ok" => swap('O'),
            "is_ok" | "is_err" | "err" | "map_err" | "map" | "and_then" | "or_else" => None,
            // the guard's `Deref`: the method is its target's
            _ if !rest.is_empty() => layer_step_ls(g, rest, method),
            _ => None,
        },
        'O' => match method {
            "unwrap" | "expect" | "unwrap_unchecked" | "unwrap_or_default" | "unwrap_or" | "unwrap_or_else"
            | "insert" | "get_or_insert" | "get_or_insert_with" => out(rest),
            "as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "clone" | "cloned" | "copied" | "take" | "replace"
            | "filter" | "or" | "or_else" | "xor" | "inspect" | "take_if" => same(),
            "iter" | "iter_mut" | "into_iter" => swap('I'),
            "ok_or" | "ok_or_else" => swap('E'),
            "flatten" if rest_top == Some('O') => out(rest),
            _ => None,
        },
        'E' => match method {
            "unwrap" | "expect" | "unwrap_unchecked" | "unwrap_or_default" | "unwrap_or" | "unwrap_or_else" => out(rest),
            "as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "clone" | "cloned" | "copied" | "inspect" | "map_err"
            | "or_else" => same(),
            "ok" => swap('O'),
            "iter" | "iter_mut" | "into_iter" => swap('I'),
            _ => None,
        },
        'C' => match method {
            "iter" | "iter_mut" | "into_iter" | "drain" => swap('I'),
            "clone" | "as_slice" | "as_mut_slice" | "to_vec" | "as_ref" | "as_mut" => same(),
            "first" | "last" | "get" | "get_mut" | "first_mut" | "last_mut" | "pop" | "pop_front" | "pop_back"
            | "front" | "back" | "front_mut" | "back_mut" | "pop_first" | "pop_last" | "pop_if" => swap('O'),
            _ => None,
        },
        'K' => match method {
            "values" | "values_mut" | "into_values" => swap('I'),
            "get" | "get_mut" | "remove" => swap('O'),
            "clone" => same(),
            _ => None,
        },
        'I' => match method {
            "next" | "next_back" | "nth" | "nth_back" | "last" | "find" | "rfind" | "min" | "max" | "min_by"
            | "max_by" | "min_by_key" | "max_by_key" | "peek" | "peek_mut" | "reduce" | "next_if" | "next_if_eq" => {
                swap('O')
            }
            "rev" | "take" | "skip" | "step_by" | "peekable" | "by_ref" | "fuse" | "filter" | "take_while"
            | "skip_while" | "inspect" | "cloned" | "copied" | "iter" | "into_iter" => same(),
            "flatten" if matches!(rest_top, Some('O' | 'E' | 'C' | 'I')) => {
                let mut v = vec![('I', String::new())];
                v.extend_from_slice(&rest[1..]);
                Some(layered_from(g, &v))
            }
            _ => None,
        },
        _ => None,
    }
}

/// `?`/`*` over a LAYERED entry. `?` pops an `Option`/`Result`/lock result; `*` pops only `Q` (a guard's
/// `Deref` — every other layer is either transparent to `*` or not dereferenceable).
pub(crate) fn layer_try(t: &str) -> Option<Layered> {
    let (g, ls) = decode_layers(t);
    matches!(ls.first()?.0, 'O' | 'E' | 'Q').then(|| layered_from(g, &ls[1..]))
}
pub(crate) fn layer_deref(t: &str) -> Option<Layered> {
    let (g, ls) = decode_layers(t);
    match ls.first()?.0 {
        'Q' => Some(layered_from(g, &ls[1..])),
        _ => Some(layered_from(g, &ls)),
    }
}

/// The binder positions a LAYERED entry can be peeled at, each popping a layer of its own kind only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LayerBinder {
    /// `for x in e` — a sequence, an iterator, an `Option`/`Result`/lock result (iterating yields the
    /// payload). NOT a map: its item is a `(K, V)` tuple.
    For,
    /// `e[i]` — a sequence or a map's value.
    Index,
    /// `Some(x)`
    Some,
    /// `Ok(x)`
    Ok,
    /// The element parameter of a closure passed to an adapter `method` called ON the entry.
    Hof,
}

/// SOUNDNESS R1023 — the binding a `binder` peels out of a LAYERED entry `t`. `None` when the top layer
/// is not one that binder peels — refused.
pub(crate) fn layer_bind(t: &str, binder: LayerBinder, method: &str) -> Option<Layered> {
    let (g, ls) = decode_layers(t);
    layer_bind_ls(g, &ls, binder, method)
}
fn layer_bind_ls(g: &str, ls: &[Layer], binder: LayerBinder, method: &str) -> Option<Layered> {
    let top = ls.first()?.0;
    let ok = match binder {
        LayerBinder::For => matches!(top, 'C' | 'I' | 'O' | 'E' | 'Q'),
        LayerBinder::Index => matches!(top, 'C' | 'K'),
        LayerBinder::Some => top == 'O',
        LayerBinder::Ok => matches!(top, 'E' | 'Q'),
        LayerBinder::Hof => match top {
            'I' | 'O' | 'E' => true,
            // `LockResult::map`/`and_then`/`is_ok_and` receive the guard; any other adapter is the
            // guarded value's (a `parking_lot` guard's `Deref`), so pop `Q` and ask again.
            'Q' => {
                if matches!(method, "map" | "and_then" | "is_ok_and" | "inspect" | "map_or" | "map_or_else") {
                    true
                } else {
                    return layer_bind_ls(g, &ls[1..], binder, method);
                }
            }
            // `Vec::retain(|x| ..)`, `sort_by_key`, … take the element.
            'C' => matches!(
                method,
                "retain" | "retain_mut" | "sort_by_key" | "sort_by_cached_key" | "sort_unstable_by_key"
                    | "dedup_by_key" | "binary_search_by" | "binary_search_by_key" | "partition_point"
                    | "extract_if" | "is_sorted_by_key"
            ),
            _ => false,
        },
    };
    ok.then(|| layered_from(g, &ls[1..]))
}

pub(crate) fn is_value_wrapper(name: &str) -> bool {
    matches!(
        name,
        "RefCell" | "Cell" | "Mutex" | "RwLock" | "OnceLock" | "OnceCell" | "LazyLock" | "LazyCell"
            | "ReentrantMutex"
    )
}

/// VEIN B — `(wrapper kind, method)` pairs whose result IS the wrapper's type argument (possibly behind a
/// guard, `&`, `LockResult` or `Option`, all of which the typer already treats as transparent). Keyed on
/// the KIND, never on the method alone: `Vec::as_ref` yields a slice and `Mutex::get_mut` a `&mut T`, so
/// the same leaf means different things on different receivers. Every entry is a std inherent method.
/// True when ANY wrapper kind in `is_wrapper_accessor` declares `method` — the cheap pre-test that keeps
/// the receiver re-typing off every other chain step.
/// VEIN B — the `Option`/`Result` PLUMBING a guard or cell accessor's result is unwrapped through
/// (`m.lock().unwrap()`, `c.try_borrow_mut().expect(..)`). The typer answers the accessor with the
/// wrapped `T`, so a typed call formed for the plumbing would read `T::unwrap` — and for a std effect
/// handle the whole-type rule charges that. The method is never `T`'s own.
pub(crate) fn is_result_plumbing(method: &str) -> bool {
    matches!(
        method,
        "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" | "unwrap_unchecked"
            | "ok" | "err" | "map_err" | "is_ok" | "is_err" | "is_some" | "is_none" | "as_ref" | "as_mut"
            | "as_deref" | "as_deref_mut" | "cloned" | "copied"
    )
}

/// VEIN B — whether any step of a method-call RECEIVER chain is a wrapper accessor, i.e. whether the
/// vein-B wrapper arm can have changed the walk's answer for a call on it.
pub(crate) fn is_any_wrapper_accessor_chain(expr: &syn::Expr) -> bool {
    let mut e = expr;
    loop {
        match e {
            syn::Expr::Reference(r) => e = &r.expr,
            syn::Expr::Paren(p) => e = &p.expr,
            syn::Expr::Group(g) => e = &g.expr,
            syn::Expr::Try(t) => e = &t.expr,
            syn::Expr::Await(a) => e = &a.base,
            syn::Expr::Field(f) => e = &f.base,
            syn::Expr::MethodCall(m) => {
                if is_any_wrapper_accessor(&m.method.to_string()) {
                    return true;
                }
                e = &m.receiver;
            }
            _ => return false,
        }
    }
}

pub(crate) fn is_any_wrapper_accessor(method: &str) -> bool {
    ["RefCell", "Mutex", "RwLock", "OnceLock", "LazyLock", "Cell", "Option", "Result"]
        .iter()
        .any(|k| is_wrapper_accessor(k, method))
}

pub(crate) fn is_wrapper_accessor(kind: &str, method: &str) -> bool {
    match kind {
        "RefCell" => matches!(method, "borrow" | "borrow_mut" | "try_borrow" | "try_borrow_mut" | "get_mut"),
        "Mutex" | "ReentrantMutex" => matches!(method, "lock" | "try_lock" | "get_mut" | "blocking_lock"),
        "RwLock" => matches!(method, "read" | "write" | "try_read" | "try_write" | "get_mut"
            | "blocking_read" | "blocking_write"),
        "OnceLock" | "OnceCell" => matches!(method, "get" | "get_mut" | "get_or_init" | "get_or_try_init" | "wait"),
        "LazyLock" | "LazyCell" => matches!(method, "force"),
        "Cell" => matches!(method, "get" | "take" | "replace" | "get_mut"),
        // NOT `as_ref`/`as_mut`/`as_deref`: those yield `Option<&T>`, still an Option, and typing them as
        // `T` formed `Child::unwrap` on `self.inner.as_mut().unwrap()` — charged `Exec` by the whole-type
        // handle rule over a getter (async-process `ChildGuard::get_mut`, measured on the corpus). They
        // are element-PRESERVING adapters, which is how the `unwrap` after them already reaches `T`.
        "Option" => matches!(method, "unwrap" | "expect"
            | "unwrap_unchecked" | "unwrap_or_default" | "insert" | "get_or_insert" | "get_or_insert_with"),
        "Result" | "IoResult" => matches!(method, "unwrap" | "expect" | "unwrap_unchecked"
            | "unwrap_or_default"),
        _ => false,
    }
}

pub(crate) fn is_element_yielding_accessor(method: &str) -> bool {
    matches!(
        method,
        "get" | "get_mut" | "first" | "last" | "upgrade"
        // R536 — the rest of the family. Same order and same warrant as the additions to
        // `is_element_preserving_adapter`; see there for the exclusions and why each is out.
            | "first_mut" | "last_mut" | "front" | "back" | "front_mut" | "back_mut"
            | "pop" | "pop_if" | "pop_front" | "pop_back" | "pop_first" | "pop_last"
            | "remove" | "swap_remove"
            | "next" | "next_back" | "nth" | "nth_back" | "find" | "rfind"
            | "min" | "max" | "min_by" | "max_by" | "min_by_key" | "max_by_key" | "reduce"
            | "peek" | "peek_mut" | "next_if" | "next_if_eq"
            | "ok" | "replace"
    )
}

/// SOUNDNESS R536 §E1 REACH PROBE — true for the names R536 ADDED to either list, and for nothing
/// else. Every consumer of the two lists is instrumented through this one predicate so "the branch
/// never ran" and "the branch ran and moved nothing" are distinguishable claims in the A/B, which is
/// the distinction R79/R85/R87/R92 each got wrong by measuring only the diff. Compiled in
/// unconditionally and gated at each call site on `CANDOR_R536_INSTR`.
pub(crate) fn is_r536_added_name(method: &str) -> bool {
    matches!(
        method,
        "next" | "next_back" | "nth" | "nth_back" | "find" | "rfind"
            | "min" | "max" | "min_by" | "max_by" | "min_by_key" | "max_by_key" | "reduce"
            | "peek" | "peek_mut" | "next_if" | "next_if_eq"
            | "pop" | "pop_if" | "pop_front" | "pop_back" | "pop_first" | "pop_last"
            | "front" | "back" | "front_mut" | "back_mut" | "first_mut" | "last_mut"
            | "remove" | "swap_remove"
            | "ok" | "replace"
            | "into_values"
    )
}

pub(crate) fn is_elem_last_param_adapter(method: &str) -> bool {
    matches!(method, "fold" | "rfold" | "try_fold" | "try_rfold" | "scan")
}

/// SOUNDNESS R349 — see `is_elem_last_param_adapter`. EVERY closure parameter is the element.
/// `eq_by`/`cmp_by`/`partial_cmp_by` are deliberately ABSENT: their second parameter is the OTHER
/// iterator's item, not this receiver's, so typing it from this element would FABRICATE.
pub(crate) fn is_elem_pair_adapter(method: &str) -> bool {
    matches!(
        method,
        "sort_by"
            | "sort_unstable_by"
            | "max_by"
            | "min_by"
            | "dedup_by"
            | "reduce"
            | "is_sorted_by"
            | "chunk_by"
            | "chunk_by_mut"
            | "select_nth_unstable_by"
    )
}

/// SOUNDNESS R349 — the (name, element type) bindings a TUPLE pattern takes from a per-slot element
/// answer (`Collector::resolve_elem_tuple`). Used by BOTH tuple consumers — the `for (_, g) in
/// xs.iter().enumerate()` binder and the `for_each(|(_, g)| ..)` closure parameter — because they are
/// the same question and this family's bugs recur wherever one question has two implementations.
///
/// STRICTLY ADDITIVE: a slot with no resolved type contributes no binding and is left ALONE rather than
/// cleared, and a pattern whose arity disagrees with the answer contributes NOTHING — an arity mismatch
/// means the shape is not what the resolver thinks it is, and binding positionally through it would
/// mistype every slot after the disagreement.
///
/// SOUNDNESS R538 — the slot carries a `Bound`, not a type STRING. R349 wrote it as a `String` and that
/// is the whole of R538: a `Vec<Box<dyn Sink>>` element has no concrete type to put in one, so the
/// dispatch half of the question could not be carried through this function even after the resolver
/// answered it. The pattern side is unchanged.
pub(crate) fn tuple_pat_elem_binds(
    pat: &syn::Pat,
    slots: Option<&[Option<crate::collector::Bound>]>,
) -> Vec<(String, crate::collector::Bound)> {
    let slots = match slots {
        Some(s) => s,
        None => return Vec::new(),
    };
    let inner = match pat {
        syn::Pat::Reference(r) => &*r.pat,
        syn::Pat::Paren(p) => &*p.pat,
        syn::Pat::Type(t) => &*t.pat,
        p => p,
    };
    let syn::Pat::Tuple(tup) = inner else { return Vec::new() };
    if tup.elems.len() != slots.len() {
        return Vec::new();
    }
    tup.elems
        .iter()
        .zip(slots)
        .filter_map(|(el, slot)| Some((single_pat_ident(el)?, slot.clone()?)))
        .collect()
}

/// SOUNDNESS R350 — OF THE ADAPTERS ABOVE, THE ONES THAT MUST **NOT** FALL BACK TO THE `returns`
/// INDEX when the receiver route answers nothing. This is a DENYLIST, and the direction is the whole
/// point: a name added to `is_element_preserving_adapter` in future falls back BY DEFAULT, which is
/// the safe direction. **The allowlist spelling is what caused R350 in the first place** — R347
/// unified the two element-resolver lists and the dispatch arm's fallback stayed keyed on a
/// three-name allowlist (`get`/`get_mut`/`get_or_init`), so the twenty names that moved into that arm
/// silently lost the `returns`-index route they had always had. Every one became a purity CLAIM over a
/// caller-supplied trait object. See `candor-denylist-over-allowlist`: when you narrow a sound
/// over-approximation, narrow with a denylist and say which direction it fails in.
///
/// **THESE SEVENTEEN, AND WHY EACH.** They are exactly the pre-R347 DISPATCH list minus the R101 cell
/// accessors — i.e. the set whose fallback was MEASURED bad, not the set that looked risky. Extending
/// the fallback to them cost 4 real rows their `invisible` disclosure across 78 registry crates
/// (sea-query-derive `iden::find_attr`, wit-bindgen-rust `declare_import`, x509-parser 0.17/0.18
/// `find_attribute`) — each an `xs.iter().find(..)` whose closure param stopped resolving through the
/// field route once a local `fn iter` answered for `.iter()`. `returns` is keyed by bare method LEAF
/// crate-wide, so one local `fn iter` answers for EVERY `.iter()` in the crate; these are the names a
/// crate is most likely to define itself.
///
/// Everything else in the union — the R346 iterator adapters, the R345 `as_deref` family, `clone`,
/// `to_vec`, `first`, `last`, and the R101 cell accessors — falls back, which is byte-for-byte the
/// route it took before R347 for the empty-receiver path — though note the arm now tries
/// `resolve_elem_trait_leaves(receiver)` FIRST and short-circuits, which pre-R347 it did not for these
/// names; that ordering is the safe direction (a resolved receiver beats a leaf-keyed guess) but the
/// first draft of this sentence said "byte-for-byte" without the qualifier.
///
/// `the_receiver_only_denylist_is_a_subset_of_the_adapter_union` in the test module asserts BOTH
/// directions: that each of these seventeen IS in the union, and that a name deliberately OUTSIDE the
/// union (`map`, `flat_map`, `zip`, `windows`, …) is not on this denylist. **The first draft of this
/// comment named `partition_is_total`, a symbol that does not exist, and claimed a guarantee the test
/// did not make** — it walked a hardcoded literal, so adding an out-of-union name here passed 430/430.
/// Both were found by review, and both are the class this very function was written to close: a
/// sentence that makes its own diff look correct.
pub(crate) fn is_receiver_only_adapter(method: &str) -> bool {
    matches!(
        method,
        "iter" | "into_iter" | "iter_mut" | "drain" | "as_slice" | "as_mut_slice"
            | "values" | "values_mut"
            | "lock" | "unwrap" | "expect" | "borrow" | "borrow_mut" | "read" | "write"
            | "as_ref" | "as_mut"
    )
}

/// SOUNDNESS R308 — PARSE A FILE, AND IF AND ONLY IF THAT FAILS, RETRY ONCE WITH RUST-2015 BARE
/// CLOSURE-TRAIT OBJECTS NORMALISED.
///
/// **THE DEFECT.** `syn` parses `&dyn Fn(..)` and rejects the 2015 spelling `&Fn(..)`, and a parse
/// failure is per-FILE, so ONE elided `dyn` drops every function in the file. Measured on
/// `serial-core-0.4.0`: 802 lines, 35 bodied fns, the entire crate reports zero rows over
/// `fn reconfigure(&mut self, setup: &Fn(&mut SerialPortSettings) -> ::Result<()>)`. Two-line repro:
/// `&Fn(&mut u8)` beside a `std::fs::read` gives analyzed=0 / rows=0; `&dyn Fn(&mut u8)` gives
/// analyzed=1 / rows=1. The arrow is not required — `&Fn(&mut u8)` alone does it.
///
/// **WHY THIS CANNOT REGRESS A FILE THAT PARSES TODAY, by construction rather than by care.** The
/// rewrite runs ONLY on text `syn` has already rejected. A file that parses is returned from the first
/// attempt and never sees the transform, so the blast radius is exactly the set of files that
/// currently contribute nothing. The worst case for a file in that set is that it still fails, which
/// is where it already was.
///
/// **AND THE PARSER IS THE VALIDATOR.** If the rewrite produced nonsense, `syn` rejects the retry and
/// we fall back — the normalisation cannot smuggle a mis-parse through, only fail to help. It is also
/// semantics-preserving where it fires: in the 2015 edition `Fn(..)` in type position IS `dyn Fn(..)`,
/// which is why rustc's own migration is this same insertion.
///
/// **SCOPE, and why it is not "insert `dyn` before every bare trait".** A general 2015 trait object
/// (`&Error`, `Box<Error>`) cannot be told from a type by syntax, so normalising it would need name
/// resolution. `Fn`/`FnMut`/`FnOnce` followed by `(` are unambiguous — they are traits, never types —
/// which is the whole family the row names and the only one attempted. The match additionally requires
/// a preceding `&`, `<` or `:` so a `Fn(` inside a string literal is not touched.
/// SOUNDNESS R1827 — a RAW identifier as a macro's name (`r#mrf!()` calling `macro_rules! mrf`, `mrg!()` calling `macro_rules!
/// r#mrg`) names the same macro as the plain one, and every macro reader compares names as strings, so the call bound to no
/// definition and read ABSENT over the expansion's effect (EXECUTED). The `r#` of a macro-name position (an identifier followed by
/// `!`, or the name after `macro_rules!`) is blanked to two spaces, which keeps every byte offset, line and column; a raw string
/// (`r#"..`) is not an identifier and is untouched.
/// Every Rust keyword, strict, reserved and edition-dependent (`async`, `await`, `dyn`, `try`, `gen`): an identifier spelled `r#<kw>`.
fn is_rust_keyword(s: &str) -> bool {
    matches!(s, "as" | "break" | "const" | "continue" | "crate" | "else" | "enum" | "extern" | "false" | "fn" | "for" | "if" | "impl"
        | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut" | "pub" | "ref" | "return" | "self" | "Self" | "static" | "struct"
        | "super" | "trait" | "true" | "type" | "unsafe" | "use" | "where" | "while" | "async" | "await" | "dyn" | "abstract"
        | "become" | "box" | "do" | "final" | "macro" | "override" | "priv" | "typeof" | "unsized" | "virtual" | "yield" | "try"
        | "gen" | "union" | "macro_rules" | "raw" | "safe")
}

fn unraw_macro_names(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("r#") {
        return std::borrow::Cow::Borrowed(text);
    }
    let b = text.as_bytes();
    let is_id = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out: Vec<u8> = b.to_vec();
    let mut changed = false;
    let mut i = 0usize;
    while i + 2 < b.len() {
        if b[i] == b'r' && b[i + 1] == b'#' && (i == 0 || !is_id(b[i - 1])) && (b[i + 2].is_ascii_alphabetic() || b[i + 2] == b'_') {
            let mut j = i + 2;
            while j < b.len() && is_id(b[j]) {
                j += 1;
            }
            let mut k = j;
            while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                k += 1;
            }
            let bang = k < b.len() && b[k] == b'!' && !(k + 1 < b.len() && b[k + 1] == b'=');
            let before = text[..i].trim_end();
            // A name that is raw BECAUSE it is a keyword (`r#yield`, `r#async`, `r#try`) stays raw: unblanked it no longer parses
            // as a macro name (Fable merge review, block 1: the file went unanalyzed), and it cannot mismatch, because a keyword
            // macro name must be spelled raw at every site.
            if (bang || before.ends_with("macro_rules!")) && !is_rust_keyword(&text[i + 2..j]) {
                out[i] = b' ';
                out[i + 1] = b' ';
                changed = true;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    if !changed {
        return std::borrow::Cow::Borrowed(text);
    }
    match String::from_utf8(out) {
        Ok(s) => std::borrow::Cow::Owned(s),
        Err(_) => std::borrow::Cow::Borrowed(text),
    }
}

pub(crate) fn parse_file_2015_tolerant(text: &str) -> Option<(syn::File, bool)> {
    let unraw = unraw_macro_names(text);
    let text: &str = &unraw;
    let first = match syn::parse_file(text) {
        Ok(f) => return Some((f, false)),
        Err(e) => e,
    };
    let mut out = String::with_capacity(text.len() + 32);
    let b = text.as_bytes();
    let mut i = 0usize;
    let mut rewrote = false;
    while i < b.len() {
        let rest = &text[i..];
        let hit = ["Fn(", "FnMut(", "FnOnce("]
            .iter()
            .find(|k| rest.starts_with(**k))
            .filter(|_| {
                // TYPE POSITION, approximated by the token that introduces it. Also refuse when the
                // previous non-space char could make this an identifier tail (`MyFn(`) or when `dyn`
                // or `impl` is already there.
                let before = text[..i].trim_end();
                // `=` is the TYPE-ALIAS position — `type Action = Fn(&siginfo_t) + Send + Sync;`,
                // which is signal-hook-registry 1.4.8 lib.rs:140 and was the second real instance,
                // found in seconds by the `PARSEFAIL` diagnostic below after the first one cost an
                // hour of bisecting. It is as unambiguous as the others: `Fn` is a trait, and a trait
                // is the only thing that can follow `=` in a type alias.
                // `:` IS DELIBERATELY NOT HERE, and the reason is measured. It is ambiguous between a
                // parameter type (`setup: &Fn(..)`, a trait object) and a GENERIC BOUND
                // (`F: Fn() + Sync + Send`, where `dyn` is a syntax error) — signal-hook-registry
                // 1.4.8 lib.rs:576 has both in one file. Dropping it costs nothing: every real trait
                // object is already reached by `&`, `<` or `=`, because a bare `x: Fn()` parameter is
                // unsized and does not compile in any edition.
                //
                // The wrong version of this shipped for about a minute and was caught by `syn`
                // rejecting the retry rather than by review — which is the safety property working
                // exactly as designed, and the reason a rewrite that only ever sees already-failing
                // source can afford to be approximate.
                (before.ends_with('&') || before.ends_with('<') || before.ends_with('='))
                    && !before.ends_with("==")
            });
        match hit {
            Some(k) => {
                out.push_str("dyn ");
                out.push_str(k);
                i += k.len();
                rewrote = true;
            }
            None => {
                let c = text[i..].chars().next().unwrap();
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    if !rewrote {
        report_parse_error(&first, text);
        return None;
    }
    match syn::parse_file(&out) {
        Ok(f) => Some((f, true)),
        Err(e) => {
            report_parse_error(&e, text);
            None
        }
    }
}

/// SOUNDNESS R308 — say WHY a file could not be parsed, when asked.
///
/// The `unanalyzed` entry a failed parse produces reads `"source failed to read/parse"` and carries
/// nothing else, so identifying the construct means bisecting the file by hand — which is how R308 was
/// found and it cost an hour. `syn`'s error already knows the line, the column and the token it choked
/// on; it was simply being dropped with `.ok()`. Behind `CANDOR_ALIAS_DEBUG` (the same switch the §E1
/// hit counters use) rather than in the report, because a parse error is a diagnostic for whoever is
/// extending the scanner, not a fact about the scanned crate's effects.
fn report_parse_error(e: &syn::Error, text: &str) {
    if !candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
        return;
    }
    let start = e.span().start();
    let line = text.lines().nth(start.line.saturating_sub(1)).unwrap_or("");
    eprintln!(
        "PARSEFAIL {}:{} — {} | {}",
        start.line,
        start.column,
        e,
        line.trim().chars().take(100).collect::<String>()
    );
}

/// SOUNDNESS R140/R287 — RECORD A SECOND TARGET FOR A NAME BOUND TWICE, in a COMPANION map rather
/// than by making `out` multi-valued.
///
/// Two `use` items can bind one name under mutually-exclusive `#[cfg]`s. `out` is single-valued, so the
/// second silently overwrites the first and the answer is decided by SOURCE ORDER: with the unix arm
/// written first, `run_it` reads pure over a real `Command::new("true").status()`; swapping only those
/// two lines charges `Exec`. That is R140, live at 221 crates / 451 sites.
///
/// **WHY A COMPANION MAP AND NOT A JOINED VALUE IN `out`.** `record_alias` already joins alternatives
/// with `ALIAS_ALT_SEP`, and routing this insert through it was the obvious fix — it is also wrong: the
/// collector reads these maps at 34 sites and only 17 places in the whole crate are join-aware, so a
/// joined value would flow into path construction as a literal and produce malformed paths, which land
/// as fabrication or as silence depending where. Measured before writing this: the obvious fix did not
/// even fire, because `collect_use` has TWO callers and the alias substitution that builds a call's path
/// runs through the OTHER one (R213's double-collection shape, in a second place).
///
/// So `out` keeps exactly the value it has today — every existing reader is untouched — and the
/// collision is recorded beside it. This mirrors `fn_alias`, which already holds a LIST of targets for
/// a `let`-bound function alias and whose call site already pushes every target beyond the first as its
/// own edge so the row carries the UNION. A `use` alias simply never reached that machinery.
///
/// **SOUNDNESS R375 — THE PARAGRAPH ABOVE IS HALF WRONG AND IS KEPT SO THE CORRECTION IS LEGIBLE.** It
/// argues a joined value "would flow into path construction as a literal and produce malformed paths".
/// The companion map did exactly that: `prev` is read straight out of `out`, and `out` ALREADY holds
/// `ALIAS_ALT_SEP`-joined values written by `record_alias` and seeded by `seed_mod_aliases` —
/// `arc-swap` binds `Arc` to `alloc::sync::Arc<SEP>std::sync::Arc`, `axum` binds `FromRef` to a
/// trait/derive-macro pair. The call site then built `format!("{t}::{rest}")` over one, so the suffix
/// reached only the LAST arm and `alloc::sync::Arc` lost its `::new`. Fixed at the point the value
/// ENTERS rather than at each place it is read: the arms are SPLIT here, so `alts` can only ever hold
/// flat single paths and every consumer's concatenation is safe by construction. 7 live sites / 6
/// crates (`jiff` ×2, `redis` ×3, `similar`), all previously inert.
///
/// **SOUNDNESS R370 — THE ARM-SET TEST IS "DID THIS ITEM LIST BIND THE NAME TWICE", which this helper
/// did not have.** It fired on "this name already had a different value in `out`" and nothing more, so
/// ordinary legal SHADOWING was recorded as an alternative and the union charged a binding the code
/// cannot reach: an inline `mod inner { use std::vec::Vec as Cmd; }` under a file-level `use
/// std::process::Command as Cmd` read `["Exec"]` — Rust does not propagate a parent's imports into an
/// inline `mod` at all — and so did a body that DECLARES the name, while rustc itself says
/// `warning: unused import`. Gate teeth measured: `deny Exec` 0→1, bare `pure` 0→1, scoped
/// `deny Exec <fn>` 0→1. 676 of 1,168 collision records over 1,545 registry crates had no `#[cfg]`.
///
/// **A CFG TEST WAS THE FIRST FIX AND IT WAS TOO BLUNT — the corpus priced it and the price is the
/// reason this rule is the one it is.** Requiring a `#[cfg]` also silences a same-file pair that is
/// genuinely two live bindings in two NAMESPACES: `tracing-subscriber`'s `fmt_layer.rs` binds `format`
/// to `crate::fmt::format` (a MODULE) on line 3 and to `alloc::format` (the MACRO) on line 7, source
/// order picks the macro, and `Layer::default` lost three real call edges to `fmt::format::*`. Same
/// shape cost `lettre`, `quinn-proto` and `aws-smithy-types` their blind-spot disclosures. Two `use`
/// items binding one name in ONE list is E0252 unless they are cfg-gated or in different namespaces —
/// and in BOTH of those cases keeping every target is right, so the list is the test and the `#[cfg]`
/// is not. Inheritance is what must be excluded, and `seen` excludes exactly it.
///
/// The narrowing is a DENYLIST on the recording side and it fails in the pre-R140 direction: an
/// inherited rebind goes back to being decided by source order, which is no worse than before this
/// helper existed and strictly better than a fabricated edge with gate teeth.
///
/// R140 — note that `name` now names a SECOND, different target. `out` is left alone; the alternative
/// is appended to `alts`, deduped, with the value `out` already held recorded first so the set is the
/// whole arm set rather than only the losers.
fn note_use_collision(
    out: &HashMap<String, String>,
    alts: &mut HashMap<String, Vec<String>>,
    name: &str,
    target: &str,
) {
    let prev = match out.get(name) {
        Some(p) if p != target => p.clone(),
        _ => return,
    };
    let e = alts.entry(name.to_string()).or_default();
    // R375 — SPLIT, never push a joined value. `prev` can already carry `ALIAS_ALT_SEP` arms.
    let push = |t: &str, e: &mut Vec<String>| {
        for arm in t.split(crate::decls::ALIAS_ALT_SEP) {
            if !arm.is_empty() && !e.iter().any(|x| x == arm) {
                e.push(arm.to_string());
            }
        }
    };
    if e.is_empty() {
        push(&prev, e);
    }
    push(target, e);
}

/// Expand one `use` TREE into `out`, recording `#[cfg]` arm-set collisions in `alts`.
///
/// `seen` is the set of names ALREADY BOUND BY THIS ITEM LIST — the arm-set test. See
/// `note_use_collision`'s R370 paragraph. It is per-SCOPE, so it is threaded through the `Path`/`Group`
/// recursion and accumulated across the sibling `use` items of one list.
/// SOUNDNESS R1541 / I1 stage 2 — `collect_use` for a whole `use` ITEM, keeping a LEADING `::` on the globs it records.
/// `use ::dep::prelude::*;` names the extern crate `dep` even where the crate also has a module `dep`; `collect_use` sees
/// only the tree, so the glob was stored as `dep::prelude` and a bare call through it resolved against the LOCAL module,
/// naming nothing — the `invisible:[dep]` disclosure was lost (hand-written: `mod dep1;` + `use ::dep1::prelude::*; g()`
/// read ABSENT on main). Stage 2 exposed it: time's benchmarks declare `mod rand09;` inside `mods![..]`, which is now
/// spliced, and `shuffle`'s `use ::rand09::prelude::*;` lost `invisible:[rand09]` on 129 rows. The glob is now stored
/// `::dep::prelude`, which `expand` already reads as an extern path (R1697). `CANDOR_I1S2_LCGLOB_OFF=1` restores the old
/// spelling.
pub(crate) fn collect_use_item(
    u: &syn::ItemUse,
    out: &mut HashMap<String, String>,
    alts: &mut HashMap<String, Vec<String>>,
    seen: &mut std::collections::HashSet<String>,
) {
    if u.leading_colon.is_none() || candor_report::env::switch("CANDOR_I1S2_LCGLOB_OFF") {
        collect_use(&u.tree, String::new(), out, alts, seen);
        return;
    }
    collect_use(&u.tree, String::new(), out, alts, seen);
    // Every glob this item records, spelled as `collect_use` stored it, is listed under `LCGLOB_KEY`.
    fn globs(t: &syn::UseTree, prefix: String, v: &mut Vec<String>) {
        let join = |p: &str, s: &str| if p.is_empty() { s.to_string() } else { format!("{p}::{s}") };
        match t {
            syn::UseTree::Path(p) => globs(&p.tree, join(&prefix, &p.ident.to_string()), v),
            syn::UseTree::Group(g) => g.items.iter().for_each(|i| globs(i, prefix.clone(), v)),
            syn::UseTree::Glob(_) if !prefix.is_empty() => v.push(prefix),
            _ => {}
        }
    }
    let mut v = Vec::new();
    globs(&u.tree, String::new(), &mut v);
    if !v.is_empty() {
        let e = out.entry(LCGLOB_KEY.to_string()).or_default();
        for g in v {
            if !e.split('\u{1}').any(|x| x == g) {
                if !e.is_empty() {
                    e.push('\u{1}');
                }
                e.push_str(&g);
            }
        }
    }
}

/// I1 stage 2 — the globs a `use ::…::*` (leading `::`) recorded: their head is the extern crate, never a local module.
pub(crate) const LCGLOB_KEY: &str = "*lcglobs";

pub(crate) fn collect_use(
    tree: &syn::UseTree,
    prefix: String,
    out: &mut HashMap<String, String>,
    alts: &mut HashMap<String, Vec<String>>,
    seen: &mut std::collections::HashSet<String>,
) {
    let join = |p: &str, s: &str| if p.is_empty() { s.to_string() } else { format!("{p}::{s}") };
    // A crate-LOCAL re-bind (`use crate::net`, `use super::net`) names a target in THIS crate. Store what
    // that target ALREADY resolves to in the (inherited) `use` map rather than the literal `crate::net`,
    // which names no local def and reads silent-pure (iso_B): a submodule's `use crate::net` must inherit
    // the crate-root `net` binding — a direct `use mycore::net` (→ `mycore::net`) or a glob re-export
    // (→ `mycore::…::net`). Resolving the FULL rebind path through `expand` (which follows the glob
    // fallback) recovers the origin crate; a target that resolves to nothing local is stored as-is.
    let rebound = |full: &str, out: &HashMap<String, String>| -> String {
        // SOUNDNESS R378 — `super::X` IS RE-RESOLVED ONLY INSIDE AN INLINE MODULE, AND ONLY WHEN `X`
        // IS A NAME THE ENCLOSING MODULE ACTUALLY IMPORTS. Both halves are load-bearing, and each was
        // measured by the corpus rows the other one broke. Inside an INLINE module, `out` starts as the parent's `use` map
        // (`submodule_uses`), so `use super::proc_alias` names a binding that is right there — and
        // storing the literal `super::proc_alias` names no local def, so the origin was LOST and every
        // call through it read silent-pure. Measured: `mod inner { use super::proc_alias; fn via_super()
        // { proc_alias::Command::new("true").status(); } }` reported ABSENT while the identical call in
        // the parent charged `Exec`. Found because R370's cfg gate stopped R140's union from ACCIDENTALLY
        // masking it — the union had been pushing the parent's binding as a second edge, which papered
        // over this for the effect but not for the row.
        //
        // The narrowing is the whole safety argument, and the comment below is why it is needed: a
        // `super::` path is RELATIVE to a module whose path `collect_use` does not know, so re-resolving
        // one blindly drops the module context and breaks tail2's link to a LOCAL def (clap's
        // `super::core::display_width`). Requiring the first segment to be a key in `out` distinguishes
        // the two exactly: `core` is a local MODULE and not a `use` key, so it keeps its literal; a
        // parent's imported alias is a key, and resolving it is the only way to keep its origin.
        //
        // AND THE SCOPE TEST IS THE OTHER HALF, measured after the first version of this shipped without
        // it. `out` is the ENCLOSING module's map only for an INLINE `mod` — `submodule_uses` clones it
        // and plants `SUPER_SCOPE_MARKER`. For a FILE module `out` is that FILE's own map while `super::`
        // still means its parent, which is a different scope entirely. `hyper`'s `proto/h1/conn.rs` binds
        // `io` to `std::io` on line 2 and writes `use super::io::Buffered` on line 19, where `super::io`
        // is hyper's own `proto::h1::io` MODULE: without the marker test that resolved to
        // `std::io::Buffered`, dropped the local edge, and removed 19 rows from `hyper` — two of them
        // carrying a real `Log`. A full-registry A/B caught it, in the REMOVED column.
        // SOUNDNESS R400 — REVERTED 2026-09-14, AND THE REVERT IS THE FINDING.
        //
        // This was briefly `strip exactly one level, refuse beyond`, to kill a measured FABRICATION
        // (grandparent `Vec`, parent `Command`, `super::super::Runner` → a body that constructs a Vec
        // reported `['Exec']`). The justification I wrote was: "the grandparent's binding is not
        // recoverable here, because `submodule_uses` builds each inline module's map FROM its parent's,
        // so the grandparent's binding has already been SHADOWED".
        //
        // **THAT PREMISE IS FALSE, and a pre-release review falsified it at the root.** `decls.rs:244`
        // is `let mut subuses = uses.clone();` — it CLONES the parent's map and removes only the names
        // the inline module itself DECLARES. So `out` is a FLATTENED CHAIN and `out[X]` is the NEAREST
        // ENCLOSING binding of `X`. The grandparent's binding is shadowed only when the parent rebinds
        // that exact name — which is the UNCOMMON case for a program that compiles and spells
        // `super::super::X`. I generalised from my own fabrication fixture, in which the parent DID
        // rebind the name; that is the whole error.
        //
        // Measured, one variable, parent does NOT rebind:
        //     mod b { mod c { use super::super::Command; fn go() { Command::new("true").status(); } } }
        //   pre-refusal: `b::c::go` → ['Exec'], `deny Exec <fn>` exit 1
        //   with refusal: ABSENT, exit 0 — over a real spawn, with a direct-spawn control charging in
        //   the same scan.
        //
        // So the refusal closed the rarer FABRICATION and opened a commoner SILENT UNDER-REPORT, which
        // is the direction this family ranks worst. Reverted to the behaviour that was shipped for
        // months, and R400 is OPEN AGAIN with both halves measured rather than one.
        //
        // THE CORRECT FIX, for whoever takes it: refuse only when the PARENT'S OWN use-list binds the
        // head name — i.e. only when the grandparent really is shadowed. That fact exists at
        // `submodule_uses`'s call site (`decls.rs:153`) and is not threaded through; `out` alone cannot
        // tell an inherited entry from an own one. It is a real change to the recursion and wants its
        // own measured cycle, not a hurried one before a cut.
        let supers = {
            let mut r = full;
            while let Some(t) = r.strip_prefix("super::") { r = t; }
            r
        };
        if !std::ptr::eq(supers, full) && out.contains_key(crate::decls::SUPER_SCOPE_MARKER) {
            // SOUNDNESS R400 — DEPTH ≥ 2 IS RESOLVED AS AN EXPRESSION PATH IS, NOT AGAINST `out`. `out` is the
            // flattened chain and `out[X]` the NEAREST enclosing binding, so `use super::super::X` read the
            // PARENT's `X` whenever the parent rebinds it — both directions EXECUTED at 0.40.16 (grandparent
            // `Command`, parent `Vec`: the spawn ABSENT, `deny Exec` 0; reversed: a `Vec`-only body charged
            // `['Exec']`), plus depth 3 and a module alias. The same path WRITTEN IN AN EXPRESSION
            // (`super::super::Runner::new(..)`) was right in both directions, because it is absolutised
            // against this module's own path and resolved through the module-qualified alias map — the
            // binding of the module it names, not the nearest one. So the `use` value takes that route
            // (`anchored_value`), which is stored crate-rooted and re-expanded at each use. The refusal
            // 6b7acba tried instead was a silence (9889929). Only where this pass seeded the module path;
            // otherwise `anchored_value` declines and today's reading stands. Depth 1 is unchanged: there
            // the nearest binding IS the parent's. `CANDOR_R400_OFF` restores the old reading.
            let depth = (full.len() - supers.len()) / "super::".len();
            if depth >= 2 && !candor_report::env::switch("CANDOR_R400_OFF") {
                // The ancestor's own BINDING first, where `submodule_uses` carried it (`super::super::X` keys): that is
                // the binding the path names, whatever the module between rebinds. A name no ancestor `use` binds (an
                // item it DECLARES) has no key and takes the module-path route below.
                let segs: Vec<&str> = supers.split("::").collect();
                let key = format!("{}{}", crate::decls::SUPER_SCOPE_MARKER.repeat(depth), segs[0]);
                if let Some(v) = out.get(&key) {
                    let r = alias_join(v, &segs[1..]);
                    if candor_report::env::trace("CANDOR_R400_INSTR") {
                        eprintln!("R400ANCHOR\t{full}\tcarried\t{r}"); // §E1 REACH COUNTER, on the CHANGED branch only
                    }
                    return r;
                }
                if let Some(a) = anchored_value(full, out) {
                    // …and then read exactly as the equivalent `use crate::<that path>` is (the crate-root branch
                    // at the end of this closure): a root re-export or module-qualified alias that fires is
                    // followed, else the crate-rooted literal is kept. Without this a grandparent that is the
                    // CRATE ROOT (`use super::super::Runner` in an inline mod of a file module) stored
                    // `crate::Runner`, which no later expansion reads.
                    let r = match a.strip_prefix("crate::") {
                        Some(local) => {
                            let e = expand(&a, out);
                            if e == local { a.clone() } else { e }
                        }
                        None => a.clone(),
                    };
                    if candor_report::env::trace("CANDOR_R400_INSTR") {
                        eprintln!("R400ANCHOR\t{full}\t{a}\t{r}"); // §E1 REACH COUNTER, on the CHANGED branch only
                    }
                    return r;
                }
            }
            let head = supers.split("::").next().unwrap_or(supers);
            // RESOLVER STEP 1 — `use super::X` at depth 1 names the PARENT's `X`. The bare key is the parent's binding unless
            // `submodule_uses` replaced it with this module's extern-prelude answer; the carried `super::X` key is still the
            // parent's, so where the two differ the parent's is put back for this one expansion.
            let prelude_set = depth == 1
                && !step1_scope_off()
                && out.get(SCOPE_PRELUDE_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == head));
            if prelude_set {
                let mut parent = out.clone();
                match out.get(&format!("{}{head}", crate::decls::SUPER_SCOPE_MARKER)) {
                    Some(c) => {
                        parent.insert(head.to_string(), c.clone());
                    }
                    None => {
                        parent.remove(head);
                    }
                }
                if parent.contains_key(head) {
                    let resolved = expand(supers, &parent);
                    if resolved != supers {
                        return resolved;
                    }
                }
                return anchored_value(full, out).unwrap_or_else(|| full.to_string());
            }
            if out.contains_key(head) {
                let resolved = expand(supers, out);
                if resolved != supers {
                    return resolved;
                }
            }
            return anchored_value(full, out).unwrap_or_else(|| full.to_string());
        }
        // VEIN A — a `self::`/`super::` VALUE is relative to the module this `use` is written in, and
        // `out` is that module's own map whenever it carries `MODPATH_KEY` (`submodule_uses` strips the
        // key from an inherited map, so a present one is never a parent's). Stored crate-ROOTED so it
        // cannot be re-read against a different module later: an inline child inherits this map by
        // clone, and a `self::a::Tx` read in the child would name the CHILD's `a`, one level off — the
        // R400 shape. An absolute value means the same thing from everywhere. Without it,
        // `fn f_use() { use self::a::Tx; Tx::grab(p) }` stored `self::a::Tx`, which `arm_exact_target`
        // could only strip to the relative `a::Tx::grab`, tied, and R830's `x::f_use` went ABSENT.
        if matches!(full.split("::").next(), Some("self" | "super")) {
            if let Some(a) = anchored_value(full, out) {
                return a;
            }
            // …and `self::X::…` where this module says `extern crate X;` is that EXTERN crate's path,
            // stored as the crate's own spelling (lazy_static's `core_lazy`: `extern crate spin; use
            // self::spin::Once;`). Kept `self::`-headed, every later expansion read it as a local path,
            // the typed `self.0.call_once(..)` named nothing, and the chained join into `spin` went with it.
            if let Some(rest) = full.strip_prefix("self::") {
                let head = rest.split("::").next().unwrap_or(rest);
                if rest.contains("::")
                    && out.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == head))
                {
                    return rest.to_string();
                }
            }
        }
        // SOUNDNESS R1710 — `use ffi::unlink;` / `use mystd::fs;` whose head is a RENAMED extern crate (the root's, in the
        // extern prelude, or this module's own `extern crate X as ffi;`) imports from `X`: stored as `X::unlink`, the value
        // `use X::unlink;` stores. The literal `ffi::unlink` named no unit (EXECUTED: ABSENT, `deny Fs` 0 over an `unlink`).
        if let Some(v) = extern_alias_head(full, out) {
            return v;
        }
        // ONLY a `crate::`-rooted re-bind (`use crate::net`) is re-resolved: `crate::X` names the CRATE
        // ROOT, where a re-export can bring an external name into scope. `self::`/`super::` are RELATIVE to
        // the current module (whose path `collect_use` doesn't know) — a `use super::core::foo` must keep
        // its literal so downstream tail2 resolution (`core::foo`) links it to the local def; re-resolving
        // it here would DROP the module context and break that edge (clap's `super::core::display_width`).
        // A non-`crate` path is likewise authoritative and stored as-is.
        if full.split("::").next() != Some("crate") {
            return full.to_string();
        }
        // `crate::net` — does the crate ROOT re-export `net`? Consult the seeded root re-exports via
        // `expand` (a crate-root DIRECT re-export `pub use x::net`, iso_B/iso_D/reqwest; or the crate's
        // UNIQUE re-export glob `pub use x::…::*`, iso_A/iso_C/sqlx). `expand` strips the `crate::` root, so
        // an UNRESOLVED `crate::net` comes back as the bare local path `net` (unchanged meaning); a FIRED
        // re-export comes back rooted at the external crate (`mycore::…::net`, `http::header`). Take the
        // resolved value ONLY when a re-export actually fired — else keep the literal `crate::net` so a
        // genuine crate-local `net` module still resolves by tail2 (no meaning change, no fabrication).
        // This closes the cardinal-sin hole: a cross-crate effect reached via a root re-export was read
        // silent-pure because `crate::net` named no local def and disclosed no origin crate.
        let local = full.strip_prefix("crate::").unwrap_or(full);
        let resolved = expand(full, out);
        if resolved == local { full.to_string() } else { resolved }
    };
    match tree {
        syn::UseTree::Path(p) => collect_use(&p.tree, join(&prefix, &p.ident.to_string()), out, alts, seen),
        syn::UseTree::Name(n) => {
            let id = n.ident.to_string();
            if id == "self" {
                // `use a::b::{self, ..}` imports the MODULE `b` itself under name `b` → map `b -> a::b`
                // so a later `b::func()` resolves. Without this, `self` was mapped uselessly as
                // `b::self` and the module alias was lost. (Found on coreutils `ls`: `use std::fs::{self,
                // Metadata}` then `fs::read_dir` was unresolved → a file lister reporting ZERO Fs.)
                if let Some(last) = prefix.rsplit("::").next() {
                    let v = rebound(&prefix, out);
                    if !seen.insert(last.to_string()) {
                        note_use_collision(out, alts, last, &v);
                    }
                    out.insert(last.to_string(), v);
                }
            } else {
                let v = rebound(&join(&prefix, &id), out);
                if !seen.insert(id.clone()) {
                    note_use_collision(out, alts, &id.clone(), &v);
                }
                out.insert(id.clone(), v);
            }
        }
        syn::UseTree::Rename(r) => {
            let v = rebound(&join(&prefix, &r.ident.to_string()), out);
            if !seen.insert(r.rename.to_string()) {
                note_use_collision(out, alts, &r.rename.to_string(), &v);
            }
            out.insert(r.rename.to_string(), v);
        }
        syn::UseTree::Group(g) => {
            for t in &g.items {
                collect_use(t, prefix.clone(), out, alts, seen);
            }
        }
        // A GLOB re-export `use PATH::*` brings PATH's public items into scope under their own names. We
        // can't enumerate those names syntactically (PATH's source may be an unscanned external crate), but
        // a later call `name::foo` — where `name` resolves to no local module and no direct `use` — is
        // then attributable to PATH's crate (`PATH::name::foo`). Record the glob PATH so `expand` can apply
        // it as a fallback. ONLY external-rooted globs (`mycore::driver_prelude::*`) are recorded: a
        // crate-LOCAL glob (`crate::prelude::*`) attributes to no external crate, and its names resolve
        // locally through tail2 anyway. Without this, a cross-crate effectful call reached via a driver-
        // prelude glob (`use sqlx_core::driver_prelude::*; net::connect(..)`) read SILENT-PURE and was
        // disclosed NOWHERE — the cardinal sin (sqlx `PgStream::connect`).
        syn::UseTree::Glob(_) => {
            // SOUNDNESS R1710 — `use crate::ffi::*;` / `use self::ffi::*;` over a renamed extern crate is a glob of the extern
            // crate `X` (`use X::*;`); as written it was crate-local and recorded nowhere a glob candidate is drawn from.
            let prefix = extern_alias_glob(&prefix, out).unwrap_or(prefix);
            // VEIN A — every glob, local or not, for `glob_origin`'s "exactly one, and not local" test.
            if !prefix.is_empty() {
                let e = out.entry(ALLGLOB_KEY.to_string()).or_default();
                if !e.is_empty() {
                    e.push('\u{1}');
                }
                e.push_str(&prefix);
            }
            let rooted_local = matches!(prefix.split("::").next(), Some("crate" | "self" | "super"));
            if !prefix.is_empty() && !rooted_local {
                let e = out.entry(GLOB_KEY.to_string()).or_default();
                // `\u{1}`-separated list (a char that can't appear in a path) — a module may have several.
                if e.is_empty() {
                    *e = prefix;
                } else {
                    e.push('\u{1}');
                    e.push_str(&prefix);
                }
            }
        }
    }
}

/// VEIN A — a `self::`/`super::` `use` value made crate-root-absolute against the module whose map
/// `out` is, through `expand` so a re-export or alias on the way is followed exactly as for a written
/// path. `None` when `out` does not know its module (no `MODPATH_KEY`) or the path walks above the
/// root — the caller then keeps the literal, which is today's answer.
fn anchored_value(full: &str, out: &HashMap<String, String>) -> Option<String> {
    let segs: Vec<&str> = full.split("::").collect();
    if let Some(r) = root_one_segment(&segs, out) {
        return Some(r);
    }
    absolutise(&segs, out)?;
    // NOT alias-followed: the value names what the `use` names. Following a local type alias here
    // would bake the TARGET into the binding and leave no way back to an `impl` written on the alias
    // itself (see `expand_noalias`); a later `expand` of a path through this binding still follows it.
    Some(expand_noalias(full, out))
}

/// SOUNDNESS R1287 — a `self::`/`super::` `use` value that lands on a ONE-segment name at the CRATE ROOT (`use
/// super::{log_sendmsg_error, ..}` in quinn-udp's `unix.rs`): `absolutise` declines it (a `crate::f` prefix would break a
/// tail2 key), so the value stayed the literal `super::log_sendmsg_error`, which no resolution route reads — the
/// module's `send` lost its edge to the root's `log_sendmsg_error` (`Instant::now` → Clock). `crate::f` is exactly the
/// spelling R1154's crate-root route resolves (`use crate::f`), so the value takes it.
fn root_one_segment(segs: &[&str], out: &HashMap<String, String>) -> Option<String> {
    let modpath = out.get(MODPATH_KEY)?;
    let depth = if modpath.is_empty() { 0 } else { modpath.split("::").count() };
    let mut ups = 0usize;
    let mut i = 0usize;
    while let Some(h) = segs.get(i) {
        match *h {
            "self" => {}
            "super" => ups += 1,
            _ => break,
        }
        i += 1;
    }
    if i == 0 || ups != depth || segs.len() != i + 1 {
        return None;
    }
    let name = segs[i];
    if out.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == name)) {
        return None;
    }
    // SOUNDNESS R1710 — `use super::ffi;` naming the ROOT's `extern crate X as ffi;` names the extern crate `X`, exactly as
    // `use crate::ffi;` resolves (through the seeded `crate::ffi`); the literal `crate::ffi` names no unit.
    if !r1710_off() && out.get(XALIAS_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == name)) {
        if let Some(v) = out.get(&format!("crate::{name}")) {
            if candor_report::env::trace("CANDOR_R1710_INSTR") {
                eprintln!("R1710SUPER\t{}\t{v}", segs.join("::")); // §E1 REACH COUNTER
            }
            return Some(v.clone());
        }
    }
    Some(format!("crate::{name}"))
}

/// The CRATE-ROOT re-exports that a `use crate::name` in ANY file (even another one) resolves through —
/// a crate is scanned FILE-BY-FILE with a fresh `use` map per file, so a submodule's `use crate::net`
/// otherwise can't see that the crate ROOT re-exported `net` (from a `pub use x::prelude::*` glob or a
/// `pub use x::net`). Collected once from the root file (`lib.rs`/`main.rs`, module path ""), keyed by
/// the introduced name, and seeded into every file's `use` map under `crate::<name>` so resolution of a
/// crate-rooted path finds them WITHOUT letting a bare `net::foo` (which Rust would NOT resolve to a root
/// re-export) pick them up. The single glob is stored under `crate::` + `GLOB_KEY`. Real-world seam:
/// sqlx-postgres re-exports the whole `sqlx_core::driver_prelude::*` at its root; every driver file then
/// does `use crate::net; net::connect_tcp(..)` — the TCP dial that read SILENT-PURE before this.
pub(crate) fn collect_root_reexports(items: &[syn::Item], include_tests: bool) -> HashMap<String, String> {
    let mut m = HashMap::new();
    // R140 — a re-export collision is a DIFFERENT question (glob fan-out, R190's territory), so this
    // caller discards the companion map rather than pretending to answer it. Scoping the change to the
    // `use`-alias case is deliberate: it is the one with a measured defect and a measured fixture.
    let mut _alts = HashMap::new();
    collect_item_uses(items, include_tests, &mut m, &mut _alts);
    m.remove(R1913_OWN_KEY); // a module's own imports are not a crate-wide re-export
    m
}

/// SOUNDNESS R123 — THE ONE RULE for "does this `use` item bind a name in the build we are describing".
///
/// `collect_use` inserts into a `HashMap`, so the LAST spelling of a name wins, and the idiomatic
/// mocking pair is two MUTUALLY EXCLUSIVE `cfg`s:
///
///     #[cfg(not(test))] use std::process::Command as Runner;
///     #[cfg(test)]      use crate::mockproc::Runner;      // <- typed second, so the MOCK won
///
/// With the test arm collected, a PRODUCTION scan resolved `Runner::new(p).status()` through a mock that
/// is pure by construction: `run` vanished from `functions[]` entirely, and which answer you got was
/// decided by SOURCE ORDER. Measured on the published binary, over two crates identical in every byte
/// but the order of those two lines, BOTH compiled and RUN in a normal (non-test) build — each printed
/// `ran=true`, i.e. each really spawned `/usr/bin/true`.
///
/// FIVE SITES ANSWERED THIS QUESTION AND ONLY TWO APPLIED THE FILTER (`collect_module_glob`,
/// `collect_reexports`). `scan_items`, `collect_decls` and `collect_root_reexports` did not, and the
/// last had no `include_tests` PARAMETER to apply — the one site of the five that could not even express
/// the question. They all call this now, so there is one authority rather than five hand-rolled loops
/// free to drift apart again.
pub(crate) fn use_item_applies(u: &syn::ItemUse, include_tests: bool) -> bool {
    // SOUNDNESS R140 — this function's own doc calls itself "THE ONE RULE for does this `use` item bind
    // a name in the build we are describing", and it answered only the `test` half. `is_cfg_inactive`
    // is the authority for the OTHER half and already exists: a `#[cfg(feature = "x")]` on a feature
    // that is DECLARED and INACTIVE is `Some(false)`, so the item binds nothing in this build and
    // keeping it made a second arm compete with the real one.
    //
    // This is the DECIDABLE half only. `cfg_eval` deliberately returns `None` for `unix`, `windows` and
    // `target_os` — a source scan does not assume a target — so a platform-gated pair is genuinely
    // undecidable here and is handled the other way, by `record_alias` keeping BOTH arms so the answer
    // stops depending on source order. Dropping a decidable arm and hedging an undecidable one are the
    // two halves of one fix, and neither is sufficient alone: without this, an inactive feature arm
    // would turn a precise answer into `Unknown`; without the join, a platform arm would still be
    // decided by whichever line was written last.
    if is_cfg_inactive(&u.attrs) {
        return false;
    }
    include_tests || !is_cfg_test(&u.attrs)
}

/// Collect every module-level `use` that [`use_item_applies`] admits into `out`.
pub(crate) fn collect_item_uses(
    items: &[syn::Item],
    include_tests: bool,
    out: &mut HashMap<String, String>,
    alts: &mut HashMap<String, Vec<String>>,
) {
    // R370 — the arm-set test is "THIS ITEM LIST bound the name twice", accumulated across the sibling
    // `use` items of one scope. A name already in `out` because it was INHERITED (an inline module's
    // map is its parent's, via `submodule_uses`) is being SHADOWED, not alternated with.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut off: HashMap<String, String> = HashMap::new();
    // SOUNDNESS R1682 — the `use` items an item-position `cfg_if!` arm writes are bindings of this scope (every arm: the
    // conditions are undecidable to a source scan, R140), and `syn` leaves the macro opaque, so they were never read:
    // `cfg_if! { if #[cfg(unix)] { use crate::unix as sys; } else { use crate::windows as sys; } }` left `sys` unbound
    // and every `sys::f()` named nothing (EXECUTED: ABSENT, `deny Fs` 0 over a file write). Each counts as cfg-gated.
    let lifted = if r1682_off() { Vec::new() } else { cfg_if_use_items(items) };
    // …and which names are bound ONLY by cfg-gated items: the arm sets that `cfg_arm_key` carries to child scopes.
    let mut ungated: std::collections::HashSet<String> = std::collections::HashSet::new();
    let lifted_items: Vec<&syn::ItemUse> = lifted.iter().collect();
    // SOUNDNESS R1710 — `extern crate X as Y;` binds `Y` in this module exactly as `use X as Y;` would (a RENAMED extern
    // crate: rusqlite `extern crate libsqlite3_sys as ffi;`, boring `boring_sys as ffi`, backtrace `std as mystd`). It was
    // read as a DECLARATION only (`decls::declared_item_name`), so `ffi::f()` was anchored to the local path `crate::ffi::f`,
    // which names no unit and no dependency: no edge, no κ, no `invisible` (EXECUTED: ABSENT, `deny Fs` 0 over a real
    // `unlink`). The binding's value is the extern crate's own name, so every reader resolves it as it resolves an
    // unrenamed `X::f`. `extern crate self as Y` names this crate (`crate`). Unrenamed ones need no entry (`X` is `X`).
    if !r1710_off() {
        for it in items {
            if let syn::Item::ExternCrate(e) = it {
                if let Some((bound, target)) = extern_alias(e, include_tests) {
                    if !seen.insert(bound.clone()) {
                        note_use_collision(out, alts, &bound, &target);
                    }
                    out.insert(bound, target);
                }
            }
        }
    }
    let real = items.iter().filter_map(|it| if let syn::Item::Use(u) = it { Some(u) } else { None });
    for u in real.chain(lifted_items.iter().copied()) {
        {
            let is_lifted = lifted_items.iter().any(|l| std::ptr::eq(*l, u));
            if use_item_applies(u, include_tests) {
                if !is_lifted && !has_cfg(&u.attrs) {
                    let mut scratch = HashMap::new();
                    let (mut a2, mut s2) = (HashMap::new(), std::collections::HashSet::new());
                    collect_use(&u.tree, String::new(), &mut scratch, &mut a2, &mut s2);
                    ungated.extend(scratch.into_keys());
                }
                collect_use_item(u, out, alts, &mut seen);
            } else if (include_tests || !is_cfg_test(&u.attrs)) && is_cfg_inactive(&u.attrs) {
                // R982 — kept aside, under `CFG_OFF_USE_PREFIX`, for `expand` inside a `CfgOffScope`.
                let mut a2 = HashMap::new();
                let mut s2 = std::collections::HashSet::new();
                collect_use(&u.tree, String::new(), &mut off, &mut a2, &mut s2);
            }
        }
    }
    for (k, v) in off {
        if !k.starts_with(['*', '\u{1}']) {
            // SOUNDNESS R1711 (c) — the inactive arm was collected into a scratch map, which has not seen the extern prelude
            // or this module's renamed `extern crate`: `#[cfg(feature = "raw_value")] use serde::de::Visitor;` under serde_json's
            // `extern crate serde_core as serde;` kept `serde::de::Visitor`, so a bound read inside the `CfgOffScope` keyed the
            // dispatch `serde#…` while every active site of the crate keys `serde_core#…`. Resolved here as `collect_use` does
            // for an active arm.
            let v = if candor_report::env::switch("CANDOR_R1711C_OFF") { v } else { extern_alias_head(&v, out).unwrap_or(v) };
            out.entry(format!("{CFG_OFF_USE_PREFIX}{k}")).or_insert(v);
        }
    }
    // SOUNDNESS R1710 — a LOCAL glob that may supply the extern-prelude name shadows the prelude (rustc: glob imports are
    // looked up before the extern prelude). EXECUTED: `use crate::other::*;` with `other::ffi` a pure module, `ffi::unlink`
    // is the module's — charging `libc::unlink` there fabricated `Fs`.
    drop_glob_shadowed_prelude(out, &seen);
    // SOUNDNESS R1682 — a name this item list binds under SEVERAL `#[cfg]` arms keeps its single `out` value (the arm
    // written last; this scope's own calls union through `alts`, R140/R1474), and the whole arm set is recorded beside
    // it under `cfg_arm_key`, which `decls::submodule_uses` turns into the inline child's binding — the route a child's
    // `use super::sys` / inherited `sys::f()` reads. Without it the child took the LAST arm only: written windows-last,
    // the unix call (the one that runs here) had no edge. A name any UNGATED item binds is a namespace pair (R370's
    // `format` module + macro), not an arm set, and is left alone.
    if !r1682_off() {
        for (k, arms) in alts.iter() {
            if ungated.contains(k) {
                continue;
            }
            let mut a: Vec<&str> = arms.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
            a.sort_unstable();
            a.dedup();
            // …and only a set with a LOCAL arm (the R1682 class: a platform module pair). An all-external set (flate2's
            // `#[cfg(..)] use {alloc::io, ..}` / `use std::{error, io}`) types BOUNDS and fields through this map, and a
            // joined value there withdrew a measured `dispatch:Read.read` disclosure without adding an edge.
            let local = |v: &str| {
                v.starts_with("crate::") || v.starts_with("self::") || v.starts_with("super::")
                    || module_declares(out, v.split("::").next().unwrap_or(v)) == Some(true)
            };
            if a.len() >= 2 && a.iter().any(|v| local(v)) {
                out.insert(cfg_arm_key(k), a.join(&crate::decls::ALIAS_ALT_SEP.to_string()));
            }
        }
    }
    // SOUNDNESS R1913 — this item list's OWN std-rooted `use` paths (plain, ungated items only: a gated or lifted import is not decided here).
    let mut own: Vec<String> = Vec::new();
    for it in items {
        let syn::Item::Use(u) = it else { continue };
        if !use_item_applies(u, include_tests) || has_cfg(&u.attrs) {
            continue;
        }
        let mut scratch = HashMap::new();
        let (mut a2, mut s2) = (HashMap::new(), std::collections::HashSet::new());
        collect_use(&u.tree, String::new(), &mut scratch, &mut a2, &mut s2);
        for (k, v) in &scratch {
            // SOUNDNESS R1956 — a glob is recorded as `<module>::*` (`ALLGLOB_KEY` holds every glob of the item, `\u{1}`-joined), so the
            // sealed-trait withholding can tell `use std::os::unix::ffi::*` from `use std::os::unix::ffi;` (a module import brings no trait)
            let vs: Vec<String> = if k == ALLGLOB_KEY {
                v.split('\u{1}').map(|g| format!("{g}::*")).collect()
            } else if k.starts_with('*') {
                Vec::new()
            } else {
                vec![v.clone()]
            };
            for v in vs {
                if matches!(v.split("::").next(), Some("std" | "core" | "alloc")) && !own.contains(&v) {
                    own.push(v);
                }
            }
        }
    }
    if own.is_empty() {
        out.remove(R1913_OWN_KEY);
    } else {
        out.insert(R1913_OWN_KEY.to_string(), own.join("\u{1}"));
    }
}

/// SOUNDNESS R1913 — the std-rooted `use` paths THIS item list's own `use` items bind (`\u{1}`-joined), NOT the flattened chain `uses` is: a
/// re-export alias elsewhere in the crate and an enclosing module's imports do not reach it, so it answers "does THIS module import that
/// std trait". Reset (not inherited) for every item list.
pub(crate) const R1913_OWN_KEY: &str = "*r1913own";

/// SOUNDNESS R1710 — the kill switch for resolving a RENAMED `extern crate X as Y;` binding to `X` (every route: the
/// module's own binding, the crate-root extern prelude, `crate::Y`, `self::Y`, and the re-export table's terminal arm).
pub(crate) fn r1710_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1710_OFF"))
}

/// SOUNDNESS R1710 — `(Y, X)` for an `extern crate X as Y;` that binds a NEW name in the build this scan describes
/// (`use_item_applies`' rule: not `#[cfg(test)]` unless tests are scanned, not a decidably-inactive feature). `as _` binds
/// nothing and `extern crate X as X` is the unrenamed case. `self` (`extern crate self as Y`) is this crate: `crate`.
pub(crate) fn extern_alias(e: &syn::ItemExternCrate, include_tests: bool) -> Option<(String, String)> {
    let (_, r) = e.rename.as_ref()?;
    let bound = r.to_string();
    let target = e.ident.to_string();
    if bound == "_" || bound == target || is_cfg_inactive(&e.attrs) || (!include_tests && is_cfg_test(&e.attrs)) {
        return None;
    }
    // The toolchain's workspace shims (`#[cfg(feature = "rustc-dep-of-std")] extern crate rustc_std_workspace_core as core;`) ARE
    // the toolchain crate they re-export; resolving to the shim's name would read every `core::` path as an unscanned dependency.
    let target = match target.as_str() {
        "self" => "crate".to_string(),
        "rustc_std_workspace_core" => "core".to_string(),
        "rustc_std_workspace_alloc" => "alloc".to_string(),
        "rustc_std_workspace_std" => "std".to_string(),
        _ => target,
    };
    if bound == target {
        return None;
    }
    Some((bound, target))
}

/// SOUNDNESS R1710 — every renamed `extern crate` binding in this file's item tree (inline modules included), as
/// `(<module>::<Y>, X)`. A Pass A fact (`FileDecls::extern_aliases`): the crate ROOT's entries are the extern prelude every
/// module sees (`scan.rs` seeds them), and every entry is a terminal arm of the re-export table, so `use crate::ffi;` /
/// `use super::ffi;` re-bound in another module chase to the dependency instead of a crate-local path naming nothing.
pub(crate) fn collect_extern_aliases(items: &[syn::Item], modpath: &str, include_tests: bool, out: &mut Vec<(String, String)>) {
    for it in items {
        match it {
            syn::Item::ExternCrate(e) => {
                if let Some((bound, target)) = extern_alias(e, include_tests) {
                    let q = if modpath.is_empty() { bound } else { format!("{modpath}::{bound}") };
                    out.push((q, target));
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    let q = if modpath.is_empty() { m.ident.to_string() } else { format!("{modpath}::{}", m.ident) };
                    collect_extern_aliases(inner, &q, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1710 — is `name` a renamed extern crate binding in scope here: the crate root's (`XALIAS_KEY`, the extern
/// prelude) or this module's own (`MODEXTERN_KEY`)? Answered with its target only when the map still binds it to one.
fn extern_alias_target<'a>(name: &str, out: &'a HashMap<String, String>) -> Option<&'a String> {
    if r1710_off() {
        return None;
    }
    let listed = |k: &str| out.get(k).is_some_and(|l| l.split('\u{1}').any(|n| n == name));
    if !(listed(XALIAS_KEY) || listed(MODEXTERN_KEY)) {
        return None;
    }
    out.get(name).filter(|v| v.as_str() != name)
}

/// SOUNDNESS R1710 — a `use` path whose HEAD is a renamed extern binding (`ffi::unlink`), rewritten onto its target.
fn extern_alias_head(full: &str, out: &HashMap<String, String>) -> Option<String> {
    let segs: Vec<&str> = full.split("::").collect();
    if segs.len() < 2 || matches!(segs[0], "crate" | "self" | "super") {
        return None;
    }
    let v = extern_alias_target(segs[0], out)?;
    let r = alias_join(v, &segs[1..]);
    if candor_report::env::trace("CANDOR_R1710_INSTR") {
        eprintln!("R1710USE\t{full}\t{r}"); // §E1 REACH COUNTER
    }
    Some(r)
}

/// SOUNDNESS R1710 — a GLOB base that names a renamed extern crate through `crate::` (the root's binding) or `self::` (this
/// module's): `crate::ffi` -> `X`, `self::ffi::sub` -> `X::sub`. `None` otherwise (the base is kept as written). Only a
/// single-target binding: a `#[cfg]` pair has no one glob base.
fn extern_alias_glob(prefix: &str, out: &HashMap<String, String>) -> Option<String> {
    if r1710_off() {
        return None;
    }
    let segs: Vec<&str> = prefix.split("::").collect();
    if segs.len() < 2 {
        return None;
    }
    let v = match segs[0] {
        "crate" if out.get(XALIAS_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == segs[1])) => {
            out.get(&format!("crate::{}", segs[1]))?
        }
        "self" if out.get(MODEXTERN_KEY).is_some_and(|l| l.split('\u{1}').any(|n| n == segs[1])) => {
            out.get(segs[1]).filter(|v| v.as_str() != segs[1])?
        }
        _ => return None,
    };
    if v.contains(crate::decls::ALIAS_ALT_SEP) || v == "crate" {
        return None;
    }
    let r = alias_join(v, &segs[2..]);
    if candor_report::env::trace("CANDOR_R1710_INSTR") {
        eprintln!("R1710GLOB\t{prefix}\t{r}"); // §E1 REACH COUNTER
    }
    Some(r)
}

/// SOUNDNESS R1710 — the crate-wide facts that decide whether a LOCAL glob base `G` can supply a root extern-prelude name
/// `Y`: `G::Y` in `shadow` when `G` declares `Y` (a module, a type), imports something other than the same extern crate
/// as `Y`, or binds `Y` to another extern crate; `G` in `unknown` when an item-position macro may declare anything there.
/// Built after the merge (`install_prelude_shadow`), EMPTY during Pass A, which seeds no prelude.
#[derive(Default)]
pub(crate) struct PreludeShadow {
    pub(crate) shadow: std::collections::HashSet<String>,
    pub(crate) unknown: std::collections::HashSet<String>,
}

pub(crate) static PRELUDE_SHADOW: std::sync::OnceLock<std::sync::RwLock<PreludeShadow>> = std::sync::OnceLock::new();

pub(crate) fn prelude_shadow_cell() -> &'static std::sync::RwLock<PreludeShadow> {
    PRELUDE_SHADOW.get_or_init(|| std::sync::RwLock::new(Default::default()))
}

/// SOUNDNESS R1710 — build `PRELUDE_SHADOW` for the crate's ROOT renamed extern bindings. `mods` are every `mod` item's own
/// path (`mod_places`), `types` every declared type qual, `use_bound` every `{module}::{name}` a `use` binds, `macro_mods`
/// the modules whose item lists hide macro-declared items. Reads the re-export table, so it is called after it is installed.
pub(crate) fn install_prelude_shadow<'a>(
    aliases: &std::collections::BTreeMap<String, String>,
    mods: impl Iterator<Item = &'a String>,
    types: impl Iterator<Item = &'a String>,
    use_bound: impl Iterator<Item = &'a String>,
    macro_mods: impl Iterator<Item = &'a String>,
) {
    let mut ps = PreludeShadow::default();
    let root: HashMap<&str, &str> =
        aliases.iter().filter(|(k, _)| !k.contains("::")).map(|(k, v)| (k.as_str(), v.as_str())).collect();
    if !root.is_empty() && !r1710_off() {
        let last = |q: &str| q.rsplit("::").next().unwrap_or(q).to_string();
        for q in mods.chain(types) {
            if root.contains_key(last(q).as_str()) {
                ps.shadow.insert(q.clone());
            }
        }
        for q in use_bound.filter(|q| !q.starts_with('\u{6}')) {
            if let Some(x) = root.get(last(q).as_str()) {
                if reexport_lookup(q).as_deref() != Some(*x) {
                    ps.shadow.insert(q.clone());
                }
            }
        }
        for (q, v) in aliases.iter().filter(|(k, _)| k.contains("::")) {
            if root.get(last(q).as_str()).is_some_and(|x| x != v) {
                ps.shadow.insert(q.clone());
            }
        }
        ps.unknown.extend(macro_mods.cloned());
    }
    *prelude_shadow_cell().write().unwrap() = ps;
}

/// SOUNDNESS R1710 — the end of a module's `collect_item_uses`: drop the seeded extern-prelude binding of every root name
/// this module did not bind itself (`seen`) when one of its LOCAL globs (`crate::G::*`, `self::G::*`, `super::*`) may
/// supply that name (`PRELUDE_SHADOW`). A glob base this map cannot place counts as one that may. The dropped name keeps
/// the reading it had before R1710 (the written path).
fn drop_glob_shadowed_prelude(out: &mut HashMap<String, String>, seen: &std::collections::HashSet<String>) {
    if r1710_off() {
        return;
    }
    let Some(names) = out.get(XALIAS_KEY).cloned() else { return };
    let Some(globs) = out.get(ALLGLOB_KEY).cloned() else { return };
    let modpath = out.get(MODPATH_KEY).cloned();
    let bases: Vec<Option<String>> = globs
        .split('\u{1}')
        .filter(|g| matches!(g.split("::").next(), Some("crate" | "self" | "super")))
        .map(|g| {
            let mut base: Vec<String> = Vec::new();
            for (i, seg) in g.split("::").enumerate() {
                match seg {
                    "crate" if i == 0 => base.clear(),
                    "self" if i == 0 => {
                        let m = modpath.as_ref()?;
                        base = m.split("::").filter(|x| !x.is_empty()).map(str::to_string).collect();
                    }
                    "super" => {
                        if i == 0 {
                            let m = modpath.as_ref()?;
                            base = m.split("::").filter(|x| !x.is_empty()).map(str::to_string).collect();
                        }
                        base.pop()?;
                    }
                    s => base.push(s.to_string()),
                }
            }
            Some(base.join("::"))
        })
        .collect();
    if bases.is_empty() {
        return;
    }
    let cell = prelude_shadow_cell().read().ok();
    for y in names.split('\u{1}').filter(|n| !n.is_empty()) {
        if seen.contains(y) || !out.contains_key(y) {
            continue;
        }
        let shadowed = bases.iter().any(|b| match (b, &cell) {
            (Some(g), Some(ps)) => {
                let q = if g.is_empty() { y.to_string() } else { format!("{g}::{y}") };
                ps.shadow.contains(&q) || ps.unknown.contains(g)
            }
            _ => true,
        });
        if shadowed {
            if candor_report::env::trace("CANDOR_R1710_INSTR") {
                eprintln!("R1710GLOBSHADOW\t{y}\t{globs}"); // §E1 REACH COUNTER
            }
            out.remove(y);
        }
    }
}

/// SOUNDNESS R1710 — seed the crate ROOT's renamed extern bindings into ONE file's map at Pass B. A root `extern crate X as Y;`
/// puts `Y` in the EXTERN PRELUDE (2018+), so `Y::f()` names `X::f` in every module of the crate, with no import (rusqlite,
/// boring: `ffi::…` written beside, or without, `use crate::ffi;`). The prelude is the LAST place a name is looked up, so the
/// bare key is seeded only where nothing nearer binds it: not when this file's top level declares `Y` (an own `mod ffi`
/// shadows the prelude; an inline module that declares it drops it in `submodule_uses`), and never over a key already
/// present; the file's own `use` items, read after this seed, overwrite it. A glob import that supplies a DIFFERENT `Y` is not
/// modelled, the same precedence a manifest dependency name already takes over a glob (`DEPS_KEY`). `extern crate self as Y`
/// seeds `Y -> crate`. Also lists the root's `Y`s under `XALIAS_KEY` for `root_one_segment`.
pub(crate) fn seed_extern_prelude(
    aliases: &std::collections::BTreeMap<String, String>,
    items: &[syn::Item],
    include_tests: bool,
    uses: &mut HashMap<String, String>,
) {
    if r1710_off() {
        return;
    }
    let root: Vec<(&String, &String)> = aliases.iter().filter(|(k, _)| !k.contains("::")).collect();
    if root.is_empty() {
        return;
    }
    let declared: std::collections::HashSet<String> =
        items.iter().filter_map(|it| crate::decls::declared_item_name(it, include_tests)).collect();
    let mut names: Vec<&str> = Vec::new();
    let mut prelude: Vec<String> = Vec::new();
    for (y, x) in root {
        names.push(y);
        prelude.push(format!("{y}\u{2}{x}"));
        if !declared.contains(y.as_str()) && !uses.contains_key(y.as_str()) {
            uses.insert(y.clone(), x.clone());
        }
    }
    uses.insert(XALIAS_KEY.to_string(), names.join("\u{1}"));
    // RESOLVER STEP 1 — the renamed half of the extern prelude with its TARGETS, whatever this file declares, so an inline
    // module that does not declare `Y` can be given the prelude's `Y` (`decls::submodule_uses`). Read nowhere else.
    if !step1_scope_off() {
        uses.insert(XPRELUDE_KEY.to_string(), prelude.join("\u{1}"));
    }
}

/// RESOLVER STEP 1 — the reserved per-file key carrying the crate root's renamed extern bindings as `Y\u{2}X`, `\u{1}`-joined.
pub(crate) const XPRELUDE_KEY: &str = "*xprelude";
/// RESOLVER STEP 1 — the reserved per-scope key listing the names `decls::submodule_uses` re-answered from the extern prelude
/// in THIS inline module (`\u{1}`-joined), so `use super::X` can still name the parent's `X`.
pub(crate) const SCOPE_PRELUDE_KEY: &str = "*scopeprelude";

/// RESOLVER STEP 1 (namespace authority) — the kill switch for PER-SCOPE name resolution of an inline module: the extern prelude
/// a module that imports nothing sees (`decls::submodule_uses`). `CANDOR_RESOLVER_STEP1_OFF=1` (or a list naming `scope`).
pub(crate) fn step1_scope_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("scope"))
}

/// RESOLVER STEP 1 — the kill switch for the root map's own declarations refusing the root glob (`expand`). Part `passa`.
pub(crate) fn step1_passa_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("passa"))
}

/// RESOLVER STEP 1 — the kill switch for a type-namespace declaration beside a same-name `use` (`foreign_trait_owner_qual`).
/// Part `ns`.
pub(crate) fn step1_ns_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("ns"))
}

/// RESOLVER STEP 1 — the kill switch for the associated-type dispatch disclosure (`collector`, the `assoc_via` site). Part
/// `assoc`.
pub(crate) fn step1_assoc_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("assoc"))
}

/// RESOLVER STEP 1 — the kill switch for a crate-local glob's dependency answer (`local_glob_alias`). Part `glob`.
pub(crate) fn step1_glob_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| step1_part_off("glob"))
}

/// RESOLVER STEP 1 — `CANDOR_RESOLVER_STEP1_OFF` is `1`/`all` (every part off) or a comma list of part names.
pub(crate) fn step1_part_off(part: &str) -> bool {
    candor_report::env::switch_value(
        "CANDOR_RESOLVER_STEP1_OFF",
        candor_report::env::Selects::ListOrAny { whole: &["1", "all"], member: part },
    )
}

/// SOUNDNESS R1710 — the reserved per-file key listing the crate ROOT's renamed extern bindings (`\u{1}`-joined `Y`s),
/// seeded at Pass B. `root_one_segment` reads it: `use super::ffi;` one level below the root names the extern crate.
pub(crate) const XALIAS_KEY: &str = "*xalias";

/// SOUNDNESS R1682 — the reserved `uses` key carrying a `#[cfg]`-duplicated binding's whole arm set (see
/// `collect_item_uses`). `*` cannot begin a path segment, so no import can bind it.
pub(crate) const CFG_ARMS_PREFIX: &str = "*cfgarms:";
pub(crate) fn cfg_arm_key(name: &str) -> String {
    format!("{CFG_ARMS_PREFIX}{name}")
}

/// SOUNDNESS R1682 — the kill switch for every cross-scope route of a `#[cfg]`-duplicated binding's arm set.
/// SOUNDNESS R1919 — the falsification switch for the visible cfg-arm resolutions (a crate-root alias arm, a gated
/// override's inherited default, module-gated `macro_rules!` twins, same-leaf default claimants). Never a user setting.
pub(crate) fn r1919_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1919_OFF"))
}

pub(crate) fn r1682_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| candor_report::env::switch("CANDOR_R1682_OFF"))
}

/// Whether a `use` tree contains a glob leaf anywhere.
fn use_tree_has_glob(t: &syn::UseTree) -> bool {
    match t {
        syn::UseTree::Path(p) => use_tree_has_glob(&p.tree),
        syn::UseTree::Group(g) => g.items.iter().any(use_tree_has_glob),
        syn::UseTree::Glob(_) => true,
        _ => false,
    }
}

/// SOUNDNESS R1682 — the `use` items written inside an item-position `cfg_if!` (bare or `cfg_if::cfg_if!`), every arm,
/// nested `cfg_if!` arms included, each given a synthetic `#[cfg(..)]` so it is read as one arm of a cfg-gated set. An
/// arm body the `CfgIfArms` grammar does not accept contributes nothing (today's reading).
pub(crate) fn cfg_if_use_items(items: &[syn::Item]) -> Vec<syn::ItemUse> {
    fn walk(items: &[syn::Item], depth: usize, out: &mut Vec<syn::ItemUse>) {
        for it in items {
            let syn::Item::Macro(m) = it else { continue };
            if m.ident.is_some() || m.mac.path.segments.last().is_none_or(|s| s.ident != "cfg_if") || depth > 8 {
                continue;
            }
            let Ok(arms) = syn::parse2::<crate::collector::CfgIfArms>(crate::model::respan_call_site(m.mac.tokens.clone())) else {
                continue;
            };
            for b in &arms.0 {
                let inner: Vec<syn::Item> =
                    b.stmts.iter().filter_map(|st| if let syn::Stmt::Item(i) = st { Some(i.clone()) } else { None }).collect();
                for i in &inner {
                    // A GLOB arm (`pub use vxworks::*;`, libc's platform `cfg_if!`) is not a name binding and is left out: a
                    // glob in a `use` map is read as an EXTERNAL attribution unless it is written crate-rooted, and lifting it
                    // attributed libc's `crate::pread` to `vxworks::pread` on every platform (first-cut A/B: emscripten
                    // `lfs64::pread64` lost its `native:extern fn` disclosure for a wrong edge).
                    if let syn::Item::Use(u) = i.clone() {
                        if use_tree_has_glob(&u.tree) {
                            continue;
                        }
                        let mut u = u;
                        u.attrs.push(syn::parse_quote!(#[cfg(candor_cfg_if_arm)]));
                        out.push(u);
                    }
                }
                walk(&inner, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(items, 0, &mut out);
    out
}

/// SOUNDNESS R1907 (a) — the out-of-line `mod NAME;` items written inside an item-position `cfg_if!` (bare or `cfg_if::cfg_if!`),
/// every arm, nested `cfg_if!` arms included. `decls::mod_targets` reads only the module's own item list, so a `#[path]` redirect
/// hosted in a carrier (`cfg_if! { if #[cfg(unix)] { #[path = "live.rs"] pub mod m; } else { #[path = "pure.rs"] pub mod m; } }`)
/// recorded no redirected module (R986) and a call through `m` named no unit with no disclosure (cfgtwin d9v6). An arm body the
/// `CfgIfArms` grammar does not accept contributes nothing (today's reading).
pub(crate) fn cfg_if_mod_items(items: &[syn::Item]) -> Vec<syn::Item> {
    fn walk(items: &[syn::Item], depth: usize, out: &mut Vec<syn::Item>) {
        for it in items {
            let syn::Item::Macro(m) = it else { continue };
            if m.ident.is_some() || m.mac.path.segments.last().is_none_or(|s| s.ident != "cfg_if") || depth > 8 {
                continue;
            }
            let Ok(arms) = syn::parse2::<crate::collector::CfgIfArms>(crate::model::respan_call_site(m.mac.tokens.clone())) else {
                continue;
            };
            for b in &arms.0 {
                let inner: Vec<syn::Item> =
                    b.stmts.iter().filter_map(|st| if let syn::Stmt::Item(i) = st { Some(i.clone()) } else { None }).collect();
                for i in &inner {
                    if let syn::Item::Mod(md) = i {
                        if md.content.is_none() {
                            out.push(i.clone());
                        }
                    }
                }
                walk(&inner, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(items, 0, &mut out);
    out
}

/// SOUNDNESS R128 — the MODULES whose item list this scan could not read in full, because an
/// item-position MACRO INVOCATION sits in it and `syn` leaves a macro body opaque.
///
/// A macro at item position can declare anything: a `pub fn`, a `pub(crate) use` re-export, a whole
/// `impl`. `collect_decls` deliberately skips those (see its `Item::Macro` arm — only a `macro_rules!`
/// DEFINITION, which carries an `ident`, is recorded), so the module's `by_tail2`/re-export entries are
/// INCOMPLETE and candor cannot tell "this module has no such name" from "the macro declared it".
/// Recording which modules are in that state is what lets the call resolver DISCLOSE the difference
/// instead of reading the absence as purity — see the R128 hedge in `scan.rs`.
///
/// The three shapes measured, each compiled and RUN spawning a real process, each of which left the
/// CALLER absent from `functions[]` before this existed:
///   * `mod m { macro_rules! r { () => { pub(crate) use crate::real::f; } } r!(); }` — tokio's own
///     `cfg_rt! { pub(crate) use crate::runtime::spawn_blocking; }` in `src/blocking.rs`.
///   * `mod m { defit!(); }` where the macro declares the `pub fn` itself — the worst of the three: the
///     TARGET has no report row either, so blanket `deny Exec` also exits 0.
///   * `mod m { include!("gen.rs"); }` — the `include!`/`OUT_DIR` build-script convention. An
///     `Item::Macro` like any other, so it needs no separate rule.
///
/// A `macro_rules!` DEFINITION is not an invocation and declares nothing by itself, so it does not mark
/// the module — only `ident: None` items, which is exactly `collect_decls`'s own skip condition. Reading
/// the same syn shape from the same predicate is deliberate: the index must mark precisely the modules
/// whose items were skipped, so a future arm that starts EXPANDING one of these shapes narrows both.
/// SOUNDNESS R503 — the MODULE-QUALIFIED path of every trait this file DECLARES (`backend` +
/// `Backend` → `backend::Backend`), keyed by leaf.
///
/// WHY IT EXISTS. `trait_decls`/`trait_impls` are keyed by trait LEAF throughout this engine, which is
/// fine for CHA (the ambiguity count guards the collision) and is NOT fine for a WIRE key. SPEC §4
/// ⟨0.39⟩ pins both obligation 2's key and `dispatchesOn`'s value to the ⟨0.23⟩ rule — *fully qualified
/// in the OWNING package's namespace, the namespace that package's entry hashes use* — and names the
/// leaf-abbreviated spelling (`ratatui_core#Backend::size`) as the second spelling the clause forbids.
/// The FOREIGN half of that key comes free from the implementing file's `use` map
/// (`collect_foreign_trait_impls`); the LOCAL half has no such source, because a crate does not `use`
/// its own trait by its full path. This walk is that source.
///
/// A leaf declared twice (two modules, one name) records BOTH quals. Every consumer already refuses an
/// ambiguous leaf (`LocalTrait::count > 1`), and a set with two members is the same refusal one field
/// over — never a guess between two traits.
pub(crate) fn collect_trait_decl_quals(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    out: &mut HashMap<String, std::collections::BTreeSet<String>>,
) {
    for it in items {
        match it {
            // NO `#[cfg(test)]` FILTER ON THE TRAIT ITSELF, and that is not an oversight: `collect_decls`
            // records EVERY `Item::Trait` into `trait_decls` and filters only the enclosing MODULE. A
            // filter here that the index does not share would leave a leaf present in `trait_decls` with
            // no qual beside it, and `union_member_key` refuses such a leaf — so a `#[cfg(test)]` trait
            // would silently DELETE its crate's interface-union entry. Two walks answering one question
            // must admit the same items; this comment is the reason they do.
            syn::Item::Trait(t) => {
                let leaf = t.ident.to_string();
                let qual = if modpath.is_empty() { leaf.clone() } else { format!("{modpath}::{leaf}") };
                out.entry(leaf).or_default().insert(qual);
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let sub = if modpath.is_empty() {
                        m.ident.to_string()
                    } else {
                        format!("{modpath}::{}", m.ident)
                    };
                    collect_trait_decl_quals(inner, &sub, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1748 (b) — is this WRITTEN type a crate-local nominal type, by what the scope SHOWS rather than by its leaf?
/// A bare name the module itself declares (an item shadows any glob); a `crate::`/`self::`/`super::` path; or a name an
/// explicit `use` binds to such a path. Anything else — a bare name only a glob, the prelude or a dependency `use` can
/// supply — is refused. The resolved path must not be a dependency's (`expand` follows a crate-local re-export of one).
pub(crate) fn r1748_local_type_written(t: &syn::Type, uses: &HashMap<String, String>) -> bool {
    let syn::Type::Path(tp) = t else { return false };
    if tp.qself.is_some() || tp.path.leading_colon.is_some() {
        return false;
    }
    let segs: Vec<String> = tp.path.segments.iter().map(|s| s.ident.to_string()).collect();
    let Some(head) = segs.first() else { return false };
    let local_prefix = |v: &str| v.starts_with("crate::") || v.starts_with("self::") || v.starts_with("super::") || v == "crate";
    let declared = |key: &str, n: &str| uses.get(key).is_some_and(|d| d.split('\u{1}').any(|x| x == n));
    let shown = if matches!(head.as_str(), "crate" | "self" | "super") || (segs.len() == 1 && declared(MODDECL_KEY, head)) {
        true
    } else if let Some(v) = uses.get(head.as_str()) {
        // `use crate::x::E` / `use self::x::E`, or `use x::E` where `x` is a module this one declares
        local_prefix(v) || v.split("::").next().is_some_and(|r| r != v && declared(MODDECL_ALL_KEY, r))
    } else {
        segs.len() > 1 && declared(MODDECL_ALL_KEY, head)
    };
    if !shown {
        return false;
    }
    let full = expand(&segs.join("::"), uses);
    let root = full.split("::").next().unwrap_or("");
    let dep = uses.get(DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == root));
    !dep && !matches!(root, "std" | "core" | "alloc")
}

/// SOUNDNESS R1748 (b) — for every `impl <dependency trait> for T` member this file declares returning `Self` (or `T`),
/// record `model::r1748_selfret_key`. Same key authority (`foreign_trait_owner_qual`) and the same inline-module scoping as
/// `collect_foreign_trait_impls`.
pub(crate) fn collect_r1748_selfret(
    items: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    rets: &mut HashMap<String, Option<String>>,
) {
    for it in items {
        match it {
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                let Some((None, tr, _)) = &im.trait_ else { continue };
                let Some(ty) = impl_type_name(&im.self_ty) else { continue };
                let ty_leaf = ty.rsplit("::").next().unwrap_or(&ty).to_string();
                let Some((root, qual)) = foreign_trait_owner_qual(tr, uses) else { continue };
                for ii in &im.items {
                    let syn::ImplItem::Fn(m) = ii else { continue };
                    let syn::ReturnType::Type(_, rt) = &m.sig.output else { continue };
                    let syn::Type::Path(rp) = &**rt else { continue };
                    if rp.qself.is_some() || rp.path.segments.len() != 1 {
                        continue;
                    }
                    let id = rp.path.segments[0].ident.to_string();
                    if id == "Self" || id == ty_leaf {
                        rets.insert(crate::model::r1748_selfret_key(&format!("{root}#{qual}::{}", m.sig.ident)), Some("1".to_string()));
                    }
                }
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let sub = inner_module_impl_uses(uses, inner, include_tests);
                    collect_r1748_selfret(inner, include_tests, &sub, rets);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1748 (a) — the MODULE-QUALIFIED path of every trait a local `macro_rules!` expansion in this file declares
/// (`mbe::mbe_trait_of`'s markers), with the `fn` members its declaration writes. A separate index from
/// `collect_trait_decl_quals` on purpose: those traits are NOT in `trait_decls`, so the leaf-keyed CHA and the ambiguity
/// count are untouched; this index is read only where a dispatch KEY is spelled (`scan.rs`, `dispatch_direct`).
pub(crate) fn collect_mbe_traits(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    out: &mut HashMap<String, std::collections::BTreeSet<String>>,
) {
    for it in items {
        if let Some((name, members)) = crate::mbe::mbe_trait_of(it) {
            let qual = if modpath.is_empty() { name } else { format!("{modpath}::{name}") };
            out.entry(qual).or_default().extend(members);
            continue;
        }
        if let syn::Item::Mod(m) = it {
            if !include_tests && is_cfg_test(&m.attrs) {
                continue;
            }
            if let Some((_, inner)) = &m.content {
                let sub = if modpath.is_empty() { m.ident.to_string() } else { format!("{modpath}::{}", m.ident) };
                collect_mbe_traits(inner, &sub, include_tests, out);
            }
        }
    }
}

pub(crate) fn collect_macro_modules(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    out: &mut std::collections::HashSet<String>,
) {
    for it in items {
        match it {
            syn::Item::Macro(m) if m.ident.is_none() && (include_tests || !is_cfg_test(&m.attrs)) => {
                out.insert(modpath.to_string());
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let sub = if modpath.is_empty() {
                        m.ident.to_string()
                    } else {
                        format!("{modpath}::{}", m.ident)
                    };
                    collect_macro_modules(inner, &sub, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R452 — TWO facts about what an unexpanded macro hid in this file: the TYPE names declared
/// inside a module `collect_macro_modules` just marked (a module whose item list candor could NOT read
/// in full), and the `fn` NAMES that appear inside any unexpanded macro text at all.
///
/// WHY A SECOND INDEX AND NOT `local_types`. `local_types` is built in Pass B from FUNCTION quals, so a
/// type whose every `impl` sits inside an unexpanded item-position macro is absent from it — and the
/// call `s.deregister(3)` on such a type is then not even *attempted*: `resolvable` is false, the whole
/// resolution block is skipped, and the call leaves NO edge, NO `Unknown` and NO reason. That is R452's
/// measured fixture and mio-0.8.11's `cfg_os_poll!` shape.
///
/// WHY IT IS KEYED ON THE TYPE AND NOT ON THE CALL PATH, which is what R128 does. A receiver-typed
/// method call arrives at the resolver as `Type::method` — the collector formed it from the receiver's
/// TYPE, so it carries no module and `macro_hidden_owner` (which needs one, and needs a `crate::` head)
/// can never answer for it. That is the half of R452's premise that does not hold: the engine has the
/// disclosure VOCABULARY for this state but not the EVIDENCE, because the evidence R128 uses is a
/// module qualifier this call shape does not have. Keying on the declared type restores it.
///
/// WHY BOTH, AND WHY THE SECOND IS NOT OPTIONAL — MEASURED. The module fact alone condemns every type
/// in the module: over 250 registry crates it hedges 581 caller functions, and the sample is dominated
/// by `BigDecimal::unwrap`, `SmallIndex::expect`, `Unstructured::collect`, `Vec::add` — std combinators
/// on a receiver this engine typed wrongly, where nothing was hidden at all. Requiring the METHOD NAME
/// to appear as `fn <name>` inside unexpanded macro text narrows that to 95 callers and keeps the real
/// catches: aho-corasick's `StateID::as_usize`/`as_u32` and `PatternID::as_usize` (declared by
/// `index_type_impls!`) and bitflags' `Flag::bits`. Both conditions NARROW a sound over-approximation on
/// a named fact, which is the denylist direction; neither is an allowlist of shapes permitted to hedge.
///
/// THE BOUNDARY, STATED. A type whose DECLARATION candor could read is here, and (SOUNDNESS R1636) so is
/// a type an item-position invocation's own text declares (`struct`/`enum`/`union`/`type <Name>` inside
/// `cfg_io_driver! { .. }`); a type a `macro_rules!` BODY declares through a metavariable is not. The module set is this FILE's, so a type declared in a readable
/// module whose `impl` lives in a macro-hidden module elsewhere is not covered either. Both are misses,
/// both are stated; neither is a guess.
/// SOUNDNESS R1636 — the prefix under which `collect_macro_hidden_decls` files a type name an item-position invocation's
/// own text DECLARES (beside the plain R452 name). Angle-bracketed, so no type leaf can equal it.
pub(crate) const MACRO_DECL_TYPE: &str = "<macrodecl>";
/// SOUNDNESS R1636 — the same, for a `type` ALIAS that text declares.
pub(crate) const MACRO_DECL_ALIAS: &str = "<macroalias>";
/// SOUNDNESS R1901 (cfg-twin lane A) — a MODULE name an item-position invocation's text declares (`mod NAME`), filed in
/// `macro_hidden_fns` under this prefix: the head of a path call that names a module only unexpanded text declares
/// (`cfg_if! { if #[cfg(unix)] { pub mod m { .. } } else { .. } }`, then `m::go()`) is R128's state (`scan.rs`).
pub(crate) const MACRO_DECL_MOD: &str = "<macromod>";

pub(crate) fn collect_macro_hidden_decls(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    macro_modules: &std::collections::HashSet<String>,
    types: &mut std::collections::HashSet<String>,
    fns: &mut std::collections::HashSet<String>,
    tagged: &mut std::collections::BTreeSet<String>,
) {
    let hidden = macro_modules.contains(modpath);
    for it in items {
        if hidden {
            match it {
                syn::Item::Struct(s) if include_tests || !is_cfg_test(&s.attrs) => {
                    types.insert(s.ident.to_string());
                }
                syn::Item::Enum(e) if include_tests || !is_cfg_test(&e.attrs) => {
                    types.insert(e.ident.to_string());
                }
                syn::Item::Union(u) if include_tests || !is_cfg_test(&u.attrs) => {
                    types.insert(u.ident.to_string());
                }
                _ => {}
            }
        }
        // The `fn` NAMES the unexpanded text mentions — from an item-position INVOCATION's arguments
        // (`os_only! { impl Sel { pub fn deregister(..) } }`, mio's `cfg_os_poll!` shape, where the items
        // are at the call site) AND from a `macro_rules!` BODY (`index_type_impls!` declares
        // `fn as_usize` inside itself and the invocation names only the type). Both are collected, in
        // any module: a macro defined in one module and invoked in another is ordinary, and this index
        // answers "did candor SEE this fn name inside something it could not expand", which is a fact
        // about the text rather than about where it sits.
        if let syn::Item::Macro(m) = it {
            if include_tests || !is_cfg_test(&m.attrs) {
                let toks = m.mac.tokens.to_string();
                let mut prev_fn = false;
                // SOUNDNESS R1636 — and, for an item-position INVOCATION (not a `macro_rules!` body, whose `struct $name`
                // names a metavariable), the TYPE names its text declares: tokio's `cfg_io_driver! { pub(crate) enum IoStack
                // { .. } impl IoStack { fn park(..) } }` beside `cfg_not_io_driver! { pub(crate) struct IoStack(ParkThread); .. }`.
                // A cross-file cfg macro is never expanded (`mbe::expand_items`), so `IoStack` has no declaration candor
                // read anywhere, `collect_decls` saw no module item to file it under, and `self.park.park(h)` on a field
                // typed `IoStack` (tokio's `runtime::time::Driver::park_internal`) formed `IoStack::park` with no claimant and
                // read PURE over the I/O driver's park. Filing the type here is R452 (b)'s evidence for exactly that shape:
                // a type this crate declares where candor could not read it, and a `fn` name the same kind of text writes.
                // Read off the PARSED item list, never off the token text (a doc comment's "the struct is" would file
                // `is`); an invocation whose arguments are not an item list contributes no type.
                // SOUNDNESS R1901 (cfg-twin lane A) — a `cfg_if!` invocation's arms are item lists too (`if #[cfg(..)] { .. }`),
                // read at every inline module depth: a type declared in a module only the unexpanded `cfg_if!` text holds is the
                // same R452 (b) evidence as one in a module candor read in part.
                let cfgif_items: Vec<syn::Item> = if m.ident.is_none()
                    && m.mac.path.segments.last().is_some_and(|s| s.ident == "cfg_if")
                    && !candor_report::env::switch("CANDOR_R1636_OFF")
                {
                    fn flat(items: &[syn::Item], out: &mut Vec<syn::Item>) {
                        for it in items {
                            if let syn::Item::Mod(md) = it {
                                if let Some((_, inner)) = &md.content {
                                    flat(inner, out);
                                }
                            }
                            out.push(it.clone());
                        }
                    }
                    let mut v = Vec::new();
                    if let Ok(arms) =
                        syn::parse2::<crate::collector::CfgIfArms>(crate::model::respan_call_site(m.mac.tokens.clone()))
                    {
                        for b in &arms.0 {
                            let items: Vec<syn::Item> = b
                                .stmts
                                .iter()
                                .filter_map(|st| match st {
                                    syn::Stmt::Item(i) => Some(i.clone()),
                                    _ => None,
                                })
                                .collect();
                            flat(&items, &mut v);
                        }
                    }
                    v
                } else {
                    Vec::new()
                };
                // SOUNDNESS R1907 (a) — a `type` ALIAS an item-position `cfg_if!` arm declares (at any inline-module depth) is the same
                // evidence as one a plain invocation's text declares: no declaration of it was read, so a method call on a receiver
                // typed through it (`fn via(x: &m::Tt) { x.go() }`) formed `Tt::go`, named no unit and read ABSENT over an executed
                // write (cfgtwin d8v6; d2v6, the same twin with no carrier, reads `E`). Filed as the plain-invocation form is, so the
                // R1636 channel in `scan.rs` (no claimant for the tail, the alias declared only in unexpanded text) discloses it.
                // The same name declared in BOTH arms files once; a pure twin spelled this way is hedged too, and counted.
                for gi in cfgif_items.iter() {
                    if let syn::Item::Type(x) = gi {
                        types.insert(format!("{MACRO_DECL_ALIAS}{}", x.ident));
                        types.insert(format!("{MACRO_DECL_TYPE}{}", x.ident));
                        types.insert(x.ident.to_string());
                    }
                }
                for gi in cfgif_items.iter().filter(|g| !matches!(g, syn::Item::Type(_) | syn::Item::Mod(_))) {
                    let n = match gi {
                        syn::Item::Struct(x) => x.ident.to_string(),
                        syn::Item::Enum(x) => x.ident.to_string(),
                        syn::Item::Union(x) => x.ident.to_string(),
                        _ => continue,
                    };
                    types.insert(format!("{MACRO_DECL_TYPE}{n}"));
                    types.insert(n);
                }
                if m.ident.is_none() && !candor_report::env::switch("CANDOR_R1636_OFF") {
                    if let Ok(f) = syn::parse2::<syn::File>(m.mac.tokens.clone()) {
                        for gi in &f.items {
                            let n = match gi {
                                syn::Item::Struct(x) => x.ident.to_string(),
                                syn::Item::Enum(x) => x.ident.to_string(),
                                syn::Item::Union(x) => x.ident.to_string(),
                                syn::Item::Type(x) => {
                                    // A type ALIAS: every member reached through it is the hidden target's, so no
                                    // method-name evidence is needed for it (`scan.rs`, R452 (b)).
                                    types.insert(format!("{MACRO_DECL_ALIAS}{}", x.ident));
                                    x.ident.to_string()
                                }
                                _ => continue,
                            };
                            // Both the R452 name and a `MACRO_DECL_TYPE`-marked one: the marked fact says the TYPE ITSELF
                            // was declared where candor could not read it (see `scan.rs`, R452 (b)).
                            types.insert(format!("{MACRO_DECL_TYPE}{n}"));
                            types.insert(n);
                        }
                    }
                }
                // SOUNDNESS R1935 (Fable round 2) — only an INLINE `mod NAME { .. }` hides items: an out-of-line `mod NAME;` inside the text is a file
                // the engine READS (chacha20 `cfg_if! { pub(crate) mod avx512; }`, polling `mod iocp;`), so "items hidden by an unexpanded macro"
                // is false of it. The name is filed for R1901/R1923 only when some occurrence in the text is followed by `{`.
                let inline_mods: std::collections::HashSet<String> = {
                    let b: Vec<char> = toks.chars().collect();
                    let isid = |c: char| c.is_alphanumeric() || c == '_';
                    let mut out = std::collections::HashSet::new();
                    let mut i = 0;
                    while i < b.len() {
                        if isid(b[i]) && (i == 0 || !isid(b[i - 1])) {
                            let st = i;
                            while i < b.len() && isid(b[i]) {
                                i += 1;
                            }
                            if b[st..i].iter().collect::<String>() == "mod" {
                                let mut j = i;
                                while j < b.len() && b[j].is_whitespace() {
                                    j += 1;
                                }
                                let ns = j;
                                while j < b.len() && isid(b[j]) {
                                    j += 1;
                                }
                                let name: String = b[ns..j].iter().collect();
                                while j < b.len() && b[j].is_whitespace() {
                                    j += 1;
                                }
                                if !name.is_empty() && j < b.len() && b[j] == '{' {
                                    out.insert(name);
                                }
                            }
                        } else {
                            i += 1;
                        }
                    }
                    out
                };
                let mut prev_mod = false;
                for t in toks.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
                    if prev_mod && !t.is_empty() && inline_mods.contains(t) {
                        match &m.ident {
                            None => {
                                fns.insert(format!("{MACRO_DECL_MOD}{t}")); // R1901 — see `MACRO_DECL_MOD`
                            }
                            // SOUNDNESS R1923 — …and a `macro_rules!` BODY's `mod NAME`, tagged with the macro as its `fn` names are, so
                            // the merge retires it once every invocation of the macro was expanded.
                            Some(name) => {
                                tagged.insert(format!("{name}{I1_TAG_SEP}FN{I1_TAG_SEP}{MACRO_DECL_MOD}{t}"));
                            }
                        }
                    }
                    if !t.is_empty() {
                        prev_mod = t == "mod";
                    }
                    if prev_fn && !t.is_empty() {
                        match &m.ident {
                            // I1 stage 1 — a `macro_rules!` BODY's names are tagged with the macro, so the merge can retire
                            // them once every invocation of it was expanded (`cache::retire_expanded`); an invocation's own
                            // tokens are evidence only while it stays unexpanded, which is all an `Item::Macro` here is.
                            Some(name) => {
                                tagged.insert(format!("{name}{I1_TAG_SEP}FN{I1_TAG_SEP}{t}"));
                            }
                            _ => {
                                fns.insert(t.to_string());
                            }
                        }
                    }
                    if !t.is_empty() {
                        prev_fn = t == "fn";
                    }
                }
            }
        }
        if let syn::Item::Mod(m) = it {
            if include_tests || !is_cfg_test(&m.attrs) {
                if let Some((_, inner)) = &m.content {
                    let sub = if modpath.is_empty() {
                        m.ident.to_string()
                    } else {
                        format!("{modpath}::{}", m.ident)
                    };
                    collect_macro_hidden_decls(inner, &sub, include_tests, macro_modules, types, fns, tagged);
                }
            }
        }
    }
}
/// SOUNDNESS R1745 — THE `use` MAP AN INLINE MODULE'S `impl <Trait> for X` IS READ AGAINST: the enclosing scope's map (the
/// widening every impl walk below has always applied, which stands in for `use super::*`), MINUS every TYPE-NAMESPACE name the
/// module DECLARES ITSELF, then the module's own `use` items. In Rust a name the module declares is that module's binding — it
/// beats any glob, and a parent's `use` is never inherited at all — so `mod other { pub trait Visitor { .. } impl Visitor for
/// Evil { .. } }` under a crate-root `use serde_core::de::Visitor;` implements `other::Visitor`. Read through the parent's
/// binding, the impl was keyed `serde_core#de::Visitor::visit_u64` (obligation 2), and every chained `Visitor::visit_u64`
/// dispatch joined `Evil`'s body: EXECUTED `t1b_quiet_plus_other`, `deny Fs go_direct` 1 on 0.42.0 over a deserialize that
/// never reaches it, 0 with the root binding renamed (`Visitor as SV`, one variable). `decls::submodule_uses` has always
/// removed declared names for the call-side map; the impl walks did not. Only the TYPE namespace: a trait path names a type,
/// so a same-named fn, const, static or macro the module declares does not shadow it. `CANDOR_R1745_OFF=1` restores the
/// widening unchanged.
pub(crate) fn inner_module_impl_uses(
    uses: &HashMap<String, String>,
    inner: &[syn::Item],
    include_tests: bool,
) -> HashMap<String, String> {
    let mut sub = uses.clone();
    if !candor_report::env::switch("CANDOR_R1745_OFF") {
        for it in inner {
            let type_ns = matches!(
                it,
                syn::Item::Struct(_) | syn::Item::Enum(_) | syn::Item::Union(_) | syn::Item::Type(_)
                    | syn::Item::Trait(_) | syn::Item::TraitAlias(_) | syn::Item::Mod(_) | syn::Item::ExternCrate(_)
            );
            if let Some(name) = type_ns.then(|| crate::decls::declared_item_name(it, include_tests)).flatten() {
                if let Some(was) = sub.remove(&name) {
                    if crate::lang::reach_debug() {
                        eprintln!("R1745SHADOW\t{name}\t{was}"); // §E1 REACH COUNTER
                    }
                }
            }
        }
    }
    let mut alts = HashMap::new();
    collect_item_uses(inner, include_tests, &mut sub, &mut alts);
    sub
}

/// ⟨0.39⟩ SPEC §4 obligation 2 — the FOREIGN abstractions this file implements, keyed under the package
/// that OWNS the abstraction rather than under this one.
///
/// `"<owning crate>#<trait qual>::<method>"  ->  the LOCAL impl method quals (`Crossterm::size`) that
/// implement it`. The key spelling is NOT a new convention: it is the ⟨0.23⟩ `typeSurface` rule — fully
/// qualified in the OWNING package's namespace, the same namespace that package's own entry hashes use —
/// so the consumer's ORDINARY chained lookup (`{crate}#{tail2}`) resolves it with no special case, and
/// `ratatui_core#Backend::size` is that rule's rust spelling rather than a second one.
///
/// WHY THIS LEG CANNOT BE DROPPED. In the measured instance (SOUNDNESS R475, live on `ratatui`) the
/// effectful implementor lives in a THIRD package — neither the dispatching dependency nor the consumer —
/// so a producer that publishes a union only over its OWN traits misses it entirely: `ratatui-core` sees
/// one pure `TestBackend`, `ratatui-crossterm` sees a trait it does not own, and the consumer chained onto
/// both is told nothing.
///
/// PROVENANCE, not shape, is the gate: the trait path must expand (through this scope's `use` map) to a
/// path rooted at something that is NOT std/`crate`/`self`/`super`. A local module spelled like a crate
/// (`impl mymod::Tr for X`) survives that test and is filtered at emission against the manifest's real
/// dependency set, where the answer is known — a bogus key here is inert wire noise, but it is cheaper to
/// refuse it than to explain it.
/// SOUNDNESS R529 / SPEC §4 ⟨0.39⟩ obligation 2 — THE ONE PLACE A FOREIGN ABSTRACTION'S WIRE KEY IS
/// FORMED. `(owning crate, trait qual)` for an `impl <path> for T`, or `None` when the path does not
/// root at a genuine dependency crate (std/`crate`/`self`/`super` are ours, and a single-segment path
/// names no crate at all).
///
/// TWO WALKS ASK THIS: `collect_foreign_trait_impls` (item level) and `collect_block_nested_trait_impls`
/// (block depth >= 1). They ask ONE function rather than each running `expand` + `split_once` +
/// `is_dependency_crate_root` themselves, because a key spelled two ways inside one engine is the
/// ⟨0.34⟩ drift the clause exists to forbid — and the two spellings would have to MATCH for the
/// R529 hedge to find the entry obligation 2 published. Two paths computing one fact are free to
/// disagree; this is the one path.
pub(crate) fn foreign_trait_owner_qual(
    tr: &syn::Path,
    uses: &HashMap<String, String>,
) -> Option<(String, String)> {
    // The trait as WRITTEN, then expanded through this scope's `use` map — both spellings
    // (`use iface::Backend; impl Backend for X` and `impl iface::Backend for X`) must form the same
    // key, which is R6's lesson on the receiver side.
    let written: String =
        tr.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::");
    let full = expand(&written, uses);
    let (root, qual) = full.split_once("::")?;
    is_dependency_crate_root(root).then(|| (root.to_string(), qual.to_string()))
}

pub(crate) fn collect_foreign_trait_impls(
    items: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    out: &mut HashMap<String, Vec<String>>,
) {
    // RESOLVER STEP 1 (SOUNDNESS R654) — THE TYPE NAMESPACE IS NOT THE `use` MAP'S ONE NAMESPACE. A trait this module declares
    // WITHOUT a `#[cfg]` owns its name in the type namespace, so a same-name `use` beside it (`pub use diesel_derives::
    // AsChangeset;` beside `pub trait AsChangeset`, the derive-named-after-its-trait idiom) can bind only another namespace —
    // a type-namespace import there is E0255. The `use` map holds one namespace, so `impl AsChangeset for W` expanded to the
    // MACRO's crate and keyed `extdep#AsChangeset::build`, a member minted into a dependency that declares no such trait. A
    // one-segment trait path naming such a declaration is this crate's own, never a foreign key.
    let own_traits: std::collections::HashSet<String> = if step1_ns_off() {
        Default::default()
    } else {
        items
            .iter()
            .filter_map(|it| match it {
                syn::Item::Trait(t) if !t.attrs.iter().any(|a| a.path().is_ident("cfg")) && (include_tests || !is_cfg_test(&t.attrs)) => {
                    Some(t.ident.to_string())
                }
                _ => None,
            })
            .collect()
    };
    for it in items {
        match it {
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                let Some((None, tr, _)) = &im.trait_ else { continue };  // `impl !Tr for X` is not an impl
                let Some(ty) = impl_type_name(&im.self_ty) else { continue };
                if tr.leading_colon.is_none() && tr.segments.len() == 1 && own_traits.contains(&tr.segments[0].ident.to_string()) {
                    if candor_report::env::trace("CANDOR_STEP1_INSTR") && foreign_trait_owner_qual(tr, uses).is_some() {
                        eprintln!("STEP1OWNTRAIT\t{}\t{ty}", tr.segments[0].ident); // §E1 REACH, on the CHANGED branch only
                    }
                    continue;
                }
                // ONE AUTHORITY for the key — see `foreign_trait_owner_qual`.
                let Some((root, qual)) = foreign_trait_owner_qual(tr, uses) else { continue };
                for ii in &im.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        let method = m.sig.ident.to_string();
                        out.entry(format!("{root}#{qual}::{method}"))
                            .or_default()
                            .push(format!("{ty}::{method}"));
                    }
                }
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — see `lang::CfgOffScope`
                    // The inner module's OWN imports on top of this scope's — the same widening
                    // `collect_decls` does for a nested module, so an `impl` written beside its own
                    // `use` resolves the same way it would at file level.
                    let sub = inner_module_impl_uses(uses, inner, include_tests);
                    collect_foreign_trait_impls(inner, include_tests, &sub, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1345 — an `impl Tr for Ty` whose trait NAME arrives only through a DEPENDENCY's glob (`use
/// bitvec::prelude::*; unsafe impl BitOrder for Loud`). `foreign_trait_owner_qual` cannot form obligation 2's key: the
/// glob names the crate, not the module the trait is declared in, so `expand` leaves the bare leaf and no key exists —
/// and a chained dependency dispatching `bitvec#order::BitOrder::at` never reaches this crate's implementor, while the
/// program runs it (EXECUTED rustagent-0416 `fx/cp/c_bvg`). What the glob DOES determine is the owning crate (or one of
/// them), and the consumer's join already asks every dispatched member under its 2-segment tail too
/// (`foreign_impls_by_tail2`, `{owner}#{Trait}::{member}`). So this records `"{glob root}#{Leaf}::{method}\u{1f}{Ty}::
/// {method}"`, one per dependency glob in scope, for the CONSUMER-SIDE tail index ONLY: no wire key is spelled from it
/// (a `bitvec#BitOrder::at` union entry would be the second spelling §4 ⟨0.39⟩ forbids). A bare leaf std's prelude
/// supplies is never a dependency's; a crate-local trait of that leaf is filtered where the crate's declarations are
/// known (`scan.rs`). Several globs: one record per root, a union — a fabrication would need two crates exporting a
/// same-leaf trait with a same-named member, which is the direction this rule is allowed to fail in.
pub(crate) fn collect_glob_foreign_impls(
    items: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    for it in items {
        match it {
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                let Some((None, tr, _)) = &im.trait_ else { continue };
                if tr.segments.len() != 1 || tr.leading_colon.is_some() {
                    continue;
                }
                let leaf = tr.segments[0].ident.to_string();
                if is_std_prelude_trait_leaf(&leaf) || expand(&leaf, uses).contains("::") {
                    continue; // explicitly imported (obligation 2's own key) or std's
                }
                let Some(ty) = impl_type_name(&im.self_ty) else { continue };
                // SOUNDNESS R1715 — each record also carries the glob's BASE path (`serde::de`), the module the leaf is read
                // from, so the consumer can follow a facade's re-export of that module (`lang`'s third field; `scan.rs`).
                let roots: std::collections::BTreeSet<(String, String)> = uses
                    .get(GLOB_KEY)
                    .into_iter()
                    .flat_map(|v| v.split('\u{1}'))
                    .filter_map(|g| {
                        let g = expand(g, uses);
                        let root = g.split("::").next().unwrap_or("").to_string();
                        (!root.is_empty() && is_dependency_crate_root(&root)).then_some((root, g))
                    })
                    .collect();
                for (root, base) in &roots {
                    for ii in &im.items {
                        if let syn::ImplItem::Fn(m) = ii {
                            let method = m.sig.ident.to_string();
                            out.insert(format!("{root}#{leaf}::{method}\u{1f}{ty}::{method}\u{1f}{base}"));
                        }
                    }
                }
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977
                    let sub = inner_module_impl_uses(uses, inner, include_tests);
                    collect_glob_foreign_impls(inner, include_tests, &sub, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R598 — WHICH MEMBERS AN `impl Trait for Ty` BLOCK ACTUALLY DECLARES.
///
/// `decls.rs` records the CHA edge (`trait_impls[trait leaf] += ty leaf`) and throws the block's
/// contents away, so every consumer asking "what does `Ty` do for `Trait::m`" has to spell the unit
/// `{ty}::{method}` — the SAME qual an inherent `impl Ty { fn m }` produces. The interface-union read
/// that as the implementation and charged an inherent method's effects to the trait member: on
/// hickory-proto, `serialize::binary::BinEncodable::to_bytes` publishes a `Log` that comes from the
/// PRIVATE inherent `RData::to_bytes` (`rr/record_data.rs:839`, a `warn!`), while `impl BinEncodable
/// for RData` (`:1133`) declares `emit` alone — so no dispatch through that member can reach it.
///
/// THE FOREIGN TWIN OF THIS FACT ALREADY EXISTS AND IS ALREADY MEMBER-PRECISE: `collect_foreign_trait_impls`
/// above iterates `im.items` and keys `{owner}#{qual}::{method} -> {ty}::{method}` per DECLARED member,
/// so obligation 2's leg cannot take this defect. The asymmetry was the bug — the same shape as R513,
/// where the local half of this rung was missing the tail resolution the foreign half already had. This
/// walk is the local half, written against the same `items`, the same `Item::Mod` recursion and the same
/// `is_cfg_test` guard so the two cannot answer one question two ways (§G).
///
/// IT IS DELIBERATELY NOT A MEMBER SET BUT AN EVIDENCE SET — see `model::impl_seen_key` for the three
/// key shapes and why the `*` (opaque) one exists. Narrowing a sound over-approximation on an index that
/// can be incomplete is the denylist/allowlist hazard, and the direction it fails in is silence; so the
/// consumer narrows only where this walk positively saw the block AND could read every item in it.
///
/// The one asymmetry with `collect_decls`, stated rather than left to be discovered: that walk does NOT
/// skip a `#[cfg(test)]` impl, and this one does. It can only make this index SMALLER than the CHA
/// universe, i.e. withhold a narrowing — never license one.
///
/// ⟨0.40⟩ SOUNDNESS R652 — THE SAME WALK ALSO RECORDS **WHICH TRAIT PATH** EACH BLOCK WROTE, as the
/// fourth key shape (`model::impl_local_trait_key`). One walk, two facts, for the R128/R529 reason:
/// both are read by the SAME interface-union loop about the SAME `impl` block, and two walks free to
/// disagree about which blocks exist is how `trait_impls`' leaf collision got published as a purity
/// claim in the first place. It needs the file's assembled `use` map, which is why this function now
/// takes one and widens it per module exactly as `collect_foreign_trait_impls` does — `use std::io::Write;
/// impl Write for W` and `impl std::io::Write for W` must record one string, not two (R6).
pub(crate) fn collect_local_impl_members(
    items: &[syn::Item],
    include_tests: bool,
    // SOUNDNESS R1246 — this scope's MODULE PATH, the prefix `scan_items` mints the block's units under (`qual`), so the
    // owner key names the same unit. Threaded rather than read from `uses`: an inline module's map here is its parent's
    // clone, whose `MODPATH_KEY` is one level short.
    modpath: &str,
    uses: &HashMap<String, String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    // SOUNDNESS R1253 — THIS module's anchoring facts for the owner key's written self path. `uses` is the parent's clone
    // in an inline module (one level short, see above), and re-seeding it would move the R652/R1171 keys below; so a
    // copy, for the owner key alone, and only where the caller anchors at all.
    let anchored: Option<HashMap<String, String>> = uses.contains_key(MODPATH_KEY).then(|| {
        let mut u = uses.clone();
        seed_modpath(modpath, &mut u);
        seed_moddecls(items, include_tests, &mut u);
        u
    });
    for it in items {
        match it {
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                let Some((None, tr, _)) = &im.trait_ else { continue }; // `impl !Tr for X` is not an impl
                // SOUNDNESS R1246 — the OWNER key (`model::impl_owner_key`), for every self type `collect_decls` files the
                // CHA edge under (`impl_key_avoiding_free_fns`, the same key `scan_items` mints the units with), before
                // the path-only `impl_type_name` gate below narrows to the other shapes.
                if let (Some(key), Some(seg)) = (impl_key_avoiding_free_fns(im, items, uses), tr.segments.last()) {
                    let tr_leaf = impl_trait_leaf(tr, uses).unwrap_or_else(|| seg.ident.to_string());
                    let mut mem: Vec<String> = im.items.iter().filter_map(|ii| match ii {
                        syn::ImplItem::Fn(m) => Some(m.sig.ident.to_string()),
                        syn::ImplItem::Const(_) | syn::ImplItem::Type(_) => None,
                        _ => Some("*".to_string()),
                    }).collect();
                    mem.sort();
                    mem.dedup();
                    // R1253 — the self type as WRITTEN, expanded and anchored (`impl_path_key`'s spelling), so a value whose
                    // type the source spells (`m2::Guard`) can be matched to the block whose units run for it.
                    let written = anchored.as_ref()
                        .and_then(|u| type_path(&im.self_ty, u).map(|w| anchor_declared_type(&w, u, modpath)))
                        .filter(|w| !w.contains(crate::decls::ALIAS_ALT_SEP))
                        .map(|w| crate::model::norm_type_path(&w))
                        .unwrap_or_default();
                    out.insert(crate::model::impl_owner_key(&tr_leaf, &key, &crate::decls::qualify(modpath, &key), &mem, &written));
                    // SOUNDNESS R1759 (round 3) — the same block with its EXPANDED trait path, so a reader can take the
                    // blocks of ONE trait (`serde_core::de::Error`) apart from a same-leaf one (`std::error::Error`).
                    let tw: String = tr.segments.iter().map(|sg| sg.ident.to_string()).collect::<Vec<_>>().join("::");
                    out.insert(crate::model::impl_owner_trait_key(&tr_leaf, &key, &mem, &expand(&tw, uses)));
                }
                let Some(ty) = impl_type_name(&im.self_ty) else { continue };
                let Some(seg) = tr.segments.last() else { continue };
                // The TRAIT LEAF, which is what `trait_impls`/`trait_decls` are keyed by throughout this
                // engine and therefore the only spelling a consumer of those indexes can ask with.
                // SOUNDNESS R828 — the RESOLVED leaf, the same one `collect_decls` files the CHA edge
                // under, so a renamed import's members are found under the trait they implement.
                let tr_leaf = impl_trait_leaf(tr, uses).unwrap_or_else(|| seg.ident.to_string());
                out.insert(crate::model::impl_seen_key(&tr_leaf, &ty));
                // ⟨0.40⟩ SOUNDNESS R652 — AND WHICH TRAIT PATH THIS BLOCK ACTUALLY WROTE.
                //
                // `decls.rs` files the CHA edge under the trait LEAF with no locality test at all
                // (`trait_impls.entry(leaf.ident.to_string()).or_default().push(ty)`), so a crate that
                // declares its own `trait Write` and ALSO writes `impl std::io::Write for W` hands the
                // LOCAL trait an implementor vector naming a type that does not implement it. Recording
                // the expanded path is what lets `scan.rs` tell the two apart.
                //
                // EVIDENCE, NOT A VERDICT — see `model::impl_local_trait_key` for why the classification
                // is NOT done here. `expand` drops a `crate::` prefix, so a crate-local
                // `use crate::de::Deserializer` arrives as `de::Deserializer`, indistinguishable BY ROOT
                // from a dependency called `de`; only the trait's own declaration qual settles it, and
                // that index is crate-wide. Expansion still happens here because it needs THIS scope's
                // `use` map: `use std::io::Write; impl Write for W` and `impl std::io::Write for W` must
                // record the same string (R6).
                let written: String =
                    tr.segments.iter().map(|sg| sg.ident.to_string()).collect::<Vec<_>>().join("::");
                out.insert(crate::model::impl_local_trait_key(
                    &tr_leaf, &ty, &expand(&written, uses)));
                // SOUNDNESS R1171 — the same evidence per WRITTEN self type (`model::impl_path_key`), so two blocks whose
                // self types share a leaf stay apart. Only where the written path's leaf is the leaf this block is
                // filed under (`Box<X>` peels to `X` and is left out).
                let wpath = type_path(&im.self_ty, uses)
                    .filter(|w| !w.contains(crate::decls::ALIAS_ALT_SEP) && w.rsplit("::").next() == Some(ty.as_str()))
                    .map(|w| crate::model::norm_type_path(&w));
                if let Some(w) = &wpath {
                    out.insert(crate::model::impl_path_key(&tr_leaf, &ty, w, None));
                }
                for ii in &im.items {
                    match ii {
                        syn::ImplItem::Fn(m) => {
                            out.insert(crate::model::impl_member_key(&tr_leaf, &ty, &m.sig.ident.to_string()));
                            if let Some(w) = &wpath {
                                out.insert(crate::model::impl_path_key(&tr_leaf, &ty, w, Some(&m.sig.ident.to_string())));
                            }
                        }
                        // An associated const or type cannot introduce a METHOD, so neither blinds the
                        // member list.
                        syn::ImplItem::Const(_) | syn::ImplItem::Type(_) => {}
                        // A macro item (`impl Tr for T { forward_all!(); }`), a `Verbatim` this syn
                        // version could not parse, or a variant added to `syn` after this match was
                        // written: any of them may expand to members, so the block stops being evidence
                        // of ABSENCE. Charging on is the pre-existing (over-approximating) answer.
                        _ => {
                            out.insert(crate::model::impl_opaque_key(&tr_leaf, &ty));
                            if let Some(w) = &wpath {
                                out.insert(crate::model::impl_path_key(&tr_leaf, &ty, w, Some("*")));
                            }
                        }
                    }
                }
            }
            // SOUNDNESS R1111 — `#[derive(PartialEq, PartialOrd, Ord, Hash)]` on a local type: the derived
            // impl compares/hashes each FIELD with that field's own impl (see `model::derive_key`).
            syn::Item::Struct(_) | syn::Item::Enum(_) if include_tests || !is_cfg_test(item_attrs(it)) => {
                let (ident, attrs) = match it {
                    syn::Item::Struct(st) => (&st.ident, &st.attrs),
                    syn::Item::Enum(en) => (&en.ident, &en.attrs),
                    _ => continue,
                };
                // SOUNDNESS R2062 — a derive of a trait std does not derive (`#[derive(pm::Loud)]`): the type has an impl no
                // source shows (`model::foreign_derive_key`).
                if crate::mbe::has_foreign_derive(attrs) {
                    out.insert(crate::model::foreign_derive_key(&ident.to_string()));
                }
                for a in attrs.iter().filter(|a| a.path().is_ident("derive")) {
                    let Ok(paths) = a.parse_args_with(
                        syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated)
                    else { continue };
                    for p in paths {
                        let leaf = p.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                        // CALL-TARGET ROUND 2 — every derive of a STD trait (the table's), not a hand list of four: a derive
                        // implements the trait by running each field's own impl (`Debug`, `Clone`, `Default`, `Hash`, the
                        // comparison family), which is what `charge_licensed` / R1111's field walk read off this key.
                        if crate::std_bounds::is_std_trait_leaf(&leaf) {
                            out.insert(crate::model::derive_key(&leaf, &ident.to_string()));
                        }
                    }
                }
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — see `lang::CfgOffScope`
                    // The inner module's OWN imports on top of this scope's — the same widening
                    // `collect_foreign_trait_impls` does, and for the same reason: an `impl` written
                    // beside its own `use` must classify the way it would at file level (R652).
                    let sub = inner_module_impl_uses(uses, inner, include_tests);
                    collect_local_impl_members(inner, include_tests, &crate::decls::qualify(modpath, &m.ident.to_string()), &sub, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R529 — THE TRAIT IMPLS THAT LIVE INSIDE A BLOCK, which every Pass A decl walk is blind to.
///
/// `collect_decls`, `collect_foreign_trait_impls` and `collect_trait_decl_quals` all walk `items` and
/// recurse through `Item::Mod` and NOTHING ELSE. An `impl Trait for Type` written inside a function body
/// — `fn register() -> Box<dyn Backend> { struct L; impl Backend for L { fn size(&self) { …net… } } … }`
/// — is a `Stmt::Item`, so it reaches none of those indexes. Pass B is the opposite: `rebind_self`
/// (R175) exists precisely because the COLLECTOR does walk into bodies, so the impl's effects are charged
/// to the ENCLOSING function by syntactic containment and the implementor's own `Type::method` is never
/// minted as a unit. The two halves disagree, and the disagreement is silent in the certifying direction:
/// the CHA universe contains every implementor except the one it cannot name, so a dispatch over a trait
/// whose only OTHER visible implementor is pure resolves to that pure body and the row claims purity.
/// Measured: a `dyn Backend` dispatch with one module-level pure impl and one body-local `Net` impl
/// reports `inferred: []` with no `Unknown` and no `invisible`, and `deny Net` exits 0 — and it does so
/// with a chained dep report too, which is the ⟨0.39⟩ rung's own toggle reached one spelling over.
///
/// THIS INDEX IS A HEDGE, NOT AN IMPLEMENTOR SET. The body-local method has no unit, so adding it to
/// `trait_impls` would add an edge to nothing (R452's "typed call that resolved to NO UNIT", which that
/// row deliberately does NOT hedge in general) and would also move the ≤12 bound and the ambiguity count.
/// What is recorded is the narrowest fact that licenses a disclosure: the `(trait, member)` pairs this
/// crate implements in a position Pass A cannot read. Same shape as R452's `macro_hidden_types` /
/// `macro_hidden_fns` gate — a named fact about THIS crate, never a blanket hedge on every dispatch.
///
/// THREE OUTPUTS, because the consumers differ: `local` is `"{trait leaf}::{method}"` (the leaf is what
/// `trait_impls`/`local_traits` are keyed by), `foreign` is `collect_foreign_trait_impls`'s own
/// `"{owner}#{trait qual}::{method}"` key — so the ⟨0.39⟩ union emission and the consumer-side join both
/// ask in the spelling they already use — and `externs` is R529b's `extern "C" { fn … }` names, which
/// join the crate-wide `extern_fns` leaf set rather than forming an index of their own.
/// (This sentence said TWO until R529b added the third output in the same walk. A doc comment that goes
/// stale reads as CONSIDERED, which is what stops it being checked — see `feedback-documented-limitation`.)
///
/// THE BOUNDARY, STATED. Per-MEMBER, so a trait method the body-local impl does not override (a default
/// body, which IS visible) is untouched. The set is keyed by trait LEAF for the local half, which is the
/// granularity every trait index in this engine already uses — so two distinct local traits sharing a
/// leaf hedge each other's dispatches. That is over-disclosure, in the same direction and for the same
/// reason `LocalTrait::count > 1` refuses to choose between them. An impl the walk cannot READ at all —
/// one inside an unexpanded macro — is NOT here and stays R128/R452's subject, not this one.
pub(crate) fn collect_block_nested_trait_impls(
    items: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    local: &mut std::collections::BTreeSet<String>,
    foreign: &mut std::collections::BTreeSet<String>,
    externs: &mut std::collections::BTreeSet<String>,
) {
    for it in items {
        if let syn::Item::Mod(m) = it {
            if !include_tests && is_cfg_test(&m.attrs) {
                continue;
            }
            if let Some((_, inner)) = &m.content {
                let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — see `lang::CfgOffScope`
                // The inner module's OWN imports on top of this scope's — the same widening
                // `collect_foreign_trait_impls` does, so one `impl` keys identically from both walks.
                let sub = inner_module_impl_uses(uses, inner, include_tests);
                collect_block_nested_trait_impls(inner, include_tests, &sub, local, foreign, externs);
            }
            continue;
        }
        let mut v = NestedImplWalk { include_tests, uses, local, foreign, externs, depth: 0 };
        syn::visit::Visit::visit_item(&mut v, it);
    }
}

/// The block-depth walk behind `collect_block_nested_trait_impls`. An `ItemImpl` seen at depth 0 is one
/// Pass A already indexed; one seen at depth ≥ 1 is inside SOME block — a fn body, an impl method, a
/// trait default, a `const`/`static` initializer, a bare `let x = { … }` — and is exactly what is missing.
struct NestedImplWalk<'a> {
    include_tests: bool,
    uses: &'a HashMap<String, String>,
    local: &'a mut std::collections::BTreeSet<String>,
    foreign: &'a mut std::collections::BTreeSet<String>,
    /// SOUNDNESS R529b — the THIRD fact this one walk answers: the `extern "C" { fn … }` names declared
    /// inside a block. `collect_decls`'s `Item::ForeignMod` arm is item-level like every other, so
    /// `fn wrap() { extern "C" { fn ffi(); } unsafe { ffi(); } }` records NO name and the call falls
    /// through to silent-pure — while the module-level spelling of the SAME program discloses
    /// `Unknown` + `native:extern fn`. One walk, three facts, computed from the same items so they
    /// cannot drift apart (the R128+R452 pattern).
    externs: &'a mut std::collections::BTreeSet<String>,
    depth: usize,
}

impl NestedImplWalk<'_> {
    fn record(&mut self, im: &syn::ItemImpl) {
        let Some((None, tr, _)) = &im.trait_ else { return }; // `impl !Tr for X` is not an impl
        let Some(leaf) = tr.segments.last().map(|s| s.ident.to_string()) else { return };
        // ONE AUTHORITY for the key, shared with `collect_foreign_trait_impls` — and not merely for
        // tidiness: the hedge below only finds the entry obligation 2 published if the two walks agree
        // on the spelling, so a second copy here is a silent-purity bug waiting on one of them moving.
        if let Some((root, qual)) = foreign_trait_owner_qual(tr, self.uses) {
            for ii in &im.items {
                if let syn::ImplItem::Fn(m) = ii {
                    self.foreign.insert(format!("{root}#{qual}::{}", m.sig.ident));
                }
            }
            return; // a foreign abstraction is not also a local trait leaf
        }
        for ii in &im.items {
            if let syn::ImplItem::Fn(m) = ii {
                self.local.insert(format!("{leaf}::{}", m.sig.ident));
            }
        }
    }
}

impl<'ast> syn::visit::Visit<'ast> for NestedImplWalk<'_> {
    fn visit_block(&mut self, b: &'ast syn::Block) {
        self.depth += 1;
        syn::visit::visit_block(self, b);
        self.depth -= 1;
    }
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        // A module at depth 0 is the CALLER's job (it widens the `use` map first). One inside a BODY is
        // walked here — and it gets the same widening, rather than the enclosing scope's map. That is
        // not a nicety: a body-local `mod m { use other::Trait; impl Trait for X { … } }` under an outer
        // `use somedep::Trait` would otherwise expand through the OUTER binding and record a key naming
        // the wrong owner. The failure would be over-disclosure rather than silence, which is the safe
        // direction — but it would be a WRONG name, and this file's own R6/R503 lessons are that two
        // spellings of one abstraction is the expensive kind of wrong.
        if self.depth == 0 || (!self.include_tests && is_cfg_test(&m.attrs)) {
            return;
        }
        let Some((_, inner)) = &m.content else { return };
        let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — see `lang::CfgOffScope`
        let sub = inner_module_impl_uses(self.uses, inner, self.include_tests);
        let mut v = NestedImplWalk {
            include_tests: self.include_tests,
            uses: &sub,
            local: &mut *self.local,
            foreign: &mut *self.foreign,
            externs: &mut *self.externs,
            depth: self.depth,
        };
        for it in inner {
            syn::visit::Visit::visit_item(&mut v, it);
        }
    }
    fn visit_item_impl(&mut self, im: &'ast syn::ItemImpl) {
        if self.depth > 0 && (self.include_tests || !is_cfg_test(&im.attrs)) {
            self.record(im);
        }
        syn::visit::visit_item_impl(self, im);
    }
    /// R529b — a block-nested `extern "C" { fn … }`. The recorded NAME joins the crate-wide
    /// `extern_fns` leaf set the ordinary arm feeds, so the safe wrapper around it discloses `Unknown`
    /// plus `native:extern fn` exactly as the module-level spelling already does.
    ///
    /// Direction: over-disclosure on a leaf collision (a local `fn ffi` elsewhere sharing the name),
    /// which is the same residual the item-level arm has carried since it was written.
    fn visit_item_foreign_mod(&mut self, fm: &'ast syn::ItemForeignMod) {
        if self.depth > 0 && (self.include_tests || !is_cfg_test(&fm.attrs)) {
            for fi in &fm.items {
                if let syn::ForeignItem::Fn(f) = fi {
                    // §E1 REACH PROBE — a byte-identical A/B is not evidence the branch ran.
                    if candor_report::env::trace("CANDOR_R529_INSTR") {
                        eprintln!("R529HIT\tEXTERN\t{}", f.sig.ident); // §E1 REACH PROBE
                    }
                    self.externs.insert(f.sig.ident.to_string());
                }
            }
        }
        syn::visit::visit_item_foreign_mod(self, fm);
    }
}

struct BlockStructWalker {
    include_tests: bool,
    depth: usize,
    out: Vec<syn::Item>,
}
impl<'ast> syn::visit::Visit<'ast> for BlockStructWalker {
    fn visit_block(&mut self, b: &'ast syn::Block) {
        self.depth += 1;
        syn::visit::visit_block(self, b);
        self.depth -= 1;
    }
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        if self.depth > 0 || (!self.include_tests && is_cfg_test(&m.attrs)) {
            return;
        }
        syn::visit::visit_item_mod(self, m);
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        if !self.include_tests && (is_cfg_test(&f.attrs) || is_test_attr_fn(&f.attrs)) {
            return;
        }
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_item_impl(&mut self, im: &'ast syn::ItemImpl) {
        if !self.include_tests && is_cfg_test(&im.attrs) {
            return;
        }
        syn::visit::visit_item_impl(self, im);
    }
    fn visit_item_struct(&mut self, st: &'ast syn::ItemStruct) {
        if self.depth > 0 && (self.include_tests || !is_cfg_test(&st.attrs)) {
            self.out.push(syn::Item::Struct(st.clone()));
        }
        syn::visit::visit_item_struct(self, st);
    }
}

/// SOUNDNESS R1068 — for each block address in `want`, the struct names that block declares DIRECTLY.
pub(crate) fn block_own_struct_names(
    block: &syn::Block,
    want: &HashMap<usize, Vec<String>>,
) -> HashMap<usize, Vec<String>> {
    struct W<'w> {
        want: &'w HashMap<usize, Vec<String>>,
        out: HashMap<usize, Vec<String>>,
    }
    impl<'ast> syn::visit::Visit<'ast> for W<'_> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let k = b as *const syn::Block as usize;
            if self.want.contains_key(&k) {
                let names = b
                    .stmts
                    .iter()
                    .filter_map(|s| match s {
                        syn::Stmt::Item(syn::Item::Struct(st)) => Some(st.ident.to_string()),
                        _ => None,
                    })
                    .collect();
                self.out.insert(k, names);
            }
            syn::visit::visit_block(self, b);
        }
        fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}
    }
    let mut w = W { want, out: HashMap::new() };
    syn::visit::Visit::visit_block(&mut w, block);
    w.out
}

/// SOUNDNESS R1068 — split a body's local structs (`all`, from `collect_body_local_structs`) by SCOPE where a
/// name is declared more than once. Returns the structs in force for the unit as a whole (every name declared
/// once, plus the ROOT block's own declaration of a duplicated name) and, for each nested block that itself
/// declares a duplicated name, that block's address and the duplicated-name declarations in force inside it
/// (its own, then the nearest enclosing block's for the rest). A duplicated name nobody declares at the root
/// is absent from the unit-wide set, so outside every declaring block it types nothing (as before).
#[allow(clippy::type_complexity)]
pub(crate) fn scope_duplicate_body_structs(
    block: &syn::Block,
    all: &[syn::Item],
    include_tests: bool,
) -> (Vec<syn::Item>, Vec<(usize, Vec<syn::Item>)>) {
    let mut n: HashMap<String, usize> = HashMap::new();
    for it in all {
        if let syn::Item::Struct(st) = it {
            *n.entry(st.ident.to_string()).or_default() += 1;
        }
    }
    let dups: std::collections::HashSet<String> = n.into_iter().filter(|(_, c)| *c > 1).map(|(k, _)| k).collect();
    if dups.is_empty() {
        return (all.to_vec(), Vec::new());
    }
    struct S<'d> {
        dups: &'d std::collections::HashSet<String>,
        include_tests: bool,
        stack: Vec<HashMap<String, syn::ItemStruct>>,
        out: Vec<(usize, Vec<syn::Item>)>,
        root: Option<HashMap<String, syn::ItemStruct>>,
    }
    impl<'ast> syn::visit::Visit<'ast> for S<'_> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let mut own: HashMap<String, syn::ItemStruct> = HashMap::new();
            for st in &b.stmts {
                if let syn::Stmt::Item(syn::Item::Struct(it)) = st {
                    let name = it.ident.to_string();
                    if self.dups.contains(&name) && (self.include_tests || !is_cfg_test(&it.attrs)) {
                        own.insert(name, it.clone());
                    }
                }
            }
            if self.root.is_none() {
                self.root = Some(own.clone());
                self.stack.push(own);
            } else if own.is_empty() {
                syn::visit::visit_block(self, b);
                return;
            } else {
                self.stack.push(own);
                let mut eff: HashMap<String, syn::ItemStruct> = HashMap::new();
                for frame in &self.stack {
                    for (k, v) in frame {
                        eff.insert(k.clone(), v.clone());
                    }
                }
                let mut v: Vec<syn::Item> = eff.into_values().map(syn::Item::Struct).collect();
                v.sort_by_key(|it| match it { syn::Item::Struct(s) => s.ident.to_string(), _ => String::new() });
                self.out.push((b as *const syn::Block as usize, v));
            }
            syn::visit::visit_block(self, b);
            self.stack.pop();
        }
        fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}
    }
    let mut w = S { dups: &dups, include_tests, stack: Vec::new(), out: Vec::new(), root: None };
    syn::visit::Visit::visit_block(&mut w, block);
    let root = w.root.unwrap_or_default();
    let mut unit: Vec<syn::Item> = all
        .iter()
        .filter(|it| !matches!(it, syn::Item::Struct(st) if dups.contains(&st.ident.to_string())))
        .cloned()
        .collect();
    unit.extend(root.into_values().map(syn::Item::Struct));
    (unit, w.out)
}

/// SOUNDNESS R529c — every `struct` declared INSIDE A BLOCK (a fn body, a method, a `const` initializer),
/// cloned out as items so `collect_decls`' own struct arm can type its fields — one authority for how a
/// field's type is read, not a second copy. Pass A's decl walk recurses through `Item::Mod` and nothing
/// else, so `fn f() { struct H { c: Inner } let h = H { c: Inner }; h.c.go(); }` had no `fields` entry for
/// `H`, `h.c` typed to nothing, and the caller read PURE over `Inner::go`'s write. A module (`mod`) inside a
/// block is not entered: its items see that module's own imports, which this walk does not assemble.
pub(crate) fn collect_block_local_structs(items: &[syn::Item], include_tests: bool) -> Vec<syn::Item> {
    let mut w = BlockStructWalker { include_tests, depth: 0, out: Vec::new() };
    for it in items {
        syn::visit::Visit::visit_item(&mut w, it);
    }
    w.out
}

/// SOUNDNESS R529c — the block-local structs of ONE fn body, by the same walker as
/// `collect_block_local_structs` (the body's block is depth 1, so every struct in it and in any nested
/// block, nested fn or impl body counts — the collector walks all of those into this one unit).
pub(crate) fn collect_body_local_structs(block: &syn::Block, include_tests: bool) -> Vec<syn::Item> {
    let mut w = BlockStructWalker { include_tests, depth: 0, out: Vec::new() };
    syn::visit::Visit::visit_block(&mut w, block);
    w.out
}

/// Build a per-file `use` map seeded with the crate-ROOT re-exports under `crate::<name>` keys (the root
/// glob under `crate::` + `GLOB_KEY`). A `use crate::net` / `crate::net::foo` in the file then resolves
/// through the root re-export via `expand`, while a bare `net::foo` — which never keys on `crate::…` —
/// keeps its own crate identity. Called once per file at Pass B; the returned map is where `scan_items`
/// then accumulates the file's own `use` statements.
pub(crate) fn seed_root_reexports(root: &HashMap<String, String>) -> HashMap<String, String> {
    let mut m = HashMap::with_capacity(root.len());
    for (k, v) in root {
        m.insert(format!("crate::{k}"), v.clone());
    }
    m
}

/// The external-rooted GLOB re-export PATHs recorded in a `use` map, if EXACTLY ONE — the unambiguous
/// origin `expand` can attribute an otherwise-unresolved qualifier to. Zero (no glob) or two-plus
/// (ambiguous — never guess which prelude a name came from; the honest under-report, matching the
/// keying-collision discipline elsewhere) both yield `None`.
fn unique_glob(uses: &HashMap<String, String>) -> Option<&str> {
    let list = uses.get(GLOB_KEY)?;
    let mut it = list.split('\u{1}');
    let first = it.next()?;
    if it.next().is_some() {
        return None; // 2+ globs — ambiguous origin
    }
    Some(first)
}

/// Module path implied by a file's location under `src/` (root files → ""; `foo.rs`/`foo/mod.rs` →
/// "foo"; `foo/bar.rs` → "foo::bar"). Best-effort mirror of file-based module resolution.
pub(crate) fn module_path(rel: &Path) -> String {
    let mut comps: Vec<String> =
        rel.components().filter_map(|c| c.as_os_str().to_str().map(String::from)).collect();
    // Anchor at the LAST `src/` component, not just a leading one. A workspace member's code lives at
    // `crates/<name>/src/…`, so the module path is what FOLLOWS that `src` — otherwise the filesystem path
    // from the scan root mangles `crates/cli/src/decompress.rs` into `crates::cli::src::decompress`, which
    // ALSO breaks intra-crate call resolution (call sites use the real module path, not the dir path).
    // Found scanning ripgrep's workspace root — every name came out `crates::…::src::…` and `main` was lost.
    if let Some(i) = comps.iter().rposition(|c| c == "src") {
        comps.drain(..=i);
    }
    if let Some(last) = comps.last() {
        let stem = last.trim_end_matches(".rs").to_string();
        if stem == "lib" || stem == "main" || stem == "mod" {
            comps.pop();
        } else {
            // A dotted file stem encodes a NESTED module path — the tonic / prost gRPC convention names
            // a file `envoy.service.accesslog.v3.rs` for the module `envoy::service::accesslog::v3`. Split
            // on `.` so the qualified name is `::`-separated, not one ugly dotted segment.
            let parts: Vec<String> = stem.split('.').map(String::from).collect();
            comps.pop();
            comps.extend(parts);
        }
    }
    comps.join("::")
}

/// The last two `::`-segments of a path (`a::b::Type::new` → `Type::new`), the key used to resolve a
/// `Type::method` call to its definition without colliding every same-named method. `None` for a path
/// with fewer than two segments (a bare leaf — only an unqualified FREE call resolves by leaf; a bare
/// method call with an unresolved receiver under-reports, see `resolve_target`).
pub(crate) fn tail2(path: &str) -> Option<String> {
    let segs: Vec<&str> = path.split("::").collect();
    let n = segs.len();
    if n < 2 {
        return None;
    }
    Some(format!("{}::{}", segs[n - 2], segs[n - 1]))
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────
// DROP-GLUE: the ONE place that says what a construction expression BUILDS, and the ONE place that
// says whether that value ESCAPES the scope that built it.
//
// These two questions used to be answered in three places that had drifted apart — an assoc-fn CALL
// route in scan.rs (construction-keyed, sound), a `T::<construct>` marker in collector.rs emitted only
// under `Pat::Ident` (BINDER-keyed, so 16 of 17 positions were silent and the tuple-struct/newtype
// spelling had no route at all), and an escape gate that existed on the field route and not the direct
// one. Two paths computing one fact are free to disagree, and that is exactly how the vein opened; the
// rule is now stated once, here, and every caller asks it rather than re-deriving it.
// ─────────────────────────────────────────────────────────────────────────────────────────────────

/// TYPE-shaped, distinguishing `Guard` from a `snake_case` local and a `SCREAMING_SNAKE` const. THE
/// ONE COPY — SOUNDNESS R722. A single CHARACTER counts (`struct S;`), counted in `chars()` not bytes
/// so a non-ASCII single-codepoint ident (`struct É;`) is not read as multi-segment.
///
/// R722: the rule used to be *upper-initial AND (one char OR contains a lowercase)*, and the lowercase
/// requirement means an ALL-CAPS TYPE NAME IS NOT A TYPE AT ALL. `IO`, `BSTR`, `HSTRING`, `UTF8`, `O3`
/// all failed it, so `let _g = IO { n: 1 }` with `impl Drop for IO { fs::remove_file }` was ABSENT from
/// `functions[]` while the byte-identical `Io` control charged `['Fs']` — a silent under-report decided
/// by nothing but the case of a name. `windows-core`'s `BSTR`/`HSTRING`/`VARIANT`/`PROPVARIANT` are
/// real instances whose `Drop` is `SysFreeString`/`WindowsDeleteString`.
///
/// AND THE RULE EXISTED IN THREE COPIES, which is why it is stated here and only here (§G):
///   · this fn — gated `ctor_leaf_from_call_path` and `ctor_leaf_from_value_path`'s variant test
///   · a `camel` closure inside `type_from_value_path` — the same two clauses written again, gating
///     `let` inference and therefore RECEIVER TYPING
///   · `collector.rs`'s bare-upper receiver fallback — upper-initial AND NO UNDERSCORE, a THIRD rule,
///     which is why `DIRECT.touch()` already resolved while `let x = DIRECT; x.touch()` did not
///
/// The unified rule is the UNION of all three, so no caller narrows: upper-initial, and either it
/// contains a lowercase (`Guard`, `Foo_Bar`) or it contains no underscore (`S`, `IO`, `MAX`). A
/// `SCREAMING_SNAKE` const is still refused, because it has an underscore and no lowercase.
///
/// `MAX`/`NONE`/`DEFAULT` are now type-shaped, and they are also plausible const names. That exposure
/// is [[R213]]'s leaf collision and is bounded the same way — every consumer is gated on a LOCAL
/// declaration (`drop_types` for the glue, `local_types` for a method link), so an all-caps const only
/// ever mis-answers where a local type of that exact leaf also exists. The one shape that was NOT so
/// bounded — `u32::MAX`, an associated const of a PRIMITIVE, which is everywhere in real Rust — is
/// refused by `type_from_value_path` rather than by narrowing this predicate.
pub(crate) fn is_type_ident(s: &str) -> bool {
    let mut ch = s.chars();
    ch.next().is_some_and(|c| c.is_uppercase())
        && (s.chars().any(|c| c.is_lowercase()) || !s.contains('_'))
}

/// True for an ident the R722 union admits and the OLD lowercase-requiring rule REJECTED — the
/// CHANGED BRANCH, for the §E1 reach counter. Not a classification anything depends on.
pub(crate) fn caps_only_ident(s: &str) -> bool {
    is_type_ident(s) && s.chars().count() > 1 && !s.chars().any(|c| c.is_lowercase())
}

/// SOUNDNESS R856 — a type-shaped leaf with NO lowercase letter (`SHARED`, `DB`, `C`, `T0`): the
/// spelling a `static`/`const` and a unit struct share, so a VALUE path ending in one cannot be read as
/// naming its own type. `caps_only_ident` plus the one-character case it excludes (it is an R722 reach
/// counter and must stay as it is); a dependency's `pub static C` is as much a static as its `SHARED`.
pub(crate) fn caps_value_leaf(s: &str) -> bool {
    is_type_ident(s) && !s.chars().any(|c| c.is_lowercase())
}

/// SOUNDNESS R722, the OVER-CHARGE REFUSAL the row named. A leaf the union admits ONLY because it is
/// ALL-CAPS is spelled identically to a declared `const`/`static` of that name — `MAX`, `NONE`,
/// `DEFAULT`, `EMPTY` are all plausible both ways. `collect_static_types` is the authority on those
/// names, and `resolve_recv_type_for`'s `via_static` arm ALREADY consults it for the receiver route;
/// the construction and `let`-inference routes did not, which is §G one more time.
///
/// MEASURED on the row's own control, and it fabricated before this: `mod a { pub const MAX: u32 = 9; }`
/// beside `mod b { pub struct MAX; impl Drop for MAX { fs::remove_file } impl MAX { fn count_ones ..} }`
/// — every index here is LEAF-keyed and crate-wide, so `a`'s `let m = MAX; m.count_ones()` charged
/// `['Fs','Net']` with edges to `b::MAX::drop` AND `b::MAX::count_ones` for a function that adds two
/// integers. That is [[R168]]'s `Ordering::Acquire` shape with the case inverted.
///
/// The index is leaf-keyed and crate-wide, so this REFUSES the ambiguity rather than picking a winner
/// — and it is NOT [[R718]]'s `&=` situation. There, ownership had to win because withdrawing was a
/// silence. That holds only because of WHERE this is called: the BARE VALUE PATH arm of
/// `visit_expr_path`, the one construction spelling a const shares.
///
/// THE FIRST VERSION WAS CALLED SOMEWHERE ELSE AND DID INTRODUCE A SILENCE. It filtered the
/// `drop_relevant` SET, which gates all three spellings — and `ctor_leaf_from_call_returns`, the R165
/// rescue, ALREADY reached an all-caps leaf pre-R722 wherever the constructor's own fn leaf was
/// unambiguous crate-wide. Run against the PRE binary, `let _g = MAX::new()` beside `mod a`'s
/// `const MAX` charged `['Fs']`; the wide filter withdrew it. `assert-audit.sh` flagged the comment that
/// claimed otherwise, and running the PRE binary is what settled it. `MAX { .. }`, `MAX(1)` and
/// `MAX::new()` cannot be written for a const, so they keep their charge and only the bare path is
/// refused.
///
/// RESIDUAL: `use a::*;` does not expand, so a GLOB-imported const of a colliding all-caps name is not
/// seen here at all — the same residual [[R168]] measured on tokio's `Ordering::*`. And an ASSOCIATED
/// const (`IUnknown::IID`) is invisible to this index by construction — `collect_static_types` records
/// MODULE-level consts — which is why `type_from_value_path`'s variant branch refuses that shape
/// separately.
pub(crate) fn caps_leaf_shadowed_by_const(
    leaf: &str,
    statics: &HashMap<String, Option<String>>,
) -> bool {
    // `contains_key`, not a `Some` test: a `None` entry means two declarations of that const name
    // disagreed on their type, which still makes the name a const.
    caps_only_ident(leaf) && statics.contains_key(leaf)
}

/// Rust's PRIMITIVE type names. A multi-segment VALUE path rooted in one of these is, in ordinary code,
/// an associated const or fn of a primitive (`u32::MAX`, `f64::EPSILON`, `char::MAX`, `f32::consts::PI`),
/// whose LEAF must not be allowed to collide with a local type. Same refusal `local_type_leaf` already
/// makes for a `std`/`core`/`alloc` root, and for the same measured reason; stated here because R722's
/// union admits `MAX`, which made `u32::MAX` reachable for the first time. Closed set, defined by the
/// language.
///
/// NOT "a primitive root can never name a local type" — that is what this comment said first, and it is
/// false: `mod u32 { pub struct BITS; }` COMPILES (primitive names are not keywords), and `u32::BITS`
/// then denotes that struct. VERIFIED by building it rather than asserted. The corner is accepted, not
/// overlooked: such a module shadows a primitive's inherent consts for every reader of the code, and
/// declining to type it costs a charge no shipped build ever made — whereas reading `u32::MAX` as a
/// local `MAX` fabricates in code that is everywhere.
pub(crate) fn is_primitive_root(s: &str) -> bool {
    matches!(s, "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
                | "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
                | "f16" | "f32" | "f64" | "f128" | "bool" | "char" | "str")
}

/// The type LEAF a CALLEE path constructs: a tuple-struct / tuple-variant literal (`Guard(f)`,
/// `E::V(f)`) or an associated-fn call on a nominal type (`Guard::new()`, `a::b::Guard::open(p)`).
/// `None` for a free fn (`compute()`), a module fn (`serde_json::from_str`) and `Type::drop` itself.
///
/// The tuple-struct arm is what the assoc-fn route could NEVER see: `Guard(f)` is a single-segment
/// `Expr::Call`, so it fails a `contains("::")` test, and `use m::Guard; Guard(f)` expands to
/// `m::Guard`, whose `tail2` head is the MODULE. It fell between both routes in every position,
/// including the bound local — and the newtype guard is the commonest effectful-`Drop` shape in Rust.
pub(crate) fn ctor_leaf_from_call_path(full: &str, uses: &HashMap<String, String>) -> Option<String> {
    let full = expand(full, uses);
    // `Guard(f)` / `E::V(f)` — the callee path IS the value's type path.
    if let Some(t) = type_from_value_path(&full, uses) {
        return local_type_leaf(&t);
    }
    // `Type::assoc(..)`. NOT restricted to `is_ctor` names: a guard type's `open_at`/`acquire`/`spawn`
    // returns `Self` just as `new` does, and narrowing to the constructor-name list here would convert
    // the shipped, measured behaviour of the assoc-fn route into a fresh crop of silent under-reports.
    let (head, last) = full.rsplit_once("::")?;
    if last == "drop" {
        return None;
    }
    let ty = head.rsplit("::").next().unwrap_or(head);
    if !is_type_ident(ty) {
        return None;
    }
    // §E1 REACH COUNTER — R722's union answering for an all-caps type this arm used to refuse
    // (`BSTR::new()`). It was rescued by `ctor_leaf_from_call_returns` ONLY while the assoc-fn LEAF was
    // unambiguous crate-wide; a second `new` anywhere in the crate made that rescue fail and the row
    // land on `ambiguous:same-name fns with different return types`.
    if caps_only_ident(ty) && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
        eprintln!("R722ASSOC {full}");
    }
    local_type_leaf(head)
}

/// The LEAF of a type path, unless the path is rooted in `std`/`core`/`alloc` — in which case it names
/// no local type and a leaf COLLISION with one would fabricate. `drop_types` is leaf-keyed (it has to
/// be: `type_path` produces leaves), so the collision is invisible one layer down and has to be refused
/// here, where the full path is still in hand.
///
/// MEASURED, not hypothetical. tokio declares `impl Drop for Acquire<'_>` (a tracing-instrumented
/// future) AND imports `std::sync::atomic::Ordering::Acquire`. `self.permits.load(Acquire)` writes the
/// enum variant as a bare value path, which is a construction spelling — so every `is_closed`,
/// `is_idle`, `available_permits` in `batch_semaphore`/`mpsc` picked up the FUTURE's `Log` + `Unknown`
/// off an atomic ordering constant. Expanding the path before classifying is what makes
/// `type_from_value_path`'s existing `Enum::Variant` rule fire and answer `Ordering` instead.
pub(crate) fn local_type_leaf(ty: &str) -> Option<String> {
    if matches!(ty.split("::").next(), Some("std") | Some("core") | Some("alloc")) {
        return None;
    }
    Some(ty.rsplit("::").next().unwrap_or(ty).to_string())
}

/// SOUNDNESS R1474 — `ctor_leaf_from_call_returns` for a callee whose recorded return is a `#[cfg]`-DUPLICATED type
/// (Pass A types it through `uses_ty`, so the index holds the arms joined by `ALIAS_ALT_SEP`, R372): the route above
/// read the leaf off the whole joined string, i.e. ONE arm. Every arm's leaf, under exactly the same refusals (the route
/// above must answer first); empty for an ordinary return.
pub(crate) fn ctor_arm_leaves_from_call_returns(full: &str, returns: &ReturnIndex) -> Vec<String> {
    if ctor_leaf_from_call_returns(full, returns).is_none() {
        return Vec::new();
    }
    let last = full.rsplit("::").next().unwrap_or(full);
    let Some(rt) = recorded_return_type(last, returns) else { return Vec::new() };
    if !rt.contains(crate::decls::ALIAS_ALT_SEP) {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for l in rt.split(crate::decls::ALIAS_ALT_SEP).filter_map(local_type_leaf) {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// The type LEAF a bare VALUE path denotes: a unit struct (`Guard`) or a unit enum variant
/// (`State::Open`, whose value's type is the ENUM). `None` for a local, a const, a module path.
pub(crate) fn ctor_leaf_from_value_path(
    full: &str,
    uses: &HashMap<String, String>,
    fields: &FieldIndex,
) -> Option<String> {
    let full = expand(full, uses);
    let leaf = type_from_value_path(&full, uses).as_deref().and_then(local_type_leaf)?;
    // A bare value path constructs only a FIELDLESS type — a unit struct (`UnitGuard`) or an enum
    // variant (`State::Open`). A struct WITH fields cannot be written as a bare path at all, so a path
    // resolving to one is a name collision, not a construction.
    //
    // MEASURED on tokio, and it is exactly the collision the leaf keying invites. `batch_semaphore.rs`
    // has `use std::sync::atomic::Ordering::*;` — a GLOB, so `Acquire` in `self.permits.load(Acquire)`
    // does not expand — beside `pub(crate) struct Acquire<'a> { .. }` with a tracing-instrumented
    // `impl Drop`. Every `is_closed`/`is_idle`/`available_permits` in `batch_semaphore` and `mpsc` read
    // the atomic-ordering CONSTANT as a construction of the FUTURE and inherited its `Log` + `Unknown`.
    // The real `Acquire` has fields; the constant does not name a type at all.
    let variant = {
        let segs: Vec<&str> = full.split("::").collect();
        segs.len() >= 2 && is_type_ident(segs[segs.len() - 2]) && is_type_ident(segs[segs.len() - 1])
    };
    if !variant && fields.get(&leaf).is_some_and(|m| !m.is_empty()) {
        return None;
    }
    Some(leaf)
}

/// The type LEAF a construction EXPRESSION builds — the expression-shaped form of the two path
/// functions above, used by the escape pre-pass (which walks raw syntax rather than the collector's
/// already-expanded call paths).
pub(crate) fn ctor_leaf_of_expr(
    expr: &syn::Expr,
    uses: &HashMap<String, String>,
    fields: &FieldIndex,
    // SOUNDNESS R165 — the crate-wide fn-leaf -> return-type index, so a FREE-FUNCTION constructor is
    // the same construction to this authority as `Type::assoc()`. Threaded here rather than added at
    // the marker's call site alone: this fn is read by BOTH the marker and the ESCAPE GATE
    // (`mark_escape`), and widening only the marker made `fn forwards(p) -> H { from_handle(p) }`
    // fabricate a Drop the caller runs — measured on the fixture's own over-charge control, which is
    // why that control exists. Two paths computing one fact are free to disagree; this is the one path.
    returns: &ReturnIndex,
) -> Option<String> {
    match expr {
        // A struct LITERAL names its type directly, so the fieldless test above does not apply to it
        // (`Guard { .. }` is a construction precisely because it has fields).
        syn::Expr::Struct(s) => {
            let full = expand(&path_to_string_lc(&s.path), uses);
            type_from_value_path(&full, uses).as_deref().and_then(local_type_leaf)
        }
        syn::Expr::Path(p) if p.qself.is_none() => {
            ctor_leaf_from_value_path(&path_to_string(&p.path), uses, fields)
        }
        syn::Expr::Call(c) => {
            let syn::Expr::Path(p) = &*c.func else { return None };
            let written = path_to_string(&p.path);
            ctor_leaf_from_call_path(&written, uses)
                .or_else(|| ctor_leaf_from_call_returns(&expand(&written, uses), returns))
        }
        _ => None,
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────
// CROSS-CRATE DROP-GLUE — SOUNDNESS R68(1). The three functions above answer "what type leaf does this
// construction build" for the IN-CRATE authority (`CallCollector::note_construction`, gated on
// `drop_relevant`, which can only ever be built from `impl Drop` blocks this scan actually parsed — so a
// DEPENDENCY's drop-relevant type is invisible to it by construction, no matter how the site is spelled).
// The cross-crate join in `scan.rs` needs the SAME construction-keyed authority one boundary further out:
// `cr::<drop>::Type`, not `Type::<construct>`. Before this, only a bare 2-segment VALUE PATH
// (`deplib::UnitGuard`) reached a correctly-keyed marker, and only by ACCIDENT — it shared code with the
// lazy-static forcing route, whose `dep_lazy_keys` derivation uses the WRITTEN PATH'S REST verbatim as the
// key. That happens to equal the type leaf for a 2-segment path, and is wrong for anything longer:
// `deplib::Guard::new(1)` derived the key `"Guard::new"` (and `"new"`), neither of which is the `"Guard"`
// the join's `{ty}::drop` lookup needs — silent. A STRUCT LITERAL never reached that code at all: syn
// walks a literal's type as a bare `syn::Path`, never as an `ExprPath`, so `visit_expr_path` never sees it.
//
// Each function below returns `(crate, type leaf)` instead of stripping the crate the way
// `local_type_leaf` does — that stripped segment IS the piece the cross-crate marker needs. The crate
// segment is NOT validated against this project's real dependency graph here (collector.rs has no
// visibility into it); a local module that merely LOOKS crate-qualified (`mymod::Guard::new()`) produces a
// marker too, exactly like the lazy-static marker beside it — self-limiting, because `scan.rs`'s join only
// ever consumes the marker when the head resolves to a real, CHAINED `CANDOR_DEPS` crate
// (`deps_idx.crates.contains(cr_real)`); anything else costs nothing.

/// A crate-qualified path's leading segment, or `None` if it names no crate at all (single-segment) or
/// is explicitly LOCAL (`crate`/`self`/`super`, already the in-crate route's territory) or is one of the
/// three roots no `CANDOR_DEPS` report is ever emitted for.
fn cross_crate_head(expanded: &str) -> Option<&str> {
    let (head, _) = expanded.split_once("::")?;
    if matches!(head, "crate" | "self" | "super" | "std" | "core" | "alloc") {
        return None;
    }
    Some(head)
}

/// The cross-crate sibling of `ctor_leaf_from_call_path`: `deplib::Guard::new(1)` (assoc-fn) and
/// `deplib::TupleGuard(1)` (tuple-struct call) both resolve here, keeping the crate the in-crate leaf
/// function discards.
pub(crate) fn cross_ctor_leaf_from_call_path(
    full: &str,
    uses: &HashMap<String, String>,
) -> Option<(String, String)> {
    let leaf = ctor_leaf_from_call_path(full, uses)?;
    let expanded = expand(full, uses);
    let cr = cross_crate_head(&expanded)?;
    Some((cr.to_string(), leaf))
}

/// The cross-crate sibling of `ctor_leaf_from_value_path`: a bare VALUE PATH rooted in another crate
/// (`deplib::UnitGuard`, `deplib::State::Open`).
pub(crate) fn cross_ctor_leaf_from_value_path(
    full: &str,
    uses: &HashMap<String, String>,
    fields: &FieldIndex,
) -> Option<(String, String)> {
    let leaf = ctor_leaf_from_value_path(full, uses, fields)?;
    let expanded = expand(full, uses);
    let cr = cross_crate_head(&expanded)?;
    Some((cr.to_string(), leaf))
}

/// The cross-crate sibling of the `ctor_leaf_of_expr` STRUCT-LITERAL arm: `deplib::Guard { n: 1 }` /
/// `deplib::E::V { .. }`. No `fields`-based fieldless test — a struct literal is a construction
/// precisely because it names fields, the same reasoning `ctor_leaf_of_expr`'s own comment gives.
pub(crate) fn cross_ctor_leaf_from_struct_path(
    full: &str,
    uses: &HashMap<String, String>,
) -> Option<(String, String)> {
    let ty_path = type_from_value_path(full, uses)?;
    let cr = cross_crate_head(&ty_path)?;
    let leaf = ty_path.rsplit("::").next().unwrap_or(&ty_path).to_string();
    Some((cr.to_string(), leaf))
}

/// LEXICAL ESCAPE GATE — the type leaves whose construction in this body does NOT die in this scope,
/// so charging their `Drop` here would FABRICATE an effect that runs in someone else's frame.
///
/// This is the load-bearing half. candor-spec SOUNDNESS R49: the analogous field-route fix went
/// regression-green and was reverted on the A/B for fabricating 14 false `Unknown`s on flate2 —
/// `Compress::new`/`Decompress::new` CONSTRUCT AND RETURN the owner, whose destructor runs in the
/// CALLER. Widening the construction route without this would multiply that over every constructor of
/// every guard type in a real crate.
///
/// A construction escapes when it is (transitively, through value positions) part of:
///   · a `return` expression, or the body's TAIL expression (the implicit return);
///   · an assignment into a FIELD / INDEX / DEREF lvalue (a stored property, a global, `self.g = …`);
///   · an assignment into, or a `let` binding of, a NAME that itself escapes (fixpoint);
///   · an argument of a method call whose RECEIVER is an escaping name (`let mut v = …; v.push(g); v`
///     — the builder shape, which is otherwise the commonest way a guard leaves by the back door).
///
/// STATED LIMIT, not a claim of completeness: a value handed to a FREE callee that RETAINS it is
/// charged, because syntax cannot see the callee's retention. That is the same over-approximation the
/// bound-local path has always made (`let g = Guard::new(); REGISTRY.lock().push(g)`), and extending
/// it rather than special-casing it is what keeps the answers equal across positions.
///
/// Keyed by type LEAF, not by expression identity: a body that constructs the SAME type both escaping
/// and locally collapses to "escapes", losing the local charge. That is strictly more precise than the
/// `returns_escapable` gate it replaces (which skipped EVERY type as soon as the fn returned an
/// aggregate) and it fails toward not-charging, which is the direction that cannot fabricate.
///
/// MUST, NOT MAY. A NAME-BASED gate that suppresses whenever the constructed name reaches *some*
/// return/tail is unsound: `let g = Guard{..}; if f { Some(g) } else { None } }` escapes only on the
/// `f` branch and drops `g` locally — and genuinely runs its `Drop` — on the other, so a single "does
/// ANY exit use the name" test silently suppressed the charge for every conditional shape (`if`/`match`,
/// an early-return guard, a `for`/`?` continuation). This function's contract is the CONSERVATIVE
/// sufficient condition the family's denylist-over-allowlist rule asks for (a narrowing must carve out
/// PROVEN-safe cases, never merely POSSIBLE ones): a leaf is suppressed only when the construction
/// escapes on *every* terminal exit reachable from it — never charging is unsound, never suppressing is
/// merely expensive, so the two implementing passes below both fail toward CHARGING, which is the
/// direction that cannot fabricate:
///   · every independent terminal exit of the function (the tail, each `return`'s operand — including
///     one nested inside a loop/if/match — and `?`'s own implicit early-return, which carries nothing)
///     is analysed SEPARATELY, seeded from nothing but that one exit, and only what every exit agrees on
///     survives the intersection (`escape_from_root`, below);
///   · within a single exit, an `if`/`else` or `match` is exactly one of its arms at runtime, so a name
///     or leaf must appear in *every* arm to count, not just one (`mark_escape`'s `If`/`Match` case).
/// An exit with NO reachable value at all (a bare `return;`, or `?`'s failure residual) is a real,
/// present counterexample — represented as an EMPTY set, not skipped — because a name that does not
/// reach it is proven to sometimes stay behind.
///
/// A known gap, not attempted here per this family's "no full path-sensitive analysis in a syntactic
/// scanner" rule: a `let` whose ESCAPE is unconditional but which follows an EARLIER, wholly unrelated
/// early return (`if unrelated { return Err(..); } let g = Guard::new(); Ok(g)`) is intersected against
/// that unrelated exit too and reads as conditional, over-charging a value that in fact always escapes.
/// Measured cost of that gap: see the corpus A/B in the commit this fixes.
/// SOUNDNESS R172 — THE ANSWER IS PER CONSTRUCTION SITE, NOT PER TYPE LEAF, and the leaf set this
/// returns is only the sites' summary.
///
///     pub fn swap_free(p: &str, q: &str) -> H { let _g = H::new(p); from_handle(q) }
///
/// Two DIFFERENT `H` values: one dies here (executed — `H::drop` really runs inside that frame), one
/// is returned. Keyed by leaf, the returned one's escape suppressed the local one's drop and the
/// function vanished from `functions[]` — a silent under-report, and a REGRESSION against published
/// 0.34.0, because R160 (`Self::mk(q)`) and R165 (`from_handle(q)`) taught `ctor_leaf_of_expr` to
/// answer `H` for two tail spellings that used to answer nothing. R168 fixed exactly this shape for
/// the PARAMETER half by keying on `escapes.names`; this is the construction half of the same defect,
/// and the pre-existing `swap_type` (`H::mk(q)`) victim goes with it — same mechanism, so a fix scoped
/// to the two spellings the row was filed for would be an audit boundary drawn around its trigger.
///
/// So a leaf is suppressed only when EVERY construction of it in this body escapes. One non-escaping
/// site is a live counterexample and the whole leaf is charged, which is the over-approximating
/// direction: a site-set that is too small can only ever charge more.
///
/// SITES ARE IDENTIFIED BY THE ADDRESS of the borrowed `syn::Expr`, which is why the body walk and the
/// escape walk have to see the SAME tree. The one place they cannot is a MACRO body — `mark_escape`
/// parses `vec![Guard::new()]`'s tokens into owned temporaries whose addresses die with the call (and
/// could be reused by a later allocation).
///
/// SOUNDNESS R229 — SO THE TWO WALKS SHARE A READING AND A NUMBERING INSTEAD. `macro_reading` is the
/// one reading (invocation tokens as an expression list, as statements, and the resolved
/// `macro_rules!` arms) and `macro_reading_ordinals` the one numbering, so a construction inside a
/// macro is a SITE with an identity both walks can compute; `ord_nested` composes a nested reading's
/// ordinals into the enclosing one's space. What this replaced was `macro_ctor_leaves`, a leaf-keyed
/// set that made this gate CERTIFY the escape for any leaf a macro anywhere in the body constructed —
/// an unevidenced licence, and the direction this file is not allowed to be wrong in.
#[allow(clippy::too_many_arguments)] // the body's indexes plus three per-fn facts (params, ret_short, future_impls); each is named and documented at the parameter
pub(crate) fn escaping_ctor_leaves<'a>(
    block: &'a syn::Block,
    uses: &'a HashMap<String, String>,
    fields: &'a FieldIndex,
    returns: &'a ReturnIndex,
    // SOUNDNESS R203 — the crate-wide `macro_rules!` NAME -> arm-tokens index the collector already
    // builds for R48. Read ONLY inside a `?`'s operand, and only to decide what a macro CONSTRUCTS; the
    // expansion never becomes a construction SITE (see `note_local_macro_template_leaves`).
    local_macros: &'a HashMap<String, String>,
    // SOUNDNESS R200 (caller half) — the enclosing fn's parameter names (see `MacroLens::shadow`).
    params: &[String],
    // SOUNDNESS R198 (collect arm) — the enclosing fn's declared return is a `Result`/`Option`, so a
    // bare `.collect()` in return position short-circuits (see `short_circuit_target`).
    ret_short: bool,
    // SOUNDNESS R201 — `Some(the crate's local impl Future types)` when `ret_type_drop_free` holds.
    future_impls: Option<&'a [String]>,
    // SOUNDNESS R1122 — the by-value parameters whose declared type is plain-owned (`plain_owned_param`).
    plain_params: &[String],
) -> Escapes {
    escaping_ctor_full(block, uses, fields, returns, local_macros, params, ret_short, future_impls, plain_params).0
}

/// `escaping_ctor_leaves`, plus the body's construction SITES. SOUNDNESS R300 — a body-local `fn` item's
/// sites are handed to the enclosing body, whose collector walks the nested body inline and charges what
/// it builds (see `EscapeSites::note_nested_body`).
#[allow(clippy::too_many_arguments)] // the body's indexes plus three per-fn facts (params, ret_short, future_impls); each is named and documented at the parameter
fn escaping_ctor_full<'a>(
    block: &'a syn::Block,
    uses: &'a HashMap<String, String>,
    fields: &'a FieldIndex,
    returns: &'a ReturnIndex,
    local_macros: &'a HashMap<String, String>,
    params: &[String],
    ret_short: bool,
    future_impls: Option<&'a [String]>,
    plain_params: &[String],
) -> (Escapes, HashMap<String, Vec<SiteId>>) {
    // Every binding/assignment/method-call site in the body, gathered once; each root below re-reads
    // this table (running its own copy of the fixpoint), never re-walks the tree.
    let mut sites = EscapeSites::new(uses, fields, returns, local_macros);
    {
        struct Bound<'s>(&'s mut std::collections::HashSet<String>);
        impl<'x> syn::visit::Visit<'x> for Bound<'_> {
            fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
                self.0.insert(i.ident.to_string());
                syn::visit::visit_pat_ident(self, i);
            }
        }
        syn::visit::Visit::visit_block(&mut Bound(&mut sites.call_shadow), block);
        sites.call_shadow.extend(params.iter().cloned());
    }
    sites.ret_short = ret_short;
    sites.future_impls = future_impls;
    sites.walk_block(block, true);
    sites.ref_plain = ref_transparent_names(block, &sites.lets, plain_params, uses, returns);
    // SOUNDNESS R198/R209(b) — decide the LET-BOUND closures now that the whole body is walked.
    //
    // A closure's body is only built when the closure RUNS, and only dies here if the value it
    // produces also dies here. So the suppression is withdrawn in exactly one provable case: the name
    // is used, and EVERY use of it is the callee of a call whose value is discarded (`f();`,
    // `let _ = f();`). Then the body ran in this frame and nothing carried its result out.
    //
    // Everything else keeps the old unconditional escape, and each exclusion is a measured cell:
    //   · never invoked (`let f = || H::new(); ` and no call) — the body NEVER RUNS, so charging it
    //     fabricates. Executed ground truth: 0 drops.
    //   · the result leaves (`return f()`) — it is the caller's to drop. Executed: 0 drops here.
    //   · any other use of the name (stored, passed on, invoked with its value bound and kept) — not
    //     provably local, so it stays suppressed. This is a DENYLIST of the exemption: an unrecognised
    //     spelling keeps today's behaviour and stays silent rather than fabricating.
    for (name, bind, body, seq) in std::mem::take(&mut sites.pending_closure_escapes) {
        let uses_n = sites.path_uses.get(&name).copied().unwrap_or(0);
        let disc_n = sites.discarded_calls.get(&name).copied().unwrap_or(0);
        // R304 — the counters are keyed on a BARE IDENT with no scope, so they only describe one
        // entity when the body binds that name exactly once and never spells it inside macro tokens
        // the walk cannot read. Either condition failing means the counts may be about something
        // else entirely, and the only safe answer is the old unconditional escape.
        let one_entity = sites.name_bindings.get(&name).copied().unwrap_or(0) == 1
            && !sites.macro_idents.contains(&name);
        // SOUNDNESS R323 — …and when the NAME is bound more than once, ask the same question of the
        // BINDING. `let c = || H::new(); c(); let c = || H::new(); c();` and the sibling-block spelling
        // are two entities that share a spelling; R304's guard fell back to SUPPRESSION for both, and
        // both closures really run and drop here (EXECUTED: 2 drops, ABSENT). `bind_uses`/`bind_disc`
        // count only the occurrences that RESOLVE to this `let` through the lexical scope stack, so the
        // shadowed binding's calls are not this one's. Three ways the resolution could be wrong, each a
        // refusal back to the old suppression (the denylist direction — an unrecognised shape stays as
        // it shipped): the name is ALSO bound by any binder the scope stack does not model (a pattern,
        // a closure parameter, a `match` arm, `if let`, a body-local `fn`); the binding is named inside
        // macro tokens; or it has no use at all.
        let per_binding = !one_entity
            && bind.is_some_and(|b| {
                let u = sites.bind_uses.get(&b).copied().unwrap_or(0);
                u > 0
                    && u == sites.bind_disc.get(&b).copied().unwrap_or(0)
                    && !sites.bind_macro.contains(&b)
                    && !sites.pat_bound_names.contains(&name)
            });
        if per_binding && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            eprintln!("R323BIND {name}"); // §E1 REACH COUNTER — the changed branch only
        }
        // SOUNDNESS R209(b) residual — EVERY use is a call in this frame, but some results are kept
        // (`let x = f(); x.0`, `v.push(f())`, two calls): the body runs at each call and its value IS that
        // call's value, so the value flow decides. Instead of the unconditional route, the body is reached
        // only through `mark_escape` following an escaping `f()` (an escaping call — returned, stored,
        // passed on — still suppresses, exactly as before). EXECUTED: `b_kept` 1 drop, `b_twice` 2,
        // `b_vec` 1, all ABSENT before; `b_ok_ret` (`f()` returned) 0 drops and stays uncharged. Asked
        // AFTER R323's per-binding decision, which keeps its own (discarded-call) charging route.
        let call_n = sites.callee_calls.get(&name).copied().unwrap_or(0);
        if !per_binding && one_entity && uses_n > 0 && uses_n == call_n && uses_n != disc_n {
            if candor_report::env::trace("CANDOR_R209_INSTR") {
                eprintln!("R209BKEPT {name}"); // §E1 REACH COUNTER, on the CHANGED branch only
            }
            sites.invoked_closures.insert(name, body);
        } else if !per_binding && !(one_entity && uses_n > 0 && uses_n == disc_n) {
            sites.escapes.push((seq, body));
        } else if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            // INSTRUMENTED, because an unchanged corpus row is not evidence the new code ran — the
            // same switch decls.rs's alias counter and scan.rs's R105 counter use. This fires exactly
            // when the suppression is WITHDRAWN, i.e. on the charging path this change adds.
            eprintln!("R209BCLOSURE {} ({} use(s), all discarded calls)", name, uses_n);
        }
    }
    // A body with NO terminal exit (a `()`-returning fn with no trailing value — `store` below) still
    // has to run the fixpoint: the field/index/deref `assigns` route is UNCONDITIONAL (not gated on any
    // root, by design — see `escape_from_root`), so `*slot = Some(G::new());` must still be seen. A
    // single call seeded from `None` runs exactly that unconditional half and nothing root-dependent,
    // which is the correct answer when there is no root to be dependent ON.
    // The UNCONDITIONAL half (a closure's return, a `mem::forget`/`ManuallyDrop::new` operand, a
    // field/index/deref store) is in every root's set, so intersecting the roots preserves it. IT USED
    // TO BE RE-UNITED WHOLE AFTER R173's POSITIONAL `?` FILTER, on this comment: *a forgotten value's
    // destructor does not run whichever exit the function takes*. SOUNDNESS R680 / R709 — THAT SENTENCE
    // IS FALSE WHEN THE ROUTE FOLLOWS THE EXIT, and it is the sentence that made the claim stop being
    // measured (the standing rule about a comment asserting safety). The re-union below is now
    // POSITIONAL, per route; read it there.
    let every_route: &dyn Fn(usize) -> bool = &|_| true;
    // §E1 HIT COUNTER state for R189 — the UNION of every root's binding-mediated sites, i.e. exactly
    // what `acc.sites` held before this change. Read once, at the site gate, to print the leaves whose
    // answer the intersection actually moved. It must never be read by a decision.
    let mut via_union: std::collections::HashSet<SiteId> = std::collections::HashSet::new();
    let mut acc = if sites.roots.is_empty() {
        escape_from_root(None, &sites, every_route)
    } else {
        let mut roots = sites.roots.iter();
        let (q0, first) = roots.next().expect("checked non-empty above");
        let mut acc = escape_from_root(*first, &sites, every_route);
        // SOUNDNESS R189 — every root's binding-mediated sites, WITH THAT ROOT'S POSITION, kept until
        // the whole root set is known. They cannot be folded pairwise like `names`/`leaves`, because a
        // root only gets a VOTE on a site it could have reached — see the intersection below.
        let mut via_by_root: Vec<(usize, std::collections::HashSet<SiteId>)> =
            vec![(*q0, std::mem::take(&mut acc.via))];
        for (q, r) in roots {
            if acc.names.is_empty() && acc.leaves.is_empty() {
                break; // the intersection can only shrink further; every remaining root would too.
            }
            let next = escape_from_root(*r, &sites, every_route);
            acc.names.retain(|n| next.names.contains(n));
            acc.leaves.retain(|l| next.leaves.contains(l));
            via_by_root.push((*q, next.via));
            // SITES ARE UNIONED ACROSS EXITS WHILE LEAVES ARE INTERSECTED, and the two together are the
            // rule. A site is a single construction expression, so an exit that cannot reach it has no
            // opinion about it — intersecting made `fn render(..) -> Error { .. return Error::msg(s);
            // .. Error::msg(msg) }` (anyhow) charge `Error::drop`, because each exit escapes a
            // DIFFERENT one of the two sites and neither is in both. The conditional-escape regression
            // this file exists to prevent is still caught, by the leaf INTERSECTION one line up: a name
            // bound before a branch whose fate the branch decides drops its leaf from `acc.leaves` at
            // the exit that does not carry it. The site gate below then only ever REMOVES leaves from
            // whatever set it is handed — it can never add one. (It was true at R172 that the result
            // could not exceed the shipped leaf-keyed set; R173, one commit later, deliberately widens
            // the set the gate is handed, so state the narrowing property, which is the one this code
            // actually has.)
            //
            // SOUNDNESS R189 — AND THAT REASONING IS SOUND FOR EXACTLY THE SITES IT DESCRIBES AND FOR
            // NO OTHERS. `return Error::msg(s)` and the tail `Error::msg(msg)` are each lexically
            // inside ONE root's operand, which is why "an exit that cannot reach it has no opinion
            // about it" is true of them — and it is FALSE of `let a = H::new(p);`, a value that is
            // live at every exit and whose site the old code unioned all the same. So the union is
            // kept, narrowed to the operand-local half (`sites`); the binding-mediated half (`via`) is
            // intersected one line up. The comment above claimed the leaf INTERSECTION caught the
            // conditional case; measured, it does not when both exits carry the SAME leaf under
            // DIFFERENT names — `either` (R189) keeps `H` through the intersection and then loses it
            // to this union, executed 1 drop, reported ABSENT, `deny Fs` exit 0.
            acc.sites.extend(next.sites);
        }
        // SOUNDNESS R189 — THE BINDING-MEDIATED INTERSECTION, AND IT IS POSITIONAL FOR R173's REASON.
        // A value reached through a `let`/assignment/receiver is live at every exit that comes AFTER
        // its construction, so each of those exits has to certify its escape; an exit that comes BEFORE
        // it has no opinion, because the value does not exist yet and that exit cannot drop it.
        //
        // MEASURED, and the corpus A/B is what found it: `windows-strings`' `BSTR::from_wide` is
        // `if value.is_empty() { return Self::new(); } let result = Self(SysAllocStringLen(..)); ..
        // result` — a blanket intersection let the EARLY return, taken before `result` exists, veto
        // `result`'s escape, and charged `BSTR::drop` to a body that drops nothing on either path. That
        // was the ONE row the whole 1,624-crate census moved, and it was a fabrication.
        //
        // `all()` over an empty vote set answers TRUE (suppressed), which is the pre-change direction:
        // a site no exit could have reached is not evidence of a local drop.
        let all_via: std::collections::HashSet<SiteId> =
            via_by_root.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        via_union.extend(all_via.iter().copied());
        acc.via = all_via
            .into_iter()
            .filter(|s| {
                let p = sites.site_seq.get(s).copied().unwrap_or(0);
                via_by_root.iter().filter(|(q, _)| *q > p).all(|(_, v)| v.contains(s))
            })
            .collect();
        acc
    };
    // SOUNDNESS R173 — THE `?` VETO IS POSITIONAL. A `?` is a genuine early exit that carries nothing
    // out, so anything live when it is evaluated may die there and must be charged — that is why it
    // vetoes at all, and `order_after` (`let w = Self::for_region(n); gen(n)?; Ok(w)`) is the fixture
    // that proves it still does. But it was applied as a BLANKET empty root, so it also vetoed values
    // the function has not built yet: `gen(n)?; Ok(Self::for_region(n))` charged `Wr::drop` to a body
    // where nothing is dropped at all. Pre-existing, and R160 made it fire on the dominant spelling —
    // 302 rows gained a `::drop` edge across the registry corpus, 106 of them NEW positive claims.
    //
    // So each `?` removes only what its own position can reach: a leaf whose FIRST construction, or a
    // name whose binding, precedes it. Anything with no recorded position (a parameter; a leaf the
    // site pass never placed) counts as live from the start — the charging direction, and the shipped
    // answer.
    for t in &sites.try_exits {
        if acc.names.is_empty() && acc.leaves.is_empty() {
            break;
        }
        let p = &t.seq;
        // §E1 HIT COUNTER — R173's branch is "this `?` no longer vetoes something built after it".
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            for l in &acc.leaves {
                if sites.first_ctor_seq.get(l).is_some_and(|s| s > p) {
                    eprintln!("R173ORDER {l}");
                }
            }
        }
        // SOUNDNESS R194 — POSITION IS NOT ENOUGH FOR THE `?`'S OWN OPERAND. `Expr::Try` is numbered at
        // its PRE-order position, i.e. before its operand is walked, so every construction inside the
        // operand gets a HIGHER number than the `?` and reads as "not built yet" — while evaluating
        // that operand is precisely what built it. `{ out.push(H::new()); gen(n) }?` therefore kept `H`
        // in the escaping set and lost the drop that really runs when `gen` fails (executed: one
        // `H::drop` in that frame), a REGRESSION against published 0.34.0, which vetoed blanket.
        // `t.interior` carries the leaves the operand builds OFF ITS VALUE SPINE; they are vetoed
        // regardless of position. See `value_spine_addrs` for what the spine is and why the leaves ON
        // it must NOT be vetoed — that exemption is the whole of R173's gain here (`Ok(Repr::new(s)?)`,
        // `Async::new(stream)?`), and a lump post-order without it re-fabricates published's blanket
        // charges over the corpus.
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            for l in &acc.leaves {
                // §E1 HIT COUNTER — R194's branch is "position would have KEPT this leaf and the
                // operand-interior rule removes it". Printed only when it really fires.
                if sites.first_ctor_seq.get(l).is_some_and(|s| s > p) && t.interior.contains(l) {
                    // R199's branch is the MACRO half of the same term, and it is disjoint from what
                    // R194 could ever have printed: before R199 a macro-borne leaf was not in any
                    // `interior`, so this line firing IS the new code changing the answer.
                    // ORDER MATTERS AND IS THE POINT. R203's walk deliberately re-covers the tokens
                    // R199 already walked (it goes deeper — into the blocks `for_each_child_expr` stops
                    // at), so a leaf can be inserted by both. Asking R199's question FIRST keeps
                    // `R199MACRO` a count of ITS branch across builds, and leaves `R203OPAQUE` counting
                    // exactly the leaves NO earlier mechanism could reach — the number §E1 asks for.
                    if sites.macro_interior_leaves.contains(l) {
                        eprintln!("R199MACRO {l}");
                    } else if sites.opaque_interior_leaves.contains(l) {
                        eprintln!("R203OPAQUE {l}");
                    } else {
                        eprintln!("R194OPERAND {l}");
                    }
                }
            }
        }
        acc.leaves
            .retain(|l| sites.first_ctor_seq.get(l).is_some_and(|s| s > p) && !t.interior.contains(l));
        acc.names.retain(|n| sites.first_bind_seq.get(n).is_some_and(|s| s > p));
    }
    // SOUNDNESS R709 — THE UNCONDITIONAL ROUTES ARE RE-UNITED *POSITIONALLY*. The comment on `uncond`
    // above used to justify re-uniting them whole, on the ground that "a forgotten value's destructor
    // does not run whichever exit the function takes". That is true of the FORGETTING and false of the
    // FUNCTION: if the `mem::forget`/`ManuallyDrop::new` call, the field/index/deref store, or the
    // inline closure lies AFTER a `?`, then on that `?`'s error path the route is never reached and a
    // value that was already live really does die in this frame. Executed ground truth, both spellings
    // the row was filed for plus the `ManuallyDrop` sibling: 1 in-frame `H::drop` on the Err path, 0 on
    // the Ok path, against 0/0 for every control whose route precedes the `?`.
    //
    // THE FIX IS POSITIONAL, NOT THE BLUNT ONE. Dropping the exemption outright is priced in
    // `collector.rs`'s `charge_at_construction` at 551 FABRICATED hard-effect charges over 1,561
    // crates, 0 of 28 sampled a real in-frame drop — so a route still certifies its escape, it just
    // only certifies it against the `?`s it has already passed. Each route is judged by ITS OWN
    // position: routes are grouped into BUCKETS by which `?`s precede them (which is why this is one
    // extra fixpoint run per bucket and not one per route — a body with no `?` has exactly one bucket
    // and gets the shipped answer unchanged), each bucket's marks are computed alone, and only the
    // `?`s that precede that bucket filter it, by exactly R173/R187/R194's rule.
    //
    // A `?` INSIDE A CLOSURE IS NOT AN EXIT OF THIS FUNCTION, so it cannot kill a value live here and
    // is excluded from the route comparison. R173's conditional half keeps its (pre-existing,
    // over-charging) treatment of those; this half would be ADDING the over-charge, which is the one
    // direction `charge_at_construction` measured as ruinous.
    let mut route_seqs: Vec<usize> = sites
        .escapes
        .iter()
        .map(|(q, _)| *q)
        .chain(sites.assigns.iter().filter(|(l, _, _)| l.is_none()).map(|(_, _, q)| *q))
        .collect();
    route_seqs.sort_unstable();
    route_seqs.dedup();
    let mut buckets: HashMap<Vec<usize>, Vec<usize>> = HashMap::new();
    for q in route_seqs {
        let key: Vec<usize> = sites
            .try_exits
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                (!t.in_closure
                    && t.src_seq < q
                    && !sites.route_inside.get(&q).is_some_and(|open| open.contains(i)))
                    // SOUNDNESS R198 — an accumulating closure's own `?` vetoes its own body route: the
                    // value the body built on the previous invocation is live there and dies there.
                    || t.fold_route == Some(q)
            })
            .map(|(i, _)| i)
            .collect();
        buckets.entry(key).or_default().push(q);
    }
    for (preceding, qs) in buckets {
        let gate: &dyn Fn(usize) -> bool = &|s| qs.binary_search(&s).is_ok();
        let mut m = escape_from_root(None, &sites, gate);
        for i in preceding {
            let t = &sites.try_exits[i];
            // The LEAF test reads `t.seq` (R187's rewritten position), because the question there is
            // R173's — "was this leaf already built?" — and R187 rewrote `seq` precisely for it. The
            // ROUTE test above reads `src_seq`. Two questions, two positions; see `TryExit::src_seq`.
            let p = &t.seq;
            // §E1 HIT COUNTER — R709's branch is "an unconditional route lies after this `?`, so the
            // exemption is withdrawn for something that was live there". Fires only when the answer
            // really moves, so a zero count in an A/B means the corpus never reached the change.
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                for l in &m.leaves {
                    if !(sites.first_ctor_seq.get(l).is_some_and(|s| s > p) && !t.interior.contains(l)) {
                        eprintln!("R709ROUTE {l}");
                    }
                }
                for n in &m.names {
                    if !sites.first_bind_seq.get(n).is_some_and(|s| s > p) {
                        eprintln!("R709ROUTENAME {n}");
                    }
                }
            }
            m.leaves
                .retain(|l| sites.first_ctor_seq.get(l).is_some_and(|s| s > p) && !t.interior.contains(l));
            m.names.retain(|n| sites.first_bind_seq.get(n).is_some_and(|s| s > p));
        }
        acc.names.extend(m.names);
        acc.leaves.extend(m.leaves);
        // R189 — a route-only (`root: None`) walk has no exit to be relative to: `mem::forget(a)` or
        // `*slot = a` happens on whatever path reaches it, which is what the bucket machinery above
        // already decides positionally. So BOTH halves of its marks join the unioned side here, which
        // is the shipped behaviour for the unconditional routes unchanged.
        acc.sites.extend(m.sites);
        acc.sites.extend(m.via);
    }
    // R172, the site gate. `acc.leaves` is the shipped leaf-keyed answer; a leaf survives it only if
    // every construction of that leaf recorded by the body walk is one of the escaping sites. A leaf
    // with NO recorded site (only reachable through a macro, or through a walk position the site pass
    // does not reach) keeps the old answer — the site set is an added refusal, never a new licence.
    let mut escaped_sites: std::collections::HashSet<SiteId> = std::mem::take(&mut acc.sites);
    escaped_sites.extend(std::mem::take(&mut acc.via));

    // R189 — what the pre-change code would have handed the gate. Only the hit counter reads it.
    via_union.extend(escaped_sites.iter().copied());
    acc.leaves.retain(|l| {
        // SOUNDNESS R229 — THE LEAF-KEYED MACRO LICENCE IS GONE. `macro_ctor_leaves` said "this leaf
        // was built inside a macro somewhere, and no site table can hold that construction, so keep
        // the shipped leaf-keyed answer" — i.e. CERTIFY the escape without evidence, which is the one
        // direction this file is not allowed to be wrong in. It existed because a nested macro's parse
        // produces owned temporaries whose addresses die with the call; `ord_nested` now composes a
        // nested reading's ordinals into the enclosing reading's space, so the site walk and
        // `mark_escape` agree about those constructions and the licence has nothing left to cover.
        match sites.ctor_sites.get(l) {
            Some(v) => {
                let all = v.iter().all(|s| escaped_sites.contains(s));
                // §E1 HIT COUNTER, R229's CHARGING half — and it counts the DECISION, not the walk.
                // `R229MACROSITE` counts every construction the shared macro reading finds, which is
                // six figures on this corpus and says nothing about whether the answer moved. This
                // fires only when the gate would have SUPPRESSED the leaf on the sites the pre-change
                // walk could see, and does not because of a site only the shared reading records.
                if !all && candor_report::env::trace("CANDOR_ALIAS_DEBUG")
                    && v.iter().filter(|s| s.1 < ORD_DEEP0).all(|s| escaped_sites.contains(s))
                {
                    eprintln!("R229DECIDE {l}");
                }
                // §E1 HIT COUNTER — R189's branch is "every site of this leaf was escaping under the
                // blanket site UNION, and is not under the binding-mediated INTERSECTION". That is
                // precisely the set of leaves this change charges and the old code suppressed, so a
                // zero count in an A/B means the corpus never reached it.
                if !all && v.iter().all(|s| via_union.contains(s))
                    && candor_report::env::trace("CANDOR_ALIAS_DEBUG")
                {
                    eprintln!("R189EXIT {l} ({} sites, {} escaping)", v.len(),
                              v.iter().filter(|s| escaped_sites.contains(s)).count());
                }
                // §E1 HIT COUNTER — the branch R172 adds is exactly "the leaf gate WOULD have
                // suppressed a leaf that has a NON-escaping construction site too". Printed only when
                // it really fires, so a zero count in an A/B means the corpus never reached the change.
                if !all && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("R172SITE {l} ({} sites, {} escaping)", v.len(),
                              v.iter().filter(|s| escaped_sites.contains(s)).count());
                }
                all
            }
            None => true,
        }
    });
    (Escapes { leaves: acc.leaves, names: acc.names }, std::mem::take(&mut sites.ctor_sites))
}

/// The escape fixpoint (root use, then the `lets`/`assigns`/`method_args` transitive closure — same
/// rules as before this fix), seeded from exactly ONE of the function's terminal exits. `root` is
/// `None` for an exit proven to carry nothing (see `escaping_ctor_leaves`'s doc comment); such a call
/// simply returns the empty sets, which is what makes it veto any name/leaf during the caller's
/// intersection.
fn escape_from_root(
    root: Option<&syn::Expr>,
    sites: &EscapeSites<'_>,
    // SOUNDNESS R709 — which UNCONDITIONAL routes this call may follow, by the route's own pre-order
    // position. `route_at` is the identity `|_| true` for every root-seeded call (exactly the shipped
    // behaviour: a root's set contains the whole unconditional half, which is what makes the
    // intersection across roots preserve it). `escaping_ctor_leaves` uses it to compute ONE bucket of
    // routes at a time, so each bucket's contribution can be filtered by the `?`s that precede it.
    route_at: &dyn Fn(usize) -> bool,
) -> Marks {
    let (uses, fields, returns) = (sites.uses, sites.fields, sites.returns);
    // The SAME macro indexes the site walk used. `body_macros` is complete by now — `walk_block` has
    // finished — so both walks resolve every invocation to the same template.
    let lens = MacroLens { local: sites.local_macros, body: &sites.body_macros, shadow: &sites.call_shadow, root_drop_free: false, invoked: Some(&sites.invoked_closures), let_names: Some(&sites.first_bind_seq), futs: None, ref_plain: Some(&sites.ref_plain) };
    // SOUNDNESS R201 — `X.await` yields the future's OUTPUT and DROPS THE FUTURE in this frame, so a value
    // the future owns (`FutH { h: H::new(), .. }.await`, `mk_fut(H::new(), n).await`) dies here, EXECUTED:
    // 1 drop, while `for_each_value_child`'s `Await` pass-through read every construction inside the
    // future as carried out by the output and suppressed the charge (the caller ABSENT, `deny Fs` exit 0).
    // That pass-through cannot simply be removed — `wrap(H::new()).await` over an `async fn wrap(h: H) -> H`
    // really does hand the value back — and the walk cannot type a future's `Output`. What it CAN know is
    // the function's own declared return type: when that is DROP-FREE (no nominal type outside std's plain
    // data, no generic, no `dyn`/`impl` — `lang::ret_type_drop_free`) nothing a root carries out can be a
    // value with a destructor, so on THIS route the output position is no escape at all and the future's
    // contents are judged as the statement-position `fut.await;` already is (charged). Only on the ROOT
    // route and on names that reach it through bindings alone: a name an unconditional route also carries
    // (a field store, a closure, `mem::forget`) keeps the old pass-through, because there the output's type
    // is not bounded by the return's. Direction: it can only REMOVE an escape mark, i.e. it only charges.
    let veto = sites.future_impls.is_some() && root.is_some();
    // Only an `.await` over a base that BUILDS a local hand-written future (`FutH { .. }`, `mk_fut(..)`
    // whose declared return is a local `impl Future` type, `Box::pin` of either, or a `let` bound to one) is
    // vetoed. An `async fn` call's arguments are the CALLEE's to drop (its by-value parameters, charged in
    // its own frame and inherited), and the first cut of this rule, which vetoed every `.await`, charged a
    // caller for an argument the callee hands on (mongodb's `execute_operation(op, None).await`).
    let fut_impls: &[String] = sites.future_impls.unwrap_or(&[]);
    let fut_lets: std::collections::HashSet<String> = if veto {
        sites.lets.iter().filter(|(_, init)| future_ctor(init, fut_impls, None, uses, returns)).map(|(n, _)| n.clone()).collect()
    } else {
        Default::default()
    };
    let lens_veto = MacroLens { root_drop_free: veto, futs: Some((fut_impls, &fut_lets)), ..lens };
    let route_names: std::collections::HashSet<String> =
        if veto { escape_from_root(None, sites, route_at).names } else { Default::default() };
    let lens_for = |n: &str| if route_names.contains(n) { lens } else { lens_veto };
    let guard = &mut Vec::new();
    let mut m = Marks::default();
    if let Some(e) = root {
        mark_escape(e, &lens_veto, guard, uses, fields, returns, &mut m);
    }
    // Unconditional escape ROUTES (a closure body, a `mem::forget`/`ManuallyDrop::new` operand) — not
    // gated on `root` at all, and identical on every `escape_from_root` call, which is what lets them
    // survive `escaping_ctor_leaves`'s intersection across roots undiminished.
    // SOUNDNESS R829 — a route or edge inside a conditional branch carries out only the names that branch
    // owns, or that every sibling arm also carries (`EscapeSites::edge_effective`). Names only: a
    // construction written INSIDE the branch is built only when the branch runs, so its site stays.
    let branch_filter = |sub: &mut Marks, e: &syn::Expr| {
        let addr = e as *const syn::Expr as usize;
        if sites.frames_of.contains_key(&addr) {
            sub.names.retain(|n| sites.edge_effective(addr, n));
        }
    };
    let merge_direct = |m: &mut Marks, sub: Marks| {
        m.names.extend(sub.names);
        m.leaves.extend(sub.leaves);
        m.sites.extend(sub.sites);
        m.via.extend(sub.via);
    };
    for (q, e) in &sites.escapes {
        if route_at(*q) {
            // R200 — an unconditional route is a closure body or a `forget`/`ManuallyDrop` operand; both
            // keep every argument on the spine (`Marks::in_closure`).
            let mut sub = Marks { in_closure: true, ..Default::default() };
            mark_escape(e, &lens, guard, uses, fields, returns, &mut sub);
            branch_filter(&mut sub, e);
            merge_direct(&mut m, sub);
        }
    }
    // SOUNDNESS R189 — EVERY MARK BELOW THIS LINE IS BINDING-MEDIATED, so its sites are `via`, not
    // `sites`. `mark_escape` only ever INSERTS, so a scratch `Marks` per call is equivalent to marking
    // into `m` directly, and `absorb_via` then files the sites under the kind that decides how they
    // combine across exits. The one exception is the `lhs: None` store arm, which is unconditional and
    // not exit-dependent — it keeps marking directly, exactly as the route walk above does.
    for _ in 0..8 {
        let before = (m.names.len(), m.leaves.len(), m.sites.len(), m.via.len());
        for (name, init) in &sites.lets {
            if m.names.contains(name) {
                let mut sub = Marks::default();
                mark_escape(init, &lens_for(name), guard, uses, fields, returns, &mut sub);
                branch_filter(&mut sub, init);
                m.absorb_via(sub);
            }
        }
        for (lhs, rhs, q) in &sites.assigns {
            match lhs {
                // `x = Guard::new()` — only an escape if `x` itself escapes (in THIS root).
                Some(n) => {
                    if m.names.contains(n) {
                        let mut sub = Marks::default();
                        mark_escape(rhs, &lens_for(n), guard, uses, fields, returns, &mut sub);
                        branch_filter(&mut sub, rhs);
                        m.absorb_via(sub);
                    }
                }
                // `self.g = …` / `xs[i] = …` / `*p = …` — stored somewhere this scope does not own,
                // unconditionally (not gated on this root, same as before this fix: a store is a store
                // regardless of which exit the function eventually takes). R709 — it IS gated on the
                // store's own position, because a store that has not happened yet stores nothing.
                None => {
                    if route_at(*q) {
                        let mut sub = Marks::default();
                        mark_escape(rhs, &lens, guard, uses, fields, returns, &mut sub);
                        branch_filter(&mut sub, rhs);
                        merge_direct(&mut m, sub);
                    }
                }
            }
        }
        for (recv, args) in &sites.method_args {
            if m.names.contains(recv) {
                for a in args {
                    let mut sub = Marks::default();
                    mark_escape(a, &lens_for(recv), guard, uses, fields, returns, &mut sub);
                    branch_filter(&mut sub, a);
                    m.absorb_via(sub);
                }
            }
        }
        if (m.names.len(), m.leaves.len(), m.sites.len(), m.via.len()) == before {
            break;
        }
    }
    m
}

/// One escape walk's findings. `leaves` is the shipped leaf-keyed answer, kept because it is what the
/// macro fallback still needs; `sites` is the R172 refinement — the ADDRESS of each construction
/// expression that escapes, so two constructions of one type in one body stop being one fact.
///
/// SOUNDNESS R189 — AND THE SITES COME IN TWO KINDS, BECAUSE THEY ANSWER TO DIFFERENT EXITS. A site
/// LEXICALLY INSIDE this root's operand (`return Ok(H::new(p))`, a tail operand) is evaluated on THIS
/// exit and on no other, so no other exit has an opinion about it and unioning it across roots is
/// sound — that is `sites`. A site reached through a `let`/assignment/receiver BINDING is a value that
/// exists at EVERY exit, so one exit carrying it out says nothing about the exits that do not; its
/// escape has to be certified by all of them, which is an INTERSECTION — that is `via`. Collapsing the
/// two into one unioned set is R189: `let a=H::new(p); let b=H::new(q); if n==0 { return Ok(a); } Ok(b)`
/// handed the site gate both sites as escaping, so the leaf the intersection had correctly KEPT was
/// suppressed anyway and one executed `H::drop` vanished.
#[derive(Default, Clone)]
struct Marks {
    /// SOUNDNESS R200 (caller half) — set while this walk is inside a CLOSURE body that escapes (an
    /// unconditional route, or a let-bound closure the fixpoint found escaping). A closure CAPTURES what
    /// its body names and carries it wherever the closure goes, so a unit callee in its tail
    /// (`spawn(move || run(timer, done))`, futures-timer) does not mean the captured `timer` dies here.
    /// While set, `call_returns_nothing` is not consulted and every argument stays on the spine, exactly
    /// as before. Not merged — it describes the walk, not its findings.
    in_closure: bool,
    names: std::collections::HashSet<String>,
    leaves: std::collections::HashSet<String>,
    sites: std::collections::HashSet<SiteId>,
    /// Sites reached through a BINDING rather than through this root's own operand — see the type
    /// comment. Intersected across roots by `escaping_ctor_leaves`; unioned for the route-only
    /// (`root: None`) calls, whose marks are not exit-dependent in the first place.
    via: std::collections::HashSet<SiteId>,
}

impl Marks {
    /// Merge a binding-mediated walk's findings: its names and leaves are this walk's, and every site
    /// it found — including sites IT reached through a further binding — is a `via` site here.
    fn absorb_via(&mut self, sub: Marks) {
        self.names.extend(sub.names);
        self.leaves.extend(sub.leaves);
        self.via.extend(sub.sites);
        self.via.extend(sub.via);
    }
}

/// R172 — a construction site's identity, comparable between the body walk and the escape walk.
/// `(address of the `syn::Expr`, 0)` for a construction written in the tree itself; `(address of the
/// enclosing `syn::ExprMacro`, 1-based pre-order ordinal)` for one inside a macro's token stream,
/// where the two walks each parse their OWN copy and so cannot share addresses. The macro's node IS
/// an `Expr`, but an `Expr::Macro` is never itself a construction, so the two forms cannot collide.
type SiteId = (usize, usize);

/// The canonical numbering both walks use for a macro's parsed token expressions: pre-order over
/// EVERY child, stopping at a NESTED macro (whose own parse would need its own base). Deterministic
/// from the token stream alone, which is what makes two separate parses agree.
fn macro_site_ordinals<'e>(exprs: impl IntoIterator<Item = &'e syn::Expr>) -> HashMap<usize, usize> {
    fn go(e: &syn::Expr, n: &mut usize, out: &mut HashMap<usize, usize>) {
        if matches!(e, syn::Expr::Macro(_)) {
            return;
        }
        *n += 1;
        out.insert(e as *const syn::Expr as usize, *n);
        for_each_child_expr(e, &mut |c| go(c, n, out));
    }
    let mut out = HashMap::new();
    let mut n = 0usize;
    for e in exprs {
        go(e, &mut n, &mut out);
    }
    out
}

/// The two `macro_rules!` indexes an expansion may resolve against: the crate-wide one R48 builds
/// (`local_macros`) and the body-local overlay `walk_block` fills as it passes a `Stmt::Item`
/// definition. Carried as one value so the SITE walk and the ESCAPE walk are handed the identical
/// pair — §F1 #3, two implementations of one question drift, and this family has been the proof of
/// it four times (R199, R203, R204, R210 are each one walk seeing what the other could not).
#[derive(Clone, Copy)]
struct MacroLens<'a> {
    local: &'a HashMap<String, String>,
    body: &'a HashMap<String, String>,
    /// SOUNDNESS R200 (caller half) — names this body binds locally (every pattern ident, closure
    /// parameter and fn parameter). A call through one of these is a call of a VALUE, never of the fn
    /// item a crate-wide leaf fact describes, so `call_returns_nothing` refuses it.
    shadow: &'a std::collections::HashSet<String>,
    /// SOUNDNESS R201 — `.await` is NOT a pass-through on this walk (see `escape_from_root`).
    root_drop_free: bool,
    /// SOUNDNESS R209(b) — let-bound closures every use of which is a call in this frame: a call's VALUE
    /// is the closure body's value, so `mark_escape` follows `f()` into the body (see `escaping_ctor_full`).
    invoked: Option<&'a HashMap<String, &'a syn::Expr>>,
    /// The names a `let` in this body binds (`EscapeSites::first_bind_seq`) — see the FIELD rule.
    let_names: Option<&'a HashMap<String, usize>>,
    /// SOUNDNESS R201 — the crate's local `impl Future` types, and the `let` names bound to a future of
    /// one: an `.await` is vetoed only over a base that BUILDS such a future (see `future_ctor`).
    futs: Option<(&'a [String], &'a std::collections::HashSet<String>)>,
    /// SOUNDNESS R1122 — `Some(names)` on the escape walk proper: a shared borrow `&name` of one of these,
    /// or `&` of a plain temporary construction, is not a route out of this frame (`mark_escape`).
    ref_plain: Option<&'a std::collections::HashSet<String>>,
}

/// ONE READING OF ONE MACRO INVOCATION, produced by `macro_reading` and consumed by BOTH walks.
///
/// A macro can be read three ways and the readings are not alternatives — a template invocation has
/// tokens AND a definition, and both can construct. Each reading is a REGION, and a construction in
/// region *r* is site-keyed `(address of the enclosing `syn::ExprMacro`, ordinal(r, k))`; the two
/// walks parse their own copies of the same tokens, so the ordinal is the only thing that can carry
/// identity across them (`macro_site_ordinals`' original reason, generalised to every region).
struct MacroReading {
    /// Region 0 — the invocation tokens as a comma-punctuated expression list. `vec![H::new()]`.
    token_exprs: Vec<syn::Expr>,
    /// Region 1 — the same tokens read as a STATEMENT sequence, when region 0 could not parse them.
    /// `stmts!(let x = H::new("a"); x)`.
    token_stmts: Option<syn::Block>,
    /// Region 2+ — the arms of a resolved crate-local or body-local `macro_rules!`, flattened by
    /// `macro_template_blocks_flat`. The construction of `mk_h!("a")` lives HERE and in no other
    /// region: the invocation's tokens are `"a"`.
    template_arms: Vec<syn::Block>,
}

/// Region bases for `macro_reading_ordinals`. Region 0's numbering is deliberately left at 1..n,
/// byte-identical to what `macro_site_ordinals` produced before the other regions existed, so every
/// site identity the two walks already agreed on is unchanged and this can only ADD keys.
pub(crate) const ORD_DEEP0: usize = 1 << 20;
pub(crate) const ORD_STMTS: usize = 1 << 21;
pub(crate) const ORD_TMPL: usize = 1 << 22;
pub(crate) const ORD_ARM_STRIDE: usize = 1 << 14;

/// The shallow pre-order `macro_site_ordinals` numbers — every child, stopping at a nested macro and
/// at a callee path. Factored out so the nested site walk visits exactly the nodes that numbering
/// gave an ordinal to.
fn macro_shallow_exprs<'e>(e: &'e syn::Expr, f: &mut dyn FnMut(&'e syn::Expr)) {
    if matches!(e, syn::Expr::Macro(_)) {
        return;
    }
    f(e);
    match e {
        syn::Expr::Call(c) => c.args.iter().for_each(|a| macro_shallow_exprs(a, f)),
        _ => for_each_child_expr(e, &mut |c| macro_shallow_exprs(c, f)),
    }
}

/// A macro invoked INSIDE a reading. `Expr` is one `mark_escape` can reach through a value position;
/// `Stmt` is one whose value is DISCARDED, which no escape walk ever reaches — so its constructions
/// are always non-escaping sites, i.e. they charge.
enum NestedMacro<'a> {
    Expr(&'a syn::ExprMacro),
    Stmt(&'a syn::StmtMacro),
}

/// SOUNDNESS R229 — THE ORDINAL FOR A SITE REACHED THROUGH A NESTED READING. A positional scheme
/// would need an unbounded stride (a nested reading's own ordinals already run into the millions once
/// template arms are numbered), so compose by FNV-1a over `(j, inner)` instead and set the top bit,
/// which no direct ordinal ever carries. Deterministic from the two indices alone, so the site walk
/// and the escape walk — which parse their own copies — agree.
pub(crate) fn ord_nested(j: usize, inner: usize) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in (j as u64).to_le_bytes().iter().chain((inner as u64).to_le_bytes().iter()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // The top bit of a `usize`, NOT of a `u64`: `1u64 << 63` truncates to ZERO when cast to a 32-bit
    // `usize`, and the separation this relies on would silently disappear on that target while every
    // test passed on the 64-bit machine anyone would check it on. `ORD_NESTED_FLOOR` is the pinned
    // claim; `nested_ordinals_never_alias_a_direct_one` is the test.
    (h as usize) | ORD_NESTED_FLOOR
}

/// The bit `ord_nested` sets, and the floor no DIRECT ordinal may reach. Direct ordinals are region 0's
/// 1..n, `ORD_DEEP0 + k`, `ORD_STMTS + k` and `ORD_TMPL + arm * ORD_ARM_STRIDE + k` — so the claim is
/// that a template's arm count cannot push the last of those over the floor.
pub(crate) const ORD_NESTED_FLOOR: usize = 1usize << (usize::BITS - 1);

/// Every macro invocation inside a reading, in ONE canonical order — region 0's own pre-order, then
/// the block interiors that pre-order stops at, then region 1, then each template arm. Index `j`
/// therefore means the same invocation to both walks, which is the whole of what `ord_nested` needs.
fn nested_macro_nodes(r: &MacroReading) -> Vec<NestedMacro<'_>> {
    let mut out: Vec<NestedMacro<'_>> = Vec::new();
    fn shallow<'e>(e: &'e syn::Expr, out: &mut Vec<NestedMacro<'e>>) {
        if let syn::Expr::Macro(m) = e {
            out.push(NestedMacro::Expr(m));
            return;
        }
        for_each_child_expr(e, &mut |c| shallow(c, out));
    }
    fn deep_block<'e>(b: &'e syn::Block, out: &mut Vec<NestedMacro<'e>>) {
        for st in &b.stmts {
            match st {
                syn::Stmt::Local(l) => {
                    if let Some(init) = &l.init {
                        deep_expr(&init.expr, out);
                        if let Some((_, d)) = &init.diverge {
                            deep_expr(d, out);
                        }
                    }
                }
                syn::Stmt::Expr(e, _) => deep_expr(e, out),
                syn::Stmt::Macro(m) => out.push(NestedMacro::Stmt(m)),
                syn::Stmt::Item(_) => {}
            }
        }
    }
    fn deep_expr<'e>(e: &'e syn::Expr, out: &mut Vec<NestedMacro<'e>>) {
        if let syn::Expr::Macro(m) = e {
            out.push(NestedMacro::Expr(m));
            return;
        }
        for_each_child_expr(e, &mut |c| deep_expr(c, out));
        for_each_child_block(e, &mut |bl| deep_block(bl, out));
    }
    for e in &r.token_exprs {
        shallow(e, &mut out);
    }
    // The interiors region 0's shallow pre-order stops at, walked in the same order `deep0_exprs`
    // numbers them so the two enumerations cannot disagree about which invocation is which.
    fn deep0<'e>(e: &'e syn::Expr, out: &mut Vec<NestedMacro<'e>>) {
        if matches!(e, syn::Expr::Macro(_)) {
            return;
        }
        for_each_child_expr(e, &mut |c| deep0(c, out));
        for_each_child_block(e, &mut |bl| deep_block(bl, out));
    }
    for e in &r.token_exprs {
        deep0(e, &mut out);
    }
    if let Some(b) = &r.token_stmts {
        deep_block(b, &mut out);
    }
    for arm in &r.template_arms {
        deep_block(arm, &mut out);
    }
    out
}

/// Pre-order over a block's statements and expressions, descending into nested blocks — what
/// `for_each_child_expr` deliberately does not do. Stops at a nested macro, exactly as
/// `macro_site_ordinals` does, because a nested macro's own parse needs its own base.
fn deep_exprs<'e>(b: &'e syn::Block, f: &mut dyn FnMut(&'e syn::Expr)) {
    fn ex<'e>(e: &'e syn::Expr, f: &mut dyn FnMut(&'e syn::Expr)) {
        if matches!(e, syn::Expr::Macro(_)) {
            return;
        }
        f(e);
        match e {
            // The callee PATH of a call is the constructor's own NAME, not a second construction —
            // `skip_sites`' reason, applied here by not numbering it. `mark_escape` never descends a
            // callee either (`for_each_value_child` gives a `Call` its ARGS), so a site recorded there
            // could never be marked escaping and would charge a value handed straight to the caller.
            syn::Expr::Call(c) => c.args.iter().for_each(|a| ex(a, f)),
            _ => for_each_child_expr(e, &mut |c| ex(c, f)),
        }
        for_each_child_block(e, &mut |bl| deep_exprs(bl, f));
    }
    for st in &b.stmts {
        match st {
            syn::Stmt::Local(l) => {
                if let Some(init) = &l.init {
                    ex(&init.expr, f);
                    if let Some((_, d)) = &init.diverge {
                        ex(d, f);
                    }
                }
            }
            syn::Stmt::Expr(e, _) => ex(e, f),
            _ => {}
        }
    }
}

/// The nodes region 0 reaches only by descending a BLOCK — `idm!({ out.push(H::new("a")); })`, whose
/// single token expression is an `Expr::Block` that `for_each_child_expr` stops at. Numbered in their
/// own range so region 0's shallow ordinals never move.
fn deep0_exprs<'e>(exprs: &'e [syn::Expr], f: &mut dyn FnMut(&'e syn::Expr)) {
    fn ex<'e>(e: &'e syn::Expr, f: &mut dyn FnMut(&'e syn::Expr)) {
        if matches!(e, syn::Expr::Macro(_)) {
            return;
        }
        match e {
            syn::Expr::Call(c) => c.args.iter().for_each(|a| ex(a, f)),
            _ => for_each_child_expr(e, &mut |c| ex(c, f)),
        }
        for_each_child_block(e, &mut |bl| deep_exprs(bl, f));
    }
    for e in exprs {
        ex(e, f);
    }
}

/// The canonical numbering over a whole `MacroReading`. Deterministic from the reading's structure
/// alone, which is what lets two independent parses of one token stream agree on site identity.
fn macro_reading_ordinals(r: &MacroReading) -> HashMap<usize, usize> {
    let mut out = macro_site_ordinals(r.token_exprs.iter());
    let mut n = 0usize;
    deep0_exprs(&r.token_exprs, &mut |e| {
        n += 1;
        out.entry(e as *const syn::Expr as usize).or_insert(ORD_DEEP0 + n);
    });
    if let Some(b) = &r.token_stmts {
        let mut n = 0usize;
        deep_exprs(b, &mut |e| {
            n += 1;
            out.entry(e as *const syn::Expr as usize).or_insert(ORD_STMTS + n);
        });
    }
    for (j, arm) in r.template_arms.iter().enumerate() {
        let mut n = 0usize;
        let base = ORD_TMPL + j * ORD_ARM_STRIDE;
        deep_exprs(arm, &mut |e| {
            n += 1;
            out.entry(e as *const syn::Expr as usize).or_insert(base + n);
        });
    }
    out
}

/// SOUNDNESS R205/R206 — which `macro_rules!` NAME an invocation path resolves to, if any. Extracted
/// so the site walk and the escape walk cannot resolve differently; see `note_local_macro_template`'s
/// comment for why the LEAF of a path is used and which direction that fails in.
fn resolve_local_macro(m: &syn::ExprMacro, lens: &MacroLens<'_>) -> Option<String> {
    let full = path_to_string(&m.mac.path);
    if full.contains("::") {
        let leaf = full.rsplit("::").next().unwrap_or_default().to_string();
        if lens.local.contains_key(&leaf) || lens.body.contains_key(&leaf) {
            return Some(leaf);
        }
        return None;
    }
    if lens.local.contains_key(&full) || lens.body.contains_key(&full) {
        return Some(full);
    }
    None
}

/// THE ONE READING both walks use. `guard` is the recursion guard R48 uses, threaded so a template
/// that invokes itself terminates identically on both sides.
fn macro_reading(
    m: &syn::ExprMacro,
    lens: &MacroLens<'_>,
    expanding: &dyn Fn(&str) -> bool,
) -> MacroReading {
    // `respan_call_site` is REQUIRED, not hygiene: these tokens were parsed on a rayon worker and this
    // walk runs on a different thread, so syn's one span-JOIN (`parse_negative_lit`, reached by any
    // `-1` in the tokens) aborts the parser. `every_moved_token_reparse_site_survives_the_thread_
    // boundary` is the test; `model::respan_call_site` carries the full explanation.
    let tokens = crate::model::respan_call_site(m.mac.tokens.clone());
    let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
    let (token_exprs, token_stmts) = match syn::parse::Parser::parse2(parser, tokens.clone()) {
        Ok(exprs) => (exprs.into_iter().collect::<Vec<_>>(), None),
        Err(_) => (
            Vec::new(),
            syn::parse::Parser::parse2(syn::Block::parse_within, tokens)
                .ok()
                .map(|stmts| syn::Block { brace_token: Default::default(), stmts }),
        ),
    };
    let mut template_arms = Vec::new();
    if let Some(name) = resolve_local_macro(m, lens) {
        if !expanding(&name) {
            // BOTH bodies, never one instead of the other — `note_local_macro_template`'s comment
            // states why (the overlay is per-body, not per-block, so consulting it first can silence).
            let mut bodies: Vec<&String> = Vec::new();
            if let Some(b) = lens.body.get(&name) {
                bodies.push(b);
            }
            if let Some(b) = lens.local.get(&name) {
                if !bodies.contains(&b) {
                    bodies.push(b);
                }
            }
            for b in bodies {
                template_arms.extend(crate::collector::macro_template_blocks_flat(b).1);
            }
        }
    }
    MacroReading { token_exprs, token_stmts, template_arms }
}

/// SOUNDNESS R209(a) — whether a macro invocation's tokens (or a SINGLE-arm local template) hold a `?`
/// that is an exit of the ENCLOSING function: one not inside a closure, an `async` block or a nested
/// item, whose own `?`s exit those instead. Nested invocations are read the same way, two levels deep.
/// A multi-arm template is not consulted: only one arm expands, and a `?` in an arm that does not would
/// make a live value look dropped on an exit that does not exist (the fabrication direction).
fn macro_has_exit_try(m: &syn::ExprMacro, lens: &MacroLens<'_>, depth: u8) -> bool {
    struct V<'l, 'a> {
        found: bool,
        lens: &'l MacroLens<'a>,
        depth: u8,
    }
    impl<'ast> syn::visit::Visit<'ast> for V<'_, '_> {
        fn visit_expr_try(&mut self, _: &'ast syn::ExprTry) {
            self.found = true;
        }
        fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
        fn visit_item(&mut self, _: &'ast syn::Item) {}
        fn visit_expr_macro(&mut self, m: &'ast syn::ExprMacro) {
            if !self.found && self.depth < 2 && macro_has_exit_try(m, self.lens, self.depth + 1) {
                self.found = true;
            }
        }
        fn visit_stmt_macro(&mut self, m: &'ast syn::StmtMacro) {
            let em = syn::ExprMacro { attrs: Vec::new(), mac: m.mac.clone() };
            if !self.found && self.depth < 2 && macro_has_exit_try(&em, self.lens, self.depth + 1) {
                self.found = true;
            }
        }
    }
    use syn::visit::Visit;
    let reading = macro_reading(m, lens, &|_| false);
    let mut v = V { found: false, lens, depth };
    for e in &reading.token_exprs {
        v.visit_expr(e);
    }
    if let Some(b) = &reading.token_stmts {
        v.visit_block(b);
    }
    if reading.template_arms.len() == 1 {
        v.visit_block(&reading.template_arms[0]);
    }
    v.found
}

/// What `escaping_ctor_leaves` learned: the constructed type LEAVES that leave this scope, and the
/// local/param NAMES that do. The names half is what the PARAMETER-OWNED rule needs — an owned param
/// is not constructed here, so it has no construction expression to key a leaf on.
pub(crate) struct Escapes {
    pub(crate) leaves: std::collections::HashSet<String>,
    pub(crate) names: std::collections::HashSet<String>,
}

/// Does this type mention a reference or raw pointer ANYWHERE — `&T`, `Pin<&mut T>`, `*const T`,
/// `Option<&T>`? A parameter of such a type does not own what it names, so its `Drop` does not run in
/// the callee. Checked structurally rather than at the top level, which is the whole point: an
/// arbitrary-self-type `Pin<&mut Self>` hides the `&` one layer down.
///
/// SOUNDNESS R718 — ONE AUTHORITY, TWO OWNERSHIP QUESTIONS. This is the test R168 added for the
/// PARAMETER half; the FIELD half (`owned_drops`, the R49 transitive drop-owner closure) asked the
/// same question and never consulted it, because `type_path` peels `&`/`&mut` on the way into
/// `fields` and a borrowed field arrives as a bare owned leaf. `pub(crate)` rather than a second copy
/// for the reason §G names: two paths computing one fact drift, and the FIELD side is where a wrong
/// answer FABRICATES somebody else's drop glue rather than merely missing one.
pub(crate) fn type_borrows(ty: &syn::Type) -> bool {
    struct V(bool);
    impl<'a> syn::visit::Visit<'a> for V {
        fn visit_type_reference(&mut self, _: &'a syn::TypeReference) { self.0 = true; }
        fn visit_type_ptr(&mut self, _: &'a syn::TypePtr) { self.0 = true; }
    }
    let mut v = V(false);
    syn::visit::Visit::visit_type(&mut v, ty);
    v.0
}

/// SOUNDNESS R1121 — the type leaves a BY-VALUE value of type `ty` OWNS, i.e. whose destructors run when
/// it is dropped. `type_path_b` answers one leaf and stops at a std wrapper (`Option<H>` -> `Option`), so
/// `fn eat(o: Option<H>) {}` — which really runs `H::drop` (executed) — was ABSENT, and so was every
/// caller that relied on inheriting it (`eat_opt_r(Some(H::new()), n)?`, where R194 exempts the by-value
/// argument from the caller precisely because the callee is supposed to carry the charge).
///
/// Descends: a TUPLE's and an ARRAY's elements; std's owning wrappers and collections by their std PATH
/// (`Option`, `Result` both arms, `Box`/`Rc`/`Arc`/`Pin`, the sequence and map containers incl. map KEYS,
/// the interior-mutability and lazy cells, `Cow`'s owned arm). Answers NOTHING for: a reference or raw
/// pointer, `Weak`, `ManuallyDrop`, `PhantomData`, a std lock/borrow GUARD, any other std type, a generic
/// parameter, `impl Trait`/`dyn` (the callee cannot name what it drops — stated: those arms stay the
/// caller's, closed in statement/tail position by R200's caller half and still SILENT as a `?` operand).
/// Anything else is `type_path_b`'s answer, unchanged (so a local alias and a local generic type keep
/// exactly today's leaf). `Rc`/`Arc` over-approximate (the pointee drops on the last reference only), the
/// same reading the parameter route already gave a bare `Arc<H>`.
pub(crate) fn owned_value_leaves(ty: &syn::Type, uses: &HashMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    owned_value_leaves_into(ty, uses, &mut out, 0);
    out.sort();
    out.dedup();
    out
}

fn owned_value_leaves_into(ty: &syn::Type, uses: &HashMap<String, String>, out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    match ty {
        syn::Type::Paren(p) => owned_value_leaves_into(&p.elem, uses, out, depth + 1),
        syn::Type::Group(g) => owned_value_leaves_into(&g.elem, uses, out, depth + 1),
        syn::Type::Tuple(t) => t.elems.iter().for_each(|e| owned_value_leaves_into(e, uses, out, depth + 1)),
        syn::Type::Array(a) => owned_value_leaves_into(&a.elem, uses, out, depth + 1),
        syn::Type::Path(p) if p.qself.is_none() => {
            let Some(seg) = p.path.segments.last() else { return };
            let name = seg.ident.to_string();
            let full = expand(&path_to_string_lc(&p.path), uses);
            let prelude = p.path.segments.len() == 1
                && matches!(name.as_str(), "Option" | "Result" | "Vec" | "Box" | "String")
                && !uses.contains_key(&name);
            let std_path = prelude || matches!(full.split("::").next(), Some("std" | "core" | "alloc"));
            if !std_path {
                if let Some((t, false)) = type_path_b(ty, uses) {
                    out.push(t);
                }
                return;
            }
            let owning = matches!(
                name.as_str(),
                "Option" | "Result" | "Box" | "Rc" | "Arc" | "Pin" | "Cow" | "Cell" | "RefCell" | "UnsafeCell"
                    | "Mutex" | "RwLock" | "OnceCell" | "OnceLock" | "LazyCell" | "LazyLock"
            ) || is_sequence_container(&name)
                || is_map_container(&name);
            if !owning {
                return;
            }
            if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                for a in &args.args {
                    if let syn::GenericArgument::Type(t) = a {
                        owned_value_leaves_into(t, uses, out, depth + 1);
                    }
                }
            }
        }
        _ => {}
    }
}

/// SOUNDNESS R1145 — the operators `block` applies with a LEFT operand (the dispatch receiver) that is a
/// parameter of `sig` typed by a GENERIC type parameter — the fn's own, or its impl's (`impl_generics`) — by value
/// or through references: `fn g9e<T>(&self, d: E, t: T) where E: Add<T> { d + t }` yields `0/Add/add/1` (`d` is
/// typed input 0; `1`: the fn takes a receiver). Operator expressions (`+`, `==`, `<`, unary `-`/`!`) and the
/// explicit method spellings (`d.add(t)`) count. A parameter the body RE-BINDS anywhere (`let d = ..`) is left
/// out, as are nested `fn`/`impl` items (their parameters are their own). Sorted, deduplicated.
///
/// SOUNDNESS R1167 — the in-crate siblings the operator summary did not reach, each EXECUTED silent (rustagent-v057/fx/incr):
/// * a std-trait METHOD on the parameter, charged at the trait's REQUIRED member the std body runs
///   (the std bound table, `std_bounds::method_hooks`: `a.hash(&mut h)` → `Hash/hash`, `a.max(b)` → `Ord/cmp`,
///   `w.write_all(..)` → `Write/write`, …), and `a.await` → `Future/poll`;
/// * ITERATION: `for x in i`, `i.into_iter()` (→ `IntoIterator/into_iter`) and any method chain rooted at the parameter
///   that DRIVES it (`i.into_iter().count()`, `i.next()`, `i.sum()`; → `Iterator/next`), and the parameter handed to
///   a std consumer (`v.extend(i)`). A lazy adapter alone (`i.map(f)` returned unconsumed) runs nothing here;
/// * an ELEMENT parameter — `&[T]`, `[T; N]`, `Vec<T>`, `VecDeque<T>`, `Option<T>` with `T` generic — whose
///   comparison / hash / clone / search std runs on each element (`a == b` → `0e/PartialEq/eq`): the caller charges
///   its argument's ELEMENT type;
/// * FORWARDING: the parameter handed on to a crate-local generic (`same_eq(a, b)`, `Self::f(a)`, `Ty::f(a)`,
///   `self.f(a)`), recorded as `{pos}/@F:{leaf}/{arg}/{recv}` (free fn), `@I:{Ty}:{leaf}` (path call on a type) or
///   `@M:{Ty}:{leaf}` (method call on `self`), which the caller expands through the callee's own summary
///   (`CallCollector::charge_generic_operators`). An `impl Trait` parameter is a generic parameter here.
///
/// Every entry only names WHERE a dispatch happens; the caller forms an edge only for an argument type with a LOCAL
/// impl of the trait (`charge_coercion_ty`), so a std / primitive / pure argument still adds nothing.
pub(crate) fn generic_operator_uses(
    sig: &syn::Signature,
    block: &syn::Block,
    impl_generics: &std::collections::HashSet<String>,
    self_leaf: Option<&str>,
) -> Vec<String> {
    let gens: std::collections::HashSet<String> = sig
        .generics
        .type_params()
        .map(|t| t.ident.to_string())
        .chain(impl_generics.iter().cloned())
        .collect();
    let is_gen = |t: &syn::Type| -> bool {
        match peel_ty_refs(t) {
            syn::Type::Path(tp) => {
                (tp.qself.is_none() && tp.path.get_ident().is_some_and(|g| gens.contains(&g.to_string())))
                    // SOUNDNESS R1294 — a `Box<dyn Trait>` parameter is erased exactly as `&mut dyn Trait` is.
                    || tp.path.segments.len() == 1
                        && tp.path.segments[0].ident == "Box"
                        && matches!(&tp.path.segments[0].arguments, syn::PathArguments::AngleBracketed(a)
                            if matches!(a.args.first(), Some(syn::GenericArgument::Type(syn::Type::TraitObject(_)))))
                    // SOUNDNESS R1495 — …and a trait-object ALIAS (`type W<'a> = &'a mut dyn Write;`), erased the same way.
                    || tp.qself.is_none() && !tp.path.get_ident().is_some_and(|g| gens.contains(&g.to_string()))
                        && dyn_alias_leaves_of(&tp.path).is_some()
            }
            syn::Type::ImplTrait(_) => true,
            // SOUNDNESS R1294 — a TRAIT OBJECT parameter (`&mut dyn Write`) is the caller's coercion of its argument, so
            // the member the body runs on it lands in the argument's own impl exactly as through `impl Write`: the
            // R1145/R1167 posture applies unchanged. (`inst_local_dyn(m: &mut Mine) { w_dyn(m) }` read ABSENT while the
            // same implementor through `impl Write` was charged; EXECUTED vein-r1286 fx2.)
            syn::Type::TraitObject(_) => true,
            _ => false,
        }
    };
    let recv = sig.inputs.iter().any(|i| matches!(i, syn::FnArg::Receiver(_)));
    // SOUNDNESS R1320 — the WRITTEN trait bounds of a plain generic parameter's type, when the signature itself says them
    // (`fn fl<T: Flush2>(t: &mut T)`, `impl Flush2`, `&mut dyn Flush2`, `Box<dyn Flush2>`). `None` for an impl-level
    // generic (its bounds are not passed here) and for a parameter with no trait bound at all.
    let fn_bounds = generic_bounds_of_generics(&sig.generics);
    let bounds_of = |t: &syn::Type| -> Option<Vec<String>> {
        let b = match peel_ty_refs(t) {
            syn::Type::Path(tp) if tp.qself.is_none() => match tp.path.get_ident() {
                Some(g) => fn_bounds.get(&g.to_string()).cloned().or_else(|| dyn_alias_leaves_of(&tp.path)),
                None => match &tp.path.segments[0].arguments {
                    syn::PathArguments::AngleBracketed(a) => match a.args.first() {
                        Some(syn::GenericArgument::Type(syn::Type::TraitObject(o))) => Some(bound_leaves(&o.bounds)),
                        _ => None,
                    },
                    _ => None,
                },
            },
            syn::Type::ImplTrait(i) => Some(bound_leaves(&i.bounds)),
            syn::Type::TraitObject(o) => Some(bound_leaves(&o.bounds)),
            _ => None,
        };
        b.filter(|v| !v.is_empty())
    };
    let mut pbounds: HashMap<String, Vec<String>> = HashMap::new();
    let mut pshape: HashMap<String, &'static str> = HashMap::new();
    // name -> (typed-input position, element mode)
    let mut params: HashMap<String, (usize, bool)> = HashMap::new();
    for (i, pt) in sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(pt) => Some(pt),
            _ => None,
        })
        .enumerate()
    {
        let syn::Pat::Ident(id) = &*pt.pat else { continue };
        if is_gen(&pt.ty) {
            params.insert(id.ident.to_string(), (i, false));
            if let Some(b) = bounds_of(&pt.ty) {
                pbounds.insert(id.ident.to_string(), b);
            }
            continue;
        }
        // SOUNDNESS R1167 — an element parameter.
        let elem = seq_elem_ty(&pt.ty).or_else(|| match peel_ty_refs(&pt.ty) {
            syn::Type::Path(p) => {
                let seg = p.path.segments.last()?;
                if seg.ident != "Option" {
                    return None;
                }
                let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return None };
                a.args.iter().find_map(|g| match g {
                    syn::GenericArgument::Type(t) => Some(t),
                    _ => None,
                })
            }
            _ => None,
        });
        if elem.is_some_and(is_gen) {
            params.insert(id.ident.to_string(), (i, true));
            // CALL-TARGET ROUND 2 — which std shape holds the element, for the table's `[T]` / `Vec<T>` / `Option<T>` rows.
            let shape = match peel_ty_refs(&pt.ty) {
                syn::Type::Slice(_) => "[]",
                syn::Type::Array(_) => "[;]",
                syn::Type::Path(p) => match p.path.segments.last().map(|s| s.ident.to_string()).as_deref() {
                    Some("Vec") => "Vec",
                    Some("VecDeque") => "VecDeque",
                    Some("Option") => "Option",
                    _ => "[]",
                },
                _ => "[]",
            };
            pshape.insert(id.ident.to_string(), shape);
        }
    }
    if params.is_empty() {
        return Vec::new();
    }
    struct V<'p> {
        params: &'p HashMap<String, (usize, bool)>,
        pshape: &'p HashMap<String, &'static str>,
        /// CALL-TARGET ROUND 2 — a `let` of a std shape the body spells (`let v = vec![x];`, `let h = HashSet::new();`):
        /// the shape and the PARAMETERS that are its elements.
        lshape: HashMap<String, (String, Vec<String>)>,
        /// `let mut y = x;` over a parameter `x`: `y` IS that parameter's value.
        alias: HashMap<String, String>,
        self_leaf: Option<&'p str>,
        rebound: std::collections::HashSet<String>,
        // (param, Trait or @forward, method or arg index, the METHOD WRITTEN when a std requirement was read off its name)
        hits: Vec<(String, String, String, Option<String>)>,
    }
    fn operand(e: &syn::Expr) -> Option<String> {
        let mut e = e;
        loop {
            match e {
                syn::Expr::Paren(x) => e = &x.expr,
                syn::Expr::Group(x) => e = &x.expr,
                syn::Expr::Reference(x) => e = &x.expr,
                syn::Expr::Unary(x) if matches!(x.op, syn::UnOp::Deref(_)) => e = &x.expr,
                syn::Expr::Path(p) if p.qself.is_none() => return p.path.get_ident().map(|i| i.to_string()),
                _ => return None,
            }
        }
    }
    /// The parameter a method chain is rooted at, with every method name on the way (`i.into_iter().count()` →
    /// `i`, [`into_iter`, `count`]), outermost last.
    fn chain_root(e: &syn::Expr, names: &mut Vec<String>) -> Option<String> {
        match e {
            syn::Expr::MethodCall(m) => {
                let r = chain_root(&m.receiver, names);
                names.push(m.method.to_string());
                r
            }
            syn::Expr::Paren(x) => chain_root(&x.expr, names),
            syn::Expr::Group(x) => chain_root(&x.expr, names),
            syn::Expr::Reference(x) => chain_root(&x.expr, names),
            _ => operand(e),
        }
    }
    impl V<'_> {
        fn name(&self, n: &str) -> String {
            self.alias.get(n).cloned().unwrap_or_else(|| n.to_string())
        }
        fn hit(&mut self, n: &str, tr: &str, m: &str) {
            let n = self.name(n);
            if self.params.contains_key(&n) {
                self.hits.push((n, tr.to_string(), m.to_string(), None));
            }
        }
        fn hit_named(&mut self, n: &str, tr: &str, m: &str, written: &str) {
            let n = self.name(n);
            if self.params.contains_key(&n) {
                self.hits.push((n, tr.to_string(), m.to_string(), Some(written.to_string())));
            }
        }
        fn plain(&self, n: &str) -> bool {
            self.params.get(&self.name(n)).is_some_and(|(_, e)| !e)
        }
        /// SOUNDNESS R1318 (UFCS) — `std::io::Read::read_exact(r, buf)` on a parameter is the method spelling `r.read_exact(buf)`,
        /// and runs the same required member of the argument's own impl. `segs` is the written trait path and member (the
        /// qualified spelling's path after its qself, R1960).
        fn r1318_ufcs_io(&mut self, segs: &[String], t: &str, m: &str, c: &syn::ExprCall) {
            let std_path = segs.len() == 2 || (segs.len() == 4 && segs[0] == "std" && segs[1] == "io");
            if std_path && matches!(t, "Read" | "Write" | "BufRead" | "Seek") {
                if let Some(n) = c.args.first().and_then(operand) {
                    if self.plain(&n) {
                        for h in crate::std_bounds::method_hooks(
                            crate::std_bounds::Recv::Implementor,
                            m,
                            c.args.len().saturating_sub(1),
                            Some(&[t.to_string()]),
                        ) {
                            if h.slot == crate::std_bounds::Slot::SelfRecv {
                                self.hit_named(&n, h.trait_leaf, h.member, m);
                            }
                        }
                    }
                }
            }
        }
        /// CALL-TARGET ROUND 2 — a std shape this expression spells or a `let` recorded, with the plain PARAMETERS that
        /// fill its elements (`vec![x]`, `[&x, &x]`, `Some(x)`, `(1, x)`, `Box::new(x)`, `HashSet::new()`).
        fn shape_of(&self, e: &syn::Expr) -> Option<(String, Vec<String>)> {
            let mut e = e;
            loop {
                match e {
                    syn::Expr::Reference(r) => e = &r.expr,
                    syn::Expr::Paren(p) => e = &p.expr,
                    _ => break,
                }
            }
            let params_in = |es: &mut dyn Iterator<Item = &syn::Expr>| -> Vec<String> {
                es.filter_map(operand).map(|n| self.name(&n)).filter(|n| self.plain(n)).collect()
            };
            match e {
                syn::Expr::Path(p) => {
                    let n = p.path.get_ident()?.to_string();
                    self.lshape.get(&n).cloned()
                }
                syn::Expr::Macro(m) if m.mac.path.is_ident("vec") => {
                    let args = m
                        .mac
                        .parse_body_with(syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
                        .ok()?;
                    Some(("Vec".into(), params_in(&mut args.iter())))
                }
                syn::Expr::Array(a) => Some(("[;]".into(), params_in(&mut a.elems.iter()))),
                syn::Expr::Tuple(t) if !t.elems.is_empty() => Some(("()".into(), params_in(&mut t.elems.iter()))),
                syn::Expr::Call(c) => {
                    let syn::Expr::Path(p) = &*c.func else { return None };
                    let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    match segs.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
                        ["Some"] => Some(("Option".into(), params_in(&mut c.args.iter()))),
                        ["Box", "new"] => Some(("Box".into(), params_in(&mut c.args.iter()))),
                        [.., t, f]
                            if crate::std_bounds::is_shape(t)
                                && matches!(*f, "new" | "with_capacity" | "default" | "new_in") =>
                        {
                            Some(((*t).to_string(), Vec::new()))
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        /// Hit every hook of `hooks` the call's own receiver shape, arguments and receiver parameter fill.
        fn hit_hooks(
            &mut self,
            hooks: &[crate::std_bounds::Hook],
            recv_shape: Option<&(String, Vec<String>)>,
            recv_param: Option<&str>,
            args: &[&syn::Expr],
            written: &str,
        ) {
            use crate::std_bounds::Slot;
            for h in hooks {
                if h.member == "call" {
                    continue;
                }
                match h.slot {
                    Slot::Elem(_) | Slot::ElemAll => {
                        for p in recv_shape.map(|s| s.1.clone()).unwrap_or_default() {
                            self.hit(&p, h.trait_leaf, h.member);
                        }
                    }
                    Slot::SelfRecv => {
                        if let Some(sh) = recv_shape {
                            for eh in crate::std_bounds::impl_hooks(h.trait_leaf, &sh.0).unwrap_or_default() {
                                if matches!(eh.slot, Slot::Elem(_) | Slot::ElemAll) {
                                    for p in &sh.1 {
                                        self.hit(p, eh.trait_leaf, eh.member);
                                    }
                                }
                            }
                        } else if let Some(n) = recv_param {
                            if !(h.deferred && crate::std_bounds::iterator_chain_member(written)) {
                                self.hit_named(n, h.trait_leaf, h.member, written);
                            }
                        }
                    }
                    Slot::Arg(k) => {
                        let Some(a) = args.get(k) else { continue };
                        if let Some(n) = operand(a) {
                            if self.plain(&n) {
                                self.hit(&n, h.trait_leaf, h.member);
                                continue;
                            }
                        }
                        if let Some(sh) = self.shape_of(a) {
                            for eh in crate::std_bounds::impl_hooks(h.trait_leaf, &sh.0).unwrap_or_default() {
                                for p in &sh.1 {
                                    self.hit(p, eh.trait_leaf, eh.member);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        fn iterate(&mut self, n: &str) {
            if self.plain(n) {
                self.hit(n, "IntoIterator", "into_iter");
                self.hit(n, "Iterator", "next");
            }
        }
        fn forward(&mut self, target: String, args: &syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>) {
            for (i, a) in args.iter().enumerate() {
                if let Some(n) = operand(a) {
                    self.hit(&n, &target, &i.to_string());
                }
            }
        }
    }
    impl<'x> syn::visit::Visit<'x> for V<'_> {
        fn visit_expr_binary(&mut self, b: &'x syn::ExprBinary) {
            // CALL-TARGET ROUND 2 — a comparison of a std shape the body built over parameters (`let v = vec![x]; v == v`).
            if let Some((tr, _)) = binop_trait(&b.op) {
                if operand(&b.left).is_none_or(|n| !self.params.contains_key(&self.name(&n))) {
                    if let Some(sh) = self.shape_of(&b.left) {
                        for eh in crate::std_bounds::impl_hooks(tr, &sh.0).unwrap_or_default() {
                            for p in &sh.1 {
                                self.hit(p, eh.trait_leaf, eh.member);
                            }
                        }
                    }
                }
            }
            if let (Some((tr, m)), Some(n)) = (binop_trait(&b.op), operand(&b.left)) {
                // An element parameter compares element-wise; its arithmetic is std's own (none exists).
                if self.plain(&n) || matches!(tr, "PartialEq" | "PartialOrd") {
                    self.hit(&n, tr, m);
                }
            }
            syn::visit::visit_expr_binary(self, b);
        }
        fn visit_expr_unary(&mut self, u: &'x syn::ExprUnary) {
            let tm = match u.op {
                syn::UnOp::Neg(_) => Some(("Neg", "neg")),
                syn::UnOp::Not(_) => Some(("Not", "not")),
                _ => None,
            };
            if let (Some((tr, m)), Some(n)) = (tm, operand(&u.expr)) {
                if self.plain(&n) {
                    self.hit(&n, tr, m);
                }
            }
            syn::visit::visit_expr_unary(self, u);
        }
        fn visit_expr_method_call(&mut self, c: &'x syn::ExprMethodCall) {
            let meth = c.method.to_string();
            if let Some(n) = operand(&c.receiver) {
                if let Some((tr, m)) = operator_method_trait(&meth, c.args.len()) {
                    if self.plain(&n) || matches!(tr, "PartialEq" | "PartialOrd") {
                        self.hit(&n, tr, m);
                    }
                }
                // CALL-TARGET ROUND 2 — the std bound table names the members this call may run on the parameter: as a
                // std TRAIT member of a generic value (`a.max(b)` → Ord's `cmp`, `partial_cmp`, `eq`; `w.write_all(..)`
                // → `Write::write`/`flush`), or, for an element parameter, as a method of its std shape (`v.contains(x)`
                // over `&[T]` → `T::eq`). A lazy adapter's `Self` (`i.map(f)`) runs nothing here; the chain below does.
                let elem = !self.plain(&n);
                let recv = match self.pshape.get(&n) {
                    Some(sh) if elem => crate::std_bounds::Recv::Shape(sh),
                    _ => crate::std_bounds::Recv::Implementor,
                };
                for h in crate::std_bounds::method_hooks(recv, &meth, c.args.len(), None) {
                    match h.slot {
                        crate::std_bounds::Slot::SelfRecv if !elem && !(h.deferred && crate::std_bounds::iterator_chain_member(&meth)) => {
                            self.hit_named(&n, h.trait_leaf, h.member, &meth)
                        }
                        crate::std_bounds::Slot::Elem(_) if elem => self.hit_named(&n, h.trait_leaf, h.member, &meth),
                        _ => {}
                    }
                }
                if meth == "into_iter" && c.args.is_empty() {
                    self.hit(&n, "IntoIterator", "into_iter");
                }
            }
            // A receiver that is a std SHAPE the body built (`let v = vec![x]; v.contains(&y)`, `Box::new(x).clone()`,
            // `let mut h = HashSet::new(); h.insert(x)`): the shape's rows, filled by the parameters inside it / handed to it.
            if let Some(sh) = self.shape_of(&c.receiver) {
                let hooks = crate::std_bounds::method_hooks(crate::std_bounds::Recv::Shape(&sh.0), &meth, c.args.len(), None);
                let args: Vec<&syn::Expr> = c.args.iter().collect();
                self.hit_hooks(&hooks, Some(&sh), None, &args, &meth);
            } else {
                // …or an element chain over one (`a.iter().cloned()`, `v.into_iter().max()`): the members the call runs on
                // its ITEM, which is the shape's elements.
                let mut r = &*c.receiver;
                while let syn::Expr::MethodCall(m) = r {
                    let mn = m.method.to_string();
                    if matches!(mn.as_str(), "iter" | "into_iter" | "iter_mut" | "drain") || is_element_preserving_adapter(&mn) {
                        r = &m.receiver;
                    } else {
                        break;
                    }
                }
                if !std::ptr::eq(r, &*c.receiver) {
                    if let Some(sh) = self.shape_of(r) {
                        for h in crate::std_bounds::method_hooks(crate::std_bounds::Recv::Implementor, &meth, c.args.len(), None) {
                            if h.slot == crate::std_bounds::Slot::Item {
                                for p in sh.1.clone() {
                                    self.hit(&p, h.trait_leaf, h.member);
                                }
                            }
                        }
                    }
                }
            }
            // A chain rooted at a plain parameter that DRIVES the iterator: any member the table says RUNS the receiver
            // (`count`, `is_sorted`, `nth_back`), or a method std does not have at all — an extension trait's
            // (`itertools::collect_vec`), whose body is the dependency's and may drive it.
            let mut names = Vec::new();
            if let Some(n) = chain_root(&c.receiver, &mut names) {
                names.push(meth.clone());
                if self.plain(&n)
                    && names.iter().any(|x| crate::std_bounds::iterator_member_runs(x) || !crate::std_methods::is_std_method_name(x))
                {
                    self.hit(&n, "Iterator", "next");
                    if names.iter().any(|x| crate::std_bounds::double_ended_member(x)) {
                        self.hit(&n, "DoubleEndedIterator", "next_back");
                    }
                }
            }
            // A std call handed the parameter where the table bounds that argument (`v.extend(i)`, `a.zip(i)`,
            // `a.eq(i)` → `IntoIterator`, with std's blanket impl, `next`).
            for h in crate::std_bounds::method_hooks(crate::std_bounds::Recv::Implementor, &meth, c.args.len(), None) {
                if let crate::std_bounds::Slot::Arg(k) = h.slot {
                    if let Some(a) = c.args.iter().nth(k) {
                        let mut names = Vec::new();
                        if let Some(n) = chain_root(a, &mut names) {
                            if self.plain(&n) && names.iter().all(|x| x == "into_iter" || x == "iter" || x == "by_ref") {
                                self.hit(&n, h.trait_leaf, h.member);
                            }
                        }
                    }
                }
            }
            // Forwarding through `self.f(a)`.
            if let (Some(sl), syn::Expr::Path(p)) = (self.self_leaf, &*c.receiver) {
                if p.path.is_ident("self") {
                    self.forward(format!("@M:{sl}:{meth}"), &c.args);
                }
            }
            // SOUNDNESS R1494 — …and through a std VIEW of `self` in an impl for std's `String` / `str`: borsh's
            // `self.as_bytes().serialize(writer)` runs the crate's `[u8]` (or `[T]`) impl with `writer`, so a caller
            // handing this method a handle reaches that impl's writer (`CallCollector::nonpath_recv_calls` forms the same
            // keys for the call itself). Both slice keys are forwarded: whichever the crate files answers, a missing one
            // names no summary.
            if let (Some(sl @ ("String" | "str")), syn::Expr::MethodCall(v)) = (self.self_leaf, &*c.receiver) {
                let on_self = matches!(&*v.receiver, syn::Expr::Path(p) if p.path.is_ident("self"));
                if on_self && v.args.is_empty() && !candor_report::env::switch("CANDOR_R1494_OFF") {
                    match v.method.to_string().as_str() {
                        "as_bytes" | "as_bytes_mut" => {
                            self.forward(format!("@M:[u8]:{meth}"), &c.args);
                            self.forward(format!("@M:[_]:{meth}"), &c.args);
                        }
                        "as_str" | "as_mut_str" if sl == "String" => self.forward(format!("@M:str:{meth}"), &c.args),
                        _ => {}
                    }
                }
            }
            syn::visit::visit_expr_method_call(self, c);
        }
        fn visit_expr_call(&mut self, c: &'x syn::ExprCall) {
            // CALL-TARGET ROUND 2 — a std PATH call (`std::mem::take(&mut x)`, `std::cmp::max(&a, &b)`, `std::io::copy(r,
            // &mut w)`, `Path::new(&x)`, `Vec::from_iter(i)`, `Clone::clone(&x)`) whose bounded argument is a parameter.
            // SOUNDNESS R1960 — the QUALIFIED spelling `<T as Iterator>::next(&mut t)` is the UFCS call `Iterator::next(&mut t)`: the
            // path after the qself is the trait and the member, and the first argument is the receiver. It was asked of no hook (the
            // arm below read `qself.is_none()` only), so a caller handing `g` an effectful iterator was charged nothing for the
            // qualified spelling while the UFCS and method spellings charged it (EXECUTED `bm1_b3_qself_next_e`: written, `-`
            // standalone and chained on 0.43.0 and main; `bm1_b3_ufcs_next_e` `Fs`). Only the trait-member hooks read it.
            let qtrait = |p: &syn::ExprPath| {
                p.qself.as_ref().is_some_and(|q| q.position >= 1 && q.position + 1 == p.path.segments.len())
                    && !crate::bound_proj::bp_off()
            };
            if let syn::Expr::Path(p) = &*c.func {
                if (p.qself.is_none() || qtrait(p)) && p.path.segments.len() >= 2 {
                    let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let name = segs[segs.len() - 1].clone();
                    let owner = segs[segs.len() - 2].clone();
                    let args: Vec<&syn::Expr> = c.args.iter().collect();
                    let std_root = matches!(segs[0].as_str(), "std" | "core" | "alloc");
                    if p.qself.is_some() && crate::lang::reach_debug() {
                        eprintln!("R1960QSELF\t{owner}::{name}"); // §E1 REACH COUNTER (asked; a hit needs a hook and a plain parameter)
                    }
                    if p.qself.is_some() && !crate::std_bounds::is_std_trait_leaf(&owner) {
                        // a qualified spelling reaches only the trait-member hooks below
                    } else if owner.chars().next().is_some_and(|ch| ch.is_lowercase()) {
                        if std_root {
                            let hooks = crate::std_bounds::fn_hooks(&owner, &name, args.len());
                            self.hit_hooks(&hooks, None, None, &args, &name);
                        }
                    } else if crate::std_bounds::is_std_trait_leaf(&owner) && (std_root || segs.len() == 2) {
                        if let Some((first, rest)) = args.split_first() {
                            let hooks = crate::std_bounds::method_hooks(
                                crate::std_bounds::Recv::Implementor,
                                &name,
                                rest.len(),
                                Some(&[segs[..segs.len() - 1].join("::")]),
                            );
                            let rp = operand(first).filter(|n| self.plain(n));
                            let rs = self.shape_of(first);
                            self.hit_hooks(&hooks, rs.as_ref(), rp.as_deref(), rest, &name);
                        }
                    } else if crate::std_bounds::is_shape(&owner) && (std_root || segs.len() == 2) {
                        let hooks = crate::std_bounds::method_hooks(crate::std_bounds::Recv::Shape(&owner), &name, args.len(), None);
                        self.hit_hooks(&hooks, None, None, &args, &name);
                    }
                }
            }
            if let syn::Expr::Path(p) = &*c.func {
                if qtrait(p) {
                    // R1960 — the qualified spelling of a driving std I/O member (`<R as Read>::read_exact(r, buf)`): R1318's hook below
                    let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    if let [.., t, m] = segs.as_slice() {
                        self.r1318_ufcs_io(&segs, t, m, c);
                    }
                }
                if p.qself.is_none() {
                    let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let target = match segs.as_slice() {
                        [f] => Some(format!("@F:{f}")),
                        [s, f] if s == "Self" => self.self_leaf.map(|sl| format!("@I:{sl}:{f}")),
                        [.., t, f] if t.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) => Some(format!("@I:{t}:{f}")),
                        [first, .., f] if matches!(first.as_str(), "crate" | "self" | "super") => Some(format!("@F:{f}")),
                        _ => None,
                    };
                    if let Some(t) = target {
                        self.forward(t, &c.args);
                    }
                    // SOUNDNESS R1318 (UFCS) — `std::io::Read::read_exact(r, buf)` on a parameter is the method spelling
                    // `r.read_exact(buf)`, and runs the same required member of the argument's own impl.
                    if let [.., t, m] = segs.as_slice() {
                        self.r1318_ufcs_io(&segs, t, m, c);
                    }
                }
            }
            syn::visit::visit_expr_call(self, c);
        }
        fn visit_expr_for_loop(&mut self, f: &'x syn::ExprForLoop) {
            let mut names = Vec::new();
            if let Some(n) = chain_root(&f.expr, &mut names) {
                if names.is_empty() || names.iter().all(|x| x == "into_iter" || x == "by_ref" || crate::std_bounds::iterator_member_lazy(x)) {
                    self.iterate(&n);
                    // `for x in i.rev()` drives `next_back`.
                    if self.plain(&n) && names.iter().any(|x| x == "rev") {
                        self.hit(&n, "DoubleEndedIterator", "next_back");
                    }
                }
            }
            syn::visit::visit_expr_for_loop(self, f);
        }
        // SOUNDNESS R1286 — `write!(w, ..)` / `writeln!(w, ..)` is `w.write_fmt(..)`, which runs the writer's own `write`
        // (an `io::Write`) or `write_str` (a `fmt::Write`). syn leaves a macro's tokens unparsed, so the method-call arm
        // above never saw it (`w_macro<S: Write>(s) { writeln!(s, ..) }` had no summary).
        fn visit_local(&mut self, l: &'x syn::Local) {
            // `let mut y = x;` over a parameter: `y` is the parameter's value (an alias), not a re-binding of it.
            let pid = match &l.pat {
                syn::Pat::Ident(pi) if pi.subpat.is_none() => Some(pi.ident.to_string()),
                syn::Pat::Type(pt) => match &*pt.pat {
                    syn::Pat::Ident(pi) if pi.subpat.is_none() => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            };
            if let (Some(y), Some(init)) = (pid.clone(), &l.init) {
                if init.diverge.is_none() {
                    if let syn::Expr::Path(ip) = &*init.expr {
                        if let Some(x) = ip.path.get_ident().map(|i| self.name(&i.to_string())) {
                            if self.params.contains_key(&x) && !self.rebound.contains(&x) {
                                self.alias.insert(y, x);
                                return;
                            }
                        }
                    }
                    let sh = self.shape_of(&init.expr);
                    self.alias.remove(&y);
                    match sh {
                        Some(sh) => {
                            self.lshape.insert(y, sh);
                        }
                        None => {
                            self.lshape.remove(&y);
                        }
                    }
                }
            }
            syn::visit::visit_local(self, l);
        }
        fn visit_macro(&mut self, mac: &'x syn::Macro) {
            let name = mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
            // CALL-TARGET ROUND 2 — a FORMAT macro's holes over a parameter (`format!("{}", x)`, `{x:?}`), or over a shape
            // holding one (`{:?}` of `vec![x]`): the hole's own `std::fmt` trait, run on the parameter's impl.
            if is_format_macro(&name) {
                if let Ok(args) = mac.parse_body_with(
                    syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
                ) {
                    let exprs: Vec<&syn::Expr> = args.iter().collect();
                    if let Some(fp) = exprs.iter().position(|e| matches!(e, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(_), .. }))) {
                        if let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(ls), .. }) = exprs[fp] {
                            let pos: Vec<&syn::Expr> =
                                exprs[fp + 1..].iter().copied().filter(|e| !matches!(e, syn::Expr::Assign(_))).collect();
                            let mut next = 0usize;
                            for h in parse_format_holes(&ls.value()) {
                                let target: Option<&syn::Expr> = match h.arg {
                                    FmtArg::Implicit => {
                                        next += 1;
                                        pos.get(next - 1).copied()
                                    }
                                    FmtArg::Index(i) => pos.get(i).copied(),
                                    FmtArg::Named(ref n) => {
                                        match exprs[fp + 1..].iter().find_map(|e| named_arg_value(e, n)) {
                                            Some(v) => Some(v),
                                            None => {
                                                if self.plain(n) {
                                                    self.hit(n, h.trait_leaf, "fmt");
                                                }
                                                None
                                            }
                                        }
                                    }
                                };
                                let Some(t) = target else { continue };
                                if let Some(n) = operand(t) {
                                    if self.plain(&n) {
                                        self.hit(&n, h.trait_leaf, "fmt");
                                        continue;
                                    }
                                }
                                if let Some(sh) = self.shape_of(t) {
                                    for eh in crate::std_bounds::impl_hooks(h.trait_leaf, &sh.0).unwrap_or_default() {
                                        for p in &sh.1 {
                                            self.hit(p, eh.trait_leaf, eh.member);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if matches!(name.as_str(), "write" | "writeln") {
                if let Ok(args) = mac.parse_body_with(
                    syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
                ) {
                    if let Some(n) = args.first().and_then(operand) {
                        if self.plain(&n) {
                            self.hit(&n, "Write", "write");
                            self.hit(&n, "Write", "write_str");
                        }
                    }
                }
            }
            syn::visit::visit_macro(self, mac);
        }
        fn visit_expr_await(&mut self, a: &'x syn::ExprAwait) {
            if let Some(n) = operand(&a.base) {
                if self.plain(&n) {
                    self.hit(&n, "Future", "poll");
                }
            }
            syn::visit::visit_expr_await(self, a);
        }
        fn visit_pat_ident(&mut self, p: &'x syn::PatIdent) {
            self.rebound.insert(p.ident.to_string());
            syn::visit::visit_pat_ident(self, p);
        }
        fn visit_item_fn(&mut self, _: &'x syn::ItemFn) {}
        fn visit_item_impl(&mut self, _: &'x syn::ItemImpl) {}
        fn visit_item_mod(&mut self, _: &'x syn::ItemMod) {}
    }
    let mut v = V {
        params: &params,
        pshape: &pshape,
        lshape: HashMap::new(),
        alias: HashMap::new(),
        self_leaf,
        rebound: Default::default(),
        hits: Vec::new(),
    };
    syn::visit::Visit::visit_block(&mut v, block);
    let mut out: Vec<String> = v
        .hits
        .into_iter()
        .filter(|(n, _, _, _)| !v.rebound.contains(n))
        .map(|(n, tr, m, written)| {
            let (pos, elem) = params[&n];
            // SOUNDNESS R1320 — a std requirement read off a method NAME (`t.flush()` → `Write/flush`) carries the
            // parameter's written bounds when none of them is that std trait, so the caller can tell `T: Flush2`'s own
            // `flush` (a crate-local trait declaring the member) from `Write::flush`: `/flush:Flush2`.
            let tail = match (written, pbounds.get(&n)) {
                (Some(w), Some(bs)) if !elem && !bs.iter().any(|b| b == &tr) => format!("/{w}:{}", bs.join("+")),
                _ => String::new(),
            };
            format!("{pos}{}/{tr}/{m}/{}{tail}", if elem { "e" } else { "" }, u8::from(recv))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// SOUNDNESS R1129 — `model::param_opaque_key`'s positions for `sig` (see there).
pub(crate) fn opaque_param_positions(sig: &syn::Signature) -> Vec<usize> {
    fn idents_in(t: &syn::Type, out: &mut Vec<String>) {
        struct I<'o>(&'o mut Vec<String>);
        impl<'x> syn::visit::Visit<'x> for I<'_> {
            fn visit_ident(&mut self, i: &'x syn::Ident) {
                self.0.push(i.to_string());
            }
        }
        syn::visit::Visit::visit_type(&mut I(out), t);
    }
    let gens: std::collections::HashSet<String> = sig
        .generics
        .params
        .iter()
        .filter_map(|g| match g {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            _ => None,
        })
        .collect();
    let tys: Vec<&syn::Type> = sig
        .inputs
        .iter()
        .filter_map(|i| match i {
            syn::FnArg::Typed(pt) => Some(&*pt.ty),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for (i, ty) in tys.iter().enumerate() {
        let opaque_name: Option<String> = match ty {
            syn::Type::ImplTrait(_) => Some(String::new()),
            syn::Type::Path(p) if p.qself.is_none() => {
                p.path.get_ident().map(|id| id.to_string()).filter(|n| gens.contains(n))
            }
            _ => None,
        };
        let Some(name) = opaque_name else { continue };
        if !name.is_empty() {
            let mut elsewhere = Vec::new();
            for (j, t) in tys.iter().enumerate() {
                if j != i {
                    idents_in(t, &mut elsewhere);
                }
            }
            if let syn::ReturnType::Type(_, r) = &sig.output {
                idents_in(r, &mut elsewhere);
            }
            if elsewhere.contains(&name) {
                continue;
            }
        } else if let syn::ReturnType::Type(_, r) = &sig.output {
            // An `impl Trait` argument can still be returned when the return is itself opaque/generic.
            if matches!(&**r, syn::Type::ImplTrait(_)) {
                continue;
            }
        }
        out.push(i);
    }
    out
}

/// SOUNDNESS R1129 — the argument positions of `c` whose callee parameter is opaque (`opaque_param_positions`),
/// for a callee provably this crate's free fn (bare, not imported, not a local binding; or a `crate::` path).
fn opaque_call_positions(
    c: &syn::ExprCall,
    uses: &HashMap<String, String>,
    returns: &ReturnIndex,
    shadow: &std::collections::HashSet<String>,
) -> Vec<usize> {
    let syn::Expr::Path(p) = &*c.func else { return Vec::new() };
    if p.qself.is_some() {
        return Vec::new();
    }
    let written = path_to_string(&p.path);
    let expanded = expand(&written, uses);
    let bare = !written.contains("::") && !uses.contains_key(&written) && !shadow.contains(&written);
    let local = bare
        || expanded.starts_with("crate::")
        || ["crate::", "self::", "super::"].iter().any(|h| written.starts_with(h));
    if !local {
        return Vec::new();
    }
    let leaf = written.rsplit("::").next().unwrap_or(&written);
    match returns.get(&crate::model::param_opaque_key(leaf)) {
        Some(v) => v.split(',').filter_map(|x| x.parse().ok()).filter(|i| *i < c.args.len()).collect(),
        None => Vec::new(),
    }
}

/// SOUNDNESS R1123 — `model::ret_owned_key`'s encoding of the drop-relevant leaves a value of type `ty` OWNS
/// (`owned_value_leaves`), per tuple position for a top-level tuple. A generic parameter (`generics`) names no
/// type and is dropped; `Self` is the enclosing impl's type. Any shared-ownership / interior-mutability type
/// anywhere in `ty` makes the answer `""` — `Rc<G>` discarded runs `G::drop` only on the last reference.
pub(crate) fn owned_result_encoding(
    ty: &syn::Type,
    uses: &HashMap<String, String>,
    generics: &std::collections::HashSet<String>,
    self_ty: Option<&str>,
) -> String {
    if type_mentions_shared_owner(ty) || type_borrows(ty) {
        return String::new();
    }
    // An ASSOCIATED-TYPE projection (`L::Handle`, `Self::Item`, `<T as Tr>::Out`) names no type this scan can
    // see — its last segment is a leaf COLLISION waiting to happen (tokio's `LinkedList::remove` ->
    // `Option<L::Handle>` read as the runtime's `Handle`). No claim.
    struct Proj<'g>(&'g std::collections::HashSet<String>, bool);
    impl<'x> syn::visit::Visit<'x> for Proj<'_> {
        fn visit_type_path(&mut self, p: &'x syn::TypePath) {
            let first = p.path.segments.first().map(|s| s.ident.to_string()).unwrap_or_default();
            if p.qself.is_some() || (p.path.segments.len() > 1 && (first == "Self" || self.0.contains(&first))) {
                self.1 = true;
            }
            syn::visit::visit_type_path(self, p);
        }
    }
    let mut pj = Proj(generics, false);
    syn::visit::Visit::visit_type(&mut pj, ty);
    if pj.1 {
        return String::new();
    }
    let leaves_of = |t: &syn::Type| -> Vec<String> {
        let mut v: Vec<String> = owned_value_leaves(t, uses)
            .into_iter()
            .map(|l| l.rsplit("::").next().unwrap_or(&l).to_string())
            .filter_map(|l| if l == "Self" { self_ty.map(|s| s.rsplit("::").next().unwrap_or(s).to_string()) } else { Some(l) })
            .filter(|l| !generics.contains(l))
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let mut t = ty;
    while let syn::Type::Paren(p) = t {
        t = &p.elem;
    }
    let enc = match t {
        syn::Type::Tuple(tt) if !tt.elems.is_empty() => {
            let pos: Vec<String> = tt.elems.iter().map(|e| leaves_of(e).join(",")).collect();
            if pos.iter().all(|p| p.is_empty()) { String::new() } else { format!("T{}", pos.join("|")) }
        }
        _ => {
            let v = leaves_of(t);
            if v.is_empty() { String::new() } else { format!("V{}", v.join(",")) }
        }
    };
    enc
}

/// Decode `owned_result_encoding`: `(is_tuple, per-position leaves)`; a non-tuple is one position.
pub(crate) fn decode_owned_result(enc: &str) -> Option<(bool, Vec<Vec<String>>)> {
    let split = |s: &str| -> Vec<String> { s.split(',').filter(|x| !x.is_empty()).map(str::to_string).collect() };
    if let Some(r) = enc.strip_prefix('T') {
        return Some((true, r.split('|').map(split).collect()));
    }
    enc.strip_prefix('V').map(|r| (false, vec![split(r)]))
}

/// SOUNDNESS R1123/R1124 — `released_let_bindings_full`: the `let` bindings whose value provably DIES in this body because nothing ever
/// takes it: `let NAME = ..` / `let NAME: T = ..` (by value, no sub-pattern), NAME bound exactly once in the
/// whole body (no parameter, pattern, closure parameter or other `let` shares it), never named inside macro
/// tokens, and every mention a SHARED borrow `&NAME`, std's `drop(NAME)`, or a field read `NAME.f` (the
/// members read are returned, for the collector to judge against the value's type — a field read of a
/// type with its own `impl Drop` cannot move out, E0509; a tuple position with no owned leaves moves out
/// nothing drop-relevant). Keyed by the `syn::Local`'s address. `&mut NAME` is a consumption here
/// (`mem::take`), unlike `param_never_consumed`.
///
/// SOUNDNESS R1123 — the second map is the TUPLE-pattern lets (`let (_h, n) = mk_pair();`): per
/// position, `Some(fields)` when that position is `_` (dropped at the end of the statement) or an identifier
/// the body never consumes (same test as above), `None` when the position is anything else. Keyed by the
/// `syn::Local`'s address.
#[allow(clippy::type_complexity)]
pub(crate) fn released_let_bindings_full(
    sig: &syn::Signature,
    block: &syn::Block,
) -> (HashMap<usize, Vec<String>>, HashMap<usize, Vec<Option<Vec<String>>>>) {
    struct Binds(HashMap<String, usize>, Vec<(usize, String)>, bool, Vec<(usize, Vec<Option<String>>)>);
    impl<'x> syn::visit::Visit<'x> for Binds {
        fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
            *self.0.entry(i.ident.to_string()).or_insert(0) += 1;
            syn::visit::visit_pat_ident(self, i);
        }
        fn visit_local(&mut self, l: &'x syn::Local) {
            let id = match &l.pat {
                syn::Pat::Ident(pi) => Some(pi),
                syn::Pat::Type(pt) => match &*pt.pat {
                    syn::Pat::Ident(pi) => Some(pi),
                    _ => None,
                },
                _ => None,
            };
            if let (Some(pi), Some(_)) = (id, &l.init) {
                if pi.by_ref.is_none() && pi.subpat.is_none() && l.init.as_ref().is_some_and(|i| i.diverge.is_none()) {
                    self.1.push((l as *const syn::Local as usize, pi.ident.to_string()));
                }
            }
            if let (syn::Pat::Tuple(t), Some(init)) = (&l.pat, &l.init) {
                if init.diverge.is_none() {
                    let pos: Vec<Option<String>> = t
                        .elems
                        .iter()
                        .map(|p| match p {
                            syn::Pat::Wild(_) => Some(String::new()),
                            syn::Pat::Ident(pi) if pi.by_ref.is_none() && pi.subpat.is_none() => Some(pi.ident.to_string()),
                            _ => None,
                        })
                        .collect();
                    self.3.push((l as *const syn::Local as usize, pos));
                }
            }
            syn::visit::visit_local(self, l);
        }
        // A nested fn item is a different body.
        fn visit_item_fn(&mut self, _: &'x syn::ItemFn) {
            self.2 = true;
        }
    }
    let mut b = Binds(HashMap::new(), Vec::new(), false, Vec::new());
    for i in &sig.inputs {
        if let syn::FnArg::Typed(pt) = i {
            syn::visit::Visit::visit_pat(&mut b, &pt.pat);
        }
    }
    syn::visit::Visit::visit_block(&mut b, block);
    let mut out = HashMap::new();
    let mut tuples = HashMap::new();
    if b.2 {
        return (out, tuples); // a body-local fn item: its names are a different scope; refuse the whole body.
    }
    let unconsumed = |name: &str| -> Option<Vec<String>> {
        if b.0.get(name).copied() != Some(1) {
            return None;
        }
        never_consumed_fields(name, block)
    };
    for (addr, pos) in &b.3 {
        let v: Vec<Option<Vec<String>>> = pos
            .iter()
            .map(|p| match p.as_deref() {
                Some("") => Some(Vec::new()),
                Some(n) => unconsumed(n),
                None => None,
            })
            .collect();
        tuples.insert(*addr, v);
    }
    for (addr, name) in b.1 {
        if let Some(f) = unconsumed(&name) {
            out.insert(addr, f);
        }
    }
    (out, tuples)
}

/// SOUNDNESS R1123/R1124 — `Some(field members read)` when every mention of `name` in `block` is a shared
/// borrow, std's `drop`, or a field read; `None` on any other mention (a move, `&mut`, a method receiver, a
/// macro naming it).
fn never_consumed_fields(name: &str, block: &syn::Block) -> Option<Vec<String>> {
    {
        struct V<'n> {
            name: &'n str,
            ok: bool,
            fields: Vec<String>,
        }
        impl<'x> syn::visit::Visit<'x> for V<'_> {
            fn visit_expr(&mut self, e: &'x syn::Expr) {
                let is_name = |x: &syn::Expr| matches!(x, syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident(self.name));
                match e {
                    syn::Expr::Reference(r) if r.mutability.is_none() && is_name(&r.expr) => return,
                    syn::Expr::Field(f) if is_name(&f.base) => {
                        self.fields.push(match &f.member {
                            syn::Member::Named(i) => i.to_string(),
                            syn::Member::Unnamed(i) => i.index.to_string(),
                        });
                        return;
                    }
                    syn::Expr::Call(c) if c.args.len() == 1 && is_name(&c.args[0]) => {
                        if let syn::Expr::Path(f) = &*c.func {
                            let w = path_to_string(&f.path);
                            if matches!(w.as_str(), "drop" | "std::mem::drop" | "core::mem::drop" | "mem::drop") {
                                return;
                            }
                        }
                    }
                    _ if is_name(e) => {
                        self.ok = false;
                        return;
                    }
                    _ => {}
                }
                syn::visit::visit_expr(self, e);
            }
            fn visit_macro(&mut self, m: &'x syn::Macro) {
                fn mentions(ts: proc_macro2::TokenStream, n: &str) -> bool {
                    ts.into_iter().any(|t| match t {
                        proc_macro2::TokenTree::Ident(i) => i == n,
                        proc_macro2::TokenTree::Group(g) => mentions(g.stream(), n),
                        _ => false,
                    })
                }
                if mentions(m.tokens.clone(), self.name) {
                    self.ok = false;
                }
            }
        }
        let mut v = V { name, ok: true, fields: Vec::new() };
        syn::visit::Visit::visit_block(&mut v, block);
        if v.ok {
            v.fields.sort();
            v.fields.dedup();
            return Some(v.fields);
        }
    }
    None
}

/// SOUNDNESS R1121 — whether the body never CONSUMES parameter `name`: every mention of it is the operand
/// of a borrow (`&o`, `&mut o`) or the argument of std's `drop`, the body binds no other entity of that
/// name (a pattern, closure parameter or `let`), and no macro names it. An unused `_o` qualifies.
/// SOUNDNESS R1129 (closure half) — the leaves a CLOSURE's typed by-value parameter releases when its body
/// never consumes it (`|_h: H| {}`): the same test `owned_drop_params` applies to a fn parameter. The
/// collector walks a closure body lexically into its enclosing fn, so the charge lands there, exactly as
/// every other effect in that body does.
pub(crate) fn closure_param_releases(c: &syn::ExprClosure, uses: &HashMap<String, String>) -> Vec<String> {
    let body = syn::Block {
        brace_token: Default::default(),
        stmts: vec![syn::Stmt::Expr((*c.body).clone(), None)],
    };
    let mut out = Vec::new();
    for input in &c.inputs {
        let syn::Pat::Type(pt) = input else { continue };
        let Some(name) = single_pat_ident(&pt.pat) else { continue };
        if type_borrows(&pt.ty) || !param_never_consumed(&name, &body) {
            continue;
        }
        let mut leaves = owned_value_leaves(&pt.ty, uses);
        if let Some((t, false)) = type_path_b(&pt.ty, uses) {
            leaves.push(t);
        }
        for t in leaves {
            out.push(t.rsplit("::").next().unwrap_or(&t).to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// SOUNDNESS R2193 (drop-glue S0) — `param_never_consumed`, plus a TOP-LEVEL `let x = name;` / `let _ = name;` in the fn's own
/// block: the value moves into a local (or stays put) and dies at the same scope end, so the destructor still runs in this
/// frame, provided `x` is itself never consumed. Only the body's own statements count: a `let` inside a closure or a nested
/// block is visited as a mention, which is a consumption (the closure may be stored). A same-name rebinding, a typed or
/// destructuring pattern, and `let .. else` are all left to the base test, which reads them as consumed: the direction that
/// can cost an edge (the hedge stands instead), never charge a frame that does not run the destructor.
pub(crate) fn opaque_param_released_here(name: &str, block: &syn::Block) -> bool {
    let is_name = |x: &syn::Expr| matches!(x, syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident(name));
    let mut rest: Vec<syn::Stmt> = Vec::new();
    let mut renames: Vec<String> = Vec::new();
    for st in &block.stmts {
        if let syn::Stmt::Local(l) = st {
            if l.init.as_ref().is_some_and(|i| i.diverge.is_none() && is_name(&i.expr)) {
                match &l.pat {
                    syn::Pat::Ident(pi) if pi.by_ref.is_none() && pi.subpat.is_none() && pi.ident != name => {
                        renames.push(pi.ident.to_string());
                        continue;
                    }
                    syn::Pat::Wild(_) => continue,
                    _ => {}
                }
            }
        }
        rest.push(st.clone());
    }
    if rest.len() == block.stmts.len() {
        return param_never_consumed(name, block);
    }
    let b2 = syn::Block { brace_token: block.brace_token, stmts: rest };
    param_never_consumed(name, &b2) && renames.iter().all(|r| param_never_consumed(r, &b2))
}

pub(crate) fn param_never_consumed(name: &str, block: &syn::Block) -> bool {
    struct V<'n> {
        name: &'n str,
        ok: bool,
    }
    impl<'x> syn::visit::Visit<'x> for V<'_> {
        fn visit_expr(&mut self, e: &'x syn::Expr) {
            let is_name = |x: &syn::Expr| matches!(x, syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident(self.name));
            match e {
                syn::Expr::Reference(r) if is_name(&r.expr) => return,
                syn::Expr::Call(c) if c.args.len() == 1 && is_name(&c.args[0]) => {
                    if let syn::Expr::Path(f) = &*c.func {
                        let w = path_to_string(&f.path);
                        if matches!(w.as_str(), "drop" | "std::mem::drop" | "core::mem::drop" | "mem::drop") {
                            return;
                        }
                    }
                }
                _ if is_name(e) => {
                    self.ok = false;
                    return;
                }
                _ => {}
            }
            syn::visit::visit_expr(self, e);
        }
        fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
            if i.ident == self.name {
                self.ok = false;
            }
            syn::visit::visit_pat_ident(self, i);
        }
        fn visit_macro(&mut self, m: &'x syn::Macro) {
            fn mentions(ts: proc_macro2::TokenStream, n: &str) -> bool {
                ts.into_iter().any(|t| match t {
                    proc_macro2::TokenTree::Ident(i) => i == n,
                    proc_macro2::TokenTree::Group(g) => mentions(g.stream(), n),
                    _ => false,
                })
            }
            if mentions(m.tokens.clone(), self.name) {
                self.ok = false;
            }
        }
    }
    let mut v = V { name, ok: true };
    syn::visit::Visit::visit_block(&mut v, block);
    v.ok
}

/// PARAMETER-OWNED DROP — a mechanism construction-keying cannot reach BY DEFINITION. `fn take(g:
/// Guard) {}` runs `Guard::drop` inside `take` (proven by executing the destructor against call/return
/// markers), and the scan never saw the value built, so it read `take` PURE in every spelling.
///
/// Returns the type LEAVES released here: a BY-VALUE parameter (or a by-value `self`) whose type is
/// drop-relevant and whose NAME does not escape the body. A `&T`/`&mut T`/`*const T` parameter is
/// BORROWED and must never be charged — that is the fabrication this rule is one keystroke away from,
/// and it is the same distinction the `!c.method` guard makes on the construction side.
///
/// The escape half is deliberately generous: `fn finish(self) -> Vec<u8> { self.inner.finish() }`
/// mentions `self` in the tail, so nothing is charged even though `self` really does die there. That
/// over-skips a consuming method that derives its result from `self` — the direction that cannot
/// fabricate, and the one where a wrong answer is a miss rather than a false claim about someone
/// else's frame.
pub(crate) fn owned_drop_params(
    sig: &syn::Signature,
    self_ty: Option<&str>,
    uses: &HashMap<String, String>,
    escaping_names: &std::collections::HashSet<String>,
    // SOUNDNESS R1121 — the body, read only for `param_never_consumed`.
    block: &syn::Block,
) -> Vec<(String, Option<String>)> {
    // SOUNDNESS R1253 — each leaf beside the parameter's declared type path where the source spells one (the
    // direct by-value type; `None` for `self` and for a leaf reached through a wrapper), so a twin leaf's
    // destructor can be picked by type rather than refused.
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let leaf_of = |t: String| t.rsplit("::").next().unwrap_or(&t).to_string();
    for input in &sig.inputs {
        match input {
            // `self` / `mut self` — by VALUE. `&self`/`&mut self` carry a `reference`, and consume
            // nothing.
            // `self` / `mut self` / `self: Box<Self>` — by VALUE. NOT `&self`, and NOT an ARBITRARY
            // self type that borrows: `self: Pin<&mut Self>` parses as a `Receiver` whose `reference`
            // is `None` (the `&` is inside the `Pin`, not on the binder), so the obvious
            // `r.reference.is_none()` reads every `poll_read`/`poll_flush`/`poll_shutdown` in the
            // ecosystem as consuming its receiver. Measured on tokio: seven drop types charged to
            // `net::unix::pipe::Sender::poll_flush`, whose entire body is `Poll::Ready(Ok(()))`.
            // The test is therefore "the declared self type contains no reference anywhere", which
            // keeps `Box<Self>`/`Pin<Box<Self>>` (genuinely consuming) and rejects the borrowing ones.
            syn::FnArg::Receiver(r)
                if r.reference.is_none() && !type_borrows(&r.ty) =>
            {
                // §6d S2 — the NAME half of the same escape gate. Under charge-at-construction a
                // by-value receiver is charged whatever its name does, which is the whole point:
                // `escapes.names` is the site-free twin of `escaping_ctors` and it is keyed on a bare
                // identifier with no scope (R323/R305), so two bindings of one name are one key.
                if escaping_names.contains("self") && !crate::collector::charge_at_construction() {
                    continue;
                }
                if escaping_names.contains("self") && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("S2SELF {}", self_ty.unwrap_or("?"));
                }
                if let Some(t) = self_ty {
                    out.push((leaf_of(t.to_string()), None));
                }
            }
            syn::FnArg::Typed(pt) => {
                // SOUNDNESS R718, THE OWNED-WITH-A-BORROW HALF, on the PARAMETER side: the question is
                // whether the leaf charged below — `type_path`'s — is reached through a reference, so it
                // is asked along THAT walk (`type_path_b`) and not of the whole type. `type_borrows`
                // read `t: TempFile<&Path>` as borrowed and the by-value `TempFile`, whose `Drop` really
                // runs here (EXECUTED: 1 drop, the file removed), was ABSENT from `functions[]` on every
                // build since R168. The RECEIVER arm above keeps `type_borrows` deliberately: there the
                // charged leaf is `self_ty`, not the declared type, and `self: Pin<&mut Self>` is exactly
                // the `&`-inside-a-generic case where the whole-type test is the right one.
                let direct = type_path_b(&pt.ty, uses);
                // SOUNDNESS R1121 — the leaves a wrapper owns (`owned_value_leaves`), ADDED beside
                // `type_path`'s own leaf, which is pushed exactly as before. The first cut replaced the
                // direct leaf with the walk and REMOVED 307 rows (io-lifetimes' `OwnedFd` leaf behind a
                // std-rooted `use`, tokio `push_orphan`): this change is additive by construction.
                let wrapped: Vec<String> = owned_value_leaves(&pt.ty, uses)
                    .into_iter()
                    .map(leaf_of)
                    .filter(|t| direct.as_ref().is_none_or(|(d, b)| *b || leaf_of(d.clone()) != *t))
                    .collect();
                let direct = direct.filter(|(_, b)| !b).map(|(t, _)| t);
                if direct.is_none() && wrapped.is_empty() {
                    continue;
                }
                if let Some(t) = &direct {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") && type_borrows(&pt.ty) {
                        eprintln!("R718OWNP {t}"); // §E1 REACH COUNTER — the changed branch only
                    }
                }
                let Some(name) = single_pat_ident(&pt.pat) else { continue };
                if escaping_names.contains(&name) && !crate::collector::charge_at_construction() {
                    continue;
                }
                if escaping_names.contains(&name) && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("S2PARAM {name}");
                }
                if let Some(t) = direct {
                    out.push((leaf_of(t.clone()), Some(t)));
                }
                // SOUNDNESS R1121 — a leaf reached THROUGH a wrapper is charged only when the body never
                // CONSUMES the parameter. Unlike a bare `Drop` type (which cannot be destructured, E0509),
                // a wrapper hands its contents out by pattern (`if let Some(h) = o`, `let (h, _) = p`),
                // by `?`, and by consuming methods (`o.unwrap()`, `v.into_iter()`), and the escape model
                // tracks NAMES, not what a pattern moves out of them — measured: eight GT-0 consumers
                // (`o.unwrap()`, `match o`, `o?`, `o.map(..)`, `v.into_iter()`, a destructuring `let`, ..)
                // were charged by the unguarded first cut. The denylist direction: any use other than a
                // borrow or std's `drop` keeps today's answer, which is silence.
                if !wrapped.is_empty() && param_never_consumed(&name, block) {
                    for t in wrapped {
                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                            eprintln!("R1121WRAP {t}"); // §E1 REACH COUNTER — a leaf only the unwrapping finds
                        }
                        out.push((t, None));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// SOUNDNESS R187 — one `?` early exit: its position in the body walk, and whether it sits inside a
/// CLOSURE (in which case it exits the closure, not this function, and the loop rewrite leaves it alone).
/// SOUNDNESS R194 — plus the leaves this `?`'s OWN OPERAND constructs off its value spine, which a
/// position alone cannot express: they are built BEFORE the `?` runs and numbered AFTER it.
struct TryExit {
    seq: usize,
    /// SOUNDNESS R709 — the pre-order position this `?` was WALKED at, never rewritten. `seq` is moved
    /// to the enclosing loop's last position by R187 so that it vetoes everything that loop body builds;
    /// that rewrite is right for the question R187 asks ("is this leaf live when the `?` runs again?")
    /// and INVERTS for the question R709 asks ("had this escape ROUTE already run when the `?` fired?"),
    /// because moving the `?` later makes a route inside the same loop look like it came first. Within
    /// one iteration the lexical order is the evaluation order, so the route comparison reads this.
    src_seq: usize,
    in_closure: bool,
    /// SOUNDNESS R198 — `Some(q)` when this `?` sits DIRECTLY in the body of a closure handed to an
    /// ACCUMULATING iterator method (`ACCUMULATING_COMBINATORS`), `q` being that closure's escape-route
    /// position. Such a closure is a loop body whose previous output is its next input, so its `?` vetoes
    /// what the closure itself built on an earlier invocation — R187's rule, one HOF over. See the route
    /// filter in `escaping_ctor_full` and the rewrite in `walk_expr`.
    fold_route: Option<usize>,
    /// R194 — type leaves constructed inside this `?`'s operand at a position that is NOT on the
    /// operand's value spine. Evaluating the operand ran them, so they are live when this `?` takes
    /// its error exit, whatever their pre-order number says.
    interior: std::collections::HashSet<String>,
}

struct EscapeSites<'a> {
    uses: &'a HashMap<String, String>,
    fields: &'a FieldIndex,
    returns: &'a ReturnIndex,
    /// SOUNDNESS R172 — every construction site in the body, by type leaf, each identified by the
    /// ADDRESS of its `syn::Expr`. Collected from the SAME walk that finds the escape sites, so the
    /// two halves cannot disagree about what counts as a construction.
    ctor_sites: HashMap<String, Vec<SiteId>>,
    /// SOUNDNESS R189 — each site's own PRE-ORDER POSITION, which is what makes the binding-mediated
    /// site intersection positional. Exactly `first_ctor_seq`'s question asked per SITE instead of per
    /// LEAF: a construction has not happened yet at an exit that precedes it, so that exit cannot drop
    /// it and must not veto its escape. A site missing from this table counts as position 0 — live from
    /// the start, the same default R173 takes for a leaf it cannot place, and the CHARGING direction.
    site_seq: HashMap<SiteId, usize>,
    /// R172 — CALLEE positions, which are NOT construction sites. `MemBio(bio)` is a construction; the
    /// `MemBio` inside it is the callee PATH of that same call, and reading it as a second site of the
    /// same leaf is fatal, because `mark_escape` descends only VALUE children (`for_each_value_child`
    /// gives a `Call` its ARGS, never its `func`) and so can never mark it escaping. The leaf then has
    /// a site that never escapes and is charged for a value it hands straight back to its caller —
    /// measured as three fabrications on the first corpus A/B (openssl `MemBio::from_ptr`,
    /// tokio-postgres `Socket::new_tcp`/`SqlState::from_code`), all of them ABSENT on published 0.34.0.
    skip_sites: std::collections::HashSet<usize>,
    /// SOUNDNESS R198/R209(b) — addresses of closure expressions that are the initialiser of a
    /// `let NAME = |…| …`. The `Expr::Closure` arm below pushes a closure's body onto `escapes`
    /// unconditionally, which is right for an INLINE closure (an argument, a tail) whose value this
    /// scope hands away and cannot follow — but wrong for one bound to a name here, where whether the
    /// body's constructions outlive the frame is decided by what happens to that NAME. Recorded before
    /// the initialiser is walked so the arm can tell the two apart, and only for a SINGLE-IDENT binder:
    /// a destructuring binder never enters `lets`, so the fixpoint below could never reach it and the
    /// unconditional push stays its only correct treatment.
    let_bound_closures: HashMap<usize, String>,
    /// `(name, closure body)` for each `let NAME = |…| …` whose body was NOT pushed onto `escapes`
    /// during the walk. The decision needs counts that only exist once the whole body has been walked,
    /// so it is deferred to `escape_sites` and applied there.
    pending_closure_escapes: Vec<(String, Option<usize>, &'a syn::Expr, usize)>,
    /// SOUNDNESS R323 — LEXICAL BINDING IDENTITY for single-ident `let`s. A stack of scopes (one per
    /// block) mapping a name to the id of the `let` that bound it; a use resolves to the innermost. The
    /// per-binding twins of `path_uses`/`discarded_calls`/`macro_idents` count only what resolves to one
    /// binding, so a shadowed or sibling-scope `let` of the same name is a different entity.
    bind_scopes: Vec<HashMap<String, usize>>,
    next_bind: usize,
    bind_uses: HashMap<usize, usize>,
    bind_disc: HashMap<usize, usize>,
    bind_macro: std::collections::HashSet<usize>,
    /// The closure expression (by address) a single-ident `let` initialises, and that `let`'s id.
    closure_bind: HashMap<usize, usize>,
    /// Names bound by any binder the scope stack does NOT model — a destructuring `let`, a `match`/`if
    /// let`/`while let`/`for` pattern, a closure parameter, a body-local `fn`. A name in here makes the
    /// per-binding answer untrustworthy, so R323's test refuses it.
    pat_bound_names: std::collections::HashSet<String>,
    /// SOUNDNESS R198 — closure arguments (by address) of an accumulating combinator call, and the stack of
    /// such closures being walked: (escape-route position, `closure_depth` outside the closure).
    fold_closures: std::collections::HashSet<usize>,
    fold_stack: Vec<(usize, usize)>,
    /// SOUNDNESS R198 (collect arm) — `.collect()` calls (by address) whose target type is written as a
    /// `Result`/`Option` somewhere other than a turbofish (a `let` annotation, the fn's return type), and
    /// the inline closures upstream of any short-circuiting `collect` (see `short_circuit_target`).
    short_collects: std::collections::HashSet<usize>,
    maydrop_closures: std::collections::HashSet<usize>,
    ret_short: bool,
    /// SOUNDNESS R200 (caller half) — see `MacroLens::shadow`. Filled before the walk.
    call_shadow: std::collections::HashSet<String>,
    /// Every single-ident `Expr::Path` occurrence, counted.
    path_uses: HashMap<String, usize>,
    /// How many times each name is BOUND in this body — every `let NAME = …` and every body-local
    /// `fn NAME`. SOUNDNESS R304: `path_uses` is keyed on a bare identifier with no scope, so a
    /// DIFFERENT entity's discarded call satisfied the test for a closure that never runs
    /// (`let cb: fn() -> u32 = tick; cb(); let cb = || H::new();` — executed 0 in-frame drops,
    /// charged). A name bound more than once is not one name, so it is disqualified outright.
    name_bindings: HashMap<String, usize>,
    /// Identifiers appearing anywhere in a macro's token stream. `path_uses` cannot see them, and an
    /// UNSEEN use makes `uses == disc` more likely, which withdraws suppression that should stand.
    macro_idents: std::collections::HashSet<String>,
    /// Occurrences that are the callee of a call whose VALUE IS DISCARDED (`f();`, `let _ = f();`).
    discarded_calls: HashMap<String, usize>,
    /// SOUNDNESS R173 — a pre-order counter over the body, standing in for evaluation order. Only the
    /// ORDER of these numbers is ever read, never their values.
    seq: usize,
    /// R173 — the position of every `?`. Each one is a real early exit, but it can only drop what is
    /// ALREADY LIVE when it is evaluated, so it is a veto with a position rather than a blanket one.
    /// R187 — a `?` inside a LOOP is rewritten to the loop's own last position when the loop closes,
    /// so the pre-order number stops standing in for evaluation order where the two disagree.
    try_exits: Vec<TryExit>,
    /// SOUNDNESS R194 — the `?`s whose OPERAND the walk is currently inside: the index of each one in
    /// `try_exits`, paired with the ADDRESSES of its operand's value spine. A construction reached
    /// while this is non-empty and not on the spine is recorded in that `?`'s `interior`.
    open_tries: Vec<(usize, std::collections::HashSet<usize>)>,
    /// SOUNDNESS R199 — the leaves put into some `?`'s `interior` by the MACRO path rather than by
    /// `note_ctor_site`. Read only by the §E1 counter, so that R194's number stays a count of ITS branch
    /// and this one gets its own. That the two are disjoint is MEASURED, not argued: over the same
    /// 1,504-crate registry corpus `R194OPERAND` fires 2,824 times in 427 crates both before and after
    /// this change, and `R199MACRO` adds 10 hits in 9 crates on top — a leaf counted here would have
    /// been subtracted there.
    macro_interior_leaves: std::collections::HashSet<String>,
    /// SOUNDNESS R203 — the crate-local `macro_rules!` index (R48's `local_macros`), consulted ONLY
    /// while some `?`'s operand is open. A macro whose TEMPLATE constructs is invisible to the token
    /// re-parse above — the tokens are the INVOCATION's, and `mk_h!("a")` carries no construction at
    /// all — so without this the leaf gets no `interior` entry from the operand and, if the same leaf
    /// is also built somewhere AFTER the `?`, it takes that site's `first_ctor_seq` and survives.
    local_macros: &'a HashMap<String, String>,
    /// SOUNDNESS R206 — `macro_rules!` defined INSIDE the body being walked. `decls.rs` indexes
    /// ITEM-level definitions only, so a body-local one is in no index at all; it is a `Stmt::Item`,
    /// which `walk_block` discards. NAME -> arm tokens, filled as the walk passes the definition (a
    /// `macro_rules!` is not usable before its definition, so the walk order is the scope order) and
    /// read ALONGSIDE `local_macros`, never instead of it — see `note_local_macro_template`.
    /// One `EscapeSites` per function body (`decls.rs` calls `escaping_ctor_leaves` per body), so this
    /// cannot leak between functions. It can leak between BLOCKS of one body, which over-charges.
    body_macros: HashMap<String, String>,
    /// R203 — local macros being expanded on this path, the same recursion guard R48 uses.
    macro_expanding: std::collections::HashSet<String>,
    /// R203 — the leaves put into some `?`'s `interior` by a path that could not address-key the
    /// construction at all (a `macro_rules!` template, a statement-only token stream, a NESTED macro).
    /// Read only by the §E1 counter, so `R203OPAQUE` counts ITS branch and not R194's or R199's.
    opaque_interior_leaves: std::collections::HashSet<String>,
    /// R187 — how many CLOSURE bodies enclose the expression being walked. A `?` inside a closure is an
    /// exit of the CLOSURE, not of this function, so the loop rewrite must not move it: leaving it where
    /// R173 put it keeps that (pre-existing, over-charging) treatment exactly as shipped.
    closure_depth: usize,
    /// R173 — the FIRST position at which each type leaf is constructed, and at which each `let` name
    /// is bound. First, not last: a leaf built both before and after a `?` is live at it.
    first_ctor_seq: HashMap<String, usize>,
    first_bind_seq: HashMap<String, usize>,
    /// `return e` operands and the body's tail expression — each one an independent terminal exit of
    /// the function. `None` marks an exit that provably carries nothing out of this scope (a bare
    /// `return;`, or the implicit early-return a `?` can take): a real, present counterexample, not an
    /// absence of information, so it must veto a name/leaf exactly like an exit that visibly drops it.
    /// SOUNDNESS R189 — each exit WITH ITS PRE-ORDER POSITION. The position is read for one question
    /// only: whether a binding-mediated construction site had already been evaluated when this exit
    /// was taken. An exit that precedes the construction has no opinion about it (the value does not
    /// exist yet), which is R173's rule for a `?` applied to an ordinary exit.
    roots: Vec<(usize, Option<&'a syn::Expr>)>,
    /// Escape ROUTES that are not an exit of THIS function at all, so they must never be intersected
    /// against `roots`: a closure's own return value (which flows out through the closure's eventual
    /// invocation, not through this function returning) and the operand of `mem::forget`/
    /// `ManuallyDrop::new` (which flows to suppression, not to a caller). Each is unconditional — exactly
    /// like a field/deref `assigns` entry — so it is applied once per `escape_from_root` call regardless
    /// of which root that call was seeded from, which is what lets it survive the intersection.
    /// R709 — each route carries its own pre-order POSITION. Surviving the root intersection is not the
    /// same as surviving the `?` filter: a route that lies after a `?` has not run when that `?` takes
    /// its error exit, so it certifies nothing about a value that was already live there.
    escapes: Vec<(usize, &'a syn::Expr)>,
    /// `let NAME = init` — single-ident binders only (a destructuring binder cannot name the value).
    lets: Vec<(String, &'a syn::Expr)>,
    /// SOUNDNESS R1122 — names whose SHARED BORROW (`&name`) cannot carry the named value out of this frame
    /// (see `ref_transparent_names`). Filled once the walk is done; read by `mark_escape`'s `Reference` arm.
    ref_plain: std::collections::HashSet<String>,
    /// `lhs = rhs`; `Some(name)` for a plain local lvalue, `None` for a field/index/deref lvalue.
    /// R709 — each one carries the pre-order position of the assignment, read only for the `None`
    /// (unconditional) half, which is an escape ROUTE and so has a position of its own.
    assigns: Vec<(Option<String>, &'a syn::Expr, usize)>,
    /// `recv.m(args…)` where the receiver is a plain local name.
    method_args: Vec<(String, Vec<&'a syn::Expr>)>,
    /// SOUNDNESS R709 — for each unconditional-route POSITION, the `try_exits` indices whose OPERAND
    /// encloses it. This is R194's trap seen from the other side: `Expr::Try` is numbered at its
    /// PRE-order position, i.e. before its operand is walked, so a route INSIDE that operand gets a
    /// higher number and reads as "after the `?`" — while evaluating the operand is precisely what ran
    /// it. `let h = run_cb_h(|| H::try_new(n, "a"))?;` (async-std's
    /// `spawn_blocking(|| File::create(&p)).await?`, executed: 0 in-frame drops) is the fixture: the
    /// closure IS the `?`'s operand, so the `?` cannot strip its route, and reading the raw pre-order
    /// numbers charged it. A route in the operand has run — or, for a closure the callee never invoked,
    /// built nothing at all — by the time that `?` decides, either way nothing live dies there.
    route_inside: HashMap<usize, std::collections::HashSet<usize>>,
    /// SOUNDNESS R829 — the CONDITIONAL BRANCHES enclosing the expression being walked, as
    /// `(branch node id, arm index)`. An `if` has two arms (the `else` may be absent, which is an arm
    /// that mentions nothing), a `match` one per arm, a `for`/`while` body is arm 0 of two (the loop
    /// may run zero times).
    branch_stack: Vec<(usize, usize)>,
    next_branch: usize,
    branch_arms: HashMap<usize, usize>,
    /// R829 — every bare identifier mentioned anywhere inside each arm (macro tokens included).
    arm_idents: HashMap<(usize, usize), std::collections::HashSet<String>>,
    /// R829 — the branches enclosing a `let` name's FIRST binding.
    name_frames: HashMap<String, Vec<(usize, usize)>>,
    /// R829 — the branches enclosing each escape EDGE, by the address of the edge's value expression
    /// (a `let` initialiser, an assignment's RHS, a method argument, a route operand). Absent = none.
    frames_of: HashMap<usize, Vec<(usize, usize)>>,
    /// SOUNDNESS R201 — `Some(local impl Future types)` when the function's declared return type is
    /// drop-free (`ret_type_drop_free`), else `None` (the old behaviour).
    future_impls: Option<&'a [String]>,
    /// SOUNDNESS R209(b) — `f(..)` calls of a bare ident written at closure depth 0, by name.
    callee_calls: HashMap<String, usize>,
    /// SOUNDNESS R209(b) — see `MacroLens::invoked`.
    invoked_closures: HashMap<String, &'a syn::Expr>,
}

impl<'a> EscapeSites<'a> {
    fn new(
        uses: &'a HashMap<String, String>,
        fields: &'a FieldIndex,
        returns: &'a ReturnIndex,
        local_macros: &'a HashMap<String, String>,
    ) -> Self {
        EscapeSites {
            uses,
            fields,
            returns,
            local_macros,
            body_macros: HashMap::new(),
            macro_expanding: std::collections::HashSet::new(),
            opaque_interior_leaves: std::collections::HashSet::new(),
            ctor_sites: HashMap::new(),
            site_seq: HashMap::new(),
            skip_sites: std::collections::HashSet::new(),
            let_bound_closures: HashMap::new(),
            pending_closure_escapes: Vec::new(),
            path_uses: HashMap::new(),
            name_bindings: HashMap::new(),
            macro_idents: std::collections::HashSet::new(),
            discarded_calls: HashMap::new(),
            bind_scopes: vec![HashMap::new()],
            next_bind: 0,
            bind_uses: HashMap::new(),
            bind_disc: HashMap::new(),
            bind_macro: std::collections::HashSet::new(),
            closure_bind: HashMap::new(),
            pat_bound_names: std::collections::HashSet::new(),
            call_shadow: std::collections::HashSet::new(),
            fold_closures: std::collections::HashSet::new(),
            fold_stack: Vec::new(),
            short_collects: std::collections::HashSet::new(),
            maydrop_closures: std::collections::HashSet::new(),
            ret_short: false,
            seq: 0,
            try_exits: Vec::new(),
            open_tries: Vec::new(),
            macro_interior_leaves: std::collections::HashSet::new(),
            closure_depth: 0,
            first_ctor_seq: HashMap::new(),
            first_bind_seq: HashMap::new(),
            roots: Vec::new(),
            escapes: Vec::new(),
            lets: Vec::new(),
            ref_plain: std::collections::HashSet::new(),
            assigns: Vec::new(),
            method_args: Vec::new(),
            route_inside: HashMap::new(),
            branch_stack: Vec::new(),
            next_branch: 0,
            branch_arms: HashMap::new(),
            arm_idents: HashMap::new(),
            name_frames: HashMap::new(),
            frames_of: HashMap::new(),
            future_impls: None,
            callee_calls: HashMap::new(),
            invoked_closures: HashMap::new(),
        }
    }

    /// SOUNDNESS R209(a) — a `?` INSIDE MACRO TOKENS IS AN EXIT. `walk_expr` is the only place a
    /// `TryExit` was ever recorded and it sees only real `syn::Expr` nodes, so `let g = H::new(); idm!(gen(n)?);
    /// Ok(g)` — and `vec![gen(n)?]`, `println!("{}", gen(n)?)`, `assert!(gen(n)? > 0)` — had NO error exit at
    /// all: `g` read as escaping on the only exit there was, and the drop that EXECUTES when `gen` fails was
    /// silent (`deny Fs` exit 0). Recorded at the MACRO's own pre-order position, which is no later than
    /// any `?` inside it: everything built BEFORE the invocation is live at this exit (charged), and a
    /// construction INSIDE the tokens ahead of the `?` is not placed — an UNDER-veto, the stated residual,
    /// never an over-veto. Its operand spine is not opened (the operand lives in a re-parsed tree whose
    /// addresses the spine cannot hold), so `interior` is empty.
    fn note_macro_try_exit(&mut self, m: &syn::ExprMacro) {
        let lens = MacroLens { local: self.local_macros, body: &self.body_macros, shadow: &self.call_shadow, root_drop_free: false, invoked: None, let_names: None, futs: None, ref_plain: None };
        if !macro_has_exit_try(m, &lens, 0) {
            return;
        }
        if candor_report::env::trace("CANDOR_R209_INSTR") {
            eprintln!("R209MACROTRY"); // §E1 REACH COUNTER, on the ADDED branch only
        }
        // R198 — a macro-borne `?` directly inside an accumulating closure is that closure's loop exit,
        // exactly as a written one is (the same derivation as `walk_expr`'s `Try` arm).
        let fold_route = self.fold_stack.last().filter(|(_, d)| d + 1 == self.closure_depth).map(|(q, _)| *q);
        self.try_exits.push(TryExit {
            seq: self.seq,
            src_seq: self.seq,
            in_closure: self.closure_depth > 0,
            fold_route,
            interior: std::collections::HashSet::new(),
        });
    }

    /// SOUNDNESS R323 — the `let` a bare name resolves to here, innermost scope first.
    fn resolve_bind(&self, n: &str) -> Option<usize> {
        self.bind_scopes.iter().rev().find_map(|m| m.get(n).copied())
    }

    /// SOUNDNESS R323 — every name a pattern binds, into `pat_bound_names` (see its doc).
    fn note_unmodelled_binders(&mut self, p: &syn::Pat) {
        struct V<'b>(&'b mut std::collections::HashSet<String>);
        impl<'x> syn::visit::Visit<'x> for V<'_> {
            fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
                self.0.insert(i.ident.to_string());
                syn::visit::visit_pat_ident(self, i);
            }
        }
        syn::visit::Visit::visit_pat(&mut V(&mut self.pat_bound_names), p);
    }

    /// SOUNDNESS R829 — remember which branches enclose this edge's value expression.
    fn note_frames(&mut self, e: &syn::Expr) {
        if !self.branch_stack.is_empty() {
            self.frames_of.insert(e as *const syn::Expr as usize, self.branch_stack.clone());
        }
    }

    /// SOUNDNESS R829 — does the edge at `addr` carry NAME out on EVERY path that reaches it from the
    /// name's binding? An edge inside a branch the binding is outside of runs only on that branch, so on
    /// a sibling arm that never mentions the name the value is still here when the scope ends, and dies
    /// (`let g = H::new(); if c { v.push(g) }; v` — executed 1 drop with `c == false`, ABSENT). Such an
    /// edge certifies nothing about the name.
    ///
    /// COVERAGE IS GENEROUS, deliberately: a sibling arm that MENTIONS the name in any way (another
    /// store, a call argument, a borrow) is taken as carrying it too, which keeps the shipped
    /// suppression for `if c { a.push(g) } else { b.push(g) }`. That is the old answer, never a new
    /// charge — the denylist direction.
    fn edge_effective(&self, addr: usize, name: &str) -> bool {
        let Some(fr) = self.frames_of.get(&addr) else { return true };
        let bind: &[(usize, usize)] = self.name_frames.get(name).map(|v| v.as_slice()).unwrap_or(&[]);
        for f in fr {
            if bind.contains(f) {
                continue;
            }
            let (node, arm) = *f;
            let n = self.branch_arms.get(&node).copied().unwrap_or(2);
            for a in (0..n).filter(|a| *a != arm) {
                if !self.arm_idents.get(&(node, a)).is_some_and(|s| s.contains(name)) {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R829BRANCH {name}"); // §E1 REACH COUNTER — the withdrawn certification
                    }
                    return false;
                }
            }
        }
        true
    }

    /// R829 — one arm of a conditional, walked inside its frame.
    fn walk_arm_expr(&mut self, node: usize, arm: usize, e: &'a syn::Expr) {
        self.branch_stack.push((node, arm));
        self.walk_expr(e);
        self.branch_stack.pop();
    }
    fn walk_arm_block(&mut self, node: usize, arm: usize, b: &'a syn::Block) {
        self.branch_stack.push((node, arm));
        self.walk_block(b, false);
        self.branch_stack.pop();
    }

    /// R709 — record that any unconditional route at the CURRENT position sits inside the operand of
    /// every `?` the walk still has open. Called at each route push site.
    fn note_route_position(&mut self) {
        let open: std::collections::HashSet<usize> = self.open_tries.iter().map(|(i, _)| *i).collect();
        self.route_inside.entry(self.seq).or_default().extend(open);
    }

    /// R172 — record this expression if it is a construction. Called on EVERY expression the walk
    /// reaches, which is a superset of what `mark_escape` can reach from a root (that one descends
    /// only value positions; this one descends every child), so a site the escape walk finds is
    /// always in this table.
    fn note_ctor_site(&mut self, e: &'a syn::Expr) {
        if self.skip_sites.contains(&(e as *const syn::Expr as usize)) {
            return; // a callee path — see `skip_sites`
        }
        if let Some(l) = ctor_leaf_of_expr(e, self.uses, self.fields, self.returns) {
            let seq = self.seq;
            // R194 — every `?` whose operand encloses this construction OFF ITS VALUE SPINE has run it
            // by the time it takes its error exit, so it must veto this leaf whatever the pre-order
            // numbers say. Disjoint field borrows: the spine sets are read, the exits are written.
            let addr = e as *const syn::Expr as usize;
            let (open, exits) = (&self.open_tries, &mut self.try_exits);
            for (idx, spine) in open {
                if !spine.contains(&addr) {
                    exits[*idx].interior.insert(l.clone());
                }
            }
            self.first_ctor_seq.entry(l.clone()).or_insert(seq); // R173
            self.ctor_sites.entry(l).or_default().push((addr, 0));
            self.site_seq.insert((addr, 0), seq); // R189

        }
    }

    /// THE SITE HALF OF THE SHARED MACRO READING — the regions `note_macro_site`'s shallow token walk
    /// cannot address-key: the interiors of BLOCKS inside the tokens, tokens that only read as
    /// STATEMENTS, and a resolved `macro_rules!` TEMPLATE, whose construction is in the DEFINITION and
    /// appears nowhere in the invocation at all.
    ///
    /// WHY IT HAS TO EXIST. R172's site gate suppresses a leaf only when EVERY construction of it in
    /// the body is one of the escaping sites, and a construction it cannot see is not a site — so
    /// `out.push(mk_h!("a")); let h = H::try_new(m, "b")?; let _ = out; Ok(h)` had one site, the
    /// escaping one, and the gate certified the function pure while an `H::drop` really ran in that
    /// frame (executed: 1 in-frame drop; the direct twin `out.push(H::new("a"))` is charged). R199,
    /// R203, R204 and R210 each closed one spelling of this INSIDE a `?` operand and left it open
    /// outside one, because every walk they added is gated on `open_tries` and writes only
    /// `TryExit::interior`. This is not gated on anything.
    ///
    /// SAY WHICH DIRECTION IT FAILS IN. It writes `ctor_sites` and NOTHING else. Not `first_ctor_seq`
    /// — a leaf with no recorded position counts as live from the start, so CREATING one can suppress
    /// a charge. Adding sites can only make
    /// the gate's "every site escapes" test harder to satisfy: a site `mark_escape` also finds through
    /// `macro_reading_ordinals` is neutral, and one it does not find CHARGES.
    fn note_reading_sites(&mut self, reading: &MacroReading, base: usize) {
        let ords = macro_reading_ordinals(reading);
        let (uses, fields, returns) = (self.uses, self.fields, self.returns);
        let mut found: Vec<(String, usize)> = Vec::new();
        {
            let mut rec = |e: &syn::Expr| {
                if let Some(l) = ctor_leaf_of_expr(e, uses, fields, returns) {
                    if let Some(o) = ords.get(&(e as *const syn::Expr as usize)) {
                        found.push((l, *o));
                    }
                }
            };
            deep0_exprs(&reading.token_exprs, &mut rec);
            if let Some(b) = &reading.token_stmts {
                deep_exprs(b, &mut rec);
            }
            for arm in &reading.template_arms {
                deep_exprs(arm, &mut rec);
            }
        }
        if !found.is_empty() && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            for (l, _) in &found {
                eprintln!("R229MACROSITE {l}"); // §E1 HIT COUNTER
            }
        }
        for (l, o) in found {
            self.ctor_sites.entry(l).or_default().push((base, o));
            // R189 — a construction inside a macro's tokens is evaluated where the INVOCATION is, so
            // the invocation's own position is the site's position. `self.seq` is that position: this
            // runs from the walk of the `Expr::Macro` node itself.
            self.site_seq.insert((base, o), self.seq);
        }
        // NESTED READINGS. A macro invoked inside a macro is where R203 stopped, and its
        // constructions were the last shape neither walk could address-key. `ord_nested(j, inner)`
        // composes the child's own ordinal into this reading's space, and `mark_escape` composes it
        // the same way, so a nested construction that ESCAPES is still matched and stays uncharged.
        // ONE LEVEL of nesting: R203's own "nested macro" shape, and the template that reaches
        // its construction through a second template. A macro three deep keeps the pre-change answer,
        // which is stated in `soundness/known_open.tsv` rather than assumed away.
        {
            for (j, node) in nested_macro_nodes(reading).into_iter().enumerate() {
                let inner_m = match node {
                    NestedMacro::Expr(m) => syn::Expr::Macro(m.clone()),
                    // A statement macro's value is discarded, so no escape walk reaches it; its
                    // constructions are recorded as sites that can only charge.
                    NestedMacro::Stmt(m) => syn::Expr::Macro(syn::ExprMacro {
                        attrs: Vec::new(),
                        mac: m.mac.clone(),
                    }),
                };
                let syn::Expr::Macro(em) = &inner_m else { unreachable!() };
                let inner = {
                    let lens = MacroLens { local: self.local_macros, body: &self.body_macros, shadow: &self.call_shadow, root_drop_free: false, invoked: None, let_names: None, futs: None, ref_plain: None };
                    macro_reading(em, &lens, &|n| self.macro_expanding.contains(n))
                };
                let iords = macro_reading_ordinals(&inner);
                let mut sub: Vec<(String, usize)> = Vec::new();
                {
                    let (uses, fields, returns) = (self.uses, self.fields, self.returns);
                    let mut rec = |e: &syn::Expr| {
                        if let Some(l) = ctor_leaf_of_expr(e, uses, fields, returns) {
                            if let Some(o) = iords.get(&(e as *const syn::Expr as usize)) {
                                sub.push((l, ord_nested(j, *o)));
                            }
                        }
                    };
                    // Region 0's own expressions too: unlike the OUTER reading, whose shallow
                    // region 0 is already site-recorded by `note_macro_site`, nothing has walked
                    // this one.
                    for e in &inner.token_exprs {
                        macro_shallow_exprs(e, &mut rec);
                    }
                    deep0_exprs(&inner.token_exprs, &mut rec);
                    if let Some(b) = &inner.token_stmts {
                        deep_exprs(b, &mut rec);
                    }
                    for arm in &inner.template_arms {
                        deep_exprs(arm, &mut rec);
                    }
                }
                for (l, o) in sub {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R229NESTED {l}"); // §E1 HIT COUNTER
                    }
                    self.ctor_sites.entry(l).or_default().push((base, o));
                    self.site_seq.insert((base, o), self.seq); // R189, as above
                }
            }
        }
    }

    /// One macro invocation, read ONCE for both halves of this walk.
    fn note_macro_reading(&mut self, m: &syn::ExprMacro) {
        let reading = {
            let lens = MacroLens { local: self.local_macros, body: &self.body_macros, shadow: &self.call_shadow, root_drop_free: false, invoked: None, let_names: None, futs: None, ref_plain: None };
            macro_reading(m, &lens, &|n| self.macro_expanding.contains(n))
        };
        self.note_reading_sites(&reading, m as *const syn::ExprMacro as usize);
    }

    /// R172 — the leaves a MACRO body constructs, which `note_ctor_site` cannot address-key. Mirrors
    /// `mark_escape`'s macro handling (parse the tokens as a comma-punctuated expression list) and then
    /// walks the whole parsed subtree, deliberately wider than `mark_escape`'s value-position descent:
    /// over-recording here only widens the set that keeps the SHIPPED answer.
    fn note_macro_ctor_leaves(&mut self, m: &syn::ExprMacro, host: &syn::Expr) {
        // The SITE half — not gated on an open `?`, unlike everything below it.
        self.note_macro_reading(m);
        // SOUNDNESS R199 — SPINE MEMBERSHIP IS DECIDED IN TWO STEPS, because a macro's contents are
        // parsed out of TOKENS into a FRESH tree whose addresses exist in no spine set and never can:
        // `value_spine_addrs` walks the real body only.
        //   1. Is the MACRO NODE itself on this `?`'s value spine? `host` is the `syn::Expr::Macro` in
        //      the real body, which is what a spine can contain (`Ok(vec![H::new()])?` puts it there as
        //      a by-value argument). NB `base` is the `ExprMacro` PAYLOAD — a different address, used
        //      for site ordinals, never a spine key.
        //   2. If so, the macro's VALUE is on the spine, so the value positions INSIDE it are too — but
        //      only those. `idm!({ out.push(H::new()); gen(n) })?` is a macro node on the spine whose
        //      statement still runs before the error exit, so re-running the same spine rule over the
        //      parsed tree is what keeps that case charged. Judging the macro whole would exempt it.
        // A macro NOT on the spine gets no inner spine at all: everything it builds is interior.
        let on_spine: Vec<bool> = {
            let addr = host as *const syn::Expr as usize;
            self.open_tries.iter().map(|(_, spine)| spine.contains(&addr)).collect()
        };
        // SOUNDNESS R203 — TWO THINGS THE TOKEN RE-PARSE BELOW CANNOT SEE, and both of them lose a real
        // drop when the same LEAF is also built somewhere AFTER the `?`: that other site supplies a
        // `first_ctor_seq` greater than the `?`, so R173's positional filter keeps the leaf, and nothing
        // here ever put it in `interior`.
        //   (a) a crate-local `macro_rules!` whose TEMPLATE constructs. `mk_h!("a")`'s tokens are `"a"`
        //       — there is no construction in them at all; the construction is in the DEFINITION, which
        //       only the collector's R48 index has. So ask that authority rather than guessing.
        //   (b) tokens that are not an expression list — `stmts!(let x = H::new("a"); x)`. The `let`
        //       makes `parse_terminated` fail and this method used to return, silently.
        // Both are gated on an OPEN `?`: with none, there is no `interior` to write and no answer can
        // change, so the extra parsing never runs over the vast majority of macro invocations.
        if !self.open_tries.is_empty() {
            self.note_local_macro_template(m, &on_spine);
        }
        let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        let Ok(exprs) = syn::parse::Parser::parse2(parser, m.mac.tokens.clone()) else {
            if !self.open_tries.is_empty() {
                self.note_opaque_stmt_tokens(&m.mac.tokens, &on_spine);
            }
            return;
        };
        let base = m as *const syn::ExprMacro as usize;
        let mut inner_spine = std::collections::HashSet::new();
        if on_spine.iter().any(|b| *b) {
            for e in &exprs {
                value_spine_addrs(e, &mut inner_spine, (self.uses, self.returns, &self.call_shadow));
            }
        }
        let mut n = 0usize;
        for e in &exprs {
            self.note_macro_site(e, base, &on_spine, &inner_spine, &mut n);
        }
        // SOUNDNESS R203 — `note_macro_site` walks with `for_each_child_expr`, which STOPS AT A BLOCK
        // BOUNDARY, so `idm!({ out.push(H::new("a")); gen(n) })?` recorded nothing for the `H` inside the
        // braces. On its own that is harmless (a leaf with no recorded position is charged); paired with
        // a later VISIBLE `H::try_new(..)` it is the same silence as the template case. This second pass
        // is interior-only over the same spine sets, so it adds no site and no ordinal — the ordinal
        // numbering above must stay byte-identical to `macro_site_ordinals`, and this cannot touch it.
        if !self.open_tries.is_empty() {
            for e in &exprs {
                self.note_opaque_expr(e, &on_spine, &inner_spine);
            }
        }
    }
    /// The site-recording half of `macro_site_ordinals` — the SAME pre-order, the same stop at a
    /// nested macro, so ordinal `k` here is ordinal `k` in `mark_escape`'s independent parse.
    /// `on_spine[i]` is whether the enclosing macro node sits on the value spine of `open_tries[i]`;
    /// `inner_spine` is the value spine INSIDE the parsed tokens (empty unless some `on_spine[i]`).
    fn note_macro_site(
        &mut self,
        e: &syn::Expr,
        base: usize,
        on_spine: &[bool],
        inner_spine: &std::collections::HashSet<usize>,
        n: &mut usize,
    ) {
        if let syn::Expr::Macro(_) = e {
            // SOUNDNESS R229 — a nested macro's constructions are recorded as SITES by
            // `note_reading_sites`, under `ord_nested`, which `mark_escape` composes identically.
            // Before that they were recorded as a leaf-keyed LICENCE (`macro_ctor_leaves`) that made
            // the site gate certify the escape outright.
            // SOUNDNESS R203 — the interior walk below. It records no `first_ctor_seq` and no site, so
            // `{ out.extend(vec![vec![H::new("a")].pop().unwrap()]); gen(n) }?` lost the `H::drop` that
            // really runs on the error exit as soon as a later `H::try_new(..)` supplied a
            // `first_ctor_seq` past the `?`. The exemption test for the nested NODE is R199's two-step,
            // one level in.
            if !self.open_tries.is_empty() {
                let node_exempt = inner_spine.contains(&(e as *const syn::Expr as usize));
                let nested: Vec<bool> = on_spine.iter().map(|b| *b && node_exempt).collect();
                self.note_opaque_macro(e, &nested);
            }
            return;
        }
        // NUMBERED regardless (the ordinal must stay identical to `macro_site_ordinals`, which numbers
        // every node); only the SITE recording is skipped for a callee path.
        *n += 1;
        let ord = *n;
        if let syn::Expr::Call(c) = e {
            self.skip_sites.insert(&*c.func as *const syn::Expr as usize);
        }
        if self.skip_sites.contains(&(e as *const syn::Expr as usize)) {
            for_each_child_expr(e, &mut |c| self.note_macro_site(c, base, on_spine, inner_spine, n));
            return;
        }
        if let Some(l) = ctor_leaf_of_expr(e, self.uses, self.fields, self.returns) {
            let seq = self.seq; // R173 — the macro's own position; its contents evaluate there
            // SOUNDNESS R199 — the same insertion `note_ctor_site` makes, which this path never did.
            // A macro-borne construction inside a `?`'s operand is numbered at the MACRO's position,
            // which is inside the operand and therefore GREATER than the pre-order `?`, so R173's
            // positional filter reads it as "not built yet" and keeps it in the escaping set; and
            // because nothing here ever consulted `open_tries`, R194's operand-interior term — the
            // whole point of which is that position cannot express this — never saw it either.
            // `{ out.extend(vec![H::new()]); gen(n) }?` therefore lost the `H::drop` that really runs
            // when `gen` fails (executed: one drop in that frame), a REGRESSION against published
            // 0.34.0, which vetoed blanket. Denylist direction: OFF the spine unless the macro node
            // itself is on it, and `interior` can only ever veto MORE.
            let exempt = inner_spine.contains(&(e as *const syn::Expr as usize));
            let (open, exits) = (&self.open_tries, &mut self.try_exits);
            for ((idx, _), spined) in open.iter().zip(on_spine) {
                if !(*spined && exempt) {
                    exits[*idx].interior.insert(l.clone());
                    self.macro_interior_leaves.insert(l.clone());
                }
            }
            self.first_ctor_seq.entry(l.clone()).or_insert(seq);
            self.ctor_sites.entry(l).or_default().push((base, ord));
            self.site_seq.insert((base, ord), seq); // R189
        }
        for_each_child_expr(e, &mut |c| self.note_macro_site(c, base, on_spine, inner_spine, n));
    }

    // ─── SOUNDNESS R203 ──────────────────────────────────────────────────────────────────────────
    // A construction `lang.rs` cannot ADDRESS-KEY still has to reach the open `?`s' `interior`.
    //
    // R173 made the `?` veto positional and R194/R199 added `interior` for what the operand builds off
    // its value spine. Both read a table keyed by the constructions the walk can SEE. Three shapes are
    // invisible to it — a `macro_rules!` TEMPLATE (the construction is in the definition, not in the
    // invocation's tokens), a token stream that is not an expression list, and a NESTED macro (where the
    // ordinal walk deliberately stops) — and each of them, on its own, is harmless: a leaf with NO
    // recorded position counts as live from the start and is charged. What makes them a CARDINAL SIN is
    // the pair: build the leaf invisibly inside the operand AND visibly again after the `?`, and the
    // visible site's `first_ctor_seq` carries the leaf past the filter while nothing put it in
    // `interior`. `{ out.push(mk_h!("a")); gen(n) }?; let h = H::try_new(m, "b")?;` executed one
    // in-frame `H::drop` and published 0.34.0 charged it; `e9cdd23` stopped.
    //
    // SAY WHICH DIRECTION THIS FAILS IN. Everything below writes ONLY `TryExit::interior`, and
    // `interior` appears in exactly one place — a `retain` that can only REMOVE a leaf from the escaping
    // set, i.e. charge a drop that was not charged. It never writes `first_ctor_seq` or `ctor_sites`,
    // either of which can LICENSE an escape. So the failure mode of an over-reaching
    // walk here is an over-charge, never a new silence; the over-charge is what the corpus A/B and the
    // six ABSENT controls measure. The exemptions are enumerated (the value spine, as everywhere else in
    // R194) and every shape not enumerated stays charged — denylist, not allowlist.

    /// R203 — the `interior` insertion, for a construction with no address the site tables can hold.
    fn note_opaque_interior_leaf(&mut self, l: &str, on_spine: &[bool], exempt: bool) {
        let (open, exits, marks) =
            (&self.open_tries, &mut self.try_exits, &mut self.opaque_interior_leaves);
        for ((idx, _), spined) in open.iter().zip(on_spine) {
            if !(*spined && exempt) {
                exits[*idx].interior.insert(l.to_string());
                marks.insert(l.to_string());
            }
        }
    }

    /// R203 — a macro's tokens (or a `macro_rules!` template body) walked for CONSTRUCTIONS only.
    /// `inner` is the value spine inside this parse, empty unless the macro node itself is on some open
    /// `?`'s spine. Deliberately deeper than `for_each_child_expr`, which stops at a block boundary: a
    /// macro that constructs almost always does it inside `{ .. }`, and a wider veto only charges more.
    fn note_opaque_expr(
        &mut self,
        e: &syn::Expr,
        on_spine: &[bool],
        inner: &std::collections::HashSet<usize>,
    ) {
        if let syn::Expr::Macro(_) = e {
            let node_exempt = inner.contains(&(e as *const syn::Expr as usize));
            let nested: Vec<bool> = on_spine.iter().map(|b| *b && node_exempt).collect();
            self.note_opaque_macro(e, &nested);
            return;
        }
        if let Some(l) = ctor_leaf_of_expr(e, self.uses, self.fields, self.returns) {
            let exempt = inner.contains(&(e as *const syn::Expr as usize));
            self.note_opaque_interior_leaf(&l, on_spine, exempt);
        }
        match e {
            // The callee PATH of a call is the constructor's own NAME, not a second construction —
            // `skip_sites`' reason, applied by not descending into it (these addresses belong to a token
            // tree that dies with this call, so they cannot go in the persistent set).
            syn::Expr::Call(c) => c.args.iter().for_each(|a| self.note_opaque_expr(a, on_spine, inner)),
            syn::Expr::Block(b) => self.note_opaque_block(&b.block, on_spine, inner),
            syn::Expr::Unsafe(u) => self.note_opaque_block(&u.block, on_spine, inner),
            syn::Expr::Async(a) => self.note_opaque_block(&a.block, on_spine, inner),
            syn::Expr::TryBlock(t) => self.note_opaque_block(&t.block, on_spine, inner),
            syn::Expr::Loop(l) => self.note_opaque_block(&l.body, on_spine, inner),
            syn::Expr::ForLoop(f) => {
                self.note_opaque_expr(&f.expr, on_spine, inner);
                self.note_opaque_block(&f.body, on_spine, inner);
            }
            syn::Expr::While(w) => {
                self.note_opaque_expr(&w.cond, on_spine, inner);
                self.note_opaque_block(&w.body, on_spine, inner);
            }
            syn::Expr::If(i) => {
                self.note_opaque_expr(&i.cond, on_spine, inner);
                self.note_opaque_block(&i.then_branch, on_spine, inner);
                if let Some((_, els)) = &i.else_branch {
                    self.note_opaque_expr(els, on_spine, inner);
                }
            }
            syn::Expr::Closure(c) => self.note_opaque_expr(&c.body, on_spine, inner),
            syn::Expr::Const(c) => self.note_opaque_block(&c.block, on_spine, inner),
            _ => for_each_child_expr(e, &mut |c| self.note_opaque_expr(c, on_spine, inner)),
        }
    }

    /// R203 — the statement half of the walk above.
    fn note_opaque_block(
        &mut self,
        b: &syn::Block,
        on_spine: &[bool],
        inner: &std::collections::HashSet<usize>,
    ) {
        for st in &b.stmts {
            match st {
                syn::Stmt::Local(l) => {
                    if let Some(init) = &l.init {
                        self.note_opaque_expr(&init.expr, on_spine, inner);
                        if let Some((_, d)) = &init.diverge {
                            self.note_opaque_expr(d, on_spine, inner);
                        }
                    }
                }
                syn::Stmt::Expr(e, _) => self.note_opaque_expr(e, on_spine, inner),
                // SOUNDNESS R204 — a macro in STATEMENT position, walked THE SAME WAY `walk_block` walks
                // one. R203's own summary said statement-position macros go to the interior walk; this
                // arm did not, it went straight to `note_opaque_stmt_tokens`, so the TEMPLATE lookup and
                // the expression-list parse were both skipped one level in — inside a template body,
                // inside block tokens, inside statement tokens. Its value is discarded, so nothing in it
                // is exempt (the all-`false` spine), which is exactly what the old call passed too:
                // `note_opaque_stmt_tokens` hands `note_opaque_block` an EMPTY `inner`, so every leaf it
                // found was already unexempt. The new call is therefore a superset of the old one — same
                // statement-token walk on the `Err` arm, plus the two paths that were missing.
                syn::Stmt::Macro(m) => {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R204STMTMACRO {}", path_to_string(&m.mac.path));
                    }
                    let none = vec![false; on_spine.len()];
                    let host =
                        syn::Expr::Macro(syn::ExprMacro { attrs: Vec::new(), mac: m.mac.clone() });
                    self.note_opaque_macro(&host, &none);
                }
                // SOUNDNESS R206, SECOND INSTANCE — THE AUDIT BOUNDARY, DRAWN PAST ITS OWN TRIGGER.
                // R206 taught `walk_block` that a body-local `macro_rules!` is a `Stmt::Item` nobody
                // records. This is the SAME walk one level in — over a template body, block tokens or
                // statement tokens the veto had to re-parse — and it discarded `Stmt::Item` for the
                // same reason, so `idm!({ macro_rules! lm { .. } out.push(lm!("a")); gen(n) })?`
                // stayed silent while the body-level spelling beside it was closed. That is exactly
                // the R203 -> R204 relationship, one row over. Executed: 1 in-frame drop on the error
                // exit; published 0.34.0 charges it, `c22a31d` and R206 alone do not.
                //
                // Same map, same direction as `walk_block`'s arm: an item-position macro INVOCATION
                // carries no `ident` and is skipped, and a definition seen here can outlive the token
                // block it was written in, which over-charges. This walk writes `TryExit::interior`
                // only, so over-reach cannot silence.
                syn::Stmt::Item(syn::Item::Macro(im))
                    if im.ident.is_some() && im.mac.path.is_ident("macro_rules") =>
                {
                    if let Some(id) = &im.ident {
                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                            eprintln!("R206BODYMACRO2 {id}");
                        }
                        self.body_macros.insert(id.to_string(), im.mac.tokens.to_string());
                    }
                }
                syn::Stmt::Item(_) => {}
            }
        }
    }

    /// R203 — one macro invocation, walked for constructions: its INVOCATION tokens (as an expression
    /// list, else as statements) and, for a crate-local `macro_rules!`, its DEFINITION template.
    fn note_opaque_macro(&mut self, e: &syn::Expr, on_spine: &[bool]) {
        let syn::Expr::Macro(m) = e else { return };
        if self.open_tries.is_empty() {
            return;
        }
        self.note_local_macro_template(m, on_spine);
        let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        match syn::parse::Parser::parse2(parser, m.mac.tokens.clone()) {
            Ok(exprs) => {
                let mut inner = std::collections::HashSet::new();
                if on_spine.iter().any(|b| *b) {
                    for x in &exprs {
                        value_spine_addrs(x, &mut inner, (self.uses, self.returns, &self.call_shadow));
                    }
                }
                for x in &exprs {
                    self.note_opaque_expr(x, on_spine, &inner);
                }
            }
            Err(_) => self.note_opaque_stmt_tokens(&m.mac.tokens, on_spine),
        }
    }

    /// R203(b) — tokens that are not an expression list at all. `syn` will still read them as a
    /// STATEMENT sequence (`Block::parse_within`), which is what `stmts!(let x = H::new("a"); x)` is;
    /// ask it rather than treating the macro as empty. NOTHING inside is exempt: a token stream we could
    /// not read as an expression tells us nothing about which position carries the macro's VALUE, and
    /// guessing one would be an exemption — the direction that loses drops.
    fn note_opaque_stmt_tokens(&mut self, tokens: &proc_macro2::TokenStream, on_spine: &[bool]) {
        let Ok(stmts) = syn::parse::Parser::parse2(syn::Block::parse_within, tokens.clone()) else {
            return; // genuinely unreadable (`quote!{ #x }`, a `macro_rules!` arm list) — R203's residual
        };
        let b = syn::Block { brace_token: Default::default(), stmts };
        self.note_opaque_block(&b, on_spine, &std::collections::HashSet::new());
    }

    /// R203(a) — a crate-local `macro_rules!` whose TEMPLATE constructs. ASK THE AUTHORITY: this reads
    /// the SAME index the collector's R48 inline expansion reads (`local_macros`, via
    /// `macro_template_blocks`), so the two cannot drift about what a template CONTAINS.
    ///
    /// IT DIVERGES FROM R48 ON MULTI-ARM, AND ONLY HERE — DELIBERATELY, BECAUSE THE TWO PATHS ASK
    /// OPPOSITE QUESTIONS. R48 expands a template to RESOLVE CALL EDGES, i.e. to ADD an effect, so a
    /// non-matching arm fabricates one and it stops at multi-arm; that rule is untouched, and the
    /// resolution side still has exactly one authority. This path only ever adds to `TryExit::interior`,
    /// which is a REFUSAL to certify that a leaf escaped — over a macro whose arms disagree about
    /// whether they construct, "some arm builds it" is the over-approximating answer, and it is the
    /// answer published 0.34.0 gave, because it vetoed blanket. So every parseable arm is walked.
    ///
    /// SAY WHAT IT COSTS, MEASURED ON BOTH SIDES. It closes `r_multiarm_hole` — `{ out.push(two!(a
    /// "a")); gen(n) }?` with the leaf built again after the `?`, executed 1 in-frame drop, charged by
    /// published 0.34.0 and silent from R173 to `5cefa62`. It over-charges `c_multiarm_pure`, whose
    /// invocation matches an arm that constructs nothing (executed 0 in-frame drops) — an over-charge
    /// the published build already had, and a fabrication against `5cefa62`. Both cells live in the
    /// fixture. The 1,504-crate registry A/B is byte-identical either way, so the corpus cannot choose;
    /// the ruling is that a SILENCE against published outranks an over-charge AT published parity.
    fn note_local_macro_template(&mut self, m: &syn::ExprMacro, on_spine: &[bool]) {
        let full = path_to_string(&m.mac.path);
        // SOUNDNESS R205 — A PATH IS STILL A NAME. `$crate::mk_h!(..)` is the canonical hygienic spelling
        // for one exported macro calling a helper in the same crate, and `strip_dollars` renders it
        // `crate::mk_h` — so this lookup, keyed on the whole path, refused exactly the spelling the
        // ecosystem uses and the veto went blind to what those templates build. The index (R48's
        // `local_macros`) is keyed by BARE NAME, so resolve the path's LEAF against it.
        //
        // SAY WHICH DIRECTION IT FAILS IN. The leaf is not proof the macro is local: `dep::mk_h!` from
        // another crate whose leaf happens to collide with a local `macro_rules! mk_h` resolves here too,
        // and walks the wrong template. That is deliberate and it is the safe direction — this function
        // only ever adds to `TryExit::interior`, i.e. REFUSES to certify that a leaf escaped, and the
        // branch it replaces added NOTHING at all, so every outcome of a wrong resolution is an
        // over-charge. A leaf whose name is in no local index is external and stays R203's residual.
        // (Which module's template a bare name resolves to is R208's open question, not this one's: the
        // index is last-writer-wins across the crate, here and for R48's call-edge resolution alike.)
        let name = if full.contains("::") {
            let leaf = full.rsplit("::").next().unwrap_or_default().to_string();
            if !(self.local_macros.contains_key(&leaf) || self.body_macros.contains_key(&leaf)) {
                return;
            }
            leaf
        } else {
            full
        };
        if self.macro_expanding.contains(&name) {
            return;
        }
        // §E1 counter, printed HERE and not at the resolution above so that it counts templates this
        // branch actually WALKS. `tokio-util`'s own `macro_rules! trace` invokes the `tracing` crate's
        // `tracing::trace!` in its template; the leaf rule resolves that back to the local `trace` — the
        // wrong template, harmlessly — and R48's recursion guard stops it one line up. Counting the
        // resolution rather than the walk reported that as three hits that do nothing.
        if name != path_to_string(&m.mac.path) && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            eprintln!("R205PATHTMPL {}", path_to_string(&m.mac.path));
        }
        // SOUNDNESS R206 — A BODY-LOCAL DEFINITION IS A DEFINITION. `macro_rules!` written inside a fn
        // body is a `Stmt::Item`: `decls.rs` indexes item-level definitions only and `walk_block` threw
        // `Stmt::Item` away, so its template was in no index and the veto could not see what it builds.
        //
        // BOTH BODIES ARE WALKED, NEVER ONE INSTEAD OF THE OTHER, and that is the whole of the care this
        // needs. Rust's own rule is that a body-local `macro_rules!` SHADOWS a crate-level one of the
        // same name for the rest of that body, so "consult the overlay first" reads like the correct
        // model — but it is the one shape that could turn this into a new SILENCE: the overlay map is
        // filled per BODY, not per block, so an entry from an earlier block would suppress the
        // crate-level template that the later block really uses, and a template that constructs would be
        // replaced by one that does not. Walking both is a strict superset of what shipped: every leaf
        // `c22a31d` put in `interior` is still put there, and a shadowing pair adds the other template's
        // leaves as an over-charge. This term can only refuse to certify an escape, so a superset is the
        // direction it is allowed to be wrong in.
        let mut bodies: Vec<String> = Vec::new();
        if let Some(b) = self.body_macros.get(&name) {
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R206BODYMACRO {name}");
            }
            bodies.push(b.clone());
        }
        if let Some(b) = self.local_macros.get(&name) {
            if !bodies.contains(b) {
                bodies.push(b.clone());
            }
        }
        if bodies.is_empty() {
            return;
        }
        // `macro_template_blocks_flat` returns (total arms, the arms that PARSED). An arm that does not
        // parse contributes nothing here, exactly as it contributes nothing to R48 — an unreadable
        // template is a residual either way, never a fabrication.
        //
        // SOUNDNESS R207 — THE FLATTENED TRANSFORM, VETO SIDE ONLY. `strip_dollars` leaves a repetition
        // as `( X ) *`, which parses as no statement, so the whole arm was dropped and
        // `{{ $( $o.push($crate::H::new($p)); )* }}` — the ordinary way to write a template that pushes
        // — was as invisible as an unreadable one. `macro_template_blocks_flat` reads `$( X ) sep? *`
        // as `X`. That is not what any single expansion produces (a repetition can run zero times), and
        // it is the direction this term is allowed to be wrong in: everything here lands in
        // `TryExit::interior`, a REFUSAL to certify an escape. R48's resolution keeps the unflattened
        // `macro_template_blocks`, where the same reading would ADD an effect instead of withholding
        // one. The arm-splitting walk is shared, so the two cannot disagree about arm COUNT.
        let blocks: Vec<syn::Block> =
            bodies.iter().flat_map(|b| crate::collector::macro_template_blocks_flat(b).1).collect();
        self.macro_expanding.insert(name.clone());
        for b in &blocks {
            // Each arm's VALUE is its tail expression, so when the invocation sits on a `?`'s spine that
            // arm's tail is on the spine too and ONLY the tail is exempt — R199's step 2, over the
            // definition instead of the invocation. Every statement of every arm stays interior, which
            // is what `tmpl_spine_stmt_hole` pins.
            let mut inner = std::collections::HashSet::new();
            if on_spine.iter().any(|x| *x) {
                if let Some(t) = tail_expr_of(b) {
                    value_spine_addrs(t, &mut inner, (self.uses, self.returns, &self.call_shadow));
                }
            }
            self.note_opaque_block(b, on_spine, &inner);
        }
        self.macro_expanding.remove(&name);
    }

    /// `tail` says whether this block's trailing expression is in RETURN position for the unit.
    fn walk_block(&mut self, b: &'a syn::Block, tail: bool) {
        self.bind_scopes.push(HashMap::new()); // R323 — a block is a lexical scope
        self.walk_block_stmts(b, tail);
        self.bind_scopes.pop();
    }

    fn walk_block_stmts(&mut self, b: &'a syn::Block, tail: bool) {
        for (i, st) in b.stmts.iter().enumerate() {
            let last = i + 1 == b.stmts.len();
            match st {
                syn::Stmt::Local(l) => {
                    // SOUNDNESS R325 — EVERY name this statement binds, whatever the pattern shape and
                    // whether or not there is an initialiser. Counting only `single_pat_ident` inside
                    // the `if let Some(init)` saw 2 of at least 8 binder forms, and an UNDER-count makes
                    // `one_entity` wrongly TRUE — the FABRICATION direction. `let (a, b) = ..`,
                    // `let Some(x) = .. else`, and a bare `let x;` all bind names the guard must see.
                    self.note_pat_bindings(&l.pat);
                    // R323 — this `let`'s identity. Entered into the scope AFTER the initialiser is
                    // walked: the initialiser cannot name the binding it is creating.
                    let bind_id = self.next_bind;
                    self.next_bind += 1;
                    let single = single_pat_ident(&l.pat);
                    if single.is_none() {
                        self.note_unmodelled_binders(&l.pat);
                    }
                    if let Some(init) = &l.init {
                        // R198 (collect arm) — `let v: Result<Vec<H>, E> = it.collect();`
                        if let syn::Pat::Type(pt) = &l.pat {
                            if short_circuit_target(&pt.ty) {
                                if let Some(c) = bare_collect(&init.expr) {
                                    self.short_collects.insert(c);
                                }
                            }
                        }
                        // R198/R209(b) — see `let_bound_closures`. Must be recorded BEFORE the walk,
                        // because the walk is what reaches the `Expr::Closure` arm that reads it.
                        if matches!(&*init.expr, syn::Expr::Closure(_)) {
                            if let Some(n) = single_pat_ident(&l.pat) {
                                self.let_bound_closures
                                    .insert(&*init.expr as *const syn::Expr as usize, n);
                                self.closure_bind.insert(&*init.expr as *const syn::Expr as usize, bind_id);
                            }
                        }
                        // `let _ = f();` discards the value exactly as `f();` does — but ONLY in THIS
                        // frame. See the `closure_depth` note on the statement-call counter below.
                        if self.closure_depth == 0 && matches!(l.pat, syn::Pat::Wild(_)) {
                            if let syn::Expr::Call(c) = &*init.expr {
                                if let syn::Expr::Path(p) = &*c.func {
                                    if let Some(id) = p.path.get_ident() {
                                        *self
                                            .discarded_calls
                                            .entry(id.to_string())
                                            .or_insert(0) += 1;
                                        if let Some(b) = self.resolve_bind(&id.to_string()) {
                                            *self.bind_disc.entry(b).or_insert(0) += 1;
                                        }
                                    }
                                }
                            }
                        }
                        self.walk_expr(&init.expr);
                        if let Some((_, d)) = &init.diverge {
                            self.walk_expr(d);
                        }
                        if let Some(n) = &single {
                            if let Some(top) = self.bind_scopes.last_mut() {
                                top.insert(n.clone(), bind_id);
                            }
                        }
                        // R173 — the binder's position is AFTER its initialiser: in
                        // `let h = try_handle(p)?;` the `?` can take its early exit before `h` exists,
                        // so `h` is not live at that exit. Recorded after the walk for exactly that.
                        if let Some(n) = single_pat_ident(&l.pat) {
                            let seq = self.seq;
                            self.first_bind_seq.entry(n.clone()).or_insert(seq);
                            self.name_frames.entry(n.clone()).or_insert_with(|| self.branch_stack.clone());
                            self.note_frames(&init.expr);
                            self.lets.push((n, &init.expr));
                        }
                    }
                }
                syn::Stmt::Expr(e, semi) => {
                    if tail && last && semi.is_none() && self.ret_short {
                        // R198 (collect arm) — the fn's tail `.collect()` into its declared `Result`/`Option`.
                        if let Some(c) = bare_collect(e) {
                            self.short_collects.insert(c);
                        }
                    }
                    if tail && last && semi.is_none() {
                        // R189 — the TAIL is evaluated after every statement before it, so
                        // `self.seq` here is greater than every binding's position, which is what makes
                        // the tail root veto every one of them (the shipped behaviour).
                        self.roots.push((self.seq, Some(e)));
                    }
                    // `f();` — the value is discarded, so anything the callee built dies here.
                    //
                    // SOUNDNESS R303: `self.closure_depth == 0` is load-bearing, and leaving it out was a
                    // FABRICATION. A closure captured by ANOTHER closure that invokes it and discards the
                    // result — `let f = || H::new(); Box::new(move || { f(); })` — satisfied
                    // `uses == disc` at depth 1, so the suppression was withdrawn and the `Drop` charged
                    // to a frame that never runs it (executed: 0 in-frame drops). `mark_escape` cannot
                    // rescue it either: `for_each_value_child`'s `Block` arm descends only the TAIL, so an
                    // `f` in a non-tail statement never reaches `m.names` and the `lets` fixpoint never
                    // re-marks the closure. A discarded call inside a nested closure says nothing about
                    // whether THIS frame consumes the value, so it must not count as one.
                    if self.closure_depth == 0 && semi.is_some() {
                        if let syn::Expr::Call(c) = e {
                            if let syn::Expr::Path(p) = &*c.func {
                                if let Some(id) = p.path.get_ident() {
                                    *self.discarded_calls.entry(id.to_string()).or_insert(0) += 1;
                                    if let Some(b) = self.resolve_bind(&id.to_string()) {
                                        *self.bind_disc.entry(b).or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                    self.walk_expr(e);
                }
                // SOUNDNESS R203 — a macro in STATEMENT position is not an `Expr::Macro`, so the whole
                // macro machinery above (`note_macro_ctor_leaves` and everything R199 added to it) never
                // sees it: `{ push_h!(out, "a"); gen(n) }?` was silent for the same reason a
                // `macro_rules!` template is, one spelling over. Its value is DISCARDED, so nothing in
                // it is on any spine and everything it builds is interior. Interior only — never a site,
                // never a `first_ctor_seq`, so this can only charge more.
                // R304 — a body-local `fn NAME` binds that name too, and shadowing a let-bound
                // closure with one (or vice versa) is the same collision.
                syn::Stmt::Item(syn::Item::Fn(itf)) => {
                    self.pat_bound_names.insert(itf.sig.ident.to_string()); // R323
                    *self
                        .name_bindings
                        .entry(itf.sig.ident.to_string())
                        .or_insert(0) += 1;
                    self.note_nested_body(&itf.block);
                }
                // SOUNDNESS R300 — and a body-local `impl`'s methods, the same item one kind over: the
                // collector walks their bodies inline too (`visit_item_impl`).
                syn::Stmt::Item(syn::Item::Impl(imp)) => {
                    for it in &imp.items {
                        if let syn::ImplItem::Fn(f) = it {
                            self.note_nested_body(&f.block);
                        }
                    }
                }
                syn::Stmt::Macro(m) => {
                    self.note_macro_idents(m.mac.tokens.clone());
                    // The SITE half, not gated on an open `?`. A statement macro's VALUE is discarded,
                    // so `mark_escape` never reaches it from any root and every site recorded here is
                    // a non-escaping one — which is the point: `push_h!(out, "a")` builds an `H` that
                    // dies with `out`, and without a site the R172 gate certified the body pure
                    // whenever some OTHER `H` escaped. Keyed on the `StmtMacro`'s own address, which no
                    // `ExprMacro` shares.
                    let host = syn::Expr::Macro(syn::ExprMacro { attrs: Vec::new(), mac: m.mac.clone() });
                    let syn::Expr::Macro(em) = &host else { unreachable!() };
                    let reading = {
                        let lens = MacroLens { local: self.local_macros, body: &self.body_macros, shadow: &self.call_shadow, root_drop_free: false, invoked: None, let_names: None, futs: None, ref_plain: None };
                        macro_reading(em, &lens, &|n| self.macro_expanding.contains(n))
                    };
                    self.note_reading_sites(&reading, m as *const syn::StmtMacro as usize);
                    if !self.open_tries.is_empty() {
                        let on_spine = vec![false; self.open_tries.len()];
                        self.note_opaque_macro(&host, &on_spine);
                    }
                    self.seq += 1;
                    self.note_macro_try_exit(em);
                }
                // SOUNDNESS R206 — the only `Stmt::Item` this walk reads: a body-local `macro_rules!`
                // DEFINITION, recorded for `note_local_macro_template`. An item-position macro
                // INVOCATION (`foo!();`) carries no `ident` and is skipped, the same test `decls.rs`
                // uses for the crate-level index. Nothing else about `Stmt::Item` changes.
                syn::Stmt::Item(syn::Item::Macro(im))
                    if im.ident.is_some() && im.mac.path.is_ident("macro_rules") =>
                {
                    if let Some(id) = &im.ident {
                        self.body_macros.insert(id.to_string(), im.mac.tokens.to_string());
                    }
                }
                syn::Stmt::Item(_) => {}
            }
        }
    }
    /// SOUNDNESS R300 — a BODY-LOCAL `fn`'s constructions are sites of THIS body too. The collector walks
    /// the nested body inline and charges what it builds to the enclosing unit; before this the site walk
    /// discarded `Stmt::Item`, so the nested construction had no site and R172's gate suppressed its leaf
    /// whenever some OTHER construction of it here escaped (`fn inner() { let _h = H::new(); } inner();
    /// Ok(H::new())` — executed 1 drop, ABSENT; `fn mk() -> H { H::new() } let _a = mk(); Ok(H::new())`
    /// likewise).
    ///
    /// Recorded as NON-ESCAPING sites, never as escaping ones: no exit of THIS body can reach inside the
    /// nested item, so the site gate can only ever be refused by them — a pure CHARGING change. The more
    /// precise reading (a nested site that escapes the nested fn's own return is charged, or not, at its
    /// call site here) would also REMOVE the charge that today over-reports `fn outer() -> H { fn mk() ->
    /// H { H::new() } mk() }` — and that removal is exactly the shape that silences when the call site
    /// cannot be typed (`.map(|_| mk())` in an inline closure). Not taken here; stated, and the
    /// over-report stands as it shipped.
    fn note_nested_body(&mut self, b: &'a syn::Block) {
        let (_, inner_sites) = escaping_ctor_full(b, self.uses, self.fields, self.returns, self.local_macros, &[], false, None, &[]);
        for (l, v) in inner_sites {
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R300NESTED {l}"); // §E1 REACH COUNTER — the sites this change adds
            }
            self.ctor_sites.entry(l).or_default().extend(v);
        }
    }

    /// Every identifier in a macro's tokens, flattened through nested groups. R304: the escape walk
    /// does not read macro tokens as expressions, so a use spelled there is invisible to `path_uses`.
    fn note_macro_idents(&mut self, ts: proc_macro2::TokenStream) {
        for t in ts {
            match t {
                proc_macro2::TokenTree::Ident(i) => {
                    for f in &self.branch_stack {
                        self.arm_idents.entry(*f).or_default().insert(i.to_string());
                    }
                    if let Some(b) = self.resolve_bind(&i.to_string()) {
                        self.bind_macro.insert(b); // R323
                    }
                    self.macro_idents.insert(i.to_string());
                }
                proc_macro2::TokenTree::Group(g) => self.note_macro_idents(g.stream()),
                _ => {}
            }
        }
    }

    /// Every identifier a PATTERN binds, recursively. SOUNDNESS R325: the guard's key is a bare name,
    /// so it must know every binder form or its count is wrong in the FABRICATION direction — tuple and
    /// struct destructuring, `ref`/`mut`, slices, `|` alternatives, and the `@` sub-binding.
    fn note_pat_bindings(&mut self, p: &syn::Pat) {
        match p {
            syn::Pat::Ident(i) => {
                *self.name_bindings.entry(i.ident.to_string()).or_insert(0) += 1;
                if let Some((_, sub)) = &i.subpat {
                    self.note_pat_bindings(sub);
                }
            }
            syn::Pat::Tuple(t) => t.elems.iter().for_each(|q| self.note_pat_bindings(q)),
            syn::Pat::TupleStruct(t) => t.elems.iter().for_each(|q| self.note_pat_bindings(q)),
            syn::Pat::Struct(t) => t.fields.iter().for_each(|f| self.note_pat_bindings(&f.pat)),
            syn::Pat::Slice(t) => t.elems.iter().for_each(|q| self.note_pat_bindings(q)),
            syn::Pat::Or(t) => t.cases.iter().for_each(|q| self.note_pat_bindings(q)),
            syn::Pat::Reference(r) => self.note_pat_bindings(&r.pat),
            syn::Pat::Type(t) => self.note_pat_bindings(&t.pat),
            syn::Pat::Paren(t) => self.note_pat_bindings(&t.pat),
            _ => {}
        }
    }

    fn walk_expr(&mut self, e: &'a syn::Expr) {
        // R198/R209(b) — every single-ident path occurrence, counted, so the deferred decision below
        // can ask whether a let-bound closure's name is used for anything BUT a value-discarded call.
        if let syn::Expr::Path(p) = e {
            if p.qself.is_none() {
                if let Some(id) = p.path.get_ident() {
                    *self.path_uses.entry(id.to_string()).or_insert(0) += 1;
                    if let Some(b) = self.resolve_bind(&id.to_string()) {
                        *self.bind_uses.entry(b).or_insert(0) += 1; // R323
                    }
                    for f in &self.branch_stack {
                        self.arm_idents.entry(*f).or_default().insert(id.to_string());
                    }
                }
            }
        }
        self.seq += 1; // R173 — pre-order position, read only for its ORDER
        // SOUNDNESS R323 — the binders the scope stack does not model. Their names disqualify the
        // per-binding answer (`pat_bound_names`), which keeps it a refinement that can only CHARGE in
        // shapes where every same-named binder is a single-ident `let`.
        match e {
            syn::Expr::Let(l) => self.note_unmodelled_binders(&l.pat),
            syn::Expr::Match(m) => m.arms.iter().for_each(|a| self.note_unmodelled_binders(&a.pat)),
            syn::Expr::ForLoop(f) => self.note_unmodelled_binders(&f.pat),
            _ => {}
        }
        self.note_ctor_site(e); // R172
        if let syn::Expr::Macro(m) = e {
            self.note_macro_idents(m.mac.tokens.clone());
            self.note_macro_ctor_leaves(m, e); // R172 — address-keying cannot reach inside a macro
            self.note_macro_try_exit(m);
        }
        match e {
            syn::Expr::Return(r) if self.ret_short && r.expr.as_deref().and_then(bare_collect).is_some() => {
                // R198 (collect arm) — `return it.collect();` into the declared `Result`/`Option`; then the
                // exit itself, exactly as the arm below.
                if let Some(c) = r.expr.as_deref().and_then(bare_collect) {
                    self.short_collects.insert(c);
                }
                self.roots.push((self.seq, r.expr.as_deref()));
            }
            syn::Expr::Return(r) => match &r.expr {
                // R189 — the `return`'s OWN pre-order position, which is before its operand is
                // walked: the exit is taken there, so a `let` bound later is not live at it.
                Some(v) => self.roots.push((self.seq, Some(v))),
                // Bare `return;` — this exit is `()`-typed and provably carries nothing out.
                None => self.roots.push((self.seq, None)),
            },
            // `expr?`'s implicit early-return is a genuine, separate exit of the FUNCTION (not just
            // this block), and it carries only the error/`None` residual — never a name bound earlier in
            // this scope. Left unmodelled, a construction that only escapes on the SUCCESS continuation
            // (`let g = Guard::new(); fallible()?; Some(g)`) read as escaping unconditionally, because
            // the only root the old flat-union walk saw was the success-path tail. Recorded regardless of
            // this Try's own position (tail or not): every `?` is a possible early exit the moment it is
            // evaluated.
            // R173 — recorded WITH ITS POSITION rather than as a blanket empty root. Pre-order puts a
            // `?` BEFORE its own operand, which is what makes `let c = make()?;` read as "the value
            // does not exist yet at this exit" while `let g = G::new(); f()?;` reads as "it does".
            syn::Expr::Try(t) => {
                // R198 — directly inside an accumulating closure (not inside a closure nested in it).
                let fold_route =
                    self.fold_stack.last().filter(|(_, d)| d + 1 == self.closure_depth).map(|(q, _)| *q);
                let e = TryExit {
                    seq: self.seq,
                    src_seq: self.seq,
                    in_closure: self.closure_depth > 0,
                    fold_route,
                    interior: std::collections::HashSet::new(),
                };
                self.try_exits.push(e);
                // R194 — open this `?`'s operand scope for the child walk below.
                let mut spine = std::collections::HashSet::new();
                value_spine_addrs(&t.expr, &mut spine, (self.uses, self.returns, &self.call_shadow));
                self.open_tries.push((self.try_exits.len() - 1, spine));
            }
            syn::Expr::Assign(a) => match &*a.left {
                // `x = Guard::new()` — an escape only if `x` itself escapes. A MULTI-segment path is a
                // static/const (`GLOBAL = …`), which is storage this scope does not own.
                syn::Expr::Path(p) if p.qself.is_none() => {
                    self.note_frames(&a.right);
                    self.assigns
                        .push((p.path.get_ident().map(|i| i.to_string()), &a.right, self.seq));
                }
                // `self.g = …` / `xs[i] = …` / `*p = …` — stored somewhere this scope does not own.
                syn::Expr::Field(_) | syn::Expr::Index(_) | syn::Expr::Unary(_) => {
                    self.note_frames(&a.right);
                    self.assigns.push((None, &a.right, self.seq));
                    self.note_route_position(); // R709
                }
                // `_ = Guard::new();` — the DISCARD spelling. It is not an escape at all: the value is
                // dropped at the end of the statement, in THIS scope. Recording it as one made the
                // wildcard-assign position silent in every construction spelling and REGRESSED the
                // assoc-fn spelling, which the shipped code charged. (Caught by the position matrix,
                // not by reading the code.)
                _ => {}
            },
            syn::Expr::MethodCall(m) => {
                if let syn::Expr::Path(p) = &*m.receiver {
                    if let Some(id) = p.path.get_ident() {
                        for a in &m.args {
                            self.note_frames(a);
                        }
                        self.method_args
                            .push((id.to_string(), m.args.iter().collect()));
                    }
                }
            }
            // SUPPRESSED DESTRUCTORS. `mem::forget(g)` and `ManuallyDrop::new(g)` are the two std
            // spellings whose whole purpose is that the value's `Drop` never runs. Charging them is a
            // FABRICATION, not a conservative over-approximation, and it is one the shipped assoc-fn
            // route already made. Routed through the escape machinery rather than a special case at the
            // construction site, so the BOUND form (`let g = Guard::new(); mem::forget(g);`) and the
            // inline form (`ManuallyDrop::new(Guard(f))`) get the same answer. Matched on the LEAF
            // (`forget` / `ManuallyDrop::new`) so `std::mem::forget`, `mem::forget` and a
            // `use std::mem::forget;` bare call all land.
            syn::Expr::Call(c) => {
                // SOUNDNESS R209(b) — a call of a bare name in THIS frame (R303: not inside a closure).
                if self.closure_depth == 0 {
                    if let syn::Expr::Path(p) = &*c.func {
                        if let Some(id) = p.path.get_ident() {
                            *self.callee_calls.entry(id.to_string()).or_insert(0) += 1;
                        }
                    }
                }
                // R172 — the callee is not a construction site of its own, whatever it names.
                self.skip_sites.insert(&*c.func as *const syn::Expr as usize);
                if let syn::Expr::Path(p) = &*c.func {
                    let full = path_to_string(&p.path);
                    // SOUNDNESS R1125 — `Box::leak` / `Box::into_raw` (and `Rc`/`Arc::into_raw`) are the same
                    // contract: the allocation is handed out of Rust's ownership and its `Drop` does not run in
                    // this frame. `Box::leak(Box::new(RefCell::new(G::new()))).borrow()` charged `G::drop`
                    // (EXECUTED: 0 drops). Matched on the written `Type::fn` pair, so a local `leak` fn does not
                    // land; a `std::boxed::Box::leak` spelling does.
                    let leaks = ["Box::leak", "Box::into_raw", "Rc::into_raw", "Arc::into_raw"]
                        .iter()
                        .any(|l| full == *l || full.ends_with(&format!("::{l}")));
                    let suppresses = full == "forget"
                        || full.ends_with("mem::forget")
                        || full == "ManuallyDrop::new"
                        || full.ends_with("::ManuallyDrop::new")
                        || leaks;
                    if suppresses {
                        // An unconditional ESCAPE ROUTE, not an exit of this function — see `escapes`'s
                        // doc comment. Must NOT go through `roots`: it would then be intersected against
                        // an unrelated return/tail and could be vetoed by a path that never reaches this
                        // call at all.
                        for a in &c.args {
                            self.note_frames(a);
                            self.escapes.push((self.seq, a));
                        }
                        self.note_route_position(); // R709
                    }
                }
            }
            // A CLOSURE's own return value leaves the closure, and from there this scope cannot see
            // where it goes. Measured on sharded-slab: `Slab::get` builds its `Entry` inside
            // `shard.with_slot(key, |slot| … Some(Entry { .. }))` and returns it through TWO frames,
            // so without this the guard's `Drop` was charged to a `&self` accessor that releases
            // nothing. Closure bodies are walked lexically by the collector, so the two halves have
            // to agree about them. An unconditional ESCAPE ROUTE (see `escapes`'s doc comment), not an
            // exit of THIS function — the closure's return flows out through its own eventual
            // invocation, so it must not be intersected against this function's unrelated exits.
            syn::Expr::Closure(c) => {
                // A closure bound to a name is NOT an unconditional escape: `let f = || H::new("a");
                // let _ = f();` invokes it here and the value dies here, so charging is correct and the
                // old unconditional push certified the body pure. Whether it really escapes is decided
                // by the NAME, and `escape_from_root`'s `lets` fixpoint already answers that — it calls
                // `mark_escape` on this very closure expression when the name escapes, and
                // `for_each_value_child` now descends a closure's body so that reaches the
                // construction. An INLINE closure keeps the unconditional push: its value is handed to
                // something this scope cannot follow (sharded-slab's `shard.with_slot(key, |slot| …
                // Some(Entry { .. }))`, the case this arm was written for), so it must stay suppressed.
                self.note_frames(&c.body);
                for ip in &c.inputs {
                    self.note_unmodelled_binders(ip); // R323 — a closure parameter binds a name too
                }
                match self
                    .let_bound_closures
                    .get(&(e as *const syn::Expr as usize))
                    .cloned()
                {
                    Some(name) => {
                        let bind = self.closure_bind.get(&(e as *const syn::Expr as usize)).copied();
                        self.pending_closure_escapes.push((name, bind, &c.body, self.seq))
                    }
                    // SOUNDNESS R198 (collect arm) — an inline closure feeding a SHORT-CIRCUITING
                    // `collect` hands its value to std, which DROPS everything already collected when an
                    // element is `Err`/`None`. Its constructions are therefore not certified to escape.
                    None if self.maydrop_closures.contains(&(e as *const syn::Expr as usize)) => {
                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                            eprintln!("R198COLLECT"); // §E1 REACH COUNTER — the withdrawn route
                        }
                    }
                    None => self.escapes.push((self.seq, &c.body)),
                }
                self.note_route_position(); // R709 — a let-bound closure can become a route later
            }
            _ => {}
        }
        // SOUNDNESS R187 — A `?` INSIDE A LOOP IS LIVE FOR EVERYTHING THAT LOOP BODY BUILDS. R173 gave
        // each `?` a PRE-ORDER number and read it as evaluation order; in a loop the two disagree, because
        // the body runs again. `for it in items { let v = it?; out.push(H::new(v)); } Ok(out)` numbers the
        // `?` BEFORE the `H::new` it precedes in the source, so the positional filter kept `H` in the
        // escaping set and the drop that really runs on iteration 2 (executed: one `H::drop` in that frame)
        // was never charged — silent, and a REGRESSION against published 0.34.0, which vetoed blanket.
        // So when the loop closes, every `?` recorded inside it (condition INCLUDED — `while step(&mut n)?`
        // is re-evaluated after the body has built its value) moves to the loop's LAST position. That is
        // the smallest change that models re-entry: it can only ever move a `?` LATER, i.e. veto MORE, the
        // over-charging direction, and a construction AFTER the loop still outranks it, which is what keeps
        // R173's straight-line gains (`order`, `order_type`, `order_between`) and its loop-shaped sibling
        // (`for x in v { g(x)?; } let h = H::new(); Ok(h)`) intact.
        // A `?` in a CLOSURE inside the loop is NOT this function's exit and is left where it was — see
        // `closure_depth`. Nested loops rewrite twice, outermost last, which is correct and monotone.
        let loop_mark = matches!(e, syn::Expr::ForLoop(_) | syn::Expr::While(_) | syn::Expr::Loop(_))
            .then(|| self.try_exits.len());
        // SOUNDNESS R198 — an ACCUMULATING combinator's closure is a loop body. Its closure arguments are
        // registered before the children are walked, and every `?` recorded directly in one of them is
        // moved to the call's last position once it is walked (below), exactly as R187 moves a loop's.
        let fold_mark = match e {
            syn::Expr::MethodCall(m) if ACCUMULATING_COMBINATORS.contains(&m.method.to_string().as_str()) => {
                for a in &m.args {
                    if let syn::Expr::Closure(c) = a {
                        // An `async` closure or an async-block body defers to a poller's frame (R324):
                        // its `?` is not this frame's, so it is not registered.
                        if c.asyncness.is_none() && !matches!(&*c.body, syn::Expr::Async(_)) {
                            self.fold_closures.insert(a as *const syn::Expr as usize);
                        }
                    }
                }
                Some(self.try_exits.len())
            }
            _ => None,
        };
        if let syn::Expr::MethodCall(m) = e {
            if m.method == "collect" {
                let turbo = m.turbofish.as_ref().is_some_and(|tf| {
                    tf.args.iter().any(|a| matches!(a, syn::GenericArgument::Type(t) if short_circuit_target(t)))
                });
                if turbo || self.short_collects.contains(&(e as *const syn::Expr as usize)) {
                    let mut r: &syn::Expr = &m.receiver;
                    while let syn::Expr::MethodCall(inner) = r {
                        for a in &inner.args {
                            if let syn::Expr::Closure(c) = a {
                                if c.asyncness.is_none() && !matches!(&*c.body, syn::Expr::Async(_)) {
                                    self.maydrop_closures.insert(a as *const syn::Expr as usize);
                                }
                            }
                        }
                        r = &inner.receiver;
                    }
                }
            }
        }
        let fold_here = matches!(e, syn::Expr::Closure(_))
            && self.fold_closures.contains(&(e as *const syn::Expr as usize));
        if fold_here {
            self.fold_stack.push((self.seq, self.closure_depth));
        }
        // SOUNDNESS R324 — an ASYNC BLOCK defers execution exactly as a closure does, and
        // `for_each_child_block` descends `Async(x) => f(&x.block)`, so its statements were walked at
        // depth 0. R303 guarded the closure spelling of its own shape and left the async one open:
        // `let f = || H::new(); async move { f(); }` counted a discarded call as "in this frame",
        // withdrew the suppression, and charged a drop that happens in the POLLER's frame — executed,
        // 0 in-frame drops. `closure_depth` names DEFERRAL, not the `Closure` node.
        let in_closure = matches!(e, syn::Expr::Closure(_) | syn::Expr::Async(_));
        if in_closure {
            self.closure_depth += 1;
        }
        // SOUNDNESS R829 — a conditional's ARMS are walked inside their own branch frames; everything
        // else (and an `if`'s condition, a `match` scrutinee, a `for` iterable) exactly as before.
        let branched = match e {
            syn::Expr::If(x) => {
                let id = self.next_branch;
                self.next_branch += 1;
                self.branch_arms.insert(id, 2);
                // The ORDER the generic traversal used (condition, `else`, then-block) is kept: the
                // pre-order numbers are R173/R189's evaluation-order stand-in, and this change is not
                // allowed to move them.
                self.walk_expr(&x.cond);
                if let Some((_, el)) = &x.else_branch {
                    self.walk_arm_expr(id, 1, el);
                }
                self.walk_arm_block(id, 0, &x.then_branch);
                true
            }
            syn::Expr::Match(x) => {
                let id = self.next_branch;
                self.next_branch += 1;
                self.branch_arms.insert(id, x.arms.len());
                self.walk_expr(&x.expr);
                for (k, a) in x.arms.iter().enumerate() {
                    self.walk_arm_expr(id, k, &a.body);
                }
                true
            }
            syn::Expr::ForLoop(x) => {
                let id = self.next_branch;
                self.next_branch += 1;
                self.branch_arms.insert(id, 2);
                self.walk_expr(&x.expr);
                self.walk_arm_block(id, 0, &x.body);
                true
            }
            syn::Expr::While(x) => {
                let id = self.next_branch;
                self.next_branch += 1;
                self.branch_arms.insert(id, 2);
                self.walk_expr(&x.cond);
                self.walk_arm_block(id, 0, &x.body);
                true
            }
            _ => false,
        };
        if !branched {
        for_each_child_expr(e, &mut |c| self.walk_expr(c));
        // A nested block is walked ONLY to find further escape SITES (`return`, an assignment, a method
        // call on an escaping name). Its trailing expression is NOT a root: `let x = if c { Guard::new()
        // } else { … };` has an if-block whose tail is a value, but the value lands in `x`, not in the
        // caller. Treating every nested tail as a return made the ternary position silent in all five
        // construction spellings. Tail position propagates through `mark_escape`'s value-child walk
        // instead, which only ever descends from a genuine root.
        for_each_child_block(e, &mut |b| self.walk_block(b, false));
        }
        if in_closure {
            self.closure_depth -= 1;
        }
        if matches!(e, syn::Expr::Try(_)) {
            self.open_tries.pop(); // R194 — the operand scope closes with the `?`
        }
        if fold_here {
            self.fold_stack.pop();
        }
        if let Some(mark) = fold_mark {
            let end = self.seq;
            for t in &mut self.try_exits[mark..] {
                if t.fold_route.is_some() && t.seq < end {
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R198FOLD {} -> {end}", t.seq); // §E1 REACH COUNTER
                    }
                    t.seq = end;
                }
            }
        }
        if let Some(mark) = loop_mark {
            let end = self.seq; // every position inside this loop is <= this one
            for t in &mut self.try_exits[mark..] {
                if !t.in_closure && t.seq < end {
                    // §E1 HIT COUNTER — R187's branch is "a `?` inside a loop moved to the loop's end".
                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                        eprintln!("R187LOOPQ {} -> {end}", t.seq);
                    }
                    t.seq = end;
                }
            }
        }
    }
}

/// Mark one escaping expression: record any construction leaf it builds, any local NAME it hands
/// out, and recurse through the value positions that carry a value outward.
/// SOUNDNESS R1122 — the type names through which a value's destructor-bearing contents can be SHARED or
/// MOVED OUT behind a shared borrow: a refcount (`Rc::clone(&rc)` keeps the pointee alive after `rc` dies)
/// or an interior-mutability cell (`cell.borrow_mut().take()`, `Cell::take`, `Mutex`). Matched on any ident
/// in the tokens, so a third-party `triomphe::Arc` or `parking_lot::Mutex` reads the same. A DENYLIST of the
/// narrowing in `mark_escape`: a name on it keeps the shipped escape (silence), never a new charge.
fn is_shared_owner_ident(s: &str) -> bool {
    matches!(
        s,
        "Rc" | "Arc" | "Weak" | "Cell" | "RefCell" | "UnsafeCell" | "SyncUnsafeCell" | "OnceCell" | "OnceLock"
            | "LazyCell" | "LazyLock" | "Lazy" | "Mutex" | "RwLock" | "ReentrantMutex" | "AtomicPtr" | "ArcSwap"
            | "Gc"
    )
}

fn tokens_mention_shared_owner(ts: proc_macro2::TokenStream) -> bool {
    ts.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => is_shared_owner_ident(&i.to_string()),
        proc_macro2::TokenTree::Group(g) => tokens_mention_shared_owner(g.stream()),
        _ => false,
    })
}

struct SharedOwnerVisit(bool);
impl<'x> syn::visit::Visit<'x> for SharedOwnerVisit {
    fn visit_ident(&mut self, i: &'x syn::Ident) {
        if is_shared_owner_ident(&i.to_string()) {
            self.0 = true;
        }
    }
    fn visit_macro(&mut self, m: &'x syn::Macro) {
        if tokens_mention_shared_owner(m.tokens.clone()) {
            self.0 = true;
        }
        syn::visit::visit_macro(self, m);
    }
}

pub(crate) fn type_mentions_shared_owner(t: &syn::Type) -> bool {
    let mut v = SharedOwnerVisit(false);
    syn::visit::Visit::visit_type(&mut v, t);
    v.0
}

fn expr_mentions_shared_owner(e: &syn::Expr) -> bool {
    let mut v = SharedOwnerVisit(false);
    syn::visit::Visit::visit_expr(&mut v, e);
    v.0
}

/// SOUNDNESS R1122 — `init` builds a value this frame then OWNS OUTRIGHT: a struct literal, a tuple-struct /
/// `Type::assoc(..)` call, or a local factory whose recorded return is an owned (not borrowed) local type —
/// and nowhere in the expression, nor in any same-leaf factory's declared return (`ret_shared_key`), is a
/// shared-ownership or interior-mutability type. Anything else (a method call, a moved name, a macro, a
/// dependency or std call) answers `false`, i.e. keeps the shipped escape.
fn plain_owned_init(init: &syn::Expr, uses: &HashMap<String, String>, returns: &ReturnIndex) -> bool {
    let init = peel_paren_group(init);
    if expr_mentions_shared_owner(init) {
        return false;
    }
    match init {
        syn::Expr::Struct(_) => ctor_leaf_of_expr(init, uses, &FieldIndex::default(), returns).is_some(),
        syn::Expr::Call(c) => {
            let syn::Expr::Path(p) = &*c.func else { return false };
            if p.qself.is_some() {
                return false;
            }
            let written = path_to_string(&p.path);
            let leaf = written.rsplit("::").next().unwrap_or(&written);
            if returns.contains_key(&crate::model::ret_shared_key(leaf)) {
                return false;
            }
            ctor_leaf_from_call_path(&written, uses).is_some()
                || ctor_leaf_from_call_returns(&expand(&written, uses), returns).is_some()
        }
        _ => false,
    }
}

/// SOUNDNESS R1122 — the names a shared borrow of which is NOT an escape route (`mark_escape`): a `let`
/// whose every binding of that name is a `plain_owned_init`, or a by-value parameter `plain_params` lists
/// that the body never rebinds. A name bound by ANY other binder (a pattern, a closure parameter, a `let`
/// with no initialiser or a non-plain one) is left out — the scope-less key cannot tell two entities apart.
fn ref_transparent_names(
    block: &syn::Block,
    lets: &[(String, &syn::Expr)],
    plain_params: &[String],
    uses: &HashMap<String, String>,
    returns: &ReturnIndex,
) -> std::collections::HashSet<String> {
    struct Count(HashMap<String, usize>);
    impl<'x> syn::visit::Visit<'x> for Count {
        fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
            *self.0.entry(i.ident.to_string()).or_insert(0) += 1;
            syn::visit::visit_pat_ident(self, i);
        }
    }
    let mut binds = Count(HashMap::new());
    syn::visit::Visit::visit_block(&mut binds, block);
    let mut plain_lets: HashMap<&str, usize> = HashMap::new();
    let mut bad: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (n, init) in lets {
        if plain_owned_init(init, uses, returns) {
            *plain_lets.entry(n.as_str()).or_insert(0) += 1;
        } else {
            bad.insert(n.as_str());
        }
    }
    let mut out = std::collections::HashSet::new();
    for (n, k) in plain_lets {
        if !bad.contains(n) && binds.0.get(n).copied().unwrap_or(0) == k && !plain_params.iter().any(|p| p == n) {
            out.insert(n.to_string());
        }
    }
    for p in plain_params {
        if !binds.0.contains_key(p.as_str()) {
            out.insert(p.clone());
        }
    }
    out
}

/// SOUNDNESS R1122 — a by-value parameter whose declared type OWNS its value plainly: no reference or raw
/// pointer anywhere in it, no shared-ownership / interior-mutability type (`type_mentions_shared_owner`), and no
/// `impl`/`dyn`. Its shared borrow cannot carry it out of the callee.
pub(crate) fn plain_owned_param(ty: &syn::Type) -> bool {
    !type_borrows(ty)
        && !matches!(ty, syn::Type::ImplTrait(_) | syn::Type::TraitObject(_))
        && !type_mentions_shared_owner(ty)
}

fn mark_escape(
    e: &syn::Expr,
    lens: &MacroLens<'_>,
    guard: &mut Vec<String>,
    uses: &HashMap<String, String>,
    fields: &FieldIndex,
    returns: &ReturnIndex,
    m: &mut Marks,
) {
    if let Some(l) = ctor_leaf_of_expr(e, uses, fields, returns) {
        m.leaves.insert(l);
        // SOUNDNESS R172 — the ESCAPING construction site, address-keyed. `escaping_ctor_leaves`
        // suppresses a leaf only when every site of it in the body is in this set.
        m.sites.insert((e as *const syn::Expr as usize, 0));
    }
    if let syn::Expr::Path(p) = e {
        if p.qself.is_none() {
            if let Some(id) = p.path.get_ident() {
                m.names.insert(id.to_string());
            }
        }
    }
    // A FIELD/INDEX of a name also hands that name's storage outward (`fn into_inner(self) -> T
    // { self.0 }` must not charge `self`'s Drop — the value moves to the caller).
    // SOUNDNESS R209(b) — EXCEPT on a route whose value is DROP-FREE (`escape_from_root`'s R201 note):
    // there the projection copies or moves out plain data and the rest of the binding dies in this frame
    // (`let x = f(); x.0` over a closure building an `H` — EXECUTED: 1 drop, ABSENT before).
    if let syn::Expr::Field(f) = e {
        if let syn::Expr::Path(p) = &*f.base {
            if let Some(id) = p.path.get_ident().filter(|id| {
                // ONLY a `let`-bound name: a PARAMETER (`fn as_usize(self) -> usize { self.0 }`) keeps the
                // old reading, because the parameter-owned drop rule keys `self`'s type by LEAF and a
                // colliding leaf (tokio's many `State`s) would charge drop glue for a `Copy` value — the
                // first cut of this rule did exactly that on the corpus A/B.
                !lens.root_drop_free || !lens.let_names.is_some_and(|l| l.contains_key(&id.to_string()))
            }) {
                m.names.insert(id.to_string());
            }
        }
    }
    // `vec![Guard::new()]` / `Some(g)` written through a macro, in tail position. syn does not parse a
    // macro body, so without this the idiomatic collection literal reads as NOT escaping and every
    // `fn make() -> Vec<Guard> { vec![Guard::new()] }` fabricates the guard's Drop onto the factory.
    if let syn::Expr::Macro(mac) = e {
        // ONE READING, SHARED WITH THE SITE WALK. Before this, the two walks read a macro differently:
        // the site walk consulted the `macro_rules!` TEMPLATE index and re-read unparsable tokens as
        // statements (R203/R206/R207), and this one did neither — it parsed the invocation tokens as an
        // expression list and stopped. A construction the site walk can SEE and this walk cannot is a
        // site that can never be marked escaping, i.e. a FABRICATION; one this walk can see and the
        // site walk cannot is a leaf certified pure, i.e. a SILENT UNDER-REPORT. Both were live at
        // 7dfe710 and both are measured in the commit that adds this.
        let reading = macro_reading(mac, lens, &|n| guard.iter().any(|x| x == n));
        let ords = macro_reading_ordinals(&reading);
        let base = mac as *const syn::ExprMacro as usize;
        let mut sub = Marks { in_closure: m.in_closure, ..Default::default() };
        // R172 — the parsed forms are OWNED TEMPORARIES, so an address recorded under them dies with
        // this call and a later allocation could reuse one. Marked into a scratch `Marks`, then each
        // site RENUMBERED onto `macro_reading_ordinals`, the numbering the body walk also uses —
        // `vec![from_handle(q)]` beside a local `H::new(p)` has to distinguish the two, or the
        // published charge on that body stays lost (measured: `mixed_macro`).
        for one in &reading.token_exprs {
            mark_escape(one, lens, guard, uses, fields, returns, &mut sub);
        }
        // Region 0's NAMES are the caller's own tokens (`vec![g]` really does carry the local `g`
        // out) and are extended exactly as before this change.
        m.names.extend(std::mem::take(&mut sub.names));
        let region0_leaves = sub.leaves.clone();
        // Region 1 and 2 carry the macro's VALUE in exactly one position each — a block's TAIL. A
        // statement inside them runs and discards its value, so its constructions do NOT escape
        // through the invocation, which is the whole reason a template that pushes into a collection
        // (`{ let x = H::new($p); $o.push(x); }`) must stay charged while `mk_h!` (`{ H::new($p) }`)
        // must not. Marking only the tail is also the CHARGING direction: an escape mark suppresses.
        //
        // THEIR NAMES ARE DISCARDED, deliberately. `strip_dollars` renders `$o` as `o`, a name that
        // means nothing in the caller's body; extending `m.names` with it would let an unrelated local
        // of that name read as escaping — a silence, from a walk whose whole job here is to stop one.
        if let Some(b) = &reading.token_stmts {
            if let Some(t) = tail_expr_of(b) {
                mark_escape(t, lens, guard, uses, fields, returns, &mut sub);
            }
        }
        if !reading.template_arms.is_empty() {
            if let Some(name) = resolve_local_macro(mac, lens) {
                guard.push(name);
                for arm in &reading.template_arms {
                    if let Some(t) = tail_expr_of(arm) {
                        mark_escape(t, lens, guard, uses, fields, returns, &mut sub);
                    }
                }
                guard.pop();
            }
        }
        // §E1 HIT COUNTER, R229's SUPPRESSING half: a leaf that escapes through the macro's VALUE and
        // that only the template / statement-token reading can see. Before the shared reading these
        // never reached `Marks::leaves`, so the leaf was never in the escaping set and the collector's
        // own R48 expansion charged a construction that is handed to the caller.
        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
            for l in sub.leaves.difference(&region0_leaves) {
                eprintln!("R229ESCAPE {l}");
            }
        }
        m.leaves.extend(sub.leaves);
        // A site reached through a NESTED macro carries that macro's own temporary base, which dies
        // with this call. Compose it into THIS reading's space with `ord_nested`, exactly as the site
        // walk does — before this, such an entry was DROPPED, so a construction inside a nested macro
        // could never be marked escaping and the site walk had to leave it unrecorded to avoid
        // charging every one of them.
        let nested_base: HashMap<usize, usize> = nested_macro_nodes(&reading)
            .iter()
            .enumerate()
            .filter_map(|(j, n)| match n {
                NestedMacro::Expr(m) => Some((*m as *const syn::ExprMacro as usize, j)),
                NestedMacro::Stmt(_) => None,
            })
            .collect();
        // R189 — this renumbering reads `sub.sites` ONLY, and that is complete because `mark_escape`
        // never files a `via` site: the two kinds are separated by `escape_from_root`'s binding
        // fixpoint (`Marks::absorb_via`), which is not on this path. Asserted rather than commented,
        // because a `via` site silently dropped here would be a site that can never be marked
        // escaping — a FABRICATION, the direction this file is not allowed to be wrong in.
        debug_assert!(sub.via.is_empty(), "mark_escape must not produce `via` sites");
        for (addr, ord) in &sub.sites {
            // A site written DIRECTLY in this parse carries `ord == 0` and is renumbered onto this
            // reading's ordinals.
            if *ord == 0 {
                if let Some(o) = ords.get(addr) {
                    m.sites.insert((base, *o));
                }
            } else if let Some(j) = nested_base.get(addr) {
                m.sites.insert((base, ord_nested(*j, *ord)));
            }
        }
        return;
    }
    // BRANCH POINT — an `if`/`else` or `match` produces exactly ONE of its arms at runtime, so a NAME
    // only escapes THROUGH this expression if it is present in EVERY arm; one arm that doesn't use it
    // is a live counterexample (the value drops locally on that arm), same as an independent exit that
    // doesn't use it (`escaping_ctor_leaves`'s doc comment) — so NAMES are intersected across arms.
    //
    // LEAVES found DIRECTLY within one arm (a construction expression textually inside that arm's own
    // subtree, with no name indirection) are different: measured on lapin's `Channel::new` —
    // `let channel_closer = if id == 0 { None } else { Some(Arc::new(ChannelCloser::new(..))) };` — the
    // `else` arm both BUILDS and ESCAPES `ChannelCloser` in the same breath, and `then` never builds it
    // at all. Intersecting made the `then` arm's vacuous silence veto a fact the `then` arm has no
    // opinion on, reintroducing a silent under-report. A leaf discovered this way is a complete,
    // self-contained fact about the one arm that has it (whenever THAT arm runs, the construction and
    // its escape happen together, regardless of any sibling arm that never runs it at all) — so leaves
    // are UNIONED across arms, never intersected. This cannot reopen the bug this file exists to fix:
    // that bug was about a NAME bound BEFORE the branch, present on every path reaching it, whose FATE
    // the branch decides — untouched here, since such a leaf is never found by a direct in-arm
    // recursion (it only reaches `leaves` later, through `escape_from_root`'s `lets` fixpoint, keyed on
    // the intersected `names`). Every OTHER value-carrying position handled by `for_each_value_child`
    // below (`Struct`/`Tuple`/`Ok(x)`/…) is unconditional once its parent executes, so union-across-
    // children stays correct there too — `If`/`Match` are the only node kinds needing a NAME/leaf split.
    // SOUNDNESS R1122 — A SHARED BORROW OF A VALUE THIS FRAME OWNS IS NOT A ROUTE OUT OF IT. `Reference` is a
    // pass-through in `for_each_value_child`, so a tail `size_of_val(&h)` / `peek(&h)` / `ptr::eq(&h, &h)`
    // marked `h` escaping and its construction (or its by-value parameter) was suppressed — EXECUTED: one
    // `H::drop` in that frame each, ABSENT, `deny Fs` exit 0. Borrowck forbids any value derived from the
    // borrow to outlive `h`, which dies at this frame's end; so what the call returns cannot BE `h`. Two
    // ways the call CAN still hand `h`'s destructor-bearing contents out, and both keep the old escape:
    //   · `&mut h` — `mem::take`/`replace`/`swap` move the contents out (executed: 0 drops). Not narrowed.
    //   · a shared borrow of SHARED OWNERSHIP or INTERIOR MUTABILITY — `Rc::clone(&rc)` keeps the pointee
    //     alive, `take_it(&cell)` moves out of a `RefCell` (executed: 0 drops). `ref_transparent_names`
    //     admits a name only when every binding of it is a plain construction / plain-owned parameter
    //     that mentions none of those types, and a temporary only under the same test.
    // Not inside an escaping closure: a `move` closure CAPTURES `h` and carries it away (`Marks::in_closure`).
    if let (Some(plain), syn::Expr::Reference(r)) = (lens.ref_plain, e) {
        if !m.in_closure && r.mutability.is_none() {
            let inner = peel_paren_group(&r.expr);
            let transparent = match inner {
                syn::Expr::Path(p) => p.qself.is_none() && p.path.get_ident().is_some_and(|id| plain.contains(&id.to_string())),
                syn::Expr::Struct(_) | syn::Expr::Call(_) => plain_owned_init(inner, uses, returns),
                _ => false,
            };
            if transparent {
                if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                    eprintln!("R1122REF"); // §E1 REACH COUNTER — the changed branch only
                }
                return;
            }
        }
    }
    // SOUNDNESS R209(b) — `f()` of a let-bound closure whose uses are all calls: its value is the body's.
    if let (Some(inv), syn::Expr::Call(c)) = (lens.invoked, e) {
        if let syn::Expr::Path(p) = &*c.func {
            if let Some(body) = p.path.get_ident().and_then(|id| inv.get(&id.to_string())) {
                mark_escape(body, lens, guard, uses, fields, returns, m);
            }
        }
    }
    // SOUNDNESS R201 — see `escape_from_root`. An inline `async { .. }.await` is left to the old route
    // (its output IS its tail), and a closure's body answers to the closure's own return, never this one.
    if lens.root_drop_free {
        match e {
            syn::Expr::Await(a)
                if lens.futs.is_some_and(|(impls, lets)| future_ctor(&a.base, impls, Some(lets), uses, returns)) =>
            {
                if candor_report::env::trace("CANDOR_R201_INSTR") {
                    eprintln!("R201VETO"); // §E1 REACH COUNTER, on the CHANGED branch only
                }
                return;
            }
            syn::Expr::Closure(c) => {
                let plain = MacroLens { root_drop_free: false, ..*lens };
                mark_escape(&c.body, &plain, guard, uses, fields, returns, m);
                return;
            }
            _ => {}
        }
    }
    match e {
        syn::Expr::If(iff) => {
            let mut then_m = Marks { in_closure: m.in_closure, ..Default::default() };
            if let Some(t) = tail_expr_of(&iff.then_branch) {
                mark_escape(t, lens, guard, uses, fields, returns, &mut then_m);
            }
            // No `else` means the implicit value is `()`, which can carry no NAME — an empty set, which
            // (correctly) vetoes any name the `then` arm alone found. A `()`-typed branch cannot carry a
            // real leaf either (its tail would have to be unit-typed), so this never veto-by-omission a
            // leaf in practice; leaves are unioned regardless, per this fn's doc comment above.
            let else_m = match &iff.else_branch {
                Some((_, eb)) => {
                    let mut n = Marks { in_closure: m.in_closure, ..Default::default() };
                    mark_escape(eb, lens, guard, uses, fields, returns, &mut n);
                    n
                }
                None => Marks { in_closure: m.in_closure, ..Default::default() },
            };
            m.names.extend(then_m.names.intersection(&else_m.names).cloned());
            // Leaves AND their sites ride the same union rule (see the comment above): a construction
            // found directly inside one arm is a self-contained fact about that arm.
            m.leaves.extend(then_m.leaves.union(&else_m.leaves).cloned());
            m.sites.extend(then_m.sites.union(&else_m.sites).cloned());
            // R189 — `mark_escape` itself never files a `via` site (only `escape_from_root`'s
            // binding fixpoint does, through `absorb_via`), so these two sets are always empty here.
            // Carried anyway rather than dropped: a dropped set is a silent licence if that ever
            // changes, and the union is the same rule the `sites` line above uses.
            m.via.extend(then_m.via.union(&else_m.via).cloned());
            return;
        }
        // SOUNDNESS R200 (caller half) — A CALL WHOSE CALLEE PROVABLY RETURNS NOTHING CANNOT CARRY ITS
        // ARGUMENTS OUT IN ITS VALUE. `for_each_value_child` hands every `Call`'s arguments to the escape
        // walk (right for `Ok(g)`, `Box::new(g)`, a constructor), so in TAIL position `eat_opt(Some(H::new()))`
        // and `std::mem::drop(h)` marked the `H` escaping and the caller read ABSENT, while the same call
        // with a `;` charged (executed: 1 drop either way). See `call_returns_nothing` for what "provably"
        // admits; anything it refuses keeps the old walk.
        syn::Expr::Call(c) if !m.in_closure && call_returns_nothing(c, uses, returns, lens.shadow) => {
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                if let syn::Expr::Path(p) = &*c.func {
                    eprintln!("R200UNIT {}", path_to_string(&p.path)); // §E1 REACH COUNTER
                }
            }
            return;
        }
        // SOUNDNESS R1129 (std combinators) — `ok_or`/`unwrap_or`/`and`/`or`/`xor`/`get_or_insert`/`map_or`'s
        // DEFAULT carry their argument out on ONE outcome and DROP it on the other (`opt(n).ok_or(H::new())?`
        // on `Some`, `o.unwrap_or(H::new())` on `Some`, `gen(n).and(Ok(H::new()))?` on `Err` — EXECUTED: 1
        // drop each, ABSENT). An escape has to hold on EVERY path, so the argument is no value child here and
        // is charged as a may-drop, the same reading an `if`/`else` that escapes on one arm gets. Matched by
        // NAME (the escape walk cannot type a receiver): a local method of one of these names that always
        // keeps its argument is over-charged — the safe direction.
        syn::Expr::MethodCall(mc)
            if !m.in_closure
                && matches!(
                    mc.method.to_string().as_str(),
                    "ok_or" | "unwrap_or" | "and" | "or" | "xor" | "get_or_insert" | "map_or"
                ) =>
        {
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R1129STDALT {}", mc.method); // §E1 REACH COUNTER
            }
            // `map_or(default, f)`: only the default is conditional; `f`'s body is a closure route as before.
            if mc.method == "map_or" {
                for a in mc.args.iter().skip(1) {
                    mark_escape(a, lens, guard, uses, fields, returns, m);
                }
            }
            return;
        }
        // SOUNDNESS R1129 — an argument at an OPAQUE parameter position cannot come back out in the call's
        // value (the callee's signature names its type nowhere else), so it is no value child of the call:
        // `eat_gen_r(H::new(), n)` in tail position drops the `H` in the callee and its row cannot say so.
        syn::Expr::Call(c) if !m.in_closure && !opaque_call_positions(c, uses, returns, lens.shadow).is_empty() => {
            let opaque = opaque_call_positions(c, uses, returns, lens.shadow);
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                eprintln!("R1129OPAQUE"); // §E1 REACH COUNTER
            }
            for (i, a) in c.args.iter().enumerate() {
                if !opaque.contains(&i) {
                    mark_escape(a, lens, guard, uses, fields, returns, m);
                }
            }
            return;
        }
        syn::Expr::Match(mt) => {
            let mut arms = mt.arms.iter().map(|a| {
                let mut n = Marks { in_closure: m.in_closure, ..Default::default() };
                mark_escape(&a.body, lens, guard, uses, fields, returns, &mut n);
                n
            });
            if let Some(first) = arms.next() {
                let folded = arms.fold(first, |a, n| Marks {
                    in_closure: a.in_closure,
                    names: a.names.intersection(&n.names).cloned().collect(),
                    leaves: a.leaves.union(&n.leaves).cloned().collect(),
                    sites: a.sites.union(&n.sites).cloned().collect(),
                    // R189 — always empty here; see the `If` arm's note on why it is carried.
                    via: a.via.union(&n.via).cloned().collect(),
                });
                m.names.extend(folded.names);
                m.leaves.extend(folded.leaves);
                m.sites.extend(folded.sites);
                m.via.extend(folded.via);
            }
            return;
        }
        _ => {}
    }
    // R200 — a closure's body carries its captures with it; see `Marks::in_closure`.
    let was = m.in_closure;
    if matches!(e, syn::Expr::Closure(_)) {
        m.in_closure = true;
    }
    for_each_value_child(e, &mut |c| mark_escape(c, lens, guard, uses, fields, returns, m));
    m.in_closure = was;
}

/// SOUNDNESS R200 (caller half) — whether a call's value is `()` by a DECLARED fact, so that none of its
/// arguments can travel out through it. Two routes, both refusing anything not proven:
///
///   * std's `drop`: the written path EXPANDS to `std::mem::drop`/`core::mem::drop` (so `mem::drop` under
///     `use std::mem`, and any import alias, land); or it is the bare prelude `drop` — written as one
///     segment, NOT imported, NOT a local binding, and NO fn named `drop` in this crate returns a value.
///     That last clause is what makes a user's `fn drop(h: H) -> H { h }` win, and the expansion test is
///     what keeps `mymem::drop` (a local module's fn, expanded under the crate, never under `std`) on the
///     local route below instead of matching a suffix.
///   * a LOCAL fn item whose every same-leaf definition in the crate returns `()`: `unit_twin_key` present
///     and `ret_value_key` absent. Local means a bare, non-imported name that the body does not bind (a
///     parameter or closure named like a unit fn is a VALUE call), or a path written or expanding under
///     `crate::`/`self::`/`super::`.
///     A `Type::assoc(..)`, a dependency's or std's path, a method, a fn pointer and a closure are all
///     refused: a unit-returning leaf elsewhere in the crate says nothing about them.
///
/// STATED LIMIT: leaf-keyed, like the R165 route. A bare `f(h)` that resolves through a GLOB import to a
/// dependency's value-returning `f` while some module of this crate declares a unit `f` reads as unit.
fn call_returns_nothing(
    c: &syn::ExprCall,
    uses: &HashMap<String, String>,
    returns: &ReturnIndex,
    shadow: &std::collections::HashSet<String>,
) -> bool {
    let syn::Expr::Path(p) = &*c.func else { return false };
    if p.qself.is_some() {
        return false;
    }
    let written = path_to_string(&p.path);
    let expanded = expand(&written, uses);
    if matches!(expanded.as_str(), "std::mem::drop" | "core::mem::drop") {
        return true;
    }
    let bare = !written.contains("::") && !uses.contains_key(&written) && !shadow.contains(&written);
    let leaf = written.rsplit("::").next().unwrap_or(&written);
    let has_value = returns.contains_key(&crate::model::ret_value_key(leaf));
    if bare && written == "drop" && !has_value {
        return true; // the prelude `drop`, with no local `drop` fn that returns anything
    }
    let local = bare
        || expanded.starts_with("crate::")
        || ["crate::", "self::", "super::"].iter().any(|h| written.starts_with(h));
    local && !has_value && returns.contains_key(&crate::model::unit_twin_key(leaf))
}

/// SOUNDNESS R198 — iterator methods whose closure argument receives its own previous OUTPUT by value as
/// its next input (the accumulator), so a `?` inside that closure drops whatever the closure built on an
/// earlier invocation: `try_fold`/`try_rfold` (std, and rayon's `try_fold` of the same shape), `fold`/
/// `rfold` (a `?` there needs a `Try` accumulator, `fold(Ok(v), |acc, x| { let mut v = acc?; .. })`),
/// `reduce`/`try_reduce` (the accumulator is the previous item, by value).
///
/// OUT, each for a stated reason: `scan` (its state is `&mut`, owned by the adapter and dropped with it,
/// not at the closure's `?`); `try_for_each`/`for_each`/`map`/`filter_map`/`and_then`/`map_while` (no
/// value carried between invocations — what they push into is a capture this frame owns, already charged:
/// lv `a_tryforeach`); itertools' `fold_while`/`fold_ok` (the closure's return is not a `Try`, so it has
/// no `?` to take); an async closure or async-block body (its `?` runs in a poller's frame — R324). A
/// closure passed by NAME (`try_fold(v, f)`) is not seen: the let-bound closure route owns it.
const ACCUMULATING_COMBINATORS: &[&str] = &["fold", "try_fold", "rfold", "try_rfold", "reduce", "try_reduce"];

/// SOUNDNESS R198 (collect arm) — whether a written `collect` target SHORT-CIRCUITS: its outermost type
/// is `Result<..>`/`Option<..>` (std's `FromIterator` for both stops at the first `Err`/`None` and DROPS
/// what it had collected). `Vec<Result<..>>` does not, and is not matched.
fn short_circuit_target(t: &syn::Type) -> bool {
    match t {
        syn::Type::Paren(p) => short_circuit_target(&p.elem),
        syn::Type::Group(g) => short_circuit_target(&g.elem),
        syn::Type::Path(p) => p.path.segments.last().is_some_and(|s| {
            matches!(s.ident.to_string().as_str(), "Result" | "Option")
                && matches!(s.arguments, syn::PathArguments::AngleBracketed(_))
        }),
        _ => false,
    }
}

/// SOUNDNESS R198 (collect arm) — the address of `e` when it is a `.collect()` with no turbofish (a
/// turbofish answers for itself), looking through parentheses only.
fn bare_collect(e: &syn::Expr) -> Option<usize> {
    match e {
        syn::Expr::Paren(p) => bare_collect(&p.expr),
        syn::Expr::MethodCall(m) if m.method == "collect" && m.turbofish.is_none() => Some(e as *const syn::Expr as usize),
        _ => None,
    }
}

/// Value-position children of an expression — the positions through which a constructed value can
/// travel OUT of the expression it was written in (`Ok(g)`, `Owner { g }`, `(g, 1)`, `[g]`, `&g`,
/// `Box::new(g)`, `vec![g]`). Deliberately NOT the whole subtree: a `while` condition or a `for` iterator
/// carries nothing outward.
///
/// `If`/`Match` are DELIBERATELY ABSENT: unlike every case below, they are a FORK (exactly one arm
/// executes), so "found in a child" is not the right test for them — `mark_escape` intercepts both
/// before reaching this function and requires the name/leaf to be present in EVERY arm, never just one.
/// Two routes computing that one fact was exactly how the conditional-escape regression this replaces
/// opened (this fn used to answer "does any arm carry it", `mark_escape` had no opinion, and their
/// disagreement was silent); keeping only one route is the fix, not an incidental cleanup.
fn for_each_value_child<'a>(e: &'a syn::Expr, f: &mut dyn FnMut(&'a syn::Expr)) {
    match e {
        // SOUNDNESS R198/R209(b) — a closure's body is a value position OF THE CLOSURE: when the
        // closure value itself escapes this frame, everything its body constructs is built in some
        // later frame and is not this scope's to drop. Reached only from `mark_escape`, which is this
        // function's sole caller, and in practice only through `escape_from_root`'s `lets` fixpoint —
        // i.e. exactly when the name holding the closure was found to escape. Without this the narrowed
        // `Expr::Closure` arm in the collector would under-suppress a closure that IS handed away.
        syn::Expr::Closure(c) => f(&c.body),
        syn::Expr::Paren(p) => f(&p.expr),
        syn::Expr::Group(g) => f(&g.expr),
        syn::Expr::Try(t) => f(&t.expr),
        // SOUNDNESS R1127 — an AWAITED `async { .. }` block runs to completion right here and its value is its
        // TAIL: `async fn f() -> H { async { H::new() }.await }` hands the `H` to the caller (EXECUTED: 0 drops
        // here) and was charged because this walk stopped at the block. Its STATEMENTS are not value positions
        // (`async { let _g = H::new(); 1 }.await` still drops here). Only when awaited: a RETURNED async block
        // is a future whose `.await`s run later, and following its tail let the `Await` pass-through below
        // certify a consumed `JoinHandle` as carried out (async-std `OpenOptions::open`, measured) — so that
        // spelling keeps the shipped reading.
        syn::Expr::Await(a) => match peel_paren_group(&a.base) {
            syn::Expr::Async(b) => tail_expr_of(&b.block).into_iter().for_each(&mut *f),
            other => f(other),
        },
        syn::Expr::Reference(r) => f(&r.expr),
        syn::Expr::Unary(u) => f(&u.expr),
        syn::Expr::Cast(c) => f(&c.expr),
        syn::Expr::Unsafe(u) => tail_expr_of(&u.block).into_iter().for_each(&mut *f),
        syn::Expr::Block(b) => tail_expr_of(&b.block).into_iter().for_each(&mut *f),
        syn::Expr::Call(c) => c.args.iter().for_each(&mut *f),
        // ARGUMENTS ONLY, never the RECEIVER. `fn hash_xof(..) -> Result<()> { let mut h =
        // Hasher::new(t)?; h.update(data)?; h.finish_xof(buf) }` (openssl) has a tail method call whose
        // receiver is a local that DIES here — reading it as an escape suppressed the guard in every
        // such shape, which is the commonest way a local guard is used at all. And a receiver that
        // really IS consumed (`g.into_inner()`) hands the value to a callee that this same rule charges
        // for its by-value parameter, so the caller still inherits the effect transitively. Both
        // readings therefore land on "charge", by different routes; escaping the receiver only ever
        // lost rows.
        syn::Expr::MethodCall(m) => m.args.iter().for_each(f),
        syn::Expr::Struct(s) => s.fields.iter().for_each(|fv| f(&fv.expr)),
        syn::Expr::Tuple(t) => t.elems.iter().for_each(&mut *f),
        syn::Expr::Array(a) => a.elems.iter().for_each(&mut *f),
        syn::Expr::Repeat(r) => f(&r.expr),
        _ => {}
    }
}

/// SOUNDNESS R194 — THE VALUE SPINE of a `?`'s operand: every position from which the operand's own
/// RESULT can come. A construction here does not exist when that `?` takes its ERROR exit — the operand
/// returned `Err`/`None`, so it never produced the value — and charging its `Drop` fabricates an effect.
/// A construction ANYWHERE ELSE in the operand has already run by then and is live in this frame, which
/// is what `TryExit::interior` records.
///
/// SAY WHICH DIRECTION IT FAILS IN: this set is the EXEMPTION, so it is enumerated explicitly and every
/// shape not listed stays charged. Three exclusions are the load-bearing ones, each pinned by an
/// executed fixture whose `Drop` really runs in the caller's frame:
///   · `Reference` — `foo(&H::try_new(n)?)?` borrows a TEMPORARY that lives to the end of the
///     statement, so it dies on this `?`'s error exit (`attack_ref_arg`, 1 drop). Its by-value twin
///     `foo(H::try_new(n)?)?` is exempt through the `Call` args below, because a by-value argument is
///     MOVED into the callee and dies there (`spine_call_arg_byval`, 0 drops here, 1 in the callee —
///     which the caller inherits through the call edge, not through a local charge). Those two differ
///     by one `&` and by nothing else, which is why the descent has to stop at it.
///   · a `MethodCall`'s RECEIVER — `H::try_new(n)?.check()?` leaves the receiver a live temporary when
///     the second `?` fires (`attack_recv_chain`, 1 drop). `for_each_value_child` already refuses a
///     receiver for the neighbouring reason, so the two halves agree.
///   · a `Closure`/`Async` BODY and a block's non-tail STATEMENTS — `run_cb(|| { out.push(H::new());
///     .. })?` and `{ out.push(H::new()); gen(n) }?` store into a binding this frame owns
///     (`call_closure_operand_q`, `block_operand_q`, `attack_async_inline`, 1 drop each). A closure's
///     TAIL is a different matter and needs no exemption at all: it is already an unconditional escape
///     route, re-united after the positional filter, so no `?` can strip it (async-std's
///     `spawn_blocking(|| File::create(&p)).await?`).
/// The listed shapes are exactly the ones the audited corpus removals rely on: `Ok(Repr::new(s)?)`
/// (compact_str), `Ok(Self { inner: RsaPrivateKey::new(..)? })` (rsa, rusqlite), `Ok((Async::new(
/// stream)?, addr))` (async-io), `let raw = RawBatchCursor::generic_new(..)?` (mongodb, rdkafka).
type SpineCx<'c> = (&'c HashMap<String, String>, &'c ReturnIndex, &'c std::collections::HashSet<String>);

fn value_spine_addrs(e: &syn::Expr, out: &mut std::collections::HashSet<usize>, cx: SpineCx<'_>) {
    if !out.insert(e as *const syn::Expr as usize) {
        return; // already seen — a shared address cannot recur, but this keeps the walk total
    }
    match e {
        syn::Expr::Paren(p) => value_spine_addrs(&p.expr, out, cx),
        syn::Expr::Group(g) => value_spine_addrs(&g.expr, out, cx),
        // `(x?)?` / `X::new(..).await?` — the inner value is the outer operand's value.
        syn::Expr::Try(t) => value_spine_addrs(&t.expr, out, cx),
        // R1127 — an awaited `async { .. }`'s value is its tail; its statements stay interior (`attack_async_inline`).
        syn::Expr::Await(a) => match peel_paren_group(&a.base) {
            syn::Expr::Async(b) => tail_expr_of(&b.block).into_iter().for_each(|t| value_spine_addrs(t, out, cx)),
            other => value_spine_addrs(other, out, cx),
        },
        // A block's value is its TAIL; its statements are not on the spine (see above).
        syn::Expr::Block(b) => tail_expr_of(&b.block).into_iter().for_each(|t| value_spine_addrs(t, out, cx)),
        syn::Expr::Unsafe(u) => tail_expr_of(&u.block).into_iter().for_each(|t| value_spine_addrs(t, out, cx)),

        // A FORK: exactly one arm produced the operand's value, and whichever it was, an `Err` from it
        // constructed nothing. Every arm is therefore exempt, unlike `for_each_value_child`, which
        // refuses forks because it is asking the opposite question ("does this escape on EVERY path").
        syn::Expr::If(i) => {
            tail_expr_of(&i.then_branch).into_iter().for_each(|t| value_spine_addrs(t, out, cx));
            if let Some((_, e)) = &i.else_branch {
                value_spine_addrs(e, out, cx);
            }
        }
        syn::Expr::Match(m) => m.arms.iter().for_each(|a| value_spine_addrs(&a.body, out, cx)),
        // A by-value ARGUMENT is moved into the callee and dies in ITS frame. The callee PATH is not a
        // construction site at all (`skip_sites`), so it is not listed.
        // SOUNDNESS R1129 — EXCEPT an argument the callee cannot carry: a parameter OPAQUE to it (`T`/`impl
        // Trait` named nowhere else in its signature) is dropped there, but its row cannot say so, so the
        // charge has to stay here. `eat_gen_r(H::new(), n)?` — EXECUTED 1 drop, ABSENT before.
        syn::Expr::Call(c) => {
            let opaque = opaque_call_positions(c, cx.0, cx.1, cx.2);
            c.args.iter().enumerate().filter(|(i, _)| !opaque.contains(i)).for_each(|(_, a)| value_spine_addrs(a, out, cx))
        }
        syn::Expr::MethodCall(m) => m.args.iter().for_each(|a| value_spine_addrs(a, out, cx)),
        // Pure value composition: the parts move into the whole, which is the operand's value.
        syn::Expr::Tuple(t) => t.elems.iter().for_each(|x| value_spine_addrs(x, out, cx)),
        syn::Expr::Array(a) => a.elems.iter().for_each(|x| value_spine_addrs(x, out, cx)),
        syn::Expr::Struct(st) => st.fields.iter().for_each(|f| value_spine_addrs(&f.expr, out, cx)),
        _ => {}
    }
}

/// SOUNDNESS R201 — does `e` BUILD a value of a crate-local hand-written future type (`impls`: the local
/// `impl Future` types), so that `e.await` drops it in this frame? A struct literal or constructor call whose
/// type (`ctor_type`) is one, `Box::pin`/`Pin::new`/`Box::new` of such an expression, or a `let` name
/// (`lets`) bound to one. Anything else — an `async fn` call, an opaque value — answers `false`.
fn future_ctor(
    e: &syn::Expr,
    impls: &[String],
    lets: Option<&std::collections::HashSet<String>>,
    uses: &HashMap<String, String>,
    returns: &ReturnIndex,
) -> bool {
    let e = peel_paren_group(e);
    if let syn::Expr::Call(c) = e {
        if let syn::Expr::Path(p) = &*c.func {
            let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
            let n = segs.len();
            if n >= 2 && c.args.len() == 1 && matches!((segs[n - 2].as_str(), segs[n - 1].as_str()), ("Box", "pin") | ("Pin", "new") | ("Box", "new")) {
                return future_ctor(&c.args[0], impls, lets, uses, returns);
            }
        }
    }
    if let syn::Expr::Path(p) = e {
        if let Some(id) = p.path.get_ident() {
            return lets.is_some_and(|l| l.contains(&id.to_string()));
        }
    }
    if !matches!(e, syn::Expr::Call(_) | syn::Expr::Struct(_)) {
        return false;
    }
    ctor_type(e, uses, returns).is_some_and(|t| {
        let leaf = t.rsplit("::").next().unwrap_or(&t);
        impls.iter().any(|i| i == leaf)
    })
}

fn peel_paren_group(e: &syn::Expr) -> &syn::Expr {
    match e {
        syn::Expr::Paren(p) => peel_paren_group(&p.expr),
        syn::Expr::Group(g) => peel_paren_group(&g.expr),
        other => other,
    }
}

/// SOUNDNESS R2169 — whether a declared return type mentions `impl Trait` or `dyn Trait` anywhere (`-> impl Sized`,
/// `-> (u8, impl Sized)`, `-> Box<dyn Tr>`, `-> Option<impl Tr>`): the caller's R165 route reads a constructed leaf off the
/// declared return, and such a type names none, so an escaping construction's destructor is handed to the caller
/// (`FnInfo::ret_drops`) instead.
pub(crate) fn ret_mentions_opaque(out: &syn::ReturnType) -> bool {
    struct V(bool);
    impl<'a> syn::visit::Visit<'a> for V {
        fn visit_type_impl_trait(&mut self, _: &'a syn::TypeImplTrait) {
            self.0 = true;
        }
        fn visit_type_trait_object(&mut self, _: &'a syn::TypeTraitObject) {
            self.0 = true;
        }
    }
    let syn::ReturnType::Type(_, t) = out else { return false };
    let mut v = V(false);
    syn::visit::Visit::visit_type(&mut v, t);
    v.0
}

/// SOUNDNESS R201 — whether a function's declared RETURN type can carry no value with a destructor this
/// engine would charge: built only from primitives, `str`/`String`/`PathBuf`/`Duration`, references,
/// tuples/arrays/slices of those, and std containers (`Option`, `Result`, `Vec`, `Box`, maps, …) whose
/// type arguments are themselves drop-free. ANY other path — a crate type, a dependency type, a std type
/// not on the list (`io::Error` can wrap a boxed error), a generic parameter — and any `dyn`/`impl`
/// answers `false`, which keeps the old behaviour. A DENYLIST of the escape claim: forgetting a plain std
/// type here costs a missed charge, never a fabricated one.
pub(crate) fn ret_type_drop_free(out: &syn::ReturnType, uses: &HashMap<String, String>) -> bool {
    fn free(t: &syn::Type, uses: &HashMap<String, String>, d: u8) -> bool {
        if d > 8 {
            return false;
        }
        match t {
            syn::Type::Paren(p) => free(&p.elem, uses, d + 1),
            syn::Type::Group(g) => free(&g.elem, uses, d + 1),
            syn::Type::Reference(r) => free(&r.elem, uses, d + 1),
            syn::Type::Tuple(tt) => tt.elems.iter().all(|e| free(e, uses, d + 1)),
            syn::Type::Array(a) => free(&a.elem, uses, d + 1),
            syn::Type::Slice(s) => free(&s.elem, uses, d + 1),
            syn::Type::Never(_) => true,
            syn::Type::Path(p) if p.qself.is_none() => {
                let Some(seg) = p.path.segments.last() else { return false };
                let name = seg.ident.to_string();
                // A single-segment name the crate imports (or declares under `use`) is not std's.
                let written = p.path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::");
                let full = expand(&written, uses);
                let std_root = !full.contains("::") && !uses.contains_key(&name)
                    || matches!(full.split("::").next(), Some("std" | "core" | "alloc"));
                if !std_root {
                    return false;
                }
                let scalar = matches!(
                    name.as_str(),
                    "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
                        | "f32" | "f64" | "bool" | "char" | "str" | "String" | "PathBuf" | "Path" | "OsString"
                        | "Duration" | "Ordering"
                );
                let container = matches!(
                    name.as_str(),
                    "Option" | "Result" | "Vec" | "VecDeque" | "Box" | "Rc" | "Arc" | "HashMap" | "BTreeMap"
                        | "HashSet" | "BTreeSet" | "Cow"
                );
                let args: Vec<&syn::Type> = match &seg.arguments {
                    syn::PathArguments::None => Vec::new(),
                    syn::PathArguments::AngleBracketed(a) => {
                        let mut v = Vec::new();
                        for g in &a.args {
                            match g {
                                syn::GenericArgument::Type(t) => v.push(t),
                                syn::GenericArgument::Lifetime(_) => {}
                                _ => return false,
                            }
                        }
                        v
                    }
                    syn::PathArguments::Parenthesized(_) => return false,
                };
                if scalar {
                    return args.is_empty();
                }
                container && args.iter().all(|a| free(a, uses, d + 1))
            }
            _ => false,
        }
    }
    match out {
        syn::ReturnType::Default => true,
        syn::ReturnType::Type(_, t) => free(t, uses, 0),
    }
}

fn tail_expr_of(b: &syn::Block) -> Option<&syn::Expr> {
    match b.stmts.last() {
        Some(syn::Stmt::Expr(e, None)) => Some(e),
        _ => None,
    }
}

/// Sub-expressions to keep SCANNING for escape SITES (`return`/assignment/method-call), as opposed to
/// the narrower value-carrying positions above. This one is the whole expression subtree.
fn for_each_child_expr<'a>(e: &'a syn::Expr, f: &mut dyn FnMut(&'a syn::Expr)) {
    use syn::Expr::*;
    match e {
        Array(x) => x.elems.iter().for_each(f),
        Assign(x) => {
            f(&x.left);
            f(&x.right);
        }
        Await(x) => f(&x.base),
        Binary(x) => {
            f(&x.left);
            f(&x.right);
        }
        Break(x) => x.expr.iter().for_each(|e| f(e)),
        Call(x) => {
            f(&x.func);
            x.args.iter().for_each(&mut *f);
        }
        Cast(x) => f(&x.expr),
        Field(x) => f(&x.base),
        ForLoop(x) => f(&x.expr),
        Group(x) => f(&x.expr),
        If(x) => {
            f(&x.cond);
            if let Some((_, e)) = &x.else_branch {
                f(e);
            }
        }
        Index(x) => {
            f(&x.expr);
            f(&x.index);
        }
        Let(x) => f(&x.expr),
        Match(x) => {
            f(&x.expr);
            x.arms.iter().for_each(|a| f(&a.body));
        }
        MethodCall(x) => {
            f(&x.receiver);
            x.args.iter().for_each(&mut *f);
        }
        Paren(x) => f(&x.expr),
        Range(x) => {
            x.start.iter().for_each(|e| f(e));
            x.end.iter().for_each(|e| f(e));
        }
        Closure(x) => f(&x.body),
        Reference(x) => f(&x.expr),
        Repeat(x) => {
            f(&x.expr);
            f(&x.len);
        }
        Return(x) => x.expr.iter().for_each(|e| f(e)),
        Struct(x) => x.fields.iter().for_each(|fv| f(&fv.expr)),
        Try(x) => f(&x.expr),
        Tuple(x) => x.elems.iter().for_each(f),
        Unary(x) => f(&x.expr),
        While(x) => f(&x.cond),
        Yield(x) => x.expr.iter().for_each(|e| f(e)),
        _ => {}
    }
}

/// Blocks reachable from an expression, walked to find further escape SITES. A closure body is
/// included: `let f = || REGISTRY.push(Guard::new());` is walked lexically by the collector too, so
/// the two must agree about what it does.
fn for_each_child_block<'a>(e: &'a syn::Expr, f: &mut dyn FnMut(&'a syn::Block)) {
    use syn::Expr::*;
    match e {
        Block(x) => f(&x.block),
        Unsafe(x) => f(&x.block),
        If(x) => f(&x.then_branch),
        ForLoop(x) => f(&x.body),
        Loop(x) => f(&x.body),
        While(x) => f(&x.body),
        TryBlock(x) => f(&x.block),
        Async(x) => f(&x.block),
        // The closure's own tail was pushed as an escape ROOT above; its body is walked for further
        // sites through `for_each_child_expr`.
        Closure(_) => {}
        _ => {}
    }
}

/// ⟨peek-scope-attribution⟩ Every qual reachable by walking `rev` (callee -> callers, the inverse of the
/// normal `calls` graph) BACKWARD from `start` — i.e. `start` itself plus every ANCESTOR that could call
/// into it, directly or transitively. Cycle-safe (a `seen` set, not a depth bound): a caller cycle in real
/// code — mutual recursion, an event loop re-entering its own dispatcher — must not loop forever, and
/// candor's own call graph already tolerates cycles elsewhere (propagation runs to a fixpoint over the
/// SAME graph this inverts).
///
/// Used ONLY to widen which function NAMES a policy's scope string is tested against for a peeked
/// (excluded) finding — never to attribute the finding itself, and never to alter any inferred effect. A
/// normal (non-excluded) effect already gets this for free: propagation carries a callee's effect up
/// through every intermediate caller before the gate ever tests a scope string against a fn's OWN
/// (already-propagated) inferred set. This is the same treatment for the one edge the primary scan cannot
/// see at all — an excluded file's trait implementation — without re-running propagation or unioning the
/// excluded file into this scan's own universe.
pub(crate) fn reaching_ancestors<'a>(
    start: impl IntoIterator<Item = &'a str>,
    rev: &HashMap<&'a str, Vec<&'a str>>,
) -> std::collections::BTreeSet<String> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut stack: Vec<&str> = Vec::new();
    for s in start {
        if seen.insert(s.to_string()) {
            stack.push(s);
        }
    }
    while let Some(cur) = stack.pop() {
        if let Some(callers) = rev.get(cur) {
            for c in callers {
                if seen.insert((*c).to_string()) {
                    stack.push(c);
                }
            }
        }
    }
    seen
}

/// A FORMATTING macro: one whose `{}`/`{:?}` args are run through `Display::fmt`/`Debug::fmt` (#2). The
/// std family `format!`/`format_args!`/`print!`/`println!`/`eprint!`/`eprintln!`/`write!`/`writeln!` plus
/// the very common `panic!`/`assert!` family and `.to_string()` (handled at the method site, not here).
/// Only these implicitly format — a non-format macro never reaches a `Display`/`Debug` impl this way.
pub(crate) fn is_format_macro(leaf: &str) -> bool {
    matches!(
        leaf,
        "format"
            | "format_args"
            | "print"
            | "println"
            | "eprint"
            | "eprintln"
            | "write"
            | "writeln"
            | "panic"
            | "unreachable"
            | "todo"
            | "unimplemented"
            | "assert"
            | "assert_eq"
            | "assert_ne"
            | "debug_assert"
            | "debug_assert_eq"
            | "debug_assert_ne"
    )
}

/// The (trait leaf, method) a binary operator overloads to, for the operator-overload coercion (#4). The
/// dispatch receiver is the LEFT operand (Rust resolves `a OP b` as `<A>::method(a, b)`). Comparison ops
/// route through `PartialOrd::partial_cmp`/`PartialEq::eq` (the impl method, not the per-op `lt`/`gt`
/// which forward to it). Lazy boolean `&&`/`||` and plain assignment return None — no overload edge. The compound-assign
/// ops are their own family (`+=` is `AddAssign::add_assign`, SOUNDNESS R1177), dispatched on the left place.
/// SOUNDNESS R1131 — the operator trait (and the method its impl defines) an EXPLICIT method call spells:
/// `a.rem(b)` is `Rem::rem`, `a.ne(&b)` runs `PartialEq::eq`'s provided `ne`, `a.lt(&b)` `PartialOrd::partial_cmp`.
pub(crate) fn operator_method_trait(method: &str, argc: usize) -> Option<(&'static str, &'static str)> {
    Some(match (method, argc) {
        ("add", 1) => ("Add", "add"),
        ("sub", 1) => ("Sub", "sub"),
        ("mul", 1) => ("Mul", "mul"),
        ("div", 1) => ("Div", "div"),
        ("rem", 1) => ("Rem", "rem"),
        ("bitand", 1) => ("BitAnd", "bitand"),
        ("bitor", 1) => ("BitOr", "bitor"),
        ("bitxor", 1) => ("BitXor", "bitxor"),
        ("shl", 1) => ("Shl", "shl"),
        ("shr", 1) => ("Shr", "shr"),
        ("eq" | "ne", 1) => ("PartialEq", "eq"),
        ("partial_cmp" | "lt" | "le" | "gt" | "ge", 1) => ("PartialOrd", "partial_cmp"),
        // SOUNDNESS R1177 — the compound-assignment family, spelled as a method / UFCS call (`AddAssign::add_assign(&mut a, b)`).
        ("add_assign", 1) => ("AddAssign", "add_assign"),
        ("sub_assign", 1) => ("SubAssign", "sub_assign"),
        ("mul_assign", 1) => ("MulAssign", "mul_assign"),
        ("div_assign", 1) => ("DivAssign", "div_assign"),
        ("rem_assign", 1) => ("RemAssign", "rem_assign"),
        ("bitand_assign", 1) => ("BitAndAssign", "bitand_assign"),
        ("bitor_assign", 1) => ("BitOrAssign", "bitor_assign"),
        ("bitxor_assign", 1) => ("BitXorAssign", "bitxor_assign"),
        ("shl_assign", 1) => ("ShlAssign", "shl_assign"),
        ("shr_assign", 1) => ("ShrAssign", "shr_assign"),
        ("neg", 0) => ("Neg", "neg"),
        ("not", 0) => ("Not", "not"),
        _ => return None,
    })
}

pub(crate) fn binop_trait(op: &syn::BinOp) -> Option<(&'static str, &'static str)> {
    use syn::BinOp;
    Some(match op {
        BinOp::Add(_) => ("Add", "add"),
        BinOp::Sub(_) => ("Sub", "sub"),
        BinOp::Mul(_) => ("Mul", "mul"),
        BinOp::Div(_) => ("Div", "div"),
        BinOp::Rem(_) => ("Rem", "rem"),
        BinOp::BitAnd(_) => ("BitAnd", "bitand"),
        BinOp::BitOr(_) => ("BitOr", "bitor"),
        BinOp::BitXor(_) => ("BitXor", "bitxor"),
        BinOp::Shl(_) => ("Shl", "shl"),
        BinOp::Shr(_) => ("Shr", "shr"),
        BinOp::Eq(_) | BinOp::Ne(_) => ("PartialEq", "eq"),
        BinOp::Lt(_) | BinOp::Le(_) | BinOp::Gt(_) | BinOp::Ge(_) => ("PartialOrd", "partial_cmp"),
        // SOUNDNESS R1177 — a COMPOUND ASSIGNMENT is its own operator family: `a += b` runs `<A as AddAssign<B>>::
        // add_assign(&mut a, b)` and NEVER `Add` (rustc E0368 rejects `+=` on a type with only `Add`; EXECUTED,
        // rustagent-v058/fx/x177 `addonly`). The receiver is the left PLACE, so every left-operand route the binary
        // operators take applies unchanged. Before this the family returned `None` and formed no edge at all, local or
        // across the scan boundary: `a += L(2)` over an effectful `impl AddAssign for L` read ABSENT (EXECUTED, x177).
        BinOp::AddAssign(_) => ("AddAssign", "add_assign"),
        BinOp::SubAssign(_) => ("SubAssign", "sub_assign"),
        BinOp::MulAssign(_) => ("MulAssign", "mul_assign"),
        BinOp::DivAssign(_) => ("DivAssign", "div_assign"),
        BinOp::RemAssign(_) => ("RemAssign", "rem_assign"),
        BinOp::BitAndAssign(_) => ("BitAndAssign", "bitand_assign"),
        BinOp::BitOrAssign(_) => ("BitOrAssign", "bitor_assign"),
        BinOp::BitXorAssign(_) => ("BitXorAssign", "bitxor_assign"),
        BinOp::ShlAssign(_) => ("ShlAssign", "shl_assign"),
        BinOp::ShrAssign(_) => ("ShrAssign", "shr_assign"),
        _ => return None,
    })
}

/// True if `expr` is a `<recv>.into()` method call (no args), peeling effect-transparent wrappers — the
/// `.into()` coercion (#5) whose `From::from` target is the binding's annotated type.
pub(crate) fn expr_is_into_call(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::MethodCall(m) => m.method == "into" && m.args.is_empty(),
        syn::Expr::Reference(r) => expr_is_into_call(&r.expr),
        syn::Expr::Paren(p) => expr_is_into_call(&p.expr),
        syn::Expr::Group(g) => expr_is_into_call(&g.expr),
        _ => false,
    }
}

/// Which argument a format `{…}` hole references.
pub(crate) enum FmtArg {
    /// a bare `{}` / `{:?}` — the next positional value arg in order
    Implicit,
    /// an explicit positional index `{0}` / `{1:?}`
    Index(usize),
    /// a named or inline-captured hole (`{name}`, `{x:?}`) — references a `name = expr` named arg or,
    /// failing that, the same-named binding in scope (the inline capture). Carries the NAME so the
    /// formatting coercion can resolve it; it consumes no POSITIONAL slot either way.
    Named(String),
}

/// The VALUE of a `name = expr` format named-arg, when `e` is exactly that assignment for `name`
/// (`format!("{v}", v = x)` → `x`). `None` for a positional arg or a different name. Used so a NAMED
/// format hole charges the same stringification coercion a positional one does.
pub(crate) fn named_arg_value<'e>(e: &'e syn::Expr, name: &str) -> Option<&'e syn::Expr> {
    let syn::Expr::Assign(a) = e else { return None };
    let syn::Expr::Path(p) = &*a.left else { return None };
    (p.path.get_ident()? == name).then_some(&*a.right)
}

/// One parsed `{…}` hole of a format string: which arg it draws, and WHICH `std::fmt` trait it requests.
///
/// SOUNDNESS R388 — this carried a `debug: bool`, i.e. TWO of the NINE std format traits. A type
/// implementing only `LowerHex` and formatted `{:x}` was checked against `Display`, found not to
/// implement it, and — per the resolve-or-skip discipline, which never hedges to `Unknown` here — was
/// DROPPED SILENTLY. Measured: a `HexOnly` whose `fmt` writes a file reads ABSENT through `{:x}`, while
/// the byte-identical `Display` control through `{}` charges `['Fs']`.
pub(crate) struct FmtHole {
    pub(crate) arg: FmtArg,
    /// The `std::fmt` trait this hole's type char names — `Display` when the spec names none.
    pub(crate) trait_leaf: &'static str,
}

/// The `std::fmt` trait a format spec's TYPE names. The whole family, written out rather than the two
/// spellings that were implemented (R346).
///
/// `?` is tested FIRST and wins: `{:x?}` and `{:X?}` are `Debug` with hex-formatted integers, NOT
/// `LowerHex`/`UpperHex` — reading the trailing type char alone would send them to the wrong trait, which
/// is the same class of error as checking only two traits, one layer down.
pub(crate) fn fmt_trait_of_spec(spec: &str) -> &'static str {
    let t = spec.trim_end();
    if t.ends_with('?') {
        return "Debug";
    }
    if candor_report::env::trace("CANDOR_FMT_DEBUG") {
        if let Some(c) = t.chars().last() {
            if matches!(c, 'x' | 'X' | 'o' | 'b' | 'e' | 'E' | 'p') {
                eprintln!("R388HIT {t}");
            }
        }
    }
    match t.chars().last() {
        Some('x') => "LowerHex",
        Some('X') => "UpperHex",
        Some('o') => "Octal",
        Some('b') => "Binary",
        Some('e') => "LowerExp",
        Some('E') => "UpperExp",
        Some('p') => "Pointer",
        _ => "Display",
    }
}

/// Parse the `{…}` holes of a format string (`std::fmt` mini-grammar, the subset that matters for picking
/// the formatter trait). Handles `{{`/`}}` escapes, implicit (`{}`) vs indexed (`{0}`) vs named (`{x}`)
/// argument refs, and detects `Debug` via a `?`/`#?` type in the format spec after `:`. We do NOT resolve
/// width/precision `$`-args (a `{:.*}` / `{:1$}` extra positional) — at worst that misaligns one implicit
/// index, a benign miss (an edge to the wrong-but-also-local arg, or none), never a fabrication on a
/// non-local type. Best-effort and forgiving: a malformed hole is skipped.
pub(crate) fn parse_format_holes(fmt: &str) -> Vec<FmtHole> {
    let mut holes = Vec::new();
    let bytes: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            '{' => {
                if bytes.get(i + 1) == Some(&'{') {
                    i += 2; // escaped `{{`
                    continue;
                }
                // Read until the matching `}`.
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && bytes[j] != '}' {
                    j += 1;
                }
                if j >= bytes.len() {
                    break; // unterminated — malformed, stop
                }
                let inner: String = bytes[start..j].iter().collect();
                // Split off the format SPEC after the first `:`.
                let (name_part, spec) = match inner.split_once(':') {
                    Some((n, s)) => (n.trim(), s),
                    None => (inner.trim(), ""),
                };
                // R388 — the spec's TYPE names one of nine traits, not one of two. See
                // `fmt_trait_of_spec`: `?` wins over a preceding `x`/`X` because `{:x?}` is Debug.
                let trait_leaf = fmt_trait_of_spec(spec);
                let arg = if name_part.is_empty() {
                    FmtArg::Implicit
                } else if let Ok(idx) = name_part.parse::<usize>() {
                    FmtArg::Index(idx)
                } else {
                    FmtArg::Named(name_part.to_string())
                };
                holes.push(FmtHole { arg, trait_leaf });
                i = j + 1;
            }
            '}' => {
                i += if bytes.get(i + 1) == Some(&'}') { 2 } else { 1 }; // escaped `}}` or stray
            }
            _ => i += 1,
        }
    }
    holes
}

/// SOUNDNESS R828 — the trait LEAF an `impl <path> for X` block implements, with a RENAMED import
/// resolved. Every implementor index in this engine is keyed by trait leaf, and they all took the leaf
/// AS WRITTEN — so `use super::T10 as Renamed; impl Renamed for M10` filed `M10` under `Renamed`, a
/// trait that does not exist, and `T10`'s CHA and its published `interfaceUnion` row never saw the one
/// effectful implementor (`deny Fs` exit 0 while the program writes the file).
///
/// A one-segment path is expanded through the scope's `use` map and the LAST segment of what it names
/// is the trait's real leaf. Anything that does not expand to a plain identifier — no binding, a
/// sentinel, an alternation — keeps the written leaf, which is exactly the answer before this change.
/// A multi-segment path already ends in the trait's own name (a renamed MODULE does not rename the
/// trait), so it is untouched.
pub(crate) fn impl_trait_leaf(tr: &syn::Path, uses: &HashMap<String, String>) -> Option<String> {
    let written = tr.segments.last()?.ident.to_string();
    if tr.segments.len() != 1 || tr.leading_colon.is_some() {
        return Some(written);
    }
    let full = expand(&written, uses);
    let last = full.rsplit("::").next().unwrap_or(&full);
    let is_ident = !last.is_empty()
        && last.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && last.chars().all(|c| c.is_alphanumeric() || c == '_');
    if is_ident && last != written && candor_report::env::trace("CANDOR_VEINC_INSTR") {
        eprintln!("VEINC_RENAMED\t{written}\t{last}"); // §E1 REACH PROBE
    }
    Some(if is_ident { last.to_string() } else { written })
}

/// SOUNDNESS R2194 — the written ERROR type argument of a two-argument `Result<_, E>` (references and parens peeled off the
/// `Result`), whatever `E` is: a path, `Box<dyn ..>`, `impl Tr`, `&dyn Tr`.
pub(crate) fn result_err_syn_type(ty: &syn::Type) -> Option<&syn::Type> {
    let mut t = ty;
    loop {
        match t {
            syn::Type::Reference(r) => t = &r.elem,
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            _ => break,
        }
    }
    let syn::Type::Path(tp) = t else { return None };
    let seg = tp.path.segments.last()?;
    if tp.qself.is_some() || seg.ident != "Result" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return None };
    let args: Vec<&syn::Type> = a.args.iter().filter_map(|g| if let syn::GenericArgument::Type(t) = g { Some(t) } else { None }).collect();
    (args.len() == 2 && !matches!(args[1], syn::Type::Infer(_))).then(|| args[1])
}

/// SOUNDNESS R1196 — the ERROR type a `Result` TYPE carries, as the expanded path of its outer nominal (`Le`,
/// `crate::err::Le`, `Box`, `std::io::Error`): the second argument of a two-argument `Result<_, E>` (std's, or a
/// two-parameter alias of it — the second parameter is the error in every alias of `Result` that has one),
/// `std::io::Error` for `io::Result<_>`, `std::fmt::Error` for `fmt::Result`. `None` for anything else, for an `E`
/// that is (or is a reference to) one of `generics` — the caller's choice, not a type — and for an `_` or a
/// non-path `E`. This is the fact the expression typer drops (it records `Result` unwrapped to the `Ok` type), and it
/// feeds exactly one reader: R1186's conversion witness, which names the `From` source a dependency's `?` can run.
pub(crate) fn result_err_type(ty: &syn::Type, uses: &HashMap<String, String>, generics: &HashSet<String>) -> Option<String> {
    let mut t = ty;
    loop {
        match t {
            syn::Type::Reference(r) => t = &r.elem,
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            _ => break,
        }
    }
    let syn::Type::Path(p) = t else { return None };
    if p.qself.is_some() {
        return None;
    }
    let seg = p.path.segments.last()?;
    let args: Vec<&syn::Type> = match &seg.arguments {
        syn::PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|g| match g {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let full = expand(&path_to_string_lc(&p.path), uses);
    let name = seg.ident.to_string();
    if name == "Result" && args.len() == 2 {
        let mut e = args[1];
        while let syn::Type::Reference(r) = e {
            e = &r.elem;
        }
        let syn::Type::Path(ep) = e else { return None };
        if ep.qself.is_some() {
            return None;
        }
        if ep.path.segments.len() == 1 && generics.contains(&ep.path.segments[0].ident.to_string()) {
            return None;
        }
        return Some(expand(&path_to_string_lc(&ep.path), uses));
    }
    match (full.as_str(), args.len()) {
        ("std::io::Result" | "io::Result", 1) => Some("std::io::Error".to_string()),
        ("std::fmt::Result" | "fmt::Result" | "core::fmt::Result", 0) => Some("std::fmt::Error".to_string()),
        // SOUNDNESS R1197(b) — a one-argument `Name<T>` that is not std's may be a crate-local `Result` alias: a MARKER the
        // reader resolves through `model::result_alias_key` (and drops when the crate declares no such alias).
        (f, 1) if !matches!(f.split("::").next(), Some("std" | "core" | "alloc")) && !candor_report::env::switch("CANDOR_R1197B_OFF") => {
            Some(format!("{}{name}", crate::model::RESULT_ALIAS_MARK))
        }
        _ => None,
    }
}

/// SOUNDNESS R1186 — the Pass A facts of one hand-written `impl From<S> for U` / `impl TryFrom<S> for U` (`seg` is the
/// trait path's last segment, `target` the impl's unit type key): `(source leaf, target, target written bare)` per
/// source leaf. The source leaf is the OUTER nominal leaf of `S` (`Vec<u8>` → `Vec`), each element's of a slice, array
/// or tuple, and `*` when `S` is (or only names) one of the impl's own generic parameters — that impl converts any
/// type. "Bare" means the self type is a one-segment path this file does not import, so it MAY be the crate's own type
/// (`scan.rs` confirms with `model::nominal_key`); a bare name is never taken as proof of anything by itself.
pub(crate) fn from_impl_facts(
    im: &syn::ItemImpl,
    seg: &syn::PathSegment,
    target: &str,
    uses: &HashMap<String, String>,
) -> Vec<(String, String, bool)> {
    let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return Vec::new() };
    let Some(src) = a.args.iter().find_map(|g| match g {
        syn::GenericArgument::Type(t) => Some(t),
        _ => None,
    }) else {
        return Vec::new();
    };
    let generics: HashSet<String> = im
        .generics
        .params
        .iter()
        .filter_map(|g| match g {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            _ => None,
        })
        .collect();
    fn leaves(t: &syn::Type, generics: &HashSet<String>, out: &mut Vec<String>) {
        match peel_ty_refs(t) {
            syn::Type::Path(p) if p.qself.is_none() => {
                if let Some(s) = p.path.segments.last() {
                    let n = s.ident.to_string();
                    let l = if p.path.segments.len() == 1 && generics.contains(&n) { "*".to_string() } else { n };
                    if l != "Self" && !out.contains(&l) {
                        out.push(l);
                    }
                }
            }
            syn::Type::Slice(s) => leaves(&s.elem, generics, out),
            syn::Type::Array(s) => leaves(&s.elem, generics, out),
            syn::Type::Ptr(s) => leaves(&s.elem, generics, out),
            syn::Type::Tuple(tu) => tu.elems.iter().for_each(|e| leaves(e, generics, out)),
            // a qualified path, `impl Trait`, a fn pointer, a macro type: any source
            _ => {
                if !out.iter().any(|o| o == "*") {
                    out.push("*".to_string());
                }
            }
        }
    }
    let mut srcs = Vec::new();
    leaves(src, &generics, &mut srcs);
    if srcs.is_empty() {
        srcs.push("*".to_string());
    }
    let bare = match &*im.self_ty {
        syn::Type::Path(p) if p.qself.is_none() && p.path.leading_colon.is_none() && p.path.segments.len() == 1 => {
            let n = p.path.segments[0].ident.to_string();
            expand(&n, uses) == n
        }
        _ => false,
    };
    srcs.into_iter().map(|s| (s, target.to_string(), bare)).collect()
}

/// SOUNDNESS R828 — IMPLEMENTORS THE ITEM-LEVEL INDEX CANNOT NAME. A non-nominal implementor of a LOCAL
/// trait is RESOLVED (its method is a unit; recorded in `nonnominal`); every other one is recorded as the
/// R529 hedge records a block-nested one: into the SAME `nested_local` / `nested_foreign` sets, so every
/// consumer R529 already wired (the local dispatch hedge, the chained join, both union publications)
/// reads them without a second spelling of the rule.
///
/// Three positions, each one a real implementor that `trait_impls` never holds, so a `&dyn T` whose
/// other implementors are pure resolved to them and the row — and since R609 the PUBLISHED
/// `interfaceUnion` row — claimed purity over a body that writes a file:
///   * a NON-NOMINAL self type (`impl T5 for (u8, u8)`, `for &X`, `for [u8]`, `for fn()`):
///     `impl_type_name` returns `None`, so `collect_decls` records no CHA edge at all;
///   * an impl generated by a LOCAL `macro_rules!` (`macro_rules! mk { ($t:ident) => { impl T1 for $t
///     {..} } }`): the engine does not expand item macros, so the impl is never an item. The trait is
///     read off the macro's own tokens (a `$crate::` prefix is the crate itself); a trait spelled by a
///     metavariable (`impl $tr for $t`) cannot be named and is NOT recorded — the stated residual;
///   * `#[derive(Tr)]` naming a trait: the derive's expansion is the implementor. Recorded as a
///     whole-trait wildcard (`Tr::*`) because the derive's members are not in the source.
///
/// A member written as a metavariable (`fn $name`) is also recorded as the wildcard. The wildcard is
/// LOCAL-only: a foreign key needs the member, and a foreign trait with such an implementor stays the
/// residual it was.
///
/// DIRECTION: the hedged ones feed `Unknown` + `dispatch:<T>.<m>`, never an edge — the implementing body
/// has no unit to edge to — so a wrong entry costs an over-disclosure and never a purity claim. The
/// RESOLVED (non-nominal) ones edge to `{modpath}::{method}`; Pass B hedges instead when no unit carries
/// that qual, and a same-named free fn in the same module is unioned in (an over-charge, stated).
/// I1 stage 1 — the separator of a tagged `macro_rules!`-body hedge record: `{macro}␟{L|F|FN}␟{key}`.
pub(crate) const I1_TAG_SEP: char = '\u{1f}';

#[allow(clippy::too_many_arguments)] // I1: the tagged `macro_rules!`-body sink is the eighth
pub(crate) fn collect_opaque_trait_impls(
    items: &[syn::Item],
    include_tests: bool,
    modpath: &str,
    uses: &HashMap<String, String>,
    local: &mut std::collections::BTreeSet<String>,
    foreign: &mut std::collections::BTreeSet<String>,
    nonnominal: &mut std::collections::BTreeSet<String>,
    tagged: &mut std::collections::BTreeSet<String>,
) {
    fn record(
        tr: &syn::Path,
        members: &[String],
        uses: &HashMap<String, String>,
        local: &mut std::collections::BTreeSet<String>,
        foreign: &mut std::collections::BTreeSet<String>,
        why: &str,
    ) {
        if let Some((root, qual)) = foreign_trait_owner_qual(tr, uses) {
            for m in members.iter().filter(|m| m.as_str() != "*") {
                if candor_report::env::trace("CANDOR_VEINC_INSTR") {
                    eprintln!("VEINC_OPAQUE\t{why}\tforeign\t{root}#{qual}::{m}"); // §E1 REACH PROBE
                }
                foreign.insert(format!("{root}#{qual}::{m}"));
            }
            return;
        }
        let Some(leaf) = impl_trait_leaf(tr, uses) else { return };
        for m in members {
            if candor_report::env::trace("CANDOR_VEINC_INSTR") {
                eprintln!("VEINC_OPAQUE\t{why}\tlocal\t{leaf}::{m}"); // §E1 REACH PROBE
            }
            local.insert(format!("{leaf}::{m}"));
        }
    }
    for it in items {
        match it {
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — see `lang::CfgOffScope`
                    let sub = inner_module_impl_uses(uses, inner, include_tests);
                    let sub_mod = crate::decls::qualify(modpath, &m.ident.to_string());
                    collect_opaque_trait_impls(inner, include_tests, &sub_mod, &sub, local, foreign, nonnominal, tagged);
                }
            }
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                let Some((None, tr, _)) = &im.trait_ else { continue };
                if impl_type_name(&im.self_ty).is_some() {
                    continue; // nominal: `trait_impls` holds it
                }
                // A STRUCTURAL FORWARDER — a self type built only from the impl's OWN type parameters
                // (`impl<W: Write> Write for &mut W`, `impl<A: T, B: T> T for (A, B)`) — names no
                // implementor of its own: its body reaches the trait through those parameters, whose
                // implementors the CHA already holds. Not hedged. THE RESIDUAL: a forwarder whose body
                // ALSO performs an effect of its own is not disclosed by this rule.
                // SOUNDNESS R1292 — …BUT FOR A LOCAL TRAIT THE RESIDUAL IS REAL AND THE RESOLUTION IS FREE. windows' `impl<U:
                // ComInterface> TryIntoParam for &U` reaches a DIFFERENT trait (`self.cast()`, FFI), which no implementor
                // of `TryIntoParam` the CHA holds performs, and `TryIntoParam::try_into_param`'s union read `[]`. A local
                // forwarder's unit exists (`{modpath}::{method}`, minted below) and now types `self` by the parameter's
                // bounds (decls, R1292), so it is resolved like any non-nominal implementor: an edge to its own body,
                // never a hedge. A forwarder that only re-dispatches its own trait adds nothing the union does not
                // already hold. A FOREIGN trait's forwarder keeps the skip (its key has no spelling for the unit).
                if self_type_is_params_only(&im.self_ty, &im.generics) && foreign_trait_owner_qual(tr, uses).is_some() {
                    if candor_report::env::trace("CANDOR_VEINC_INSTR") {
                        eprintln!("VEINC_FORWARDER");
                    }
                    continue;
                }
                let members: Vec<String> = im.items.iter().filter_map(|ii| match ii {
                    syn::ImplItem::Fn(f) if include_tests || !is_cfg_test(&f.attrs) => Some(f.sig.ident.to_string()),
                    _ => None,
                }).collect();
                // A LOCAL trait: RESOLVE, don't hedge. `scan_items` mints each method as a unit under the
                // module path (`{modpath}::{method}` — there is no type name to put in it), so the
                // dispatch can edge to that unit; `nonnominal` records which unit answers which member.
                // A FOREIGN trait keeps the hedge: its key needs an owner-qualified implementor the
                // obligation-2 index has no spelling for.
                if foreign_trait_owner_qual(tr, uses).is_none() {
                    if let Some(leaf) = impl_trait_leaf(tr, uses) {
                        // SOUNDNESS R1034 — the unit is minted under the impl's own key now (`&str` → `str::m`),
                        // never as the free fn `{modpath}::{m}` it used to merge with.
                        let key = impl_key_avoiding_free_fns(im, items, uses);
                        for m in &members {
                            let q = match &key {
                                Some(k) => crate::decls::qualify(modpath, &format!("{k}::{m}")),
                                None => crate::decls::qualify(modpath, m),
                            };
                            if candor_report::env::trace("CANDOR_VEINC_INSTR") {
                                eprintln!("VEINC_NONNOMINAL\t{leaf}::{m}\t{q}"); // §E1 REACH PROBE
                            }
                            nonnominal.insert(format!("{leaf}::{m}\u{1f}{q}"));
                        }
                    }
                    continue;
                }
                record(tr, &members, uses, local, foreign, "nonnominal");
            }
            syn::Item::Macro(mm) if include_tests || !is_cfg_test(&mm.attrs) => {
                if !mm.mac.path.is_ident("macro_rules") {
                    continue;
                }
                let mut found: Vec<(syn::Path, Vec<String>)> = Vec::new();
                macro_token_impls(mm.mac.tokens.clone(), &mut found);
                // I1 stage 1 — tagged with the macro's name, so the merge retires the hedge once every invocation of it
                // was expanded (its impls then stand as units; `cache::retire_expanded`).
                let name = mm.ident.as_ref().map(|i| i.to_string());
                for (tr, members) in found {
                    match &name {
                        Some(n) => {
                            let (mut l, mut f) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
                            record(&tr, &members, uses, &mut l, &mut f, "macro");
                            tagged.extend(l.into_iter().map(|k| format!("{n}{I1_TAG_SEP}L{I1_TAG_SEP}{k}")));
                            tagged.extend(f.into_iter().map(|k| format!("{n}{I1_TAG_SEP}F{I1_TAG_SEP}{k}")));
                        }
                        _ => record(&tr, &members, uses, local, foreign, "macro"),
                    }
                }
            }
            syn::Item::Struct(_) | syn::Item::Enum(_) | syn::Item::Union(_) => {
                let attrs = match it {
                    syn::Item::Struct(s) => &s.attrs,
                    syn::Item::Enum(e) => &e.attrs,
                    syn::Item::Union(u) => &u.attrs,
                    _ => continue,
                };
                if !include_tests && is_cfg_test(attrs) {
                    continue;
                }
                for a in attrs.iter().filter(|a| a.path().is_ident("derive")) {
                    let Ok(paths) = a.parse_args_with(
                        syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated)
                    else { continue };
                    for p in paths {
                        let leaf = p.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                        // The toolchain's own derives implement toolchain traits: never a local leaf
                        // a consumer of this index asks about, so they are skipped rather than stored.
                        if matches!(leaf.as_str(), "Debug" | "Clone" | "Copy" | "PartialEq" | "Eq"
                            | "Hash" | "PartialOrd" | "Ord" | "Default")
                        {
                            continue;
                        }
                        record(&p, &["*".to_string()], uses, local, foreign, "derive");
                    }
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1034 (residual) — THE RECEIVER A NON-PATH IMPL'S METHODS ANSWER TO. A non-path self type
/// that collides with no free fn keeps the module-level qual it always had (`{modpath}::{m}`; see
/// `impl_key_avoiding_free_fns` for why it is not re-keyed), and a qual with no type segment is a key no
/// receiver-typed call can spell: `s.encode()` on `s: &str` is typed `str::encode`, `f.tk()` on `f: &Foo`
/// (or `f: Foo`, by autoref) is typed `Foo::tk`, and neither matched anything, so the caller read PURE over
/// an impl body that wrote a file. This records, per such method, `"{referent}::{m}\u{1f}{unit qual}\u{1f}{0|1}"`
/// (the last field: 1 when several non-path impls of the module merge into that qual) —
/// the REFERENT is the self type with its references peeled (`&'a str` → `str`, `&mut Foo` → `Foo`), which is
/// the spelling the receiver typing produces. Pass B admits it as a by_tail2 FALLBACK only where no
/// definition already claims that tail, so it can supply an edge and never displace or split an existing one.
///
/// Not recorded: a referent that is not a plain path (a slice, array, tuple — the receiver typing does not
/// type those, so no typed call could use the entry; they stay the residual), and a referent that is one of
/// the impl's OWN type parameters (`impl<T: Tr> Tr for &T` forwards to `T`'s implementor; it names no
/// receiver of its own).
pub(crate) fn collect_nonpath_receivers(
    items: &[syn::Item],
    include_tests: bool,
    modpath: &str,
    uses: &HashMap<String, String>,
    out: &mut std::collections::BTreeSet<String>,
) {
    for it in items {
        match it {
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977
                    let sub_mod = crate::decls::qualify(modpath, &m.ident.to_string());
                    // R1142 — the child's own `use` map (the scope `scan_items` / `collect_decls` give it), so the
                    // operator-impl test below resolves a renamed trait exactly as the unit's KEY was resolved.
                    let mut sub = crate::decls::submodule_uses(uses, inner, include_tests);
                    let mut alts = HashMap::new();
                    collect_item_uses(inner, include_tests, &mut sub, &mut alts);
                    collect_nonpath_receivers(inner, include_tests, &sub_mod, &sub, out);
                }
            }
            syn::Item::Impl(im) if include_tests || !is_cfg_test(&im.attrs) => {
                // SOUNDNESS R1131 — an operator impl on `&Name` is keyed `&Name::m`, and is NOT given the referent
                // fallback (`Name::m` -> `&Name::m`) the other non-path impls get: that fallback answered a BY-VALUE
                // operator's `Name::m` edge with the `&Name` units it never dispatches to (curve25519 `coset4`'s
                // three `self.0 + ..` run the macro-made by-value `<EdwardsPoint as Add>::add`; the fallback took
                // them to two `&EdwardsPoint::add` units and replaced a true `macro:` reason with `ambiguous:`).
                // The spellings that do reach the `&Name` impl are edged explicitly by the collector: the operator,
                // `a.rem(b)`, `Rem::rem(a, b)`, `<&B as Rem<&B>>::rem` and `<&B>::rem` (`edge_ufcs_operator`).
                if operator_ref_self(im, uses).is_some() {
                    continue;
                }
                if let Some(k) = impl_key_avoiding_free_fns(im, items, uses) {
                    // SOUNDNESS R1056 (residual) — a COLLIDING non-path impl is keyed under its own type
                    // (`str::m`, `[u8]::m`), a tail the typed call reaches with no alias. It is recorded with an
                    // EMPTY unit qual (which Pass B's alias builder skips) only so `NONPATH_RECV_TAILS` knows the
                    // tail exists: without it a `Vec`/`String`/slice receiver never formed the call at all.
                    if impl_type_name(&im.self_ty).is_none()
                        && (k == "str" || k.starts_with('[') || k.starts_with('('))
                        && !im.generics.type_params().any(|p| {
                            let id = p.ident.to_string();
                            k.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == id)
                        })
                    {
                        for ii in &im.items {
                            if let syn::ImplItem::Fn(f) = ii {
                                if include_tests || !is_cfg_test(&f.attrs) {
                                    out.insert(format!("{k}::{}\u{1f}\u{1f}0", f.sig.ident));
                                }
                            }
                        }
                    }
                    continue; // a path self type, or a colliding one already keyed under its own type
                }
                // How many non-path impl blocks of THIS module file a method of this name under the one
                // module-level qual: more than one means the unit is a MERGE of distinct bodies (`impl Enc
                // for &str` beside `impl Enc for &[u8]`), and an edge to it would charge one impl's effect
                // to a receiver that runs the other. Such an entry is marked SHARED and Pass B discloses
                // instead of edging.
                let shared_count = |m: &str| {
                    items.iter().filter(|o| match o {
                        syn::Item::Impl(oi) if (include_tests || !is_cfg_test(&oi.attrs))
                            && impl_key_avoiding_free_fns(oi, items, uses).is_none() =>
                        {
                            oi.items.iter().any(|x| matches!(x, syn::ImplItem::Fn(f) if f.sig.ident == m))
                        }
                        _ => false,
                    }).count()
                };
                let mut t: &syn::Type = &im.self_ty;
                loop {
                    t = match t {
                        syn::Type::Reference(r) => &r.elem,
                        syn::Type::Paren(p) => &p.elem,
                        syn::Type::Group(g) => &g.elem,
                        _ => break,
                    };
                }
                if matches!(t, syn::Type::Slice(_) | syn::Type::Array(_) | syn::Type::Tuple(_)) {
                    let Some(key) = nonpath_impl_recv_key(im) else { continue };
                    for ii in &im.items {
                        if let syn::ImplItem::Fn(f) = ii {
                            if !include_tests && is_cfg_test(&f.attrs) {
                                continue;
                            }
                            let m = f.sig.ident.to_string();
                            let shared = if shared_count(&m) > 1 { "1" } else { "0" };
                            out.insert(format!("{key}::{m}\u{1f}{}\u{1f}{shared}", crate::decls::qualify(modpath, &m)));
                        }
                    }
                    continue;
                }
                let syn::Type::Path(tp) = t else { continue };
                if tp.qself.is_some() {
                    continue;
                }
                let Some(seg) = tp.path.segments.last() else { continue };
                let referent = seg.ident.to_string();
                if im.generics.type_params().any(|p| p.ident == seg.ident) {
                    continue; // `impl<T> Tr for &T` — a forwarder, not a receiver
                }
                // SOUNDNESS R1649 — the impl's TRAIT leaf, a fourth field: where the referent's own tail is already claimed
                // by another impl (`impl AnyBackend for Conn` beside `impl Exec for &mut Conn`), which one a method call
                // runs is decided by which trait is in scope at the call, and Pass B needs the trait to ask.
                let tr_leaf = im
                    .trait_
                    .as_ref()
                    .and_then(|(_, tr, _)| impl_trait_leaf(tr, uses).or_else(|| tr.segments.last().map(|s| s.ident.to_string())))
                    .unwrap_or_default();
                for ii in &im.items {
                    if let syn::ImplItem::Fn(f) = ii {
                        if !include_tests && is_cfg_test(&f.attrs) {
                            continue;
                        }
                        let m = f.sig.ident.to_string();
                        let shared = if shared_count(&m) > 1 { "1" } else { "0" };
                        out.insert(format!(
                            "{referent}::{m}\u{1f}{}\u{1f}{shared}\u{1f}{tr_leaf}",
                            crate::decls::qualify(modpath, &m)
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1056 — the receiver key a SLICE / ARRAY / TUPLE impl (`impl Tr for &[u8]`, `for [T]`, `for (u8, u8)`) is
/// filed under in `NONPATH_RECV_TAILS`, spelled the way `impl_unit_type_name` spells it (`[u8]`, `[u8;_]`, `(u8,u8)`),
/// which is also what the collector builds from a receiver's element / per-position types. A key naming one of the impl's
/// OWN parameters (`impl<T: Tr> Tr for (T, u8)`) is a forwarder over T's implementors, not a receiver: `None`.
/// `impl<T> Tr for [T]` (or `[T; N]`) is not a forwarder: its body is the method EVERY slice (array) receiver runs,
/// whatever its element, and skipping it left `s.gen_w()` on `&[String]` / `Vec<String>` ABSENT over a write (EXECUTED,
/// scratchpad `rustagent-v044/fxvec2`). Filed under the wildcard element `[_]` / `[_;_]`, which the collector asks only
/// where no exact key answers. Where the body forwards to `T`'s own implementor (`for x in self { x.m() }`), that call is
/// the unit's bounded dispatch, the same over-approximation a generic caller already gets. A key that only CONTAINS a
/// parameter (`[Vec<T>]`, `(T, u8)`) is still skipped: no receiver forms it. SOUNDNESS R1494 — the same key files the
/// impl's R1145 operator summary (`decls`), so a caller handing such a method a std I/O handle resolves the writer.
pub(crate) fn nonpath_impl_recv_key(im: &syn::ItemImpl) -> Option<String> {
    let mut t: &syn::Type = &im.self_ty;
    loop {
        t = match t {
            syn::Type::Reference(r) => &r.elem,
            syn::Type::Paren(p) => &p.elem,
            syn::Type::Group(g) => &g.elem,
            _ => break,
        };
    }
    if !matches!(t, syn::Type::Slice(_) | syn::Type::Array(_) | syn::Type::Tuple(_)) {
        return None;
    }
    let key = impl_unit_type_name(t, &im.generics)?;
    let own = |k: &str| im.generics.type_params().any(|p| {
        let id = p.ident.to_string();
        k.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == id)
    });
    let elem_is_own_param = |e: &syn::Type| matches!(e, syn::Type::Path(tp)
        if tp.qself.is_none() && tp.path.get_ident()
            .is_some_and(|id| im.generics.type_params().any(|p| &p.ident == id)));
    match t {
        syn::Type::Slice(sl) if own(&key) && elem_is_own_param(&sl.elem) => Some("[_]".to_string()),
        syn::Type::Array(ar) if own(&key) && elem_is_own_param(&ar.elem) => Some("[_;_]".to_string()),
        _ if own(&key) => None,
        _ => Some(key),
    }
}

/// R828 — does a non-nominal self type mention ONLY the impl's own type parameters (at least one)?
fn self_type_is_params_only(ty: &syn::Type, generics: &syn::Generics) -> bool {
    let params: std::collections::HashSet<String> = generics.params.iter().filter_map(|g| match g {
        syn::GenericParam::Type(t) => Some(t.ident.to_string()),
        _ => None,
    }).collect();
    fn walk(t: &syn::Type, ps: &std::collections::HashSet<String>, seen: &mut bool) -> bool {
        match t {
            syn::Type::Reference(r) => walk(&r.elem, ps, seen),
            syn::Type::Ptr(p) => walk(&p.elem, ps, seen),
            syn::Type::Slice(s) => walk(&s.elem, ps, seen),
            syn::Type::Array(a) => walk(&a.elem, ps, seen),
            syn::Type::Paren(p) => walk(&p.elem, ps, seen),
            syn::Type::Group(g) => walk(&g.elem, ps, seen),
            syn::Type::Tuple(tu) => !tu.elems.is_empty() && tu.elems.iter().all(|e| walk(e, ps, seen)),
            syn::Type::Path(p) if p.qself.is_none() => match p.path.get_ident() {
                Some(id) if ps.contains(&id.to_string()) => { *seen = true; true }
                _ => false,
            },
            _ => false,
        }
    }
    let mut seen = false;
    !params.is_empty() && walk(ty, &params, &mut seen) && seen
}

/// R828 — every `impl <Trait> for <..> { .. }` written inside a `macro_rules!` body, as
/// `(trait path, member names)`. Token-level, because a macro body is not parseable as items: the arm
/// patterns and `$` metavariables are not Rust. A `$crate::` prefix is dropped (it IS this crate); a
/// trait path containing any other `$` is skipped, since nothing here can say which trait it names.
fn macro_token_impls(ts: proc_macro2::TokenStream, out: &mut Vec<(syn::Path, Vec<String>)>) {
    use proc_macro2::{Delimiter, TokenTree};
    let toks: Vec<TokenTree> = ts.into_iter().collect();
    let mut i = 0;
    while i < toks.len() {
        if let TokenTree::Group(g) = &toks[i] {
            macro_token_impls(g.stream(), out);
        }
        let is_impl = matches!(&toks[i], TokenTree::Ident(id) if id == "impl");
        if !is_impl {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        // skip `<...>` generics directly after `impl`
        if matches!(toks.get(j), Some(TokenTree::Punct(p)) if p.as_char() == '<') {
            let mut depth = 0i32;
            while j < toks.len() {
                if let TokenTree::Punct(p) = &toks[j] {
                    match p.as_char() {
                        '<' => depth += 1,
                        '>' => {
                            depth -= 1;
                            if depth == 0 {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                j += 1;
            }
        }
        let start = j;
        while j < toks.len() && !matches!(&toks[j], TokenTree::Ident(id) if id == "for") {
            if matches!(&toks[j], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace) {
                break; // an inherent `impl X { .. }` — no `for`
            }
            j += 1;
        }
        if j >= toks.len() || !matches!(&toks[j], TokenTree::Ident(id) if id == "for") {
            i += 1;
            continue;
        }
        let mut tr_toks: Vec<TokenTree> = toks[start..j].to_vec();
        // `$crate::Tr` names this crate's own trait.
        if matches!(tr_toks.first(), Some(TokenTree::Punct(p)) if p.as_char() == '$')
            && matches!(tr_toks.get(1), Some(TokenTree::Ident(id)) if id == "crate")
        {
            tr_toks.drain(0..2);
            while matches!(tr_toks.first(), Some(TokenTree::Punct(p)) if p.as_char() == ':') {
                tr_toks.remove(0);
            }
        }
        let has_meta = tr_toks.iter().any(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '$'));
        // find the body brace after the self type
        let mut k = j + 1;
        while k < toks.len() && !matches!(&toks[k], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace) {
            k += 1;
        }
        if has_meta || k >= toks.len() {
            i = j + 1;
            continue;
        }
        let path_ts: proc_macro2::TokenStream = tr_toks.into_iter().collect();
        let Ok(path) = syn::parse2::<syn::Path>(path_ts) else {
            i = j + 1;
            continue;
        };
        let mut members = Vec::new();
        if let TokenTree::Group(body) = &toks[k] {
            let bt: Vec<TokenTree> = body.stream().into_iter().collect();
            for w in 0..bt.len() {
                if matches!(&bt[w], TokenTree::Ident(id) if id == "fn") {
                    match bt.get(w + 1) {
                        Some(TokenTree::Ident(n)) => members.push(n.to_string()),
                        Some(TokenTree::Punct(p)) if p.as_char() == '$' => members.push("*".to_string()),
                        _ => {}
                    }
                }
            }
        }
        if !members.is_empty() {
            out.push((path, members));
        }
        i = k + 1;
    }
}

/// SOUNDNESS R732 / R754 — the FUNCTION NAME a `link!` invocation declares as a foreign import, or
/// `None` when the invocation is not that shape.
///
/// `windows_targets::link!("kernel32.dll" "system" fn CreateFileW(..) -> HANDLE)` (and its successor
/// `windows_link::link!`) expands to an `extern "system" { pub fn CreateFileW(..); }` block: a foreign
/// declaration in every sense `collect_decls`' `Item::ForeignMod` arm records, written in a spelling no
/// arm read. Recognised on the macro's LEAF plus the shape of its arguments — a LIBRARY-NAME string
/// literal first, then a `fn NAME` — rather than on the leaf alone, because `link` is an ordinary word
/// and a crate's own `link!` that declares a bodied fn is not a foreign boundary. The shape test is what
/// keeps an unrelated macro out; the failure it leaves is a third-party macro with this exact argument
/// shape that does NOT declare an import, which over-discloses (`Unknown`) and never silences.
pub(crate) fn link_macro_fn_name(mac: &syn::Macro) -> Option<String> {
    if mac.path.segments.last()?.ident != "link" {
        return None;
    }
    let toks: Vec<proc_macro2::TokenTree> = mac.tokens.clone().into_iter().collect();
    match toks.first()? {
        proc_macro2::TokenTree::Literal(l) if l.to_string().starts_with('"') => {}
        _ => return None,
    }
    toks.windows(2).find_map(|w| match (&w[0], &w[1]) {
        (proc_macro2::TokenTree::Ident(k), proc_macro2::TokenTree::Ident(n)) if k == "fn" => Some(n.to_string()),
        _ => None,
    })
}

// ── SOUNDNESS R145 — `include!` TEXT IS READ WHERE IT CAN BE, AND DISCLOSED WHERE IT CANNOT ─────────────
//
// THE DEFECT. `collect_decls` skips an item-position macro invocation, so `include!("gen.rs")` contributed
// no unit and no edge: a call into an included function was an unresolved bare call and the caller read
// PURE. Measured, EXECUTED (the file is written): an out-of-tree `include!` of a real `fs::write`, with
// `deny Fs caller` exiting 0 against an inline-write control exiting 1 — on a unit the engine CERTIFIES
// (`analyzed` counts it, `functions[]` omits it, no `unanalyzed`, no `outOfScope`).
//
// TWO ANSWERS, chosen by whether the producer can read the text:
//   * RESOLUTION — the target is a file this scan can read and does not already walk (an out-of-tree path,
//     a non-`.rs` extension like ICU's `*.rs.data`, a `concat!(env!("CARGO_MANIFEST_DIR"), ..)` path).
//     Its items are SPLICED into the invoking module in place of the macro, which is what rustc does: they
//     get the module's path, its `use` map and the invocation's own `#[cfg]`s, so every existing pass
//     reads them with no special case. A target the walk ALREADY reads (an in-tree `.rs` file) is left
//     alone — it is analysed as its own file today, and splicing it as well would emit every unit twice.
//   * DISCLOSURE — the path is not one this scan can know (`env!("OUT_DIR")`, the build-script convention,
//     or any env var other than `CARGO_MANIFEST_DIR`), or the file is missing or does not parse. The
//     invocation stays, tagged `OPAQUE_INCLUDE_ATTR`, and `scan.rs` hedges the calls whose callee that
//     module's namespace could be supplying (see `opaque_include_scope`).

/// The outer attribute a spliced item carries: the DISPLAY path of the file it came from, so `fn_locs`
/// can report the included file rather than the includer (the span's line is the included file's).
pub(crate) const INCLUDED_ATTR: &str = "candor_included";
/// The outer attribute an `include!` this scan could NOT read is tagged with. See `opaque_include_modules`.
pub(crate) const OPAQUE_INCLUDE_ATTR: &str = "candor_opaque_include";

fn marker_attr(text: &str) -> Option<syn::Attribute> {
    use syn::parse::Parser;
    syn::Attribute::parse_outer.parse_str(text).ok()?.into_iter().next()
}

pub(crate) fn has_marker(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(name))
}

/// The display path an `INCLUDED_ATTR` carries, if any.
pub(crate) fn included_label(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find(|a| a.path().is_ident(INCLUDED_ATTR)).and_then(|a| match &a.meta {
        syn::Meta::NameValue(nv) => match &nv.value {
            syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(s.value()),
            _ => None,
        },
        _ => None,
    })
}

/// An item's outer attributes, read-only — `item_attrs_mut`'s twin, for SOUNDNESS R977's `CfgOffScope`.
pub(crate) fn item_attrs(it: &syn::Item) -> &[syn::Attribute] {
    match it {
        syn::Item::Const(x) => &x.attrs,
        syn::Item::Enum(x) => &x.attrs,
        syn::Item::ExternCrate(x) => &x.attrs,
        syn::Item::Fn(x) => &x.attrs,
        syn::Item::ForeignMod(x) => &x.attrs,
        syn::Item::Impl(x) => &x.attrs,
        syn::Item::Macro(x) => &x.attrs,
        syn::Item::Mod(x) => &x.attrs,
        syn::Item::Static(x) => &x.attrs,
        syn::Item::Struct(x) => &x.attrs,
        syn::Item::Trait(x) => &x.attrs,
        syn::Item::TraitAlias(x) => &x.attrs,
        syn::Item::Type(x) => &x.attrs,
        syn::Item::Union(x) => &x.attrs,
        syn::Item::Use(x) => &x.attrs,
        _ => &[],
    }
}

pub(crate) fn item_attrs_mut(it: &mut syn::Item) -> Option<&mut Vec<syn::Attribute>> {
    Some(match it {
        syn::Item::Const(x) => &mut x.attrs,
        syn::Item::Enum(x) => &mut x.attrs,
        syn::Item::ExternCrate(x) => &mut x.attrs,
        syn::Item::Fn(x) => &mut x.attrs,
        syn::Item::ForeignMod(x) => &mut x.attrs,
        syn::Item::Impl(x) => &mut x.attrs,
        syn::Item::Macro(x) => &mut x.attrs,
        syn::Item::Mod(x) => &mut x.attrs,
        syn::Item::Static(x) => &mut x.attrs,
        syn::Item::Struct(x) => &mut x.attrs,
        syn::Item::Trait(x) => &mut x.attrs,
        syn::Item::TraitAlias(x) => &mut x.attrs,
        syn::Item::Type(x) => &mut x.attrs,
        syn::Item::Union(x) => &mut x.attrs,
        syn::Item::Use(x) => &mut x.attrs,
        _ => return None,
    })
}

/// Is this macro `include!` (bare, or `std::`/`core::`-qualified)? `include_str!`/`include_bytes!` are
/// different macros (a VALUE, never code) and are not matched.
pub(crate) fn is_include_macro(mac: &syn::Macro) -> bool {
    let segs: Vec<String> = mac.path.segments.iter().map(|s| s.ident.to_string()).collect();
    match segs.as_slice() {
        [one] => one == "include",
        [root, leaf] => leaf == "include" && (root == "std" || root == "core"),
        _ => false,
    }
}

/// The file an `include!` names, when the scan can know it without building: a string literal (relative
/// to the INVOKING file's directory, rustc's rule), or `concat!(env!("CARGO_MANIFEST_DIR"), "lit", ..)`.
/// `None` for anything else — chiefly `env!("OUT_DIR")`, which exists only inside a build.
pub(crate) fn include_target(mac: &syn::Macro, base_dir: &Path, manifest_dir: &Path) -> Option<std::path::PathBuf> {
    fn leaf_is(m: &syn::Macro, name: &str) -> bool {
        m.path.segments.last().is_some_and(|s| s.ident == name)
    }
    let e: syn::Expr = mac.parse_body().ok()?;
    match e {
        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(base_dir.join(s.value())),
        syn::Expr::Macro(m) if leaf_is(&m.mac, "concat") => {
            use syn::punctuated::Punctuated;
            let parts = m.mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated).ok()?;
            let mut out = String::new();
            for (i, p) in parts.iter().enumerate() {
                match p {
                    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => out.push_str(&s.value()),
                    syn::Expr::Macro(em) if i == 0 && leaf_is(&em.mac, "env") => {
                        let v: syn::LitStr = em.mac.parse_body().ok()?;
                        if v.value() != "CARGO_MANIFEST_DIR" {
                            return None;
                        }
                        out.push_str(manifest_dir.to_str()?);
                    }
                    _ => return None,
                }
            }
            let p = std::path::PathBuf::from(out);
            Some(if p.is_absolute() { p } else { base_dir.join(p) })
        }
        _ => None,
    }
}

/// What the splice needs to know about the scan, and what it reports back.
pub(crate) struct IncludeEnv<'a> {
    /// The scan root — `INCLUDED_ATTR` labels are relative to it when the target lies inside.
    pub(crate) root: &'a Path,
    pub(crate) manifest_dir: &'a Path,
    /// Canonical paths of every file the walk admitted. A target in here is left unspliced.
    pub(crate) walked: &'a std::collections::HashSet<std::path::PathBuf>,
    pub(crate) include_tests: bool,
}

/// Splice every readable item-position `include!` in `items` (and in their inline modules), tag every
/// unreadable one, and append to `read` the path of every target consulted — so the file's cache entry is
/// keyed on those bytes too (`include_closure_hash`). `base_dir` is the directory of the file the items
/// came from. Recursion into an included file's own `include!`s is bounded (depth 8, no cycles).
pub(crate) fn splice_includes(
    items: &mut Vec<syn::Item>,
    base_dir: &Path,
    env: &IncludeEnv<'_>,
    stack: &mut Vec<std::path::PathBuf>,
    read: &mut Vec<String>,
) {
    let old = std::mem::take(items);
    for mut it in old {
        match &mut it {
            syn::Item::Mod(m) if m.content.is_some() => {
                if let Some((_, inner)) = &mut m.content {
                    splice_includes(inner, base_dir, env, stack, read);
                }
                items.push(it);
            }
            syn::Item::Macro(m)
                if m.ident.is_none()
                    && is_include_macro(&m.mac)
                    && (env.include_tests || !is_cfg_test(&m.attrs)) =>
            {
                let target = include_target(&m.mac, base_dir, env.manifest_dir);
                let canon = target.as_ref().and_then(|t| t.canonicalize().ok());
                if let Some(t) = &target {
                    read.push(canon.as_ref().unwrap_or(t).to_string_lossy().into_owned());
                }
                if canon.as_ref().is_some_and(|c| env.walked.contains(c)) {
                    items.push(it); // read as its own file already — the status quo, see above
                    continue;
                }
                let parsed = canon
                    .as_ref()
                    .filter(|c| stack.len() < 8 && !stack.contains(c))
                    .and_then(|c| std::fs::read_to_string(c).ok().map(|t| (c.clone(), t)))
                    .and_then(|(c, t)| parse_file_2015_tolerant(&t).map(|(f, _)| (c, f)));
                match parsed {
                    Some((c, f)) => {
                        if candor_report::env::trace("CANDOR_VEINE_INSTR") {
                            eprintln!("VEINE_SPLICE\t{}", c.display()); // §E1 REACH PROBE
                        }
                        let label = c
                            .strip_prefix(env.root.canonicalize().unwrap_or_else(|_| env.root.to_path_buf()))
                            .map(|r| r.to_string_lossy().into_owned())
                            .unwrap_or_else(|_| c.to_string_lossy().into_owned());
                        let mut inner = f.items;
                        stack.push(c.clone());
                        let dir = c.parent().map(Path::to_path_buf).unwrap_or_default();
                        splice_includes(&mut inner, &dir, env, stack, read);
                        stack.pop();
                        let tag = marker_attr(&format!("#[{INCLUDED_ATTR} = {label:?}]"));
                        let outer = m.attrs.clone();
                        for mut x in inner {
                            if let Some(a) = item_attrs_mut(&mut x) {
                                // The invocation's own attributes (its `#[cfg]`s) govern every item it
                                // supplies — `#[cfg(feature = "x")] include!(..)` gates them all.
                                let mut merged = outer.clone();
                                merged.extend(tag.clone());
                                merged.append(a);
                                *a = merged;
                            }
                            items.push(x);
                        }
                    }
                    None => {
                        if candor_report::env::trace("CANDOR_VEINE_INSTR") {
                            eprintln!("VEINE_OPAQUE\t{}", m.mac.tokens); // §E1 REACH PROBE
                        }
                        m.attrs.extend(marker_attr(&format!("#[{OPAQUE_INCLUDE_ATTR}]")));
                        items.push(it);
                    }
                }
            }
            _ => items.push(it),
        }
    }
}

/// The cache key of a file whose parse READ other files: its own content hash, extended with the current
/// bytes (or absence) and walk status of every target its last parse consulted. With no targets this is
/// the plain hash, so a file with no `include!` keys exactly as before. Any change to an included file —
/// or a missing one appearing — moves the key and forces a re-parse, which is what keeps a warm
/// `--incremental` run from replaying a splice of bytes that are no longer there.
pub(crate) fn include_closure_hash(
    own: &str,
    targets: &[String],
    walked: &std::collections::HashSet<std::path::PathBuf>,
) -> String {
    if targets.is_empty() {
        return own.to_string();
    }
    let mut s = own.to_string();
    for t in targets {
        let p = Path::new(t);
        let h = std::fs::read(p).map(|b| crate::cache::fnv1a(&b)).unwrap_or_else(|_| "-".into());
        let w = p.canonicalize().ok().is_some_and(|c| walked.contains(&c));
        s.push_str(&format!("\u{1}{t}\u{2}{h}\u{2}{w}"));
    }
    crate::cache::fnv1a(s.as_bytes())
}

/// SOUNDNESS R145 — the modules (by qual) holding an `include!` this scan could NOT read.
pub(crate) fn collect_opaque_include_modules(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    out: &mut std::collections::BTreeSet<String>,
) {
    for it in items {
        match it {
            syn::Item::Macro(m) if m.ident.is_none() && has_marker(&m.attrs, OPAQUE_INCLUDE_ATTR) => {
                out.insert(modpath.to_string());
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let sub = if modpath.is_empty() { m.ident.to_string() } else { format!("{modpath}::{}", m.ident) };
                    collect_opaque_include_modules(inner, &sub, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R145 / R2130 — the module(s) a glob `use <prefix>::*;` written in `modpath` imports, crate-root-relative.
/// A `crate::`/`self::`/`super::` head anchors it; a relative head is read BOTH ways (`<here>::a` and the crate-root `a`),
/// since which one is meant needs name resolution this pass does not do — the extra reading can only widen a hedge.
/// One rule for a module-level glob (`collect_local_globs`) and a fn body's own (`decls::unread_hints`).
pub(crate) fn glob_targets(prefix: &[String], modpath: &str) -> Vec<String> {
    let join = |base: &[&str], rest: &[String]| {
        base.iter().map(|s| s.to_string()).chain(rest.iter().cloned()).collect::<Vec<_>>().join("::")
    };
    let here: Vec<&str> = if modpath.is_empty() { vec![] } else { modpath.split("::").collect() };
    let mut targets = Vec::new();
    match prefix.first().map(String::as_str) {
        Some("crate") => targets.push(join(&[], &prefix[1..])),
        Some("self") => targets.push(join(&here, &prefix[1..])),
        Some("super") => {
            let mut base = here.clone();
            let mut i = 0;
            while prefix.get(i).map(String::as_str) == Some("super") {
                base.pop();
                i += 1;
            }
            targets.push(join(&base, &prefix[i..]));
        }
        Some(_) => {
            targets.push(join(&here, prefix));
            targets.push(join(&[], prefix));
        }
        None => {}
    }
    targets
}

/// SOUNDNESS R145 — every CRATE-LOCAL glob import, as `"<importing module>\u{1}<imported module>"`. A
/// glob of a module whose namespace an unreadable `include!` supplies supplies the same unknown names to
/// the importer (libsqlite3-sys: `mod bindings { include!(OUT_DIR..) } pub use bindings::*;`). A relative
/// `use a::*` is recorded under both readings (`<here>::a` and the crate-root `a`), since which one is
/// meant needs name resolution this pass does not do; the extra reading can only widen the hedge.
pub(crate) fn collect_local_globs(
    items: &[syn::Item],
    modpath: &str,
    include_tests: bool,
    out: &mut std::collections::BTreeSet<String>,
) {
    fn walk(t: &syn::UseTree, prefix: &mut Vec<String>, modpath: &str, out: &mut std::collections::BTreeSet<String>) {
        match t {
            syn::UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                walk(&p.tree, prefix, modpath, out);
                prefix.pop();
            }
            syn::UseTree::Group(g) => {
                for x in &g.items {
                    walk(x, prefix, modpath, out);
                }
            }
            syn::UseTree::Glob(_) => {
                for tg in glob_targets(prefix, modpath) {
                    out.insert(format!("{modpath}\u{1}{tg}"));
                }
            }
            _ => {}
        }
    }
    for it in items {
        match it {
            syn::Item::Use(u) if include_tests || !is_cfg_test(&u.attrs) => {
                walk(&u.tree, &mut Vec::new(), modpath, out);
            }
            syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    let sub = if modpath.is_empty() { m.ident.to_string() } else { format!("{modpath}::{}", m.ident) };
                    collect_local_globs(inner, &sub, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1853 (rust-macropath L1(a)) — the names each module's namespace may hold that an unexpanded LOCAL item invocation
/// declares: its own (`macro_minted_free`, `"<module>\u{1}<name>"`), closed under crate-local glob imports exactly as
/// `opaque_include_scope` closes R145's modules (`use inner::*;` brings `inner`'s minted names into the importer).
pub(crate) fn minted_scope(
    free: &std::collections::HashSet<String>,
    globs: &std::collections::HashSet<String>,
) -> HashMap<String, std::collections::HashSet<String>> {
    let mut scope: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    for e in free {
        if let Some((m, n)) = e.split_once('\u{1}') {
            scope.entry(m.to_string()).or_default().insert(n.to_string());
        }
    }
    if scope.is_empty() {
        return scope;
    }
    let edges: Vec<(&str, &str)> = globs.iter().filter_map(|g| g.split_once('\u{1}')).collect();
    loop {
        let mut grew = false;
        for (from, to) in &edges {
            let Some(src) = scope.get(*to).cloned() else { continue };
            let dst = scope.entry(from.to_string()).or_default();
            for n in src {
                grew |= dst.insert(n);
            }
        }
        if !grew {
            return scope;
        }
    }
}

/// SOUNDNESS R145 — the closure of `opaque` under crate-local glob imports: every module whose namespace
/// may hold a name an unreadable `include!` supplied.
pub(crate) fn opaque_include_scope(
    opaque: &std::collections::HashSet<String>,
    globs: &std::collections::HashSet<String>,
) -> std::collections::HashSet<String> {
    let mut scope = opaque.clone();
    if scope.is_empty() {
        return scope;
    }
    let edges: Vec<(&str, &str)> = globs.iter().filter_map(|g| g.split_once('\u{1}')).collect();
    loop {
        let before = scope.len();
        for (from, to) in &edges {
            if scope.contains(*to) && !scope.contains(*from) {
                scope.insert(from.to_string());
            }
        }
        if scope.len() == before {
            return scope;
        }
    }
}

/// SOUNDNESS R1286 — a member of a std I/O trait (`std::io::{Write, Read, BufRead, Seek}`) that RUNS the
/// implementor's I/O: the required members and the provided methods defined by calling them, plus the
/// iterator-producing `bytes`/`lines`/`split`, whose `next` is the implementor's read (the `Iterator` that then
/// drives them is SPEC §4 territory and deliberately not hedged anywhere — R190(c)). NOT the plumbing that only
/// wraps the receiver (`by_ref`, `take`, `chain`). `tr` is the trait LEAF; a member the trait does not declare is
/// a false reason and answers `false` (`flush` on a `Read` bound is a builder-chain walk, never a dispatch).
pub(crate) fn is_driving_io_member(tr: &str, leaf: &str) -> bool {
    match tr {
        "Write" => matches!(
            leaf,
            "write" | "write_all" | "write_vectored" | "write_all_vectored" | "write_fmt" | "flush"
        ),
        "Read" => matches!(
            leaf,
            "read" | "read_exact" | "read_to_end" | "read_to_string" | "read_vectored" | "read_buf"
                | "read_buf_exact" | "bytes"
        ),
        "BufRead" => matches!(
            leaf,
            "fill_buf" | "consume" | "read_line" | "read_until" | "skip_until" | "lines" | "split"
                | "has_data_left"
        ),
        "Seek" => matches!(leaf, "seek" | "rewind" | "stream_position" | "stream_len" | "seek_relative"),
        _ => false,
    }
}

/// SOUNDNESS R1325 (rustagent-0415) — EVERY member std declares on `Read`/`Write`/`BufRead`/`Seek` (stable and the
/// unstable names a nightly crate can call), not only the driving ones. `collector::blanket_ext_over_std_io` treats a
/// leaf absent from this list as some OTHER trait's member, so a name missing here would mis-route a std call: the
/// list is closed on purpose and errs toward naming too much.
pub(crate) fn std_io_trait_member(tr: &str, leaf: &str) -> bool {
    let common = matches!(leaf, "by_ref");
    common
        || match tr {
            "Read" => matches!(
                leaf,
                "read" | "read_vectored" | "is_read_vectored" | "read_to_end" | "read_to_string" | "read_exact"
                    | "read_buf" | "read_buf_exact" | "bytes" | "chain" | "take"
            ),
            "Write" => matches!(
                leaf,
                "write" | "write_vectored" | "is_write_vectored" | "flush" | "write_all" | "write_all_vectored"
                    | "write_fmt"
            ),
            "BufRead" => {
                matches!(
                    leaf,
                    "fill_buf" | "consume" | "has_data_left" | "read_until" | "skip_until" | "read_line" | "split"
                        | "lines"
                ) || std_io_trait_member("Read", leaf)
            }
            "Seek" => matches!(leaf, "seek" | "rewind" | "stream_len" | "stream_position" | "seek_relative"),
            _ => true,
        }
}

/// SOUNDNESS R1295 — the std I/O handle inside a written std buffering wrapper type (`&mut BufReader<File>` ->
/// `std::fs::File`): the wrapper must expand to `std::io::{BufReader, BufWriter, LineWriter}` and its first type
/// argument to one of the byte-stream handles (`collector::std_io_handle`). `None` otherwise.
pub(crate) fn wrapped_io_handle(ty: &syn::Type, uses: &HashMap<String, String>) -> Option<String> {
    let t = peel_ty_refs(ty);
    let syn::Type::Path(tp) = t else { return None };
    if tp.qself.is_some() {
        return None;
    }
    let seg = tp.path.segments.last()?;
    if !matches!(seg.ident.to_string().as_str(), "BufReader" | "BufWriter" | "LineWriter") {
        return None;
    }
    let head = type_path(t, uses)?;
    if !matches!(head.as_str(), "std::io::BufReader" | "std::io::BufWriter" | "std::io::LineWriter") {
        return None;
    }
    let syn::PathArguments::AngleBracketed(a) = &seg.arguments else { return None };
    let inner = a.args.iter().find_map(|g| match g {
        syn::GenericArgument::Type(t) => Some(t),
        _ => None,
    })?;
    crate::collector::std_io_handle(&type_path(inner, uses)?)
}

/// SOUNDNESS R1286 — COULD `full` (a receiver bound's expanded spelling, `tr` its leaf) be std's I/O trait? `std::io::…`
/// (or `core::io::…`), or a bare leaf nothing rooted. A bare leaf is NOT evidence on its own — a `fmt::Write` bound on
/// an impl generic reaches a field receiver bare (regex-syntax) — so the collector's `is_io_bound` decides that case.
pub(crate) fn is_std_io_trait(full: &str, tr: &str) -> bool {
    matches!(tr, "Write" | "Read" | "BufRead" | "Seek")
        && (!full.contains("::") || full.starts_with("std::io::") || full.starts_with("core::io::"))
}

/// SOUNDNESS R981 — the members of the async abstractions (`futures_core::Stream`/`TryStream`,
/// `Future`, `futures_io`/`tokio::io` `AsyncRead`/`AsyncWrite`/`AsyncBufRead`) that RUN the abstraction:
/// the required `poll_*` members, and the extension-trait methods defined by calling them. A dispatch
/// through one of these on a bound the crate itself implements may land in the crate's own impl.
pub(crate) fn is_driving_async_member(leaf: &str) -> bool {
    matches!(
        leaf,
        "poll" | "poll_next" | "poll_read" | "poll_write" | "poll_flush" | "poll_close" | "poll_shutdown"
            | "poll_fill_buf" | "poll_write_vectored" | "poll_read_buf" | "try_poll" | "try_poll_next"
            | "poll_unpin" | "poll_next_unpin" | "try_poll_unpin" | "try_poll_next_unpin" | "now_or_never"
            | "next" | "try_next" | "collect" | "try_collect" | "for_each" | "try_for_each"
            | "for_each_concurrent" | "try_for_each_concurrent" | "fold" | "try_fold" | "count" | "forward"
            | "select_next_some" | "concat" | "into_future"
            | "read" | "read_exact" | "read_to_end" | "read_to_string" | "read_buf" | "read_line"
            | "read_until" | "fill_buf" | "write" | "write_all" | "write_vectored" | "write_buf"
            | "write_all_buf" | "flush"
    )
    // NOT `close`/`shutdown`: on a lock/channel the builder-chain walk carries the bound through
    // `self.inner.lock().close()` and named `dispatch:RawMutex.close` (futures-intrusive, measured) — a
    // false reason. `poll_close`/`poll_shutdown` above are the members those extension methods drive.
}

/// SOUNDNESS R988 — `pin_project_lite::pin_project! { struct S<D> { #[pin] inner: D, .. } }` declares its
/// struct INSIDE a macro, so the struct's fields were never indexed and every `this.inner` (through the
/// generated `project()`, typed as the struct by `type_of_method`) named nothing: tower's
/// `PendingRequestsDiscover::poll_next` and `Constant::poll_next` read pure over a `D: Discover` poll.
/// The body is ordinary item syntax (`#[pin]` and `#[project = ..]` are just attributes), so the STRUCT /
/// ENUM items it contains are spliced beside the invocation — declarations only: no fn is added, so the
/// `fn_locs` / `scan_items` lockstep is unaffected. The invocation stays, so nothing it may also generate
/// is claimed.
pub(crate) fn splice_pin_project(items: &mut Vec<syn::Item>) {
    let mut add: Vec<syn::Item> = Vec::new();
    for it in items.iter_mut() {
        // SOUNDNESS R960 — clang-sys declares all of libclang through its own `link!( pub fn clang_x(..);
        // .. )` macro, which expands to foreign imports; the declarations were invisible, so the crate's
        // report covered `clang_sys` while publishing no unit for `clang_createIndex`, and a chained
        // consumer (bindgen `BindgenContext::new`) read every libclang call PURE. A `link!` body that PARSES
        // as an `extern` block's items IS one — spliced as `extern "C" { .. }`, so R894 publishes each
        // `pub fn` as a `native:extern fn` unit. The windows `link!("dll" "abi" fn X(..))` shape does not
        // parse that way and keeps R754's route.
        if let syn::Item::Macro(m) = it {
            if m.ident.is_none() && m.mac.path.segments.last().is_some_and(|s| s.ident == "link") {
                use proc_macro2::{Delimiter, Group, Ident, Literal, Span, TokenStream, TokenTree};
                let mut ts = TokenStream::new();
                ts.extend([
                    TokenTree::Ident(Ident::new("extern", Span::call_site())),
                    TokenTree::Literal(Literal::string("C")),
                    TokenTree::Group(Group::new(Delimiter::Brace, m.mac.tokens.clone())),
                ]);
                if let Ok(fm) = syn::parse2::<syn::ItemForeignMod>(ts) {
                    if fm.items.iter().any(|f| matches!(f, syn::ForeignItem::Fn(_))) {
                        add.push(syn::Item::ForeignMod(fm));
                    }
                }
            }
        }
        match it {
            syn::Item::Macro(m) if m.ident.is_none() && m.mac.path.segments.last().is_some_and(|s| s.ident == "pin_project") => {
                if let Ok(f) = syn::parse2::<syn::File>(m.mac.tokens.clone()) {
                    for inner in f.items {
                        if matches!(inner, syn::Item::Struct(_) | syn::Item::Enum(_)) {
                            add.push(inner);
                        }
                    }
                }
            }
            syn::Item::Mod(md) => {
                if let Some((_, inner)) = &mut md.content {
                    splice_pin_project(inner);
                }
            }
            _ => {}
        }
    }
    items.extend(add);
}

/// SOUNDNESS R2168 — AN `impl` WRITTEN INSIDE A BODY IS A MODULE-LEVEL IMPL WITH NO UNIT. Pass A's walks recurse through
/// `Item::Mod` and nothing else, so `fn host() { impl Tr for H { fn go(&self) { fs::write(..) } } }` minted no `H::go` unit
/// and filed no implementor; the collector walks the nested body INSIDE `host` (charging `host`, by containment). A call
/// `H.go()` from anywhere else then found no method on `H` and read PURE (EXECUTED `cfgtwin/fx/r2168fx`: a fn body whose
/// host is never called, `const _: () = { .. }`, a method body, a generic impl, `<H as Tr>::go(&h)`, `HG.mk()`, all
/// `deny Fs` exit 0 on 0.44.3). Rust makes a trait or inherent impl visible crate-wide wherever it is written, so the
/// impl is here COPIED beside the item that contains it, where every Pass A index, `fn_locs` and the unit walk read it as
/// the module-level impl it is (the typer's join, too, now finds a unit inside the callee's range). The original stays in
/// the body, so what the host was charged by containment is unchanged: this can only ADD units and implementors.
///
/// SOUNDNESS R2178 — THE BLOCK'S SCOPE TRAVELS WITH THE COPY. A block that also declares items (`use`, `fn`,
/// `macro_rules!`, `struct`, `const`, `extern crate`, `type`, `mod`, a glob `use`) puts every one of them in scope for the
/// impl and for nothing at module level, and R2168 declined such a block outright, so rkyv's `#[cfg(feature =
/// "validation")] const _: () = { use bytecheck::CheckBytes; .. impl CheckBytes<C> for ArchivedDuration { .. } }` minted no
/// unit (EXECUTED `cfgtwin/fx/r2178fx`: every spelling `deny Fs` exit 0 on 0.44.3 and on R2168's main). The copy now
/// names, from module level, what the impl named inside its block (`scoped_impl_copy`):
/// - the HEADER (trait path, self type, generics, each member's signature) has every path whose head a block `use`
///   binds rewritten to that `use`'s target — a block's `use` is resolved from the enclosing MODULE exactly as a
///   module-level one is, so the target names the same item from there — and a block-local non-generic `type` alias is
///   replaced by what it aliases;
/// - every METHOD BODY opens with the block's `use`, `extern crate` and `macro_rules!` items, and with each other item
///   the impl names (transitively, by identifier; a body-local type brings its own impls), so the collector walks the
///   body under the scope the host's walk gave it (`local_uses`, `body_macros`, the block-item sentinels). A nested
///   item is charged to the body that holds it, so a named body-local `fn` is charged to the method that names it, and
///   an effectful one the impl does NOT name is not carried (the `r2178_fn_q` twin).
/// - a `#[cfg]` on any statement, expression, match arm, method or item between the host and the impl GATES the impl
///   and is carried onto the copy beside the host's own (a conjunction, as nesting is), as is `#[cfg_attr(p, cfg(q))]`
///   (read as `cfg(any(not(p), q))`); a `#[cfg_attr]` there with any other payload (an attribute macro may rewrite what it
///   decorates) is itself carried onto the copy (SOUNDNESS R2183), so the copy reads as any impl bearing that attribute does
///   (`r2178_cfgattrmac_e` reads its effect, a real macro payload adds `Unknown`); a `#[cfg]` in a position this walk does
///   not carry declines;
/// - a header name only a block glob can answer is that glob's; where two block globs (or one beside a module glob) could
///   each answer it, one copy is made per candidate: a crate that compiles has exactly one answer (E0659), and every other
///   copy names an item that does not exist and joins nothing.
///
/// Declined, each named on the reach trace (`R2178`, one line per impl per parse round): an impl whose self type or
/// trait is the block's own (`struct L; impl Tr for L`): nothing outside the block can name it, a value of it exists only
/// by running the host (charged by containment), and a `dyn` or generic dispatch on one is disclosed (`r2178_localdyn_e`,
/// `r2178_localgen_e` read `Unknown`); two glob-only names in one header; an item-position macro call in the block; the
/// uncarried-`cfg` case above.
///
/// Beside that, a copy is made only where the host carries only built-in attributes besides `#[cfg]` (an attribute
/// macro may rewrite the body; `#[test]` is a test); the host's own `#[cfg]` is carried onto the copy. An outer fn's
/// generics and `Self` are not in scope for a nested item in Rust, so nothing is lost on those.
pub(crate) fn splice_nested_impls(items: &mut Vec<syn::Item>, rel: &str) {
    struct Found {
        im: syn::ItemImpl,
        /// Every declaring item of every enclosing block, outermost first.
        ctx: Vec<syn::Item>,
        /// Every OTHER impl written in an enclosing block (a body-local type's impls travel with that type).
        ctx_impls: Vec<syn::ItemImpl>,
        /// The `#[cfg]`s that gate it between the host and the impl.
        gate: Vec<syn::Attribute>,
    }
    struct V {
        ctx: Vec<Vec<syn::Item>>,
        ctx_impls: Vec<Vec<syn::ItemImpl>>,
        found: Vec<Found>,
        gate: Vec<syn::Attribute>,
        /// Attributes this walk has carried (by address); any other `#[cfg]`/`#[cfg_attr]` it meets declines the host.
        carried: std::collections::HashSet<usize>,
        uncarried: bool,
    }
    impl V {
        /// Carry `attrs`' gates for the duration of `f`.
        fn gated(&mut self, attrs: &[syn::Attribute], f: impl FnOnce(&mut Self)) {
            let n = self.gate.len();
            for a in attrs {
                if a.path().is_ident("cfg") {
                    self.carried.insert(a as *const syn::Attribute as usize);
                    self.gate.push(a.clone());
                } else if a.path().is_ident("cfg_attr") {
                    self.carried.insert(a as *const syn::Attribute as usize);
                    if builtin_cfg_attr(a) {
                    } else if let Some(g) = cfg_attr_gate(a) {
                        self.gate.push(g);
                    } else {
                        // Any other payload (an attribute macro may rewrite what it decorates): the attribute itself travels
                        // onto the copy, so the copy reads as any impl carrying that attribute does (R2183).
                        self.gate.push(a.clone());
                    }
                }
            }
            f(self);
            self.gate.truncate(n);
        }
    }
    impl<'a> syn::visit::Visit<'a> for V {
        fn visit_block(&mut self, b: &'a syn::Block) {
            let mut decl = Vec::new();
            let mut imps = Vec::new();
            for s in &b.stmts {
                match s {
                    syn::Stmt::Item(syn::Item::Impl(im)) => imps.push(im.clone()),
                    syn::Stmt::Item(it) => decl.push(it.clone()),
                    _ => {}
                }
            }
            self.ctx.push(decl);
            self.ctx_impls.push(imps.clone());
            for (k, im) in imps.iter().enumerate() {
                // A NEGATIVE impl (`impl !Tr for T {}`) has no members and asserts the opposite of an implementor: never copied.
                if im.trait_.as_ref().is_some_and(|(bang, _, _)| bang.is_some()) {
                    continue;
                }
                let ctx: Vec<syn::Item> = self.ctx.iter().flatten().cloned().collect();
                let n = self.ctx_impls.len();
                let ctx_impls: Vec<syn::ItemImpl> = self
                    .ctx_impls
                    .iter()
                    .enumerate()
                    .flat_map(|(d, v)| v.iter().enumerate().filter(move |(j, _)| !(d + 1 == n && *j == k)).map(|(_, x)| x))
                    .cloned()
                    .collect();
                self.found.push(Found { im: im.clone(), ctx, ctx_impls, gate: self.gate.clone() });
            }
            syn::visit::visit_block(self, b);
            self.ctx.pop();
            self.ctx_impls.pop();
        }
        fn visit_item(&mut self, i: &'a syn::Item) {
            self.gated(item_attrs(i), |v| syn::visit::visit_item(v, i));
        }
        fn visit_local(&mut self, l: &'a syn::Local) {
            self.gated(&l.attrs, |v| syn::visit::visit_local(v, l));
        }
        fn visit_stmt_macro(&mut self, m: &'a syn::StmtMacro) {
            self.gated(&m.attrs, |v| syn::visit::visit_stmt_macro(v, m));
        }
        fn visit_expr(&mut self, e: &'a syn::Expr) {
            self.gated(every_expr_attr(e), |v| syn::visit::visit_expr(v, e));
        }
        fn visit_impl_item_const(&mut self, c: &'a syn::ImplItemConst) {
            self.gated(&c.attrs, |v| syn::visit::visit_impl_item_const(v, c));
        }
        fn visit_trait_item_const(&mut self, c: &'a syn::TraitItemConst) {
            self.gated(&c.attrs, |v| syn::visit::visit_trait_item_const(v, c));
        }
        fn visit_arm(&mut self, a: &'a syn::Arm) {
            self.gated(&a.attrs, |v| syn::visit::visit_arm(v, a));
        }
        fn visit_field_value(&mut self, f: &'a syn::FieldValue) {
            self.gated(&f.attrs, |v| syn::visit::visit_field_value(v, f));
        }
        fn visit_impl_item_fn(&mut self, m: &'a syn::ImplItemFn) {
            self.gated(&m.attrs, |v| syn::visit::visit_impl_item_fn(v, m));
        }
        fn visit_trait_item_fn(&mut self, m: &'a syn::TraitItemFn) {
            self.gated(&m.attrs, |v| syn::visit::visit_trait_item_fn(v, m));
        }
        // A declaration's own parts cannot hold a block that holds an impl (bar a const-expression length), so a gate on a
        // field, variant, parameter or generic parameter gates nothing this walk copies.
        fn visit_field(&mut self, f: &'a syn::Field) {
            self.gated(&f.attrs, |v| syn::visit::visit_field(v, f));
        }
        fn visit_variant(&mut self, x: &'a syn::Variant) {
            self.gated(&x.attrs, |v| syn::visit::visit_variant(v, x));
        }
        fn visit_pat_type(&mut self, x: &'a syn::PatType) {
            self.gated(&x.attrs, |v| syn::visit::visit_pat_type(v, x));
        }
        fn visit_receiver(&mut self, x: &'a syn::Receiver) {
            self.gated(&x.attrs, |v| syn::visit::visit_receiver(v, x));
        }
        fn visit_type_param(&mut self, x: &'a syn::TypeParam) {
            self.gated(&x.attrs, |v| syn::visit::visit_type_param(v, x));
        }
        fn visit_lifetime_param(&mut self, x: &'a syn::LifetimeParam) {
            self.gated(&x.attrs, |v| syn::visit::visit_lifetime_param(v, x));
        }
        fn visit_const_param(&mut self, x: &'a syn::ConstParam) {
            self.gated(&x.attrs, |v| syn::visit::visit_const_param(v, x));
        }
        fn visit_attribute(&mut self, a: &'a syn::Attribute) {
            if (a.path().is_ident("cfg") || a.path().is_ident("cfg_attr")) && !self.carried.contains(&(a as *const syn::Attribute as usize)) {
                self.uncarried = true;
            }
        }
    }
    fn builtin_path(p: &syn::Path) -> bool {
        if p.segments.len() == 2 {
            return p.segments.first().is_some_and(|s| s.ident == "rustfmt" || s.ident == "clippy");
        }
        p.get_ident().is_some_and(|i| {
            matches!(
                i.to_string().as_str(),
                "doc" | "allow" | "warn" | "deny" | "forbid" | "expect" | "inline" | "must_use" | "cold" | "track_caller"
                    | "deprecated" | "no_mangle" | "export_name" | "link_section" | "rustfmt"
            )
        })
    }
    /// `#[cfg_attr(pred, doc(..), allow(..))]` — a `cfg_attr` whose every payload attribute is built-in changes no item.
    fn builtin_cfg_attr(a: &syn::Attribute) -> bool {
        let Ok(list) = a.meta.require_list() else { return false };
        let Ok(args) = list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated) else {
            return false;
        };
        args.len() >= 2 && args.iter().skip(1).all(|m| builtin_path(m.path()))
    }
    /// `#[cfg_attr(p, cfg(q1), .., allow(..))]` — payloads that are `cfg`s (and built-ins) gate exactly as `#[cfg(any(not(p),
    /// all(q1, ..)))]` does. `None` for any other payload (an attribute macro may rewrite what it decorates).
    fn cfg_attr_gate(a: &syn::Attribute) -> Option<syn::Attribute> {
        let list = a.meta.require_list().ok()?;
        let args = list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated).ok()?;
        let mut it = args.iter();
        let pred = it.next()?;
        let mut qs = Vec::new();
        for m in it {
            if m.path().is_ident("cfg") {
                qs.push(m.require_list().ok()?.tokens.clone());
            } else if !builtin_path(m.path()) {
                return None;
            }
        }
        if qs.is_empty() {
            return None;
        }
        Some(syn::parse_quote!(#[cfg(any(not(#pred), all(#(#qs),*)))]))
    }
    /// Every expression's outer attributes (`expr_attrs` answers only the statement-position ones).
    fn every_expr_attr(e: &syn::Expr) -> &[syn::Attribute] {
        use syn::Expr as E;
        match e {
            E::Array(x) => &x.attrs,
            E::Assign(x) => &x.attrs,
            E::Async(x) => &x.attrs,
            E::Await(x) => &x.attrs,
            E::Binary(x) => &x.attrs,
            E::Block(x) => &x.attrs,
            E::Break(x) => &x.attrs,
            E::Call(x) => &x.attrs,
            E::Cast(x) => &x.attrs,
            E::Closure(x) => &x.attrs,
            E::Const(x) => &x.attrs,
            E::Continue(x) => &x.attrs,
            E::Field(x) => &x.attrs,
            E::ForLoop(x) => &x.attrs,
            E::Group(x) => &x.attrs,
            E::If(x) => &x.attrs,
            E::Index(x) => &x.attrs,
            E::Infer(x) => &x.attrs,
            E::Let(x) => &x.attrs,
            E::Lit(x) => &x.attrs,
            E::Loop(x) => &x.attrs,
            E::Macro(x) => &x.attrs,
            E::Match(x) => &x.attrs,
            E::MethodCall(x) => &x.attrs,
            E::Paren(x) => &x.attrs,
            E::Path(x) => &x.attrs,
            E::Range(x) => &x.attrs,
            E::RawAddr(x) => &x.attrs,
            E::Reference(x) => &x.attrs,
            E::Repeat(x) => &x.attrs,
            E::Return(x) => &x.attrs,
            E::Struct(x) => &x.attrs,
            E::Try(x) => &x.attrs,
            E::TryBlock(x) => &x.attrs,
            E::Tuple(x) => &x.attrs,
            E::Unary(x) => &x.attrs,
            E::Unsafe(x) => &x.attrs,
            E::While(x) => &x.attrs,
            E::Yield(x) => &x.attrs,
            _ => &[],
        }
    }
    fn builtin_attrs(attrs: &[syn::Attribute]) -> bool {
        attrs.iter().all(|a| builtin_path(a.path()) || (a.path().is_ident("cfg_attr") && builtin_cfg_attr(a)))
    }
    let trace = |im: &syn::ItemImpl, class: &str| {
        if reach_debug() {
            let s = syn::spanned::Spanned::span(im).start();
            let tr = im.trait_.as_ref().map(|(_, p, _)| quote::ToTokens::to_token_stream(p).to_string()).unwrap_or_default();
            let ty = quote::ToTokens::to_token_stream(&*im.self_ty).to_string();
            let fns = im.items.iter().filter(|i| matches!(i, syn::ImplItem::Fn(_))).count();
            // §E1 REACH COUNTER — one line per body-local impl per parse round; `rel:line:col` de-duplicates the rounds.
            eprintln!("R2178\t{class}\t{rel}:{}:{}\t{fns}\t{tr}\t{ty}", s.line, s.column + 1);
        }
    };
    let module = ModuleNames::of(items);
    let mut adds: Vec<(usize, Vec<syn::ItemImpl>)> = Vec::new();
    for (i, it) in items.iter_mut().enumerate() {
        if let syn::Item::Mod(md) = it {
            if let Some((_, inner)) = &mut md.content {
                splice_nested_impls(inner, rel);
            }
            continue;
        }
        let attrs: &[syn::Attribute] = match &*it {
            syn::Item::Fn(f) => &f.attrs,
            syn::Item::Impl(im) => &im.attrs,
            syn::Item::Trait(t) => &t.attrs,
            syn::Item::Const(c) => &c.attrs,
            syn::Item::Static(s) => &s.attrs,
            _ => continue,
        };
        // The host's own `#[cfg(..)]` travels with the copy (a `#[cfg(test)]` host's impl stays the test build's, and R977's
        // off-build reading applies to it as to its host); any other non-built-in attribute declines.
        let (cfgs, rest): (Vec<&syn::Attribute>, Vec<&syn::Attribute>) = attrs.iter().partition(|a| a.path().is_ident("cfg"));
        let cfgs: Vec<syn::Attribute> = cfgs.into_iter().cloned().collect();
        let rest_builtin = builtin_attrs(&rest.into_iter().cloned().collect::<Vec<_>>());
        let mut v = V {
            ctx: Vec::new(),
            ctx_impls: Vec::new(),
            found: Vec::new(),
            gate: Vec::new(),
            carried: attrs.iter().map(|a| a as *const syn::Attribute as usize).collect(),
            uncarried: false,
        };
        // The host's own attributes are read above, not as gates on the path.
        match &*it {
            syn::Item::Fn(f) => syn::visit::Visit::visit_item_fn(&mut v, f),
            syn::Item::Impl(im) => syn::visit::visit_item_impl(&mut v, im),
            syn::Item::Trait(t) => syn::visit::visit_item_trait(&mut v, t),
            syn::Item::Const(c) => syn::visit::visit_item_const(&mut v, c),
            syn::Item::Static(s) => syn::visit::visit_item_static(&mut v, s),
            _ => {}
        }
        if v.found.is_empty() {
            continue;
        }
        if !rest_builtin {
            v.found.iter().for_each(|f| trace(&f.im, "decline-attr"));
            continue;
        }
        // A `#[cfg]`/`#[cfg_attr]` this walk did not carry may gate the impl or a statement around it.
        if v.uncarried {
            v.found.iter().for_each(|f| trace(&f.im, "decline-cfg"));
            continue;
        }
        let mut copies = Vec::new();
        for f in v.found {
            let made = if f.ctx.is_empty() {
                trace(&f.im, if f.gate.is_empty() { "hoist" } else { "hoist-gated" });
                vec![f.im]
            } else {
                match scoped_impl_copy(&f.im, &f.ctx, &f.ctx_impls, &module) {
                    Ok(v) => {
                        let class = match (v.len() > 1, f.gate.is_empty()) {
                            (true, _) => "hoist-scoped-globs",
                            (false, true) => "hoist-scoped",
                            (false, false) => "hoist-scoped-gated",
                        };
                        trace(&f.im, class);
                        v
                    }
                    Err(why) => {
                        trace(&f.im, why);
                        continue;
                    }
                }
            };
            for mut im in made {
                let mut a = cfgs.clone();
                a.extend(f.gate.iter().cloned());
                a.append(&mut im.attrs);
                im.attrs = a;
                copies.push(im);
            }
        }
        if !copies.is_empty() {
            adds.push((i, copies));
        }
    }
    for (i, found) in adds.into_iter().rev() {
        for (k, im) in found.into_iter().enumerate() {
            items.insert(i + 1 + k, syn::Item::Impl(im));
        }
    }
}

/// SOUNDNESS R2178 — the names a module's own items bind explicitly, and whether it holds a glob `use`: what a body-local
/// impl's header name resolves to from module level when no `use` in its block binds it.
struct ModuleNames {
    names: std::collections::HashSet<String>,
    glob: bool,
}

impl ModuleNames {
    fn of(items: &[syn::Item]) -> Self {
        let mut names = std::collections::HashSet::new();
        let mut glob = false;
        for it in items {
            match it {
                syn::Item::Use(u) => {
                    let mut b = Vec::new();
                    use_bindings(&u.tree, &mut Vec::new(), u.leading_colon.is_some(), &mut b, &mut glob);
                    names.extend(b.into_iter().map(|(n, _)| n));
                }
                _ => names.extend(declared_names(it)),
            }
        }
        ModuleNames { names, glob }
    }
}

/// The names an item declares in the type/value namespaces (`use` excluded; `macro_rules!` is the macro namespace).
fn declared_names(it: &syn::Item) -> Vec<String> {
    match it {
        syn::Item::Struct(x) => vec![x.ident.to_string()],
        syn::Item::Enum(x) => vec![x.ident.to_string()],
        syn::Item::Union(x) => vec![x.ident.to_string()],
        syn::Item::Type(x) => vec![x.ident.to_string()],
        syn::Item::Trait(x) => vec![x.ident.to_string()],
        syn::Item::TraitAlias(x) => vec![x.ident.to_string()],
        syn::Item::Fn(x) => vec![x.sig.ident.to_string()],
        syn::Item::Const(x) => vec![x.ident.to_string()],
        syn::Item::Static(x) => vec![x.ident.to_string()],
        syn::Item::Mod(x) => vec![x.ident.to_string()],
        syn::Item::ExternCrate(x) => vec![x.rename.as_ref().map(|(_, r)| r.to_string()).unwrap_or_else(|| x.ident.to_string())],
        syn::Item::ForeignMod(fm) => fm
            .items
            .iter()
            .filter_map(|f| match f {
                syn::ForeignItem::Fn(x) => Some(x.sig.ident.to_string()),
                syn::ForeignItem::Static(x) => Some(x.ident.to_string()),
                syn::ForeignItem::Type(x) => Some(x.ident.to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// What a `use` tree binds: (name, the path it names). A glob sets `glob` and binds nothing.
fn use_bindings(t: &syn::UseTree, prefix: &mut Vec<syn::PathSegment>, lc: bool, out: &mut Vec<(String, syn::Path)>, glob: &mut bool) {
    let mk = |segs: &[syn::PathSegment]| syn::Path {
        leading_colon: if lc { Some(Default::default()) } else { None },
        segments: segs.iter().cloned().collect(),
    };
    match t {
        syn::UseTree::Path(p) => {
            prefix.push(syn::PathSegment::from(p.ident.clone()));
            use_bindings(&p.tree, prefix, lc, out, glob);
            prefix.pop();
        }
        syn::UseTree::Name(n) => {
            if n.ident == "self" {
                if let Some(last) = prefix.last() {
                    out.push((last.ident.to_string(), mk(prefix)));
                }
            } else {
                prefix.push(syn::PathSegment::from(n.ident.clone()));
                out.push((n.ident.to_string(), mk(prefix)));
                prefix.pop();
            }
        }
        syn::UseTree::Rename(r) => {
            if r.rename != "_" {
                let mut p = prefix.clone();
                if r.ident != "self" {
                    p.push(syn::PathSegment::from(r.ident.clone()));
                }
                if !p.is_empty() {
                    out.push((r.rename.to_string(), mk(&p)));
                }
            }
        }
        syn::UseTree::Glob(_) => {
            *glob = true;
            out.push(("*".to_string(), mk(prefix)));
        }
        syn::UseTree::Group(g) => g.items.iter().for_each(|i| use_bindings(i, prefix, lc, out, glob)),
    }
}

/// A name every module sees without importing it: the language prelude, the primitive types, and the crate roots.
fn prelude_name(n: &str) -> bool {
    crate::model::PRIMITIVE_LEAVES.contains(&n)
        || matches!(
            n,
            "std" | "core" | "alloc" | "Option" | "Some" | "None" | "Result" | "Ok" | "Err" | "Vec" | "String" | "Box" | "ToString"
                | "ToOwned" | "Send" | "Sync" | "Sized" | "Unpin" | "Copy" | "Clone" | "Default" | "Drop" | "Fn" | "FnMut"
                | "FnOnce" | "Iterator" | "IntoIterator" | "DoubleEndedIterator" | "ExactSizeIterator" | "Extend" | "From"
                | "Into" | "TryFrom" | "TryInto" | "FromIterator" | "AsRef" | "AsMut" | "PartialEq" | "Eq" | "PartialOrd"
                | "Ord" | "str" | "char" | "bool"
        )
}

/// SOUNDNESS R2178 — the copy of a body-local `im` that names, from module level, what it named inside its block (`ctx`: the
/// enclosing blocks' declaring items, outermost first; `ctx_impls`: the other impls written there; `module`: what the
/// enclosing module binds). `Err` is the decline class for the reach trace. See `splice_nested_impls`.
fn scoped_impl_copy(
    im: &syn::ItemImpl,
    ctx: &[syn::Item],
    ctx_impls: &[syn::ItemImpl],
    module: &ModuleNames,
) -> Result<Vec<syn::ItemImpl>, &'static str> {
    use std::collections::{HashMap, HashSet};
    // What each declaring item binds. A later (inner) block's binding shadows an outer one's.
    let mut uses: HashMap<String, (syn::Path, bool)> = HashMap::new(); // name -> (target, the `use` carries a gate)
    let mut globs: Vec<syn::Path> = Vec::new();
    let mut declared: HashMap<String, usize> = HashMap::new(); // name -> index in ctx (non-`use` declarations)
    let mut aliases: HashMap<String, syn::Type> = HashMap::new();
    for (k, it) in ctx.iter().enumerate() {
        match it {
            syn::Item::Use(u) => {
                let gated = u.attrs.iter().any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"));
                let mut b = Vec::new();
                use_bindings(&u.tree, &mut Vec::new(), u.leading_colon.is_some(), &mut b, &mut false);
                for (n, p) in b {
                    if n == "*" {
                        globs.push(p);
                        continue;
                    }
                    declared.remove(&n);
                    aliases.remove(&n);
                    uses.insert(n, (p, gated));
                }
            }
            syn::Item::Macro(m) if m.mac.path.is_ident("macro_rules") => {} // the macro namespace: the collector's `body_macros`
            syn::Item::Macro(_) => return Err("decline-macro"),
            _ => {
                for n in declared_names(it) {
                    uses.remove(&n);
                    aliases.remove(&n);
                    if let syn::Item::Type(t) = it {
                        if t.generics.params.is_empty() {
                            aliases.insert(n.clone(), (*t.ty).clone());
                        }
                    }
                    declared.insert(n, k);
                }
            }
        }
    }
    let local_heads: HashSet<String> = declared.keys().cloned().collect();
    let generic_names = |g: &syn::Generics| -> HashSet<String> {
        g.params
            .iter()
            .filter_map(|p| match p {
                syn::GenericParam::Type(t) => Some(t.ident.to_string()),
                syn::GenericParam::Const(c) => Some(c.ident.to_string()),
                syn::GenericParam::Lifetime(_) => None,
            })
            .collect()
    };
    /// Every relative path head a type or path names.
    struct Heads(Vec<String>);
    impl<'a> syn::visit::Visit<'a> for Heads {
        fn visit_path(&mut self, p: &'a syn::Path) {
            if p.leading_colon.is_none() {
                if let Some(s) = p.segments.first() {
                    self.0.push(s.ident.to_string());
                }
            }
            syn::visit::visit_path(self, p);
        }
    }
    // The header rewrite. A name a generic parameter (of the impl, or of the member) shadows, and `Self`, is left alone.
    struct Sub<'u> {
        uses: &'u HashMap<String, (syn::Path, bool)>,
        aliases: &'u HashMap<String, syn::Type>,
        globs: &'u [syn::Path],
        module: &'u ModuleNames,
        local: &'u HashSet<String>,
        skip: HashSet<String>,
        fail: Option<&'static str>,
        /// Which block glob answers a name only a glob can (`Some(globs.len())` and above: none of them, as written).
        pick: Option<usize>,
        ambiguous: HashSet<String>,
    }
    impl Sub<'_> {
        /// Rewrite `p`'s head; the number of segments added at the front.
        fn rewrite(&mut self, p: &mut syn::Path) -> usize {
            if p.leading_colon.is_some() {
                return 0;
            }
            let Some(first) = p.segments.first() else { return 0 };
            let h = first.ident.to_string();
            if self.skip.contains(&h) || matches!(h.as_str(), "Self" | "self" | "super" | "crate") || self.local.contains(&h) {
                return 0;
            }
            let target = match self.uses.get(&h) {
                Some((t, gated)) => {
                    if *gated {
                        self.fail.get_or_insert("decline-cfg");
                    }
                    t.clone()
                }
                // A name no `use` in the block binds: the module's own binding (or the prelude) answers it unless a block
                // glob does. Rust searches the block before the module, so a glob that exports the name wins; which one does
                // is not known here. Read: the module binds it explicitly -> the module's (stated: a block glob exporting a
                // DIFFERENT item of the same name is misread); else one block glob and no module glob -> that glob's.
                None if self.globs.is_empty() || prelude_name(&h) || self.module.names.contains(&h) => return 0,
                None if self.globs.len() == 1 && !self.module.glob => {
                    let mut t = self.globs[0].clone();
                    t.segments.push(syn::PathSegment::from(first.ident.clone()));
                    t
                }
                // Two block globs (or one beside a module glob) could answer it. A crate that compiles has exactly one
                // answer (two globs exporting one used name is E0659), so one copy is made per candidate: the real one
                // keys the real item, every other names an item that does not exist and joins nothing.
                None => match self.pick {
                    None => {
                        self.ambiguous.insert(h);
                        return 0;
                    }
                    Some(g) if g < self.globs.len() => {
                        let mut t = self.globs[g].clone();
                        t.segments.push(syn::PathSegment::from(first.ident.clone()));
                        t
                    }
                    Some(_) => return 0,
                },
            };
            // A target whose own head the block declares (`use Local::Variant`) names what only the block can see.
            if target.leading_colon.is_none() && target.segments.first().is_some_and(|s| self.local.contains(&s.ident.to_string())) {
                self.fail.get_or_insert("decline-local");
                return 0;
            }
            let args = first.arguments.clone();
            let mut segs = target.segments.clone();
            if let Some(last) = segs.last_mut() {
                last.arguments = args;
            }
            let added = segs.len().saturating_sub(1);
            for s in p.segments.iter().skip(1) {
                segs.push(s.clone());
            }
            p.leading_colon = target.leading_colon;
            p.segments = segs;
            added
        }
    }
    impl syn::visit_mut::VisitMut for Sub<'_> {
        fn visit_type_mut(&mut self, t: &mut syn::Type) {
            if let syn::Type::Path(tp) = t {
                if tp.qself.is_none() && tp.path.leading_colon.is_none() && tp.path.segments.len() == 1 {
                    let s = &tp.path.segments[0];
                    let n = s.ident.to_string();
                    if s.arguments.is_none() && !self.skip.contains(&n) {
                        if let Some(a) = self.aliases.get(&n) {
                            let mut a = a.clone();
                            // The alias was written in the block too: its own names go through the same rewrite.
                            let saved = std::mem::take(&mut self.skip);
                            syn::visit_mut::visit_type_mut(self, &mut a);
                            self.skip = saved;
                            *t = a;
                            return;
                        }
                    }
                }
            }
            syn::visit_mut::visit_type_mut(self, t);
        }
        fn visit_type_path_mut(&mut self, tp: &mut syn::TypePath) {
            if let Some(q) = &mut tp.qself {
                syn::visit_mut::VisitMut::visit_type_mut(self, &mut q.ty);
                let added = self.rewrite(&mut tp.path);
                q.position += added;
            } else {
                self.rewrite(&mut tp.path);
            }
            for s in tp.path.segments.iter_mut() {
                syn::visit_mut::visit_path_arguments_mut(self, &mut s.arguments);
            }
        }
        fn visit_path_mut(&mut self, p: &mut syn::Path) {
            self.rewrite(p);
            for s in p.segments.iter_mut() {
                syn::visit_mut::visit_path_arguments_mut(self, &mut s.arguments);
            }
        }
    }
    let impl_g = generic_names(&im.generics);
    let header = |pick: Option<usize>| -> Result<(syn::ItemImpl, HashSet<String>), &'static str> {
    let mut out = im.clone();
    let mut sub = Sub {
        uses: &uses,
        aliases: &aliases,
        globs: &globs,
        module,
        local: &local_heads,
        skip: impl_g.clone(),
        fail: None,
        pick,
        ambiguous: HashSet::new(),
    };
    if let Some((_, p, _)) = &mut out.trait_ {
        syn::visit_mut::VisitMut::visit_path_mut(&mut sub, p);
    }
    syn::visit_mut::VisitMut::visit_type_mut(&mut sub, &mut out.self_ty);
    // The self type or trait is the block's own (`struct L; impl Tr for L`): nothing outside the block can name it.
    let mut own = Heads(Vec::new());
    syn::visit::Visit::visit_type(&mut own, &out.self_ty);
    if let Some((_, p, _)) = &out.trait_ {
        syn::visit::Visit::visit_path(&mut own, p);
    }
    if own.0.iter().any(|h| !impl_g.contains(h) && local_heads.contains(h)) {
        return Err("decline-local");
    }
    syn::visit_mut::VisitMut::visit_generics_mut(&mut sub, &mut out.generics);
    for ii in out.items.iter_mut() {
        match ii {
            syn::ImplItem::Fn(m) => {
                let mut skip = impl_g.clone();
                skip.extend(generic_names(&m.sig.generics));
                let outer = std::mem::replace(&mut sub.skip, skip);
                syn::visit_mut::VisitMut::visit_signature_mut(&mut sub, &mut m.sig);
                sub.skip = outer;
            }
            syn::ImplItem::Type(t) => {
                let mut skip = impl_g.clone();
                skip.extend(generic_names(&t.generics));
                let outer = std::mem::replace(&mut sub.skip, skip);
                syn::visit_mut::VisitMut::visit_type_mut(&mut sub, &mut t.ty);
                syn::visit_mut::VisitMut::visit_generics_mut(&mut sub, &mut t.generics);
                sub.skip = outer;
            }
            syn::ImplItem::Const(c) => syn::visit_mut::VisitMut::visit_type_mut(&mut sub, &mut c.ty),
            _ => {}
        }
    }
    if let Some(why) = sub.fail {
        return Err(why);
    }
    Ok((out, sub.ambiguous))
    };
    let (first, ambiguous) = header(None)?;
    let heads: Vec<syn::ItemImpl> = match ambiguous.len() {
        0 => vec![first],
        // Names from different globs in one header would need every combination: declined.
        1 => (0..globs.len() + usize::from(module.glob)).map(|g| header(Some(g)).map(|h| h.0)).collect::<Result<_, _>>()?,
        _ => return Err("decline-glob"),
    };
    // The body scope: every `use`/`extern crate`/`macro_rules!`, and each other item the impl names, transitively.
    fn idents(ts: proc_macro2::TokenStream, out: &mut HashSet<String>) {
        for t in ts {
            match t {
                proc_macro2::TokenTree::Ident(i) => {
                    out.insert(i.to_string());
                }
                proc_macro2::TokenTree::Group(g) => idents(g.stream(), out),
                _ => {}
            }
        }
    }
    let mut named = HashSet::new();
    idents(quote::ToTokens::to_token_stream(im), &mut named);
    let mut take = vec![false; ctx.len()];
    let mut take_impl = vec![false; ctx_impls.len()];
    for (k, it) in ctx.iter().enumerate() {
        if matches!(it, syn::Item::Use(_) | syn::Item::ExternCrate(_) | syn::Item::Macro(_)) {
            take[k] = true;
            idents(quote::ToTokens::to_token_stream(it), &mut named);
        }
    }
    loop {
        let mut grew = false;
        for (k, it) in ctx.iter().enumerate() {
            if !take[k] && declared_names(it).iter().any(|n| declared.get(n) == Some(&k) && named.contains(n)) {
                take[k] = true;
                idents(quote::ToTokens::to_token_stream(it), &mut named);
                grew = true;
            }
        }
        for (k, oi) in ctx_impls.iter().enumerate() {
            if take_impl[k] {
                continue;
            }
            let mut h = Heads(Vec::new());
            syn::visit::Visit::visit_type(&mut h, &oi.self_ty);
            if h.0.iter().any(|x| local_heads.contains(x) && named.contains(x)) {
                take_impl[k] = true;
                idents(quote::ToTokens::to_token_stream(oi), &mut named);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let scope: Vec<syn::Stmt> = ctx
        .iter()
        .zip(&take)
        .filter(|(_, t)| **t)
        .map(|(it, _)| syn::Stmt::Item(it.clone()))
        .chain(ctx_impls.iter().zip(&take_impl).filter(|(_, t)| **t).map(|(oi, _)| syn::Stmt::Item(syn::Item::Impl(oi.clone()))))
        .collect();
    let mut heads = heads;
    if !scope.is_empty() {
        for out in heads.iter_mut() {
            for ii in out.items.iter_mut() {
                if let syn::ImplItem::Fn(m) = ii {
                    let mut stmts = scope.clone();
                    stmts.append(&mut m.block.stmts);
                    m.block.stmts = stmts;
                }
            }
        }
    }
    Ok(heads)
}

/// SOUNDNESS R297/R195 — the OWNED types a declared type holds by value: the type's own path and,
/// recursively, every type argument, tuple element and array/slice element — stopping at a reference or
/// raw pointer (whatever is behind one is someone else's), at `Weak` (R1098: a `Weak` does not own its
/// pointee), and at `NonNull`/`PhantomData`/`ManuallyDrop`/`MaybeUninit`. A leaf here is only a CANDIDATE: the caller intersects with `drop_relevant`, so `Vec`, `u32`
/// and `String` cost nothing. `Self` is answered with the impl's own leaf when one is known.
///
/// Over-reach is in the charging direction and stated: an `Rc<H>`/`Arc<H>` reads as owning it outright although a reference count may keep it alive. Both say
/// "this value's destruction CAN reach `H::drop`", which is what the deep engine's drop glue says too.
///
/// Each answer is the full (use-expanded) PATH, so a DEPENDENCY's type (`dgdep::G`) can be told apart
/// from a local one and joined against the chained report (R1118).
pub(crate) fn owned_type_paths(ty: &syn::Type, uses: &HashMap<String, String>, self_leaf: Option<&str>) -> Vec<String> {
    fn go(ty: &syn::Type, uses: &HashMap<String, String>, self_leaf: Option<&str>, out: &mut Vec<String>) {
        match ty {
            syn::Type::Reference(_) | syn::Type::Ptr(_) => {}
            syn::Type::Paren(p) => go(&p.elem, uses, self_leaf, out),
            syn::Type::Group(g) => go(&g.elem, uses, self_leaf, out),
            syn::Type::Tuple(t) => t.elems.iter().for_each(|e| go(e, uses, self_leaf, out)),
            syn::Type::Array(a) => go(&a.elem, uses, self_leaf, out),
            syn::Type::Slice(s) => go(&s.elem, uses, self_leaf, out),
            syn::Type::Path(p) if p.qself.is_none() => {
                let Some(last) = p.path.segments.last() else { return };
                let name = last.ident.to_string();
                // Wrappers that do NOT own (drop) what they name: a raw/non-null pointer, a marker, and
                // the two std wrappers whose whole point is that the payload's `Drop` does not run.
                // MEASURED: tokio's `set_next(&self, next: Option<NonNull<Header>>)` read as owning a
                // `Header` and charged its drop glue to a pointer store.
                if matches!(name.as_str(), "Weak" | "NonNull" | "PhantomData" | "ManuallyDrop" | "MaybeUninit") {
                    return;
                }
                if name == "Self" && p.path.segments.len() == 1 {
                    if let Some(s) = self_leaf {
                        out.push(s.to_string());
                    }
                    return;
                }
                out.push(expand(&path_to_string_lc(&p.path), uses));
                if let syn::PathArguments::AngleBracketed(a) = &last.arguments {
                    for g in &a.args {
                        if let syn::GenericArgument::Type(t) = g {
                            go(t, uses, self_leaf, out);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(ty, uses, self_leaf, &mut out);
    out.sort();
    out.dedup();
    out
}

/// SOUNDNESS R1118 — `(crate, type leaf)` for an expanded type path rooted in another crate, the shape
/// the cross-crate drop marker (`cr::<drop>::Type`) carries. `None` for a local, `std`/`core`/`alloc`, or
/// single-segment path. Not validated against the dependency graph here: the join in `scan.rs` consumes
/// the marker only for a CHAINED crate whose report publishes `Type::drop`, so anything else is inert.
pub(crate) fn cross_type(full: &str) -> Option<(String, String)> {
    let head = cross_crate_head(full)?;
    Some((head.to_string(), full.rsplit("::").next().unwrap_or(full).to_string()))
}

/// SOUNDNESS R297/R195 — the assignments to a bare local NAME that provably do NOT drop a previous value,
/// by the address of their `syn::ExprAssign`. Everything not listed here is charged: an assignment to an
/// owned place drops the value it overwrites, in this frame, whether or not anything in this body
/// constructed that value (R297's point — `*slot = v` has no construction anywhere).
///
/// A DENYLIST, and each entry is a case where the place holds NO value when the assignment runs:
///   · a DEFERRED binding (`let g;` / `let mut g;`, no initialiser) bound once, assigned once, and not
///     assigned inside a loop the declaration is outside of — the first and only write initialises.
///   · a name MOVED before the assignment (`v.push(g); g = H::new();`), or moved anywhere inside a loop
///     that also contains the assignment (`loop { g = H::new(); out.push(g); }` re-initialises on each
///     iteration). A move is any bare use of the name that is not a borrow (`&g`), a field/index base
///     (`g.f`, `g[i]`), a comparison operand, the LHS of an assignment, or a method RECEIVER — a receiver
///     counts as a move only for `into*`/`finish`, the consuming spellings. Macro tokens are not read.
///
/// What is NOT exempt, deliberately (the row's own words): an `Option` initialised to `None` — the
/// previous value may be `Some`, and over-charging is the acceptable direction there. Assignments
/// through a place (`*p =`, `x.f =`, `v[i] =`) are never exempt: a place behind a reference always holds
/// a value. The flow model is lexical and name-keyed, so a shadowed name is one name — the over-exempt
/// direction, which is today's (silent) answer and never a new charge.
pub(crate) fn assign_drop_exempt(block: &syn::Block) -> std::collections::HashSet<usize> {
    #[derive(Default)]
    struct V {
        seq: usize,
        loops: Vec<usize>,
        next_loop: usize,
        deferred: HashMap<String, Vec<usize>>,
        bindings: HashMap<String, usize>,
        assigns: Vec<(usize, String, usize, Vec<usize>)>,
        moves: HashMap<String, Vec<(usize, Vec<usize>)>>,
    }
    impl V {
        fn pat(&mut self, p: &syn::Pat) {
            struct B<'b>(&'b mut HashMap<String, usize>);
            impl<'ast> syn::visit::Visit<'ast> for B<'_> {
                fn visit_pat_ident(&mut self, n: &'ast syn::PatIdent) {
                    *self.0.entry(n.ident.to_string()).or_insert(0) += 1;
                    syn::visit::visit_pat_ident(self, n);
                }
            }
            syn::visit::Visit::visit_pat(&mut B(&mut self.bindings), p);
        }
        fn block(&mut self, b: &syn::Block) {
            for s in &b.stmts {
                match s {
                    syn::Stmt::Local(l) => {
                        self.pat(&l.pat);
                        match &l.init {
                            Some(init) => {
                                self.expr(&init.expr, false);
                                if let Some((_, d)) = &init.diverge {
                                    self.expr(d, false);
                                }
                            }
                            None => {
                                if let Some(n) = single_pat_ident(&l.pat) {
                                    self.deferred.insert(n, self.loops.clone());
                                }
                            }
                        }
                    }
                    syn::Stmt::Expr(e, _) => self.expr(e, false),
                    syn::Stmt::Item(syn::Item::Fn(f)) => self.block(&f.block),
                    _ => {}
                }
            }
        }
        // `nonmove`: this expression sits in a position that borrows rather than moves its value.
        fn expr(&mut self, e: &syn::Expr, nonmove: bool) {
            self.seq += 1;
            match e {
                syn::Expr::Path(p) if p.qself.is_none() => {
                    if let Some(id) = p.path.get_ident() {
                        if !nonmove {
                            self.moves.entry(id.to_string()).or_default().push((self.seq, self.loops.clone()));
                        }
                    }
                }
                syn::Expr::Assign(a) => {
                    // RHS first: it is evaluated before the place is written.
                    self.expr(&a.right, false);
                    if let syn::Expr::Path(p) = &*a.left {
                        if let Some(id) = p.path.get_ident() {
                            self.seq += 1;
                            self.assigns.push((a as *const syn::ExprAssign as usize, id.to_string(), self.seq, self.loops.clone()));
                            return;
                        }
                    }
                    self.expr(&a.left, true);
                }
                syn::Expr::Reference(r) => self.expr(&r.expr, true),
                syn::Expr::Field(f) => self.expr(&f.base, true),
                syn::Expr::Index(i) => {
                    self.expr(&i.expr, true);
                    self.expr(&i.index, false);
                }
                syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => self.expr(&u.expr, true),
                syn::Expr::Binary(b)
                    if matches!(
                        b.op,
                        syn::BinOp::Eq(_) | syn::BinOp::Ne(_) | syn::BinOp::Lt(_) | syn::BinOp::Le(_)
                            | syn::BinOp::Gt(_) | syn::BinOp::Ge(_)
                    ) =>
                {
                    self.expr(&b.left, true);
                    self.expr(&b.right, true);
                }
                syn::Expr::MethodCall(m) => {
                    let n = m.method.to_string();
                    let consuming = n.starts_with("into") || n == "finish";
                    self.expr(&m.receiver, !consuming);
                    for a in &m.args {
                        self.expr(a, false);
                    }
                }
                syn::Expr::ForLoop(f) => {
                    self.expr(&f.expr, false);
                    self.next_loop += 1;
                    self.loops.push(self.next_loop);
                    self.pat(&f.pat);
                    self.block(&f.body);
                    self.loops.pop();
                }
                syn::Expr::While(w) => {
                    self.next_loop += 1;
                    self.loops.push(self.next_loop);
                    self.expr(&w.cond, false);
                    self.block(&w.body);
                    self.loops.pop();
                }
                syn::Expr::Loop(l) => {
                    self.next_loop += 1;
                    self.loops.push(self.next_loop);
                    self.block(&l.body);
                    self.loops.pop();
                }
                syn::Expr::Let(l) => {
                    self.pat(&l.pat);
                    self.expr(&l.expr, false);
                }
                syn::Expr::Match(m) => {
                    self.expr(&m.expr, false);
                    for a in &m.arms {
                        self.pat(&a.pat);
                        if let Some((_, g)) = &a.guard {
                            self.expr(g, false);
                        }
                        self.expr(&a.body, false);
                    }
                }
                syn::Expr::Closure(c) => {
                    for p in &c.inputs {
                        self.pat(p);
                    }
                    self.expr(&c.body, false);
                }
                _ => {
                    for_each_child_expr(e, &mut |c| self.expr(c, false));
                    for_each_child_block(e, &mut |b| self.block(b));
                }
            }
        }
    }
    let mut v = V::default();
    v.block(block);
    let mut out = std::collections::HashSet::new();
    let mut assign_count: HashMap<&str, usize> = HashMap::new();
    for (_, n, _, _) in &v.assigns {
        *assign_count.entry(n.as_str()).or_insert(0) += 1;
    }
    for (addr, n, seq, loops) in &v.assigns {
        let deferred_once = v.deferred.get(n).is_some_and(|decl_loops| {
            v.bindings.get(n).copied().unwrap_or(0) == 1
                && assign_count.get(n.as_str()).copied().unwrap_or(0) == 1
                && loops.iter().all(|l| decl_loops.contains(l))
        });
        let moved = v.moves.get(n).is_some_and(|ms| {
            ms.iter().any(|(ms_seq, ms_loops)| ms_seq < seq || ms_loops.iter().any(|l| loops.contains(l)))
        });
        if deferred_once || moved {
            out.insert(*addr);
        }
    }
    out
}

/// SOUNDNESS R2187 — the auto / marker bounds a block-local `Drop` type satisfies without an `impl` the block writes, so a
/// release site bounded only by them can hold one (`Box<dyn Any>`, `impl Drop`, `T: Send + 'static`).
pub(crate) const R2187_MARKER_BOUNDS: &[&str] =
    &["Send", "Sync", "Sized", "Unpin", "Drop", "Any", "UnwindSafe", "RefUnwindSafe", "Freeze"];

/// SOUNDNESS R2187 — the BLOCK-LOCAL types with a block-local `impl Drop` whose value can LEAVE the body that declares them, as
/// `"{type leaf}\t{trait leaves it implements in that body, comma-joined}"`.
///
/// THE SILENCE. Such an impl is not copied to module level (`splice_nested_impls` declines it, `decline-local`: nothing outside
/// the block can name the type), so it mints no `T::drop` unit and the type is in no `drop_types`. Its value is still released
/// wherever it ends up: `fn p(g: Box<dyn Tr>) { drop(g) }` over a guard made in `fn mk() -> Box<dyn Tr> { struct G; impl Drop
/// for G { .. } Box::new(G) }` ran the guard's write and read ABSENT, nine spellings (EXECUTED, fixture `r2187fx`).
///
/// ESCAPE, read off the declaring body and nothing else. A type whose every construction is the initialiser of a `let` the body
/// only borrows, drops or forgets (`let _bomb = Bomb;`, the abort-on-unwind guard — 30 of the 31 corpus instances) is released in
/// that body, where containment already charges its `drop` to the body. Anything else escapes: a construction in any other
/// position (a tail, an argument, an assignment, a `Box::new`), a body whose declared return mentions `impl`/`dyn`, a `const` /
/// `static` initialiser (its value IS the item), and a type with no construction the walk can see (a macro, `Default::default()`).
/// The DENYLIST direction: what this cannot prove stays escaping, which costs a hedge, never a silence.
pub(crate) fn collect_body_local_drops(items: &[syn::Item], include_tests: bool) -> std::collections::BTreeSet<String> {
    struct Hosts<'o> {
        include_tests: bool,
        out: &'o mut std::collections::BTreeSet<String>,
    }
    impl<'ast> syn::visit::Visit<'ast> for Hosts<'_> {
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            if !self.include_tests && is_cfg_test(&m.attrs) {
                return;
            }
            syn::visit::visit_item_mod(self, m);
        }
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            if !self.include_tests && (is_cfg_test(&f.attrs) || is_test_attr_fn(&f.attrs)) {
                return;
            }
            r2187_host(&f.block, ret_mentions_opaque(&f.sig.output), self.out);
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            if !self.include_tests && (is_cfg_test(&f.attrs) || is_test_attr_fn(&f.attrs)) {
                return;
            }
            r2187_host(&f.block, ret_mentions_opaque(&f.sig.output), self.out);
            syn::visit::visit_impl_item_fn(self, f);
        }
        fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
            if let Some(b) = &f.default {
                r2187_host(b, ret_mentions_opaque(&f.sig.output), self.out);
            }
            syn::visit::visit_trait_item_fn(self, f);
        }
        fn visit_item_static(&mut self, s: &'ast syn::ItemStatic) {
            r2187_init_host(&s.expr, self.out);
            syn::visit::visit_item_static(self, s);
        }
        fn visit_item_const(&mut self, c: &'ast syn::ItemConst) {
            r2187_init_host(&c.expr, self.out);
            syn::visit::visit_item_const(self, c);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let mut h = Hosts { include_tests, out: &mut out };
    for it in items {
        if !include_tests && matches!(it, syn::Item::Mod(m) if is_cfg_test(&m.attrs)) {
            continue;
        }
        syn::visit::Visit::visit_item(&mut h, it);
    }
    out
}

/// R2187 — a `static`/`const` initialiser block: every block-local Drop type in it escapes (the value IS the item's).
fn r2187_init_host(e: &syn::Expr, out: &mut std::collections::BTreeSet<String>) {
    let blk = syn::Block { brace_token: Default::default(), stmts: vec![syn::Stmt::Expr(e.clone(), None)] };
    r2187_host(&blk, true, out);
}

/// R2187 — one declaring body: its block-local types, their block-local impls, and whether each `Drop` one escapes.
fn r2187_host(block: &syn::Block, opaque_ret: bool, out: &mut std::collections::BTreeSet<String>) {
    use std::collections::{BTreeSet, HashMap, HashSet};
    // The types this body declares (any block depth, not inside a nested fn: that fn is its own host) and their derives.
    struct Decls {
        types: HashMap<String, BTreeSet<String>>,
        impls: Vec<(String, String)>,
        depth_fn: usize,
    }
    impl<'ast> syn::visit::Visit<'ast> for Decls {
        fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
        fn visit_item_struct(&mut self, s: &'ast syn::ItemStruct) {
            self.types.entry(s.ident.to_string()).or_default().extend(derive_names(&s.attrs));
        }
        fn visit_item_enum(&mut self, e: &'ast syn::ItemEnum) {
            self.types.entry(e.ident.to_string()).or_default().extend(derive_names(&e.attrs));
        }
        fn visit_item_union(&mut self, u: &'ast syn::ItemUnion) {
            self.types.entry(u.ident.to_string()).or_default();
        }
        fn visit_item_impl(&mut self, im: &'ast syn::ItemImpl) {
            let Some((None, tr, _)) = &im.trait_ else { return };
            let Some(tl) = tr.segments.last().map(|s| s.ident.to_string()) else { return };
            if let syn::Type::Path(p) = &*im.self_ty {
                if let Some(sl) = p.path.segments.last() {
                    self.impls.push((sl.ident.to_string(), tl));
                }
            }
            let _ = self.depth_fn;
        }
    }
    fn derive_names(attrs: &[syn::Attribute]) -> Vec<String> {
        let mut v = Vec::new();
        for a in attrs {
            if a.path().is_ident("derive") {
                let _ = a.parse_nested_meta(|m| {
                    if let Some(s) = m.path.segments.last() {
                        v.push(s.ident.to_string());
                    }
                    Ok(())
                });
            }
        }
        v
    }
    let mut d = Decls { types: HashMap::new(), impls: Vec::new(), depth_fn: 0 };
    for s in &block.stmts {
        syn::visit::Visit::visit_stmt(&mut d, s);
    }
    let mut traits: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut drops: HashSet<String> = HashSet::new();
    for (ty, tr) in &d.impls {
        let Some(derived) = d.types.get(ty) else { continue }; // a module-level self type: spliced, not declined
        let e = traits.entry(ty.clone()).or_insert_with(|| derived.clone());
        e.insert(tr.clone());
        if tr == "Drop" {
            drops.insert(ty.clone());
        }
    }
    if drops.is_empty() {
        return;
    }
    // Constructions of each Drop type, and the ones that are the plain initialiser of a `let` the body never moves.
    struct Ctors<'d> {
        drops: &'d HashSet<String>,
        escaping: HashSet<String>,
        safe: HashSet<usize>,
        block: &'d syn::Block,
    }
    fn ctor_leaf(e: &syn::Expr, drops: &HashSet<String>) -> Option<String> {
        let path = match e {
            syn::Expr::Struct(s) => &s.path,
            syn::Expr::Call(c) => match &*c.func {
                syn::Expr::Path(p) => &p.path,
                _ => return None,
            },
            syn::Expr::Path(p) => &p.path,
            _ => return None,
        };
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let n = segs.len();
        // `G`, `G { .. }`, `G(..)`, `Self`-less `G::new(..)` (an associated fn of the type may build it)
        if n >= 1 && drops.contains(&segs[n - 1]) {
            return Some(segs[n - 1].clone());
        }
        // `G::new(..)`, `E::V(..)`, `E::V { .. }`, a unit variant `E::V`
        if n >= 2 && drops.contains(&segs[n - 2]) {
            return Some(segs[n - 2].clone());
        }
        None
    }
    fn never_moved(name: &str, block: &syn::Block) -> bool {
        struct V<'n> {
            name: &'n str,
            ok: bool,
        }
        impl<'x> syn::visit::Visit<'x> for V<'_> {
            fn visit_expr(&mut self, e: &'x syn::Expr) {
                let is_name = |x: &syn::Expr| matches!(x, syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident(self.name));
                match e {
                    syn::Expr::Reference(r) if is_name(&r.expr) => return,
                    syn::Expr::MethodCall(m) if is_name(&m.receiver) => {
                        for a in &m.args {
                            self.visit_expr(a);
                        }
                        return;
                    }
                    syn::Expr::Field(f) if is_name(&f.base) => return,
                    syn::Expr::Assign(a) if matches!(&*a.left, syn::Expr::Field(f) if is_name(&f.base)) => {
                        self.visit_expr(&a.right);
                        return;
                    }
                    syn::Expr::Call(c) if c.args.len() == 1 && is_name(&c.args[0]) => {
                        if let syn::Expr::Path(f) = &*c.func {
                            let w = path_to_string(&f.path);
                            let last = w.rsplit("::").next().unwrap_or(&w);
                            if matches!(last, "drop" | "forget") {
                                return;
                            }
                        }
                    }
                    _ if is_name(e) => {
                        self.ok = false;
                        return;
                    }
                    _ => {}
                }
                syn::visit::visit_expr(self, e);
            }
            fn visit_macro(&mut self, m: &'x syn::Macro) {
                fn mentions(ts: proc_macro2::TokenStream, n: &str) -> bool {
                    ts.into_iter().any(|t| match t {
                        proc_macro2::TokenTree::Ident(i) => i == n,
                        proc_macro2::TokenTree::Group(g) => mentions(g.stream(), n),
                        _ => false,
                    })
                }
                // The std formatting / assertion family takes its arguments BY REFERENCE (`format_args!`), so naming the
                // value there moves nothing. Any other macro may move it, and is read as a move.
                let borrows = m.path.segments.last().is_some_and(|s| {
                    matches!(
                        s.ident.to_string().as_str(),
                        "format" | "format_args" | "write" | "writeln" | "print" | "println" | "eprint" | "eprintln" | "panic"
                            | "assert" | "assert_eq" | "assert_ne" | "debug_assert" | "debug_assert_eq" | "debug_assert_ne"
                            | "unreachable" | "todo" | "unimplemented"
                    )
                });
                if !borrows && mentions(m.tokens.clone(), self.name) {
                    self.ok = false;
                }
            }
        }
        let mut v = V { name, ok: true };
        syn::visit::Visit::visit_block(&mut v, block);
        v.ok
    }
    impl<'ast> syn::visit::Visit<'ast> for Ctors<'_> {
        // `G(..);` — built and dropped in the same statement.
        fn visit_stmt(&mut self, st: &'ast syn::Stmt) {
            if let syn::Stmt::Expr(e, Some(_)) = st {
                if ctor_leaf(e, self.drops).is_some() {
                    self.safe.insert(e as *const syn::Expr as usize);
                }
            }
            syn::visit::visit_stmt(self, st);
        }
        fn visit_local(&mut self, l: &'ast syn::Local) {
            if let Some(init) = &l.init {
                let mut e: &syn::Expr = &init.expr;
                while let syn::Expr::Paren(p) = e {
                    e = &p.expr;
                }
                if init.diverge.is_none() && ctor_leaf(e, self.drops).is_some() {
                    let mut pat = &l.pat;
                    if let syn::Pat::Type(pt) = pat {
                        pat = &pt.pat;
                    }
                    let safe = match pat {
                        syn::Pat::Wild(_) => true,
                        syn::Pat::Ident(i) if i.subpat.is_none() => never_moved(&i.ident.to_string(), self.block),
                        _ => false,
                    };
                    if safe {
                        self.safe.insert(e as *const syn::Expr as usize);
                    }
                }
            }
            syn::visit::visit_local(self, l);
        }
        fn visit_expr(&mut self, e: &'ast syn::Expr) {
            if let Some(l) = ctor_leaf(e, self.drops) {
                if !self.safe.contains(&(e as *const syn::Expr as usize)) {
                    self.escaping.insert(l);
                }
                // The CALLEE of `G(..)` / `G::new(..)` is the same construction, not a second one (R172's lesson).
                if let syn::Expr::Call(c) = e {
                    for a in &c.args {
                        self.visit_expr(a);
                    }
                    return;
                }
            }
            syn::visit::visit_expr(self, e);
        }
    }
    let mut c = Ctors { drops: &drops, escaping: HashSet::new(), safe: HashSet::new(), block };
    for s in &block.stmts {
        syn::visit::Visit::visit_stmt(&mut c, s);
    }
    // A type no visible expression builds escapes too: nothing here shows where its values go.
    let mut seen: HashSet<String> = HashSet::new();
    struct Any<'d> {
        drops: &'d HashSet<String>,
        seen: &'d mut HashSet<String>,
    }
    impl<'ast> syn::visit::Visit<'ast> for Any<'_> {
        fn visit_expr(&mut self, e: &'ast syn::Expr) {
            if let Some(l) = ctor_leaf(e, self.drops) {
                self.seen.insert(l);
            }
            syn::visit::visit_expr(self, e);
        }
    }
    {
        let mut a = Any { drops: &drops, seen: &mut seen };
        for s in &block.stmts {
            syn::visit::Visit::visit_stmt(&mut a, s);
        }
    }
    for ty in &drops {
        if opaque_ret || c.escaping.contains(ty) || !seen.contains(ty) {
            let t: Vec<&str> = traits.get(ty).map(|s| s.iter().map(|x| x.as_str()).collect()).unwrap_or_default();
            if candor_report::env::trace("CANDOR_R977_DEBUG") {
                let why = if opaque_ret { "ret" } else if c.escaping.contains(ty) { "ctor" } else { "unseen" };
                eprintln!("R2187LOCALDROP\t{ty}\t{}\t{why}", t.join(",")); // §E1 REACH COUNTER
            }
            out.insert(format!("{ty}\t{}", t.join(",")));
        }
    }
}

/// SOUNDNESS R2187 — the BOUND SETS of the by-value parameters this signature RELEASES whose type is opaque here: a `dyn`, an
/// `impl Trait` or a generic type parameter anywhere in an owned position (`Box<dyn Tr>`, `impl Drop`, `T`, `Vec<T>`,
/// `Option<Box<dyn Any>>`). Each entry is the parameter's bound leaves, `+`-joined and sorted (empty for an unbounded `T`).
/// A parameter that flows to the return (`escaping`) is the caller's to release. Borrowed positions, `PhantomData` and fn
/// pointers own nothing. What the body does with the value otherwise (drop it, let it fall out of scope, move it into a
/// callee) is not asked: every one of those runs the destructor here or in a callee that is itself such a site.
pub(crate) fn r2187_opaque_param_releases(
    sig: &syn::Signature,
    impl_generics: Option<&syn::Generics>,
    escaping: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut gb = generic_bounds_of(sig);
    let mut names: std::collections::HashSet<String> = sig.generics.type_params().map(|t| t.ident.to_string()).collect();
    if let Some(g) = impl_generics {
        for (k, v) in generic_bounds_of_generics(g) {
            gb.entry(k).or_insert(v);
        }
        names.extend(g.type_params().map(|t| t.ident.to_string()));
    }
    fn walk(
        t: &syn::Type,
        gb: &HashMap<String, Vec<String>>,
        names: &std::collections::HashSet<String>,
        out: &mut Vec<Vec<String>>,
    ) {
        match t {
            syn::Type::Reference(_) | syn::Type::Ptr(_) | syn::Type::BareFn(_) | syn::Type::Never(_) => {}
            syn::Type::Paren(p) => walk(&p.elem, gb, names, out),
            syn::Type::Group(g) => walk(&g.elem, gb, names, out),
            syn::Type::Array(a) => walk(&a.elem, gb, names, out),
            syn::Type::Slice(s) => walk(&s.elem, gb, names, out),
            syn::Type::Tuple(tp) => tp.elems.iter().for_each(|e| walk(e, gb, names, out)),
            syn::Type::TraitObject(o) => out.push(bound_leaves(&o.bounds)),
            syn::Type::ImplTrait(i) => out.push(bound_leaves(&i.bounds)),
            syn::Type::Path(p) => {
                if p.qself.is_some() {
                    return;
                }
                if let Some(id) = p.path.get_ident() {
                    let id = id.to_string();
                    if names.contains(&id) {
                        out.push(gb.get(&id).cloned().unwrap_or_default());
                    }
                    return;
                }
                let Some(last) = p.path.segments.last() else { return };
                if last.ident == "PhantomData" {
                    return;
                }
                if let syn::PathArguments::AngleBracketed(ab) = &last.arguments {
                    for a in &ab.args {
                        if let syn::GenericArgument::Type(t) = a {
                            walk(t, gb, names, out);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<String> = Vec::new();
    for input in &sig.inputs {
        let syn::FnArg::Typed(pt) = input else { continue };
        let Some(name) = single_pat_ident(&pt.pat) else { continue };
        if escaping.contains(&name) {
            continue;
        }
        let mut sets = Vec::new();
        walk(&pt.ty, &gb, &names, &mut sets);
        for mut s in sets {
            s.retain(|b| !b.starts_with('\''));
            s.sort();
            s.dedup();
            out.push(s.join("+"));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// SOUNDNESS R2190 — the std traits whose member std's own machinery drives on a value the caller holds (`for`, `.collect()`,
/// `.await`, `block_on`), as `(written bound leaf, trait whose implementors run, member)`.
pub(crate) const R2190_DRIVEN: &[(&str, &str, &str)] = &[
    ("Iterator", "Iterator", "next"),
    ("DoubleEndedIterator", "Iterator", "next"),
    ("ExactSizeIterator", "Iterator", "next"),
    ("FusedIterator", "Iterator", "next"),
    ("Future", "Future", "poll"),
    ("Stream", "Stream", "poll_next"),
];

/// SOUNDNESS R2190 — a fn whose declared return hides its type behind `impl Tr` / `dyn Tr` for a DRIVEN trait (`R2190_DRIVEN`)
/// and builds a LOCAL implementor of it: `fn mk() -> impl Iterator<Item = u8> { LoudIt(0) }`. The caller's `for _ in mk() {}`
/// runs `LoudIt::next`, and no route types `mk()` (the signature names no type), so the caller read ABSENT over the write on
/// the default arm (EXECUTED, fixture `r2190fx`; the typed arm resolves `.await` of it and not `for`). Entries are
/// `"{trait}\t{member}\t{module-level implementor leaves this body builds and returns, comma-joined}\t{1 if a BLOCK-LOCAL impl
/// of the trait sits in this body}"`; `scan.rs` hands them to the callers (R2169's shape for drops).
pub(crate) fn r2190_opaque_drives(
    out: &syn::ReturnType,
    block: &syn::Block,
    escaping: &std::collections::HashSet<String>,
    trait_impls: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let syn::ReturnType::Type(_, t) = out else { return Vec::new() };
    struct B(Vec<String>);
    impl<'a> syn::visit::Visit<'a> for B {
        fn visit_type_impl_trait(&mut self, i: &'a syn::TypeImplTrait) {
            self.0.extend(bound_leaves(&i.bounds));
            syn::visit::visit_type_impl_trait(self, i);
        }
        fn visit_type_trait_object(&mut self, o: &'a syn::TypeTraitObject) {
            self.0.extend(bound_leaves(&o.bounds));
            syn::visit::visit_type_trait_object(self, o);
        }
    }
    let mut b = B(Vec::new());
    syn::visit::Visit::visit_type(&mut b, t);
    let mut res: Vec<String> = Vec::new();
    for (written, tr, member) in R2190_DRIVEN {
        if !b.0.iter().any(|x| x == written) || res.iter().any(|r| r.starts_with(&format!("{tr}\t"))) {
            continue;
        }
        // A block-local implementor in this body (any depth): it has no unit.
        struct L<'t>(&'t str, bool);
        impl<'a> syn::visit::Visit<'a> for L<'_> {
            fn visit_item_impl(&mut self, im: &'a syn::ItemImpl) {
                if let Some((None, p, _)) = &im.trait_ {
                    if p.segments.last().is_some_and(|s| s.ident == self.0) {
                        self.1 = true;
                    }
                }
                syn::visit::visit_item_impl(self, im);
            }
        }
        let mut l = L(tr, false);
        syn::visit::Visit::visit_block(&mut l, block);
        let mut mods: Vec<&str> = trait_impls
            .get(*tr)
            .map(|v| v.iter().filter(|x| escaping.contains(x.as_str())).map(|x| x.as_str()).collect())
            .unwrap_or_default();
        mods.sort();
        mods.dedup();
        if mods.is_empty() && !l.1 {
            continue;
        }
        res.push(format!("{tr}\t{member}\t{}\t{}", mods.join(","), if l.1 { 1 } else { 0 }));
    }
    res
}
