//! Pass A over a parsed file: enumerate the functions (`scan_items`/`fninfo`) and
//! collect the crate-wide declaration indexes (`collect_decls`).

use crate::*;

/// Collect every `use` binding that appears ANYWHERE in a function body — the top-level body statements
/// AND any nested block (an inner `{ }`, an `if`/`else`/`match` arm, a loop body). A plain top-of-body
/// loop over `block.stmts` misses the nested ones, so a call through a block-local `use` binding resolved
/// to nothing and read silent-pure (fd's `else { use std::process::{Command, Stdio}; … }`). syn's `Visit`
/// walks the whole tree; every `ItemUse` it reaches (statement-position `use` only — a `use` can appear
/// nowhere else in a body) is expanded into `out`. Over-approximating scope to the whole fn is deliberate
/// and matches the module fallback: it only ever ATTRIBUTES a name to its declared origin (never invents an
/// effect for a name that has none).
struct LocalUseCollector<'a> {
    out: &'a mut HashMap<String, String>,
    // SOUNDNESS R373 — the build this scan describes. A body-local `#[cfg(test)] use` is the TEST
    // build's import, exactly as a module-level one is, and this site never asked.
    include_tests: bool,
    // R370 — names this body's own `use` items have bound; see `lang::collect_use`.
    seen: std::collections::HashSet<String>,
}

impl<'ast, 'a> Visit<'ast> for LocalUseCollector<'a> {
    fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
        // SOUNDNESS R373 — `use_item_applies`' own doc says "FIVE SITES ANSWERED THIS QUESTION … They
        // all call this now, so there is one authority rather than five hand-rolled loops free to drift
        // apart again." It enumerated MODULE-level sites. This one and `CallCollector::visit_item_use`
        // answer the identical question for a `use` written inside a BODY and neither called it — the
        // audit's boundary was drawn around its own trigger. Pre-R140 that let a body-local
        // `#[cfg(test)]` mock win by source order in a production scan; post-R140 the union always
        // included the test arm, which turned a CORRECT absent row into `inferred:["Fs"]` on a pure
        // production build in one of the two source orders.
        if !crate::lang::use_item_applies(u, self.include_tests) {
            return;
        }
        // The collision map is deliberately NOT collected here: body-local arm sets reach the union
        // through `CallCollector::visit_item_use`, which is the map a call's path is expanded from.
        // A second map written here was dead code carrying an `// R140` comment, which reads as
        // coverage — R373. `alts` is a throwaway rather than a parameter so this cannot silently
        // start feeding a consumer again without someone changing this line.
        let mut unused_alts: HashMap<String, Vec<String>> = HashMap::new();
        crate::lang::collect_use_item(u, self.out, &mut unused_alts, &mut self.seen);
        // A `use` tree contains no further `use` items — no need to recurse into it.
    }
    // SOUNDNESS R1710 — a body-local `extern crate X as Y;` binds `Y` in the body exactly as a body-local `use X as Y;` does
    // (see `lang::collect_item_uses`).
    fn visit_item_extern_crate(&mut self, e: &'ast syn::ItemExternCrate) {
        if crate::lang::r1710_off() {
            return;
        }
        if let Some((bound, target)) = crate::lang::extern_alias(e, self.include_tests) {
            self.seen.insert(bound.clone());
            self.out.insert(bound, target);
        }
    }
    // A nested `fn`/`impl`/`mod` item inside a body is a SEPARATE scope: its `use`s belong to it, not the
    // enclosing fn, and it is scanned as its own unit. Don't let the default walk descend into one and
    // leak its imports up here. (`Visit` has no dedicated hook for "item that isn't a use", so stop the
    // three item kinds that carry their own bodies; every other item kind has no fn body to mis-attribute.)
    fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
    fn visit_item_impl(&mut self, _: &'ast syn::ItemImpl) {}
    fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}
    // A CLOSURE body is still the same fn's code path (its calls are visited by CallCollector under this
    // fn), so a `use` inside a closure block should stay in scope — the default walk descends into it.
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn scan_items(
    items: &[syn::Item],
    modpath: &str,
    // Pre-resolved `file:line:col` for each emitted fn IN WALK ORDER (see `fn_locs`): line/col can only be
    // resolved on the parse thread, so Pass B threads them in. Consumed positionally via `loc_idx`, which
    // advances exactly once per emitted FnInfo, in lockstep with `fn_locs`.
    locs: &[String],
    loc_idx: &mut usize,
    include_tests: bool,
    fields: &FieldIndex,
    returns: &ReturnIndex,
    traits: TraitIndexes,
    elems: ElemIndexes,
    lazy_statics: &std::collections::HashSet<String>,
    const_strings: &HashMap<String, String>,
    local_macros: &HashMap<String, String>,
    // DROP-GLUE: the local type leaves worth emitting a `<construct>` marker for (see
    // `CallCollector::drop_relevant`). Threaded from scan.rs, where the merged decl index is complete.
    drop_relevant: &std::collections::HashSet<String>,
    // SOUNDNESS R167 -- may a `#[test]`-attributed fn be skipped in this file?
    // `!is_nonlib_target_file(rel)`, computed ONCE at the call site and handed to `fn_locs` as the same
    // bool, because these two walks are consumed in lockstep and must not answer the question twice.
    skip_test_fns: bool,
    uses: &mut HashMap<String, String>,
    out: &mut Vec<FnInfo>,
) {
    // R123: `#[cfg(test)]`-gated imports are the TEST build's, not this one's — one authority, applied
    // at all five sites (see `use_item_applies`). Unfiltered, an idiomatic mocking pair resolved a
    // production call through the mock whenever the mock's `use` was typed second.
    // R140 — the companion collision map travels with `uses` from here to every `fninfo`, and on
    // into the CallCollector, because this is the map a call's path is expanded from.
    let mut use_alts: HashMap<String, Vec<String>> = HashMap::new();
    // VEIN A — this module's own type-namespace declarations, beside the `MODPATH_KEY` the caller seeded
    // (the file's in `scan.rs`, the child's in `reseed_child_scope`), BEFORE its `use` items are read so
    // a `use self::…` value can be anchored against the right module.
    if uses.contains_key(crate::lang::MODPATH_KEY) {
        crate::lang::seed_moddecls(items, include_tests, uses);
    }
    crate::lang::collect_item_uses(items, include_tests, uses, &mut use_alts);
    let qual = |name: &str| if modpath.is_empty() { name.to_string() } else { format!("{modpath}::{name}") };
    for it in items {
        // SOUNDNESS R1754 — a macro-generated trait's PROVIDED bodies (`mbe::mbe_trait_body_marker`): the marker is read
        // as the trait it carries, so the `Item::Trait` arm below makes each default body a unit. Mirrored in `fn_locs`.
        let decoded;
        let it = match crate::mbe::mbe_trait_body_of(it) {
            Some(t) => {
                decoded = syn::Item::Trait(t);
                &decoded
            }
            None => it,
        };
        // SOUNDNESS R977 — an item compiled OUT of the default build (`#[cfg(feature = "aio")] mod aio`,
        // a feature-gated fn or impl) is still walked and reported; inside it the default-build filter
        // must keep every nested feature arm, not decide them against a build the item is not part of.
        // Held for the whole arm, so a `mod`'s own `use` items, an impl's methods and a trait's defaults
        // are all read under it. See `lang::CfgOffScope`.
        let _cfg_off = crate::lang::CfgOffScope::enter_if(crate::lang::item_attrs(it));
        // SOUNDNESS R1156 — record the ungated `macro_rules!` definition in TEXTUAL scope (see `SCOPE_MACRO_PREFIX`).
        // A `#[cfg]`-gated one is R208's twin, disclosed there, and never recorded: no textual order picks it.
        if let syn::Item::Macro(m) = it {
            if m.mac.path.is_ident("macro_rules")
                && (include_tests || !is_cfg_test(&m.attrs))
                && !crate::lang::has_cfg(&m.attrs)
            {
                if let Some(name) = &m.ident {
                    uses.insert(format!("{}{name}", crate::model::SCOPE_MACRO_PREFIX), m.mac.tokens.to_string());
                }
            }
        }
        match it {
            syn::Item::Fn(f) => {
                // A `#[cfg(test)]` FREE fn (or impl, below) at module scope is test-only — its effects are
                // the tests', not the crate's, same as a `#[cfg(test)] mod`. The guard was on `mod` only,
                // so a bare `#[cfg(test)] fn helper()` leaked into the default report.
                // R167 — and a bare `#[test] fn` at module scope is test-only too: rustc strips it
                // outside `--test`, so it is not part of the crate a consumer builds.
                if !include_tests
                    && (is_cfg_test(&f.attrs)
                        || (skip_test_fns && crate::lang::is_test_attr_fn(&f.attrs)))
                {
                    continue;
                }
                let n = f.sig.ident.to_string();
                let loc = next_loc(locs, loc_idx);
                let mut info = fninfo(&n, &qual(&n), modpath, &loc, &f.sig, &f.block, None, None, None, include_tests, uses, &use_alts, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant);
                r2063_attr_refusal(&mut info, &f.attrs, &[]);
                if crate::mbe::is_gated(&f.attrs) {
                    info.i1_cand = Some(format!("||{n}")); // I1 stage 2c — consulted only under the measured `all` scope
                }
                if f.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_TWIN_ATTR)) {
                    info.refusals.push(crate::model::MBE_TWIN_WHY.to_string()); // I1 stage 2 (`mbe::mark_hidden_twins`)
                }
                if f.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_AMBIG_ATTR)) {
                    info.refusals.push("ambiguous:same-name macro_rules! definitions".to_string()); // R1898 (`mbe::Ctx::mark_ambiguous`)
                }
                out.push(info);
            }
            syn::Item::Impl(im) => {
                if !include_tests && is_cfg_test(&im.attrs) {
                    continue; // a `#[cfg(test)] impl` block — test-only
                }
                // SOUNDNESS R1034 — a non-path self type gets its own key (see `impl_unit_type_name`).
                let tyname = crate::lang::impl_key_avoiding_free_fns(im, items, uses);
                // SOUNDNESS R160 — `Self` IS the enclosing impl's type, and nothing told the resolver so.
                // Every path in a body reaches `lang::expand` through this one `uses` map, so binding
                // `Self` HERE makes `Self::assoc()`, `Self::CONST`, `Self::Variant(..)`, `Self { .. }` and
                // `map(Self::f)` resolve byte-identically to the same code written `<Type>::…` — one
                // authority, no second resolution arm. Without it `resolve_target` looked up the tail2
                // `Self::open_with_flags`, which matches no declaration, so a public forwarder written
                // `pub fn open(p) { Self::open_with_flags(p, 0) }` reached NOTHING and the
                // mint-no-unit-unless-it-carries-or-reaches-an-effect filter dropped it from `functions[]`
                // entirely: `rusqlite::Connection::open` — the function every rusqlite user calls — absent
                // while `Connection::open_with_flags` read ['Db','Unknown'].
                //
                // The VALUE is `expand(type, uses)`, not the bare leaf, so parity holds for an
                // `impl Trait for <imported type>` too: `use inner::Far; impl Reach for Far { fn reach() {
                // Self::touch() } }` must produce `inner::Far::touch`, which is exactly what writing
                // `Far::touch()` produces. `Self` is a reserved word, so this binding can never shadow a
                // real import (asserted below rather than assumed).
                // SOUNDNESS R1131 — an operator impl on `&Name` is KEYED `&Name::m`, but its `self` / `Self` are typed as
                // the referent `Name`: method resolution auto-derefs `self` to `Name` (`(**self).partial_cmp(o)` runs
                // `Name::partial_cmp`), and no unit is keyed by a `&Name` receiver. Typing `self` by the key left that
                // call unresolved — a first cut read http's `&HeaderValue::partial_cmp` PURE, dropping the `bytes`
                // disclosure its old bare-keyed unit carried.
                let self_name: Option<String> = match crate::lang::operator_ref_self(im, uses) {
                    Some((_, referent)) => Some(referent),
                    None => tyname.clone(),
                };
                // SOUNDNESS R1832 — a path-written self type binds its written path (`impl_self_binding`).
                let self_alias = self_name.as_deref().map(|t| crate::lang::impl_self_binding(&im.self_ty, t, uses, false)); // VEIN A — the impl's OWN written type: its units are keyed under it, so an alias it names (`impl TzifOwned`) must not be followed here; a path through `Self` is still followed by `expand`, and the call site keeps the unfollowed reading beside it
                if let Some(alias) = &self_alias {
                    let prev = uses.insert(SELF_KEY.to_string(), alias.clone());
                    debug_assert!(prev.is_none(), "`Self` is a reserved word: nothing else can bind it");
                }
                if let Some(extra) = self_name.as_deref().and_then(|t| crate::lang::impl_self_extra(&im.self_ty, t, uses, false, &im.items)) {
                    uses.insert(IMPL_SELF_STD_KEY.to_string(), extra); // R1832 — the second reading of a std-rooted `Self`
                }
                // SOUNDNESS R1494 — the impl's self type WRITTEN as a full std I/O handle path (`impl Wr for
                // std::fs::File`). `Self` binds the LEAF (`File`), which expands to nothing without a `use`, so
                // `self_io_receiver_spelled` could not see the handle: `std::io::Write::write_all(self, b)` in the body
                // read pure (EXECUTED rustagent-r1494 fx1 `w_localtrait`, the previous lane's `sib/bx`).
                if let syn::Type::Path(tp) = &*im.self_ty {
                    if tp.qself.is_none() && tp.path.segments.len() >= 2 && !candor_report::env::switch("CANDOR_R1494_OFF") {
                        let full = crate::lang::expand(&path_to_string(&tp.path), uses);
                        if crate::collector::std_io_handle(&full).is_some() {
                            uses.insert(IMPL_STD_HANDLE_KEY.to_string(), full);
                        }
                    }
                }
                // SOUNDNESS R1292 — the trait this impl implements (its leaf), for `self`'s typing in a blanket forwarder.
                if let Some((_, tp, _)) = &im.trait_ {
                    if let Some(l) = tp.segments.last() {
                        uses.insert(IMPL_TRAIT_KEY.to_string(), l.ident.to_string());
                    }
                }
                // SOUNDNESS R897 — the self type's generic arguments IN ORDER, lifetimes included,
                // because the struct's parameter positions (`TF_GEN_FIELD`) count them too.
                // SOUNDNESS R1641 — and for `impl Tr for &'a Name<A, ..>` the REFERENT's arguments: R1641 types that impl's
                // `self` as `Name`, and tempfile's `impl Read for &NamedTempFile<File> { self.as_file().read(b) }` needs
                // `as_file() -> &F` answered with `File` (`impl_generic_return`), or the call falls back to the by-value
                // `NamedTempFile::read` and the row reads pure.
                let args_self_ty: &syn::Type = match &*im.self_ty {
                    syn::Type::Reference(r) if !candor_report::env::switch("CANDOR_R1641_OFF") => &r.elem,
                    t => t,
                };
                if let syn::Type::Path(tp) = args_self_ty {
                    if let Some(syn::PathArguments::AngleBracketed(ab)) = tp.path.segments.last().map(|s| &s.arguments) {
                        let args: Vec<String> = ab.args.iter().map(|a| match a {
                            syn::GenericArgument::Type(syn::Type::Path(t)) if t.qself.is_none() => {
                                t.path.get_ident().map(|i| i.to_string()).unwrap_or_else(|| "_".into())
                            }
                            _ => "_".into(),
                        }).collect();
                        uses.insert(IMPL_ARGS_KEY.to_string(), args.join(","));
                        // SOUNDNESS R1279/R1281 — the TYPE arguments only (no lifetimes), each as its written path
                        // (`T::Archived`, `Zero`), `_` where no path is written: `model::type_params_key` positions.
                        let targs: Vec<String> = ab.args.iter().filter_map(|a| match a {
                            syn::GenericArgument::Type(syn::Type::Path(t)) if t.qself.is_none() => Some(
                                t.path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::")),
                            syn::GenericArgument::Type(_) => Some("_".into()),
                            _ => None,
                        }).collect();
                        uses.insert(IMPL_TARGS_KEY.to_string(), targs.join(","));
                    }
                }
                for ii in &im.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        if !include_tests
                            && (is_cfg_test(&m.attrs)
                                || (skip_test_fns && crate::lang::is_test_attr_fn(&m.attrs)))
                        {
                            // a `#[cfg(test)]` — or R167, a `#[test]`-attributed — method within an
                            // otherwise-production impl
                            continue;
                        }
                        let _cfg_off_m = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — a gated method
                        let n = m.sig.ident.to_string();
                        // SOUNDNESS R1157 — a macro-made primitive operator impl's unit gets its OWN qual
                        // (`<prim>::<mbe>::<method>`): sharing a hand-written impl's qual would merge its body into
                        // that row (SPEC §4's union over one qual) and every edge into the hand impl would inherit it.
                        let mbe_prim = im.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_PRIM_ATTR))
                            .then(|| match crate::lang::peel_ty_refs(&im.self_ty) {
                                syn::Type::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                                _ => None,
                            })
                            .flatten();
                        let q = match (&mbe_prim, &tyname) {
                            (Some(p), _) => qual(&format!("{p}::{}::{n}", crate::model::MBE_PRIM_SEG)),
                            (None, Some(t)) => qual(&format!("{t}::{n}")),
                            (None, None) => qual(&n),
                        };
                        let loc = next_loc(locs, loc_idx);
                        let mut info = fninfo(&n, &q, modpath, &loc, &m.sig, &m.block, self_name.as_deref(), Some(&im.generics), Some(&*im.self_ty), include_tests, uses, &use_alts, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant);
                        r2063_attr_refusal(&mut info, &m.attrs, &im.attrs);
                        info.derive_synth = crate::model::is_derive_synth(&im.attrs);
                        info.mbe_prim_op = mbe_prim.is_some(); // R1157
                        info.mbe_op = im.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_OP_ATTR)); // R1180
                        // I1 stage 2c — a member of a cfg-gated impl is one arm; its twin may sit in any module of the crate.
                        if crate::mbe::is_gated(&im.attrs) || crate::mbe::is_gated(&m.attrs) || GatedModScope::active() {
                            let tr = im.trait_.as_ref().and_then(|(_, p, _)| p.segments.last()).map(|s| s.ident.to_string());
                            info.i1_cand = Some(format!("{}|{}|{n}", tr.unwrap_or_default(), crate::mbe::ty_key(&im.self_ty)));
                            info.i1_impl_id = impl_identity(im, modpath, items); // SOUNDNESS R1919
                        }
                        if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_TWIN_ATTR)) {
                            info.refusals.push(crate::model::MBE_TWIN_WHY.to_string()); // I1 stage 2 (`mbe::mark_hidden_twins`)
                        }
                        if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_AMBIG_ATTR)) {
                            info.refusals.push("ambiguous:same-name macro_rules! definitions".to_string()); // R1898 (`mbe::Ctx::mark_ambiguous`)
                        }
                        // SOUNDNESS R1537 (c) — which kind of block declared the unit, for the co-path split in `scan.rs`.
                        if mbe_prim.is_none() && tyname.is_some() {
                            match &im.trait_ {
                                Some((None, tp, _)) => {
                                    if let Some(l) = tp.segments.last() {
                                        info.impl_kind = 2;
                                        info.impl_trait = l.ident.to_string();
                                        info.impl_trait_path = syn::__private::ToTokens::to_token_stream(tp).to_string().split_whitespace().collect();
                                    }
                                }
                                Some(_) => {}
                                None => {
                                    info.impl_kind = 1;
                                    info.impl_flags = crate::model::inherent_impl_flags(im, &m.vis, &m.attrs);
                                }
                            }
                        }
                        out.push(info);
                    }
                }
                // Scoped to THIS impl block: a sibling free fn, or a later impl of a DIFFERENT type, must
                // not inherit it. (`impl_type_name` yields None for a non-nominal self type — `impl Trait
                // for &[u8]` — and then nothing was inserted and nothing is removed: an honest miss.)
                uses.remove(SELF_KEY);
                uses.remove(IMPL_ARGS_KEY);
                uses.remove(IMPL_TARGS_KEY);
                uses.remove(IMPL_TRAIT_KEY);
                uses.remove(IMPL_STD_HANDLE_KEY);
                uses.remove(IMPL_SELF_STD_KEY);
            }
            // SOUNDNESS R894 — A PUBLISHED FOREIGN DECLARATION IS A UNIT THE REPORT MUST ANSWER FOR. Its body
            // is in another language, so in-crate analysis already answers a call to it with `Unknown` +
            // `native:extern fn` (`extern_fns`). The REPORT, though, had no row and no call-graph node for
            // it, so a consumer chained onto this crate read `dep::creat(..)` as PURE — ABSENT, `deny Fs` and
            // `deny Unknown` both 0, executed — a name SPEC §2 `analyzed` says was never analysed. Emitting
            // the unit publishes the same answer the in-crate route gives, reason and all, so the chained
            // arm is neither stronger nor weaker than the single-tree one.
            syn::Item::ForeignMod(fm) => {
                for f in published_foreign_fns(fm, include_tests) {
                    let n = f.sig.ident.to_string();
                    let loc = next_loc(locs, loc_idx);
                    let block = syn::Block { brace_token: Default::default(), stmts: Vec::new() };
                    let mut info = fninfo(&n, &qual(&n), modpath, &loc, &f.sig, &block, None, None, None, include_tests, uses, &use_alts, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant);
                    info.unresolved = true;
                    info.unresolved_why = vec!["native:extern fn".to_string()];
                    info.extern_decl = true;
                    if candor_report::env::trace("CANDOR_R894_INSTR") {
                        eprintln!("R894UNIT\t{}", info.qual); // §E1 reach: the units this arm publishes
                    }
                    out.push(info);
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue; // a #[cfg(test)] module — its effects are the tests', not the crate's
                }
                if let Some((_, inner)) = &m.content {
                    let sub = qual(&m.ident.to_string());
                    // The file's imports do NOT reach into an inline module's own declarations — see
                    // `submodule_uses`, and the `mod mine { struct Command }` fabrication it closes.
                    let mut subuses = submodule_uses(uses, inner, include_tests);
                    reseed_child_scope(uses, &sub, inner, include_tests, &mut subuses);
                    // SOUNDNESS R181 — A TYPE ALIAS DECLARED IN AN INLINE MODULE IS IN SCOPE THERE BY ITS
                    // BARE NAME. `seed_mod_aliases` binds the bare name only when the FILE is the declaring
                    // module, and `submodule_uses` has just removed the name because the module declares
                    // it — so inside `mod am { pub type ModAlias = crate::Real; fn f(x: &ModAlias) {..} }`
                    // the receiver resolved to nothing and `f` went ABSENT while the identical alias at
                    // the crate root charged. The crate-rooted key `crate::am::ModAlias` IS seeded for
                    // every file, so the declaring module's bare binding is read back from it.
                    if subuses.contains_key(crate::lang::MODPATH_KEY) {
                        for it in inner.iter() {
                            if let syn::Item::Type(t) = it {
                                let name = t.ident.to_string();
                                if let Some(v) = uses.get(&format!("crate::{sub}::{name}")).cloned() {
                                    subuses.insert(name.clone(), v);
                                }
                                // R978 — and the alias's type-only POINTEE key, read back the same way (R1487: and a
                                // reference alias's).
                                for suf in [crate::lang::DEREF_ALIAS_SUF, crate::lang::REF_ALIAS_SUF] {
                                    let dk = format!("{name}{suf}");
                                    if let Some(v) = uses.get(&format!("crate::{sub}::{dk}")).cloned() {
                                        subuses.insert(dk, v);
                                    }
                                }
                            }
                        }
                    }
                    // R167 -- an inline `mod` is in the SAME FILE, so it inherits this file's answer,
                    // which is exactly what `fn_locs`' own recursion does with its unchanged `file`.
                    // I1 stage 2c — a cfg-gated module is one arm of everything in it: its impl members are gated
                    // members (`i1_cand`) though none carries a cfg of its own (Fable merge review 2c `tmi_e`/`tmi2_e`).
                    let _gm = GatedModScope::enter_if(crate::mbe::is_gated(&m.attrs));
                    scan_items(inner, &sub, locs, loc_idx, include_tests, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant, skip_test_fns, &mut subuses, out);
                    // SOUNDNESS R1156 — `#[macro_use] mod m { macro_rules! .. }`: the module's macros stay in
                    // textual scope after it.
                    if m.attrs.iter().any(|a| a.path().is_ident("macro_use")) {
                        for (k, v) in subuses.iter() {
                            if k.starts_with(crate::model::SCOPE_MACRO_PREFIX) {
                                uses.insert(k.clone(), v.clone());
                            }
                        }
                    }
                }
            }
            // A trait's PROVIDED (default) methods have bodies that can perform effects directly
            // (`fn flush(&self) { fs::write(..); }`). Without this arm those bodies were never visited,
            // so the effect — and every caller reaching it — was silently dropped (the "never silently
            // pure" contract broken on a common idiom; adversarial review). A signature-only
            // `fn f(&self);` has no `default` block and stays the impl's job (the Item::Impl arm).
            syn::Item::Trait(tr) => {
                if !include_tests && is_cfg_test(&tr.attrs) {
                    continue;
                }
                let tname = tr.ident.to_string();
                // SOUNDNESS R160, the trait-default half. Inside a default body `Self` is the (unknown)
                // IMPLEMENTOR, not a concrete type, so there is no type to alias it to. The sound answer
                // is the one this arm ALREADY gives `self` two lines below — bind it to the TRAIT, so
                // `Self::helper()` resolves exactly as the explicitly-written `<Self as Trait>::helper()`
                // and `Trait::helper()` spellings already do: to the trait's own DEFAULT body, which is a
                // body that really runs for every implementor that does not override it. An overriding
                // impl is an honest under-report, the same residual the R53 revert deliberately left for
                // the UFCS `Trait::method` edge; widening it to every implementor would be the CHA
                // fan-out that route was reverted for. A `Self::required()` whose target has NO body
                // matches no unit and evaporates — unchanged by this line, and noted as a residual.
                let prev_self = uses.insert(SELF_KEY.to_string(), tname.clone());
                debug_assert!(prev_self.is_none(), "`Self` is a reserved word: nothing else can bind it");
                // SOUNDNESS R1652/R1657 — the trait's own generic parameters shadow a same-named nominal declaration.
                let tr_gen = crate::lang::shadow_generics(uses, [&tr.generics]);
                for ti in &tr.items {
                    if let syn::TraitItem::Fn(m) = ti {
                        let Some(block) = &m.default else { continue }; // no body ⇒ abstract, skip
                        if !include_tests && is_cfg_test(&m.attrs) {
                            continue;
                        }
                        let _cfg_off_m = crate::lang::CfgOffScope::enter_if(&m.attrs); // R977 — a gated default
                        let n = m.sig.ident.to_string();
                        let loc = next_loc(locs, loc_idx);
                        // `self` is `Self` (the implementor) — type it as the trait so calls on `self`
                        // resolve through the trait's CHA, exactly like an impl method's `self`.
                        let mut info = fninfo(&n, &qual(&format!("{tname}::{n}")), modpath, &loc, &m.sig, block,
                            Some(&tname),
                            None, // R549 impl_generics — a trait-DEFAULT body has no impl block
                            None, // R1024 impl_self — nor a written self type
                            include_tests, tr_gen.as_ref().unwrap_or(uses), &use_alts, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant);
                        r2063_attr_refusal(&mut info, &m.attrs, &tr.attrs);
                        if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_TWIN_ATTR)) {
                            info.refusals.push(crate::model::MBE_TWIN_WHY.to_string()); // I1 stage 2 (`mbe::mark_hidden_twins`)
                        }
                        if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_AMBIG_ATTR)) {
                            info.refusals.push("ambiguous:same-name macro_rules! definitions".to_string()); // R1898 (`mbe::Ctx::mark_ambiguous`)
                        }
                        out.push(info);
                    }
                }
                uses.remove(SELF_KEY); // scoped to THIS trait, exactly as in the impl arm
            }
            _ => {}
        }
        // SYNTHETIC LAZY-INIT UNIT: a `static X: Lazy<_> = Lazy::new(|| ..)` (or LazyLock/LazyCell,
        // `lazy_static!`, `thread_local!`) attaches a deferred init thunk reachable from NO fn — yet it
        // runs on first use and may perform effects (the silent-under-report seam). Emit the thunk body
        // as its own unit (`<lazy>::NAME`) so the classifier/propagation charge it; forcing sites
        // (`visit_expr_path`) edge to it. Always emitted (even for a PURE init) — purity is decided
        // downstream, keeping the keying per-static so a pure lazy floods nothing. Synthetic units are
        // EXCLUDED from `by_leaf` later so they never pollute bare-leaf resolution. Mirrored in
        // `fn_locs` (same walk position + same `#[cfg(test)]` skip via `lazy_unit_emitted`).
        if lazy_unit_emitted(it, include_tests) {
            if let Some((name, body)) = lazy_static_unit(it) {
                let block = syn::Block { brace_token: Default::default(), stmts: body };
                let sig: syn::Signature = syn::parse_quote!(fn __candor_lazy_init());
                let loc = next_loc(locs, loc_idx);
                let q = lazy_qual(modpath, &name);
                out.push(fninfo(&name, &q, modpath, &loc, &sig, &block, None, None, None, include_tests, uses, &use_alts, fields, returns, traits, elems, lazy_statics, const_strings, local_macros, drop_relevant));
            }
        }
    }
}

/// The `use` map an INLINE `mod m { .. }` inherits from the file around it: the enclosing map MINUS every
/// name the module DECLARES for itself.
///
/// Rust gives an inline module its own namespace — a file-level `use` does not reach into it at all, which
/// is why a submodule that wants an import writes its own (and `scan_items`/`collect_decls` pick that up
/// from the inner items, re-binding the name over this map). Inheriting the enclosing map wholesale is a
/// deliberate over-approximation that costs nothing while the names are DISJOINT, and FABRICATES the moment
/// they are not: with `use std::process::Command;` at the top of the file, `mod mine { pub struct Command;
/// pub fn run(c: &Command) { c.spawn(); } }` typed its own receiver as `std::process::Command`, and the std
/// I/O-handle receiver route then charged the crate's own do-nothing `spawn` with `Exec` — MEASURED, a
/// false positive on a provably-pure local path, and SPEC §1 ⟨0.32⟩'s PART 66 over-charge control names
/// exactly it ("a project-local type that merely shares the name gains nothing").
///
/// Removal, not rewriting: the name becomes MODULE-RELATIVE again, which is what it is. Downstream that
/// means `Command::spawn` resolves against `local_types` (the crate's own definition, the right answer) or,
/// if the module declares the name but candor cannot link the call, an honest miss. Removing an inherited
/// binding can never invent an effect — the direction a fabrication would need.
///
/// Namespace-blind on purpose (a `fn read` removes an imported `read` whatever namespace it lives in): in
/// real Rust NO enclosing import reaches an inline module, so removing a shadowed name is always a step
/// toward the truth, never past it. `#[cfg(test)]`-gated declarations are skipped in a production scan,
/// matching the discipline of every other index here.
pub(crate) fn submodule_uses(
    uses: &HashMap<String, String>,
    inner: &[syn::Item],
    include_tests: bool,
) -> HashMap<String, String> {
    let mut subuses = uses.clone();
    subuses.remove(crate::lang::R1913_OWN_KEY); // R1913 — an enclosing module's imports do not reach the child
    // SOUNDNESS R1682 — the parent's `#[cfg]`-duplicated bindings reach the child as their WHOLE arm set, not the arm the
    // parent's map happens to hold (the one written last). See `lang::collect_item_uses`. The reserved keys are the
    // parent scope's fact and do not travel further; the child's own `use` items record its own.
    let arm_keys: Vec<String> = subuses.keys().filter(|k| k.starts_with(crate::lang::CFG_ARMS_PREFIX)).cloned().collect();
    for k in arm_keys {
        if let Some(v) = subuses.remove(&k) {
            let name = &k[crate::lang::CFG_ARMS_PREFIX.len()..];
            if subuses.contains_key(name) {
                subuses.insert(name.to_string(), v);
            }
        }
    }
    let mut own_decls: std::collections::HashSet<String> = std::collections::HashSet::new();
    for it in inner {
        if let Some(name) = declared_item_name(it, include_tests) {
            subuses.remove(&name);
            own_decls.insert(name);
        }
    }
    // SOUNDNESS R400 — EACH ANCESTOR'S OWN BINDINGS TRAVEL, KEYED BY DEPTH. The clone above is the flattened chain, so
    // `subuses[X]` is the NEAREST enclosing binding; `use super::super::X` names the GRANDPARENT's, which the parent's
    // rebinding has overwritten (both directions EXECUTED at 0.40.16: a grandparent `Command` read as the parent's
    // `Vec` — the spawn ABSENT — and the reverse charged `Exec` to a body that builds a Vec). So the child also gets
    // `super::X` = the parent's binding of every name, and each `super::…::X` the parent carried moves one level up;
    // `collect_use` reads `super::super::X` from the key with that many `super::`s. Identifier keys only (the reserved
    // `*…`/`\u{5}…`/`crate::…` keys and `Self` are scope facts, not bindings an ancestor path can name). A key of these
    // shapes cannot be a real binding: `collect_use` stores bare identifiers. `CANDOR_R400_OFF` carries nothing.
    if !candor_report::env::switch("CANDOR_R400_OFF") {
        let ident = |k: &str| {
            k != crate::lang::SELF_KEY
                && k.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
                && k.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        let carried: Vec<(String, String)> = uses
            .iter()
            .filter_map(|(k, v)| {
                let rest = k.trim_start_matches(SUPER_SCOPE_MARKER);
                (!rest.is_empty() && ident(rest)).then(|| (format!("{SUPER_SCOPE_MARKER}{k}"), v.clone()))
            })
            .collect();
        subuses.retain(|k, _| k == SUPER_SCOPE_MARKER || !k.starts_with(SUPER_SCOPE_MARKER));
        subuses.extend(carried);
    }
    // RESOLVER STEP 1 (SOUNDNESS R1716 / R1738) — THE EXTERN PRELUDE IS PER MODULE. An inline module that imports nothing by a
    // glob and has no item-position macro binds a name only by its own declarations and `use`s; everything else it writes
    // is the extern prelude's (or the std prelude's). So where the flattened clone above handed it the PARENT's binding of
    // an extern-prelude name (`use crate::other::ffi;` in the file, `ffi::unlink` in `mod child`), or where the parent's own
    // `mod ffi` kept the prelude seed out of the file's map, the child gets the prelude's answer: a renamed root `extern
    // crate X as Y` is `Y -> X`, and a dependency / `std` / `core` / `alloc` name loses the parent's binding and stays the
    // crate it names. The child's own `use` items, read after this map is built, still overwrite it. A child WITH a glob
    // (`use super::*` is the usual one) or an item macro keeps the inherited reading, which approximates what the glob
    // brings in; nothing here is decided for it. `use super::X` reads the parent's binding from the carried `super::X` key
    // (`lang::collect_use`), so it is not changed by this.
    subuses.remove(crate::lang::SCOPE_PRELUDE_KEY);
    let mut prelude_names: Vec<String> = Vec::new();
    if !crate::lang::step1_scope_off() && !child_may_import_unseen(inner, include_tests) {
        if let Some(pre) = uses.get(crate::lang::XPRELUDE_KEY) {
            for e in pre.split('\u{1}') {
                if let Some((y, x)) = e.split_once('\u{2}') {
                    if !own_decls.contains(y) && subuses.get(y).is_none_or(|v| v != x) {
                        if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                            eprintln!("STEP1PRELUDE\t{y}\t{x}\t{}", subuses.get(y).map(String::as_str).unwrap_or("-")); // §E1 REACH
                        }
                        subuses.insert(y.to_string(), x.to_string());
                        prelude_names.push(y.to_string());
                    }
                }
            }
        }
        let deps = uses.get(crate::lang::DEPS_KEY).cloned().unwrap_or_default();
        for d in deps.split('\u{1}').filter(|d| !d.is_empty()).chain(["std", "core", "alloc"]) {
            if own_decls.contains(d) {
                continue;
            }
            let renamed_prelude = uses
                .get(crate::lang::XPRELUDE_KEY)
                .is_some_and(|p| p.split('\u{1}').any(|e| e.split_once('\u{2}').is_some_and(|(y, _)| y == d)));
            if renamed_prelude {
                continue; // answered above
            }
            if let Some(v) = subuses.get(d).filter(|v| v.as_str() != d) {
                if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                    eprintln!("STEP1PRELUDE\t{d}\t{d}\t{v}"); // §E1 REACH
                }
                subuses.remove(d);
                prelude_names.push(d.to_string());
            }
        }
    }
    if !prelude_names.is_empty() {
        subuses.insert(crate::lang::SCOPE_PRELUDE_KEY.to_string(), prelude_names.join("\u{1}"));
    }
    // SOUNDNESS R378 — MARK THIS MAP AS THE CHILD'S PARENT SCOPE. `use super::X` inside an INLINE
    // module names an item of the enclosing module, and for an inline module this map IS that module's
    // `use` map — so `X` can be resolved through it. For a FILE module it is NOT: `hyper`'s
    // `proto/h1/conn.rs` binds `io` to `std::io` at line 2 and writes `use super::io::Buffered` at line
    // 19, where `super::io` is hyper's own `proto::h1::io` MODULE. Resolving that through the file's own
    // map produced `std::io::Buffered`, dropped the local edge, and cost 19 rows in `hyper` — two of
    // them a real `Log` effect. `rebound` therefore resolves `super::` ONLY when this marker is present.
    //
    // The key is `"super::"`, which no `use` can ever bind: `collect_use` stores bare identifiers and an
    // identifier cannot contain `::`, so the marker can never collide with a real name and `expand`
    // (which matches whole `::`-separated segments) can never match it.
    subuses.insert(SUPER_SCOPE_MARKER.to_string(), String::new());
    // VEIN A — the PARENT's module path and declaration list are wrong by one level in the child, so
    // they do not travel. A site that knows the child's own path re-seeds them (`reseed_child_scope`);
    // one that does not leaves them absent, and `absolutise`/`module_declares` then refuse exactly as an
    // inline module was refused before.
    subuses.remove(crate::lang::MODPATH_KEY);
    subuses.remove(crate::lang::MODDECL_KEY);
    subuses.remove(crate::lang::MODDECL_ALL_KEY);
    subuses.remove(crate::lang::MODDECL_CFGONLY_KEY);
    subuses.remove(crate::lang::MODDECL_NOMINAL_KEY);
    subuses.remove(crate::lang::MODGENERIC_KEY);
    subuses.remove(crate::lang::MODMACRO_KEY);
    subuses.remove(crate::lang::MODEXTERN_KEY);
    // A parent's glob imports do not reach an inline child in rustc (only `use super::*` brings them,
    // and that is the child's own glob, recorded when the child's `use` items are read).
    subuses.remove(crate::lang::ALLGLOB_KEY);
    subuses
}

/// RESOLVER STEP 1 — the kill switch for a cfg-gated definition arm beside an external re-export arm. Part `cfg`.
pub(crate) fn step1_cfg_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| crate::lang::step1_part_off("cfg"))
}

/// RESOLVER STEP 1 — the kill switch for a crate-local trait bound resolved through the namespace. Part `bound`.
pub(crate) fn step1_bound_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| crate::lang::step1_part_off("bound"))
}

/// RESOLVER STEP 1 — the kill switch for admitting a re-export key every claimant of which stands for one definition set
/// (`collector::reexport_aliases`). Part `ident`.
pub(crate) fn step1_ident_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| crate::lang::step1_part_off("ident"))
}

/// RESOLVER STEP 1 — the kill switch for block-scope resolution of the impl's self type (`fninfo`). Part `block`.
pub(crate) fn step1_block_off() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| crate::lang::step1_part_off("block"))
}

/// RESOLVER STEP 1 — can an inline module bind a name by something its own named `use`s and declarations do not show: a
/// glob `use` (any visibility, any base) or an item-position macro invocation (which may expand to a `use`)?
fn child_may_import_unseen(inner: &[syn::Item], include_tests: bool) -> bool {
    fn has_glob(t: &syn::UseTree) -> bool {
        match t {
            syn::UseTree::Path(p) => has_glob(&p.tree),
            syn::UseTree::Group(g) => g.items.iter().any(has_glob),
            syn::UseTree::Glob(_) => true,
            _ => false,
        }
    }
    inner.iter().any(|it| match it {
        syn::Item::Use(u) => (include_tests || !is_cfg_test(&u.attrs)) && has_glob(&u.tree),
        syn::Item::Macro(m) => m.ident.is_none() && (include_tests || !is_cfg_test(&m.attrs)),
        _ => false,
    })
}

/// VEIN A — give an inline `mod`'s map ITS OWN module path and declaration list, for a site that knows
/// the child's path. Only when the parent map was anchoring (carried `MODPATH_KEY`), so a pass that never
/// seeded one is not switched on by its recursion.
pub(crate) fn reseed_child_scope(
    parent: &HashMap<String, String>,
    sub: &str,
    inner: &[syn::Item],
    include_tests: bool,
    subuses: &mut HashMap<String, String>,
) {
    if parent.contains_key(crate::lang::MODPATH_KEY) {
        crate::lang::seed_modpath(sub, subuses);
        crate::lang::seed_moddecls(inner, include_tests, subuses);
    }
}

/// SOUNDNESS R897 — the reserved `uses` key under which `scan_items` records the CURRENT impl block's
/// self-type generic arguments, comma-separated in order (`impl<B, A> W<'a, A, B>` -> `'a,A,B`; a
/// non-identifier argument is `_`). `*` cannot appear in a path segment, so no import can bind it.
pub(crate) const IMPL_ARGS_KEY: &str = "*implargs";
/// SOUNDNESS R1279/R1281 — the impl self type's TYPE arguments as written paths (see the insertion site).
pub(crate) const IMPL_TARGS_KEY: &str = "*impltargs";
/// SOUNDNESS R1292 — the leaf of the trait the enclosing `impl` implements.
pub(crate) const IMPL_TRAIT_KEY: &str = "*impltrait";
/// SOUNDNESS R1494 — the impl self type's full path when it is WRITTEN as a std I/O handle (`std::fs::File`).
pub(crate) const IMPL_STD_HANDLE_KEY: &str = "*implstdhandle";
/// SOUNDNESS R1832 — the impl self type's WRITTEN std/core/alloc path where `Self` keeps the leaf reading
/// (`lang::impl_self_extra`); a `Self::m` call keeps the second reading beside the binding (`CallCollector`).
pub(crate) const IMPL_SELF_STD_KEY: &str = "*implselfstd";

/// The key `submodule_uses` plants to say "this map is the enclosing module's scope" — see R378 there
/// and in `lang::collect_use`'s `rebound`. Not an identifier, so it cannot collide with a bound name.
pub(crate) const SUPER_SCOPE_MARKER: &str = "super::";

/// The NAME an item declares in its enclosing scope — `None` for an item that declares none (an
/// item-position macro INVOCATION, a `use`, an `impl`) and for one a production scan skips
/// (`#[cfg(test)]`).
///
/// ONE ANSWER, TWO CONSUMERS, and the second one is why this was extracted. `submodule_uses` shadows an
/// inherited import with an INLINE MODULE's own declarations; `body_shadowed_uses` does the same for a
/// FUNCTION BODY's. Only the module half existed, which is R106: a body-local `struct Cmd` did not shadow
/// a file-level `Cmd` binding, so `Cmd::new("true").spawn()` inside the body was charged `Exec` with
/// `cmds: ["true"]` for a body that only ever wrote a file. The item-kind list lives here once so the two
/// halves cannot answer the same question differently.
pub(crate) fn declared_item_name(it: &syn::Item, include_tests: bool) -> Option<String> {
    let (attrs, name): (&[syn::Attribute], String) = match it {
        syn::Item::Fn(f) => (&f.attrs, f.sig.ident.to_string()),
        syn::Item::Struct(s) => (&s.attrs, s.ident.to_string()),
        syn::Item::Enum(e) => (&e.attrs, e.ident.to_string()),
        syn::Item::Union(u) => (&u.attrs, u.ident.to_string()),
        syn::Item::Type(t) => (&t.attrs, t.ident.to_string()),
        syn::Item::Trait(t) => (&t.attrs, t.ident.to_string()),
        syn::Item::TraitAlias(t) => (&t.attrs, t.ident.to_string()),
        syn::Item::Mod(m) => (&m.attrs, m.ident.to_string()),
        syn::Item::Const(c) => (&c.attrs, c.ident.to_string()),
        syn::Item::Static(s) => (&s.attrs, s.ident.to_string()),
        // VEIN A — `extern crate alloc as stdalloc;` binds `stdalloc`, not `alloc` (hashbrown-0.17's root,
        // which ALSO has `mod alloc;`): read by the written name, `crate::alloc::do_alloc` was taken for
        // the extern crate and lost its edge to the local module's `do_alloc`. `as _` binds nothing.
        syn::Item::ExternCrate(e) => {
            let name = e.rename.as_ref().map_or(&e.ident, |(_, r)| r).to_string();
            if name == "_" {
                return None;
            }
            (&e.attrs, name)
        }
        // a `macro_rules! NAME` DEFINITION carries an ident; an item-position INVOCATION does not.
        syn::Item::Macro(m) => (&m.attrs, m.ident.as_ref()?.to_string()),
        _ => return None,
    };
    (include_tests || !is_cfg_test(attrs)).then_some(name)
}

/// R106 — the `use` map a FUNCTION BODY sees: the file's map MINUS every name the body itself declares
/// as an item.
///
/// THE DEFECT. A body-local item is a declaration in the body's own scope and it SHADOWS anything the
/// file imported under that name — rustc's rule, and the rule `submodule_uses` has always applied to an
/// inline module. Nothing applied it to a function body, so:
///
///     pub type Cmd = std::process::Command;               // or: use std::process::Command;
///     pub fn f() { struct Cmd; impl Cmd { fn new(_: &str) -> Self { fs::write(..); Cmd } … }
///                  Cmd::new("true").spawn(); }
///
/// resolved the body's OWN `Cmd::new` through the file-level binding: EXECUTED ground truth is one file
/// write and no process, the report said `["Exec","Fs"]` with `cmds: ["true"]`, and `deny Exec` exited 1.
/// A fabricated effect AND a fabricated command surface on a provably-pure-of-Exec path.
///
/// NOT ONLY THE R99 SEED. The `pub type` spelling reaches this through the alias seed b00956b added, but
/// the plain `use std::process::Command;` spelling is the same hole and PREDATES it — measured identically
/// at HEAD. So the fix is at the BODY, where the shadow belongs, not at the seed: fixing the seed alone
/// would have left the commoner spelling silent, which is §9's audit-boundary trap exactly.
///
/// REBOUND TO A SENTINEL, **NOT REMOVED**, AND THAT DISTINCTION IS MEASURED. The first cut of this fix
/// simply removed the name, on `submodule_uses`' own stated argument that "removing an inherited binding
/// can never invent an effect". **For a function body that argument is FALSE**, and the fixture is small:
///
///     pub mod other { pub struct W; impl W { pub fn make() -> Self { fs::write(..); W } } }
///     use std::process::Command as W;
///     pub fn body_pure() { struct W; impl W { fn make() -> Self { W } } let _ = W::make(); }
///
/// `body_pure` calls a body-local, provably pure `W::make`. With the import in scope it fabricated `Exec`
/// (that is R106). With the import merely REMOVED it fabricated `Fs`, because `W::make` fell back to
/// module-relative resolution and the tail2 index linked it to `other::W::make`. One fabrication traded
/// for another. So the name is rebound to `ITEM_SENTINEL + name` — a single segment that can appear in no
/// Rust path, so `expand` yields a tail2 (`<body-item>W::make`) that matches no definition, the classifier
/// returns `None` for its head, and the κ ledger cannot mistake it for a dependency. The BODY's own item
/// is not lost by this: the collector walks a body's nested `fn`/`impl` into the SAME unit, so an
/// effectful body-local `make` still charges its caller.
///
/// What this DOES cost is precision, in the under-report direction: a body that declares `struct write`
/// and elsewhere calls a genuinely-imported `write` loses the import.
///
/// R119 — **THE SHADOW IS PER BLOCK, NOT PER FUNCTION, AND THE FIRST CUT FLATTENED IT.** The original
/// collector walked the whole body with `visit_block`, so an item declared in a NESTED block rebound its
/// name for the ENTIRE function. Measured on a fixture whose two arms differ only in the nested item's
/// NAME, ground truth EXECUTED (both spawn `/usr/bin/true`):
///
///     use std::process::Command as Cmd;
///     pub fn spawn_it(p: &str) -> bool {
///         let ok = Cmd::new(p).status().map(|s| s.success()).unwrap_or(false);
///         let _n = { struct Cmd { n: u32 } Cmd { n: 1 }.n };   // a SEPARATE scope
///         ok
///     }
///
///     spawn_it  -> ABSENT from functions[]      spawn_ctl (nested item named `Helper`) -> ["Exec"]
///
/// A silent under-report on a path that provably runs a process — the cardinal sin, in the direction the
/// sentinel was chosen to avoid. **FIFTEEN block-introducing constructs reach it**, all measured against a
/// pre-fix binary on one crate: a plain `{ }`, an `if` block, an `else` block, a `match` arm, `if let`,
/// `while let`, `loop`, `for`, `while`, a closure body, an `async` block, an `unsafe` block, a `const`
/// item's initializer, a `static` item's initializer, and a labelled `'a: { }`. The three positions that
/// were already safe — a nested `fn` body, an `impl` block, an inline `mod` — stayed safe.
///
/// THE RULE NOW. A name declared DIRECTLY in the body's own statement list shadows the whole body (Rust's
/// rule: an item is visible throughout its enclosing block, before its own declaration included). A name
/// declared in a nested block shadows only that block — and this map is FUNCTION-WIDE, so it cannot
/// express that. Rather than approximate in the sin's direction, the nested name is promoted to the
/// function-wide set only when doing so is INDISTINGUISHABLE from block scoping: when every occurrence of
/// that identifier anywhere in the body already lies inside the one block that declares it. Otherwise the
/// shadow is dropped, which restores the pre-R106 answer for that name — a possible FABRICATION inside the
/// nested block, never a lost effect. That is the deliberate direction: over-report, not silence.
///
/// **"EVERY OCCURRENCE ANYWHERE IN THE BODY" IS A CLAIM ABOUT `count_ident`, AND R119 SHIPPED IT
/// UNTESTED.** The promotion test is only as sound as that count, and the count could not see the one
/// place the collector injects tokens from OUTSIDE the body: a crate-local `macro_rules!` template
/// (`local_macros`, R48). That is R139 — a cardinal sin, EXECUTED, and `count_ident`'s own doc asserted
/// the property it lacked, written by this commit because this commit needed it true. The property is now
/// stated in the form that can be checked — *every ident the `CallCollector` resolves through the `uses`
/// map while walking this body* — with the enumeration of what is and is not injected, and a test per
/// position. See `count_ident`.
///
/// INSTRUMENTED, because an unchanged row is not evidence the new code ran. Under `CANDOR_ALIAS_DEBUG`
/// (scan.rs's R105 switch) every name whose treatment DIFFERS from the flattened collector is printed:
/// `BODYSCOPE-DROP` for a nested name no longer promoted (the sin R119 closes) and `BODYSCOPE-ADD` for one
/// now reached inside a nested `fn`/`impl`/`mod`, which the old walk stopped at. `BODYSHADOW` above still
/// counts shadows that actually took a binding away. **`BODYMACRO` is R139's own counter, and it exists
/// because neither of the R119 pair could have fired on the R139 shape** — the flattened collector and the
/// promoted one give that shape the same answer, so its cardinal sin lived inside a `CHANGED 0` A/B that
/// read as quiet.
fn body_declared_items(
    qual: &str,
    block: &syn::Block,
    local_macros: &HashMap<String, String>,
) -> std::collections::HashSet<String> {
    let dbg = candor_report::env::trace("CANDOR_ALIAS_DEBUG");
    // `include_tests: false` throughout — a `#[cfg(test)]` item inside a body is not compiled into the
    // build this report describes, so it shadows nothing in it. Under `--include-tests` that makes this
    // UNDER-shadow, i.e. exactly the pre-R106 behaviour for that one case, which is the safe way to be
    // wrong here (stated, not assumed away).
    fn direct(stmts: &[syn::Stmt]) -> std::collections::HashSet<String> {
        stmts
            .iter()
            .filter_map(|s| match s {
                syn::Stmt::Item(it) => crate::decls::declared_item_name(it, false),
                _ => None,
            })
            .collect()
    }
    // The body's OWN statement list — an unconditional shadow (`impl` yields no name; a nested
    // `fn`/`mod` yields its own name and nothing from inside it, which is what `declared_item_name` does).
    let mut out = direct(&block.stmts);

    // Every STRICTLY-nested block that declares an item of its own, paired with what it declares and with
    // whether it sits under a nested `fn`/`impl`/`mod` (a scope the FLATTENED collector stopped at — kept
    // only so the A/B can label its hits). The root is not pushed because the walk starts at
    // `syn::visit::visit_block` (the free fn), which descends into the root's statements without
    // re-entering the override for the root itself.
    struct Nested<'ast> {
        out: Vec<(&'ast syn::Block, std::collections::HashSet<String>, bool)>,
        under_item: bool,
    }
    impl<'ast> Nested<'ast> {
        fn in_item(&mut self, f: impl FnOnce(&mut Self)) {
            let prev = std::mem::replace(&mut self.under_item, true);
            f(self);
            self.under_item = prev;
        }
    }
    impl<'ast> Visit<'ast> for Nested<'ast> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let d = direct(&b.stmts);
            if !d.is_empty() {
                self.out.push((b, d, self.under_item));
            }
            syn::visit::visit_block(self, b);
        }
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            self.in_item(|s| syn::visit::visit_item_fn(s, f));
        }
        fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
            self.in_item(|s| syn::visit::visit_item_impl(s, i));
        }
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            self.in_item(|s| syn::visit::visit_item_mod(s, m));
        }
    }
    let mut n = Nested { out: Vec::new(), under_item: false };
    syn::visit::visit_block(&mut n, block);
    if n.out.is_empty() {
        return out;
    }
    let direct_only = out.clone();

    // A name declared by TWO nested scopes gets no promotion. NOT because that is unsound to check — if
    // one declaring block CONTAINS the other, every occurrence really can lie inside the outer one, and
    // this drops a shadow it could have kept. It is a deliberate simplification, and it is the cheap
    // direction to be wrong in: no promotion means the file's binding stays in scope, which is the
    // pre-R106 answer — an over-report inside those blocks, never a lost effect. `time` 0.3.55's
    // `macro_rules! item` in both arms of one if/else is the real-world instance (see the A/B in the
    // commit message); it costs one `invisible` disclosure and no effect.
    let mut cand: HashMap<String, Option<usize>> = HashMap::new();
    for (i, (_, names, _)) in n.out.iter().enumerate() {
        for name in names {
            if out.contains(name) {
                continue; // already shadowed body-wide by the body's own statement list
            }
            cand.entry(name.clone()).and_modify(|v| *v = None).or_insert(Some(i));
        }
    }
    // R139's HIT COUNTERS, and the reason they had to be NEW ones. The R119 counters below print the
    // symmetric difference against the FLATTENED collector — and on the R139 shape the flattened and the
    // promoted answers are IDENTICAL (both shadow `Cmd` function-wide), so that A/B emitted nothing and
    // the defect sat inside a `CHANGED 0` read as quiet. **A zero-diff over a shape your counters cannot
    // distinguish is not evidence.** Two counters, because "reached" and "changed the answer" are
    // different questions and only the first one licenses reading a byte-identical A/B as coverage:
    //   `BODYMACRO-REACH` — the templates contributed occurrences the old count could not see, whether or
    //                       not that moved the decision. This is the CHANGED-BRANCH hit count.
    //   `BODYMACRO`       — the promotion itself flips. This is the R139 shape.
    let empty_macros: HashMap<String, String> = HashMap::new();
    for (name, who) in cand {
        let Some(i) = who else { continue };
        let (outer, inner) = (count_ident(block, &name, local_macros), count_ident(n.out[i].0, &name, local_macros));
        let promote = outer == inner;
        if dbg && !local_macros.is_empty() {
            let (was_o, was_i) =
                (count_ident(block, &name, &empty_macros), count_ident(n.out[i].0, &name, &empty_macros));
            if (outer, inner) != (was_o, was_i) {
                eprintln!("BODYMACRO-REACH {qual} :: {name} :: {was_o}/{was_i} -> {outer}/{inner}");
            }
            if (was_o == was_i) != promote {
                eprintln!("BODYMACRO {qual} :: {name} :: {}", if promote { "PROMOTE" } else { "DROP" });
            }
        }
        if promote {
            out.insert(name);
        }
    }

    if dbg {
        // What the FLATTENED collector would have produced: the body's own items plus everything declared
        // in a nested block it did not stop at. Printing the symmetric difference makes both directions of
        // this change countable per crate, which is what the A/B's hits column needs.
        let mut old = direct_only;
        for (_, names, under_item) in &n.out {
            if !under_item {
                old.extend(names.iter().cloned());
            }
        }
        for name in old.difference(&out) {
            eprintln!("BODYSCOPE-DROP {qual} :: {name}");
        }
        for name in out.difference(&old) {
            eprintln!("BODYSCOPE-ADD {qual} :: {name}");
        }
    }
    out
}

/// SOUNDNESS R754 — the prefix a bare call to a FUNCTION-BODY-LOCAL FOREIGN declaration is recorded
/// under. A call that expands to `EXTERN_SENTINEL + name` is, by Rust's own scoping, a call to
/// the foreign function the body declared — and `scan.rs` discloses it as such before any name lookup can
/// send it anywhere else. Same construction as `ITEM_SENTINEL`: characters no Rust path can carry, so no
/// index, classifier head or dependency key can match it by accident.
pub(crate) const EXTERN_SENTINEL: &str = "<body-extern>";

/// SOUNDNESS R754 — the foreign functions a FUNCTION BODY declares, by name: `extern "C" { fn f(); }`
/// blocks and `link!("lib" "abi" fn f(..))` invocations written as statements of the body or of a block
/// nested in it.
///
/// THE DEFECT. `windows`' generated wrappers are all one shape:
///
///     pub unsafe fn CreateFileW(..) -> HANDLE {
///         windows_targets::link!("kernel32.dll" "system" fn CreateFileW(..) -> HANDLE);
///         CreateFileW(..)
///     }
///
/// The inner `CreateFileW(..)` names the body-local import — a block item shadows the module item of the
/// same name — but the resolver looks the bare leaf up crate-wide, finds exactly one unit (the wrapper
/// ITSELF), drops the self-edge and marks the call `resolved_local`, which suppresses every disclosure
/// after it. So `CreateFileW`, `CreateProcessW` and `WinSock::connect` read `inferred: []`. Putting the
/// leaf in the crate-wide `extern_fns` set cannot help (the hedge is skipped once `resolved_local` is
/// set), and R106's `ITEM_SENTINEL` defeats the leaf lookup too. The disclosure has to come from the
/// DECLARATION SITE, which is what this set is: the body knows what it declared, and a bare call naming
/// it is recorded under `EXTERN_SENTINEL` (by the collector — not through the `use` map, which conflates
/// the value and macro namespaces) and answered as an FFI call before any lookup runs.
///
/// NOT ONLY `link!`, measured: a REAL `extern "C" { fn truncate(..); }` block in the body of a wrapper
/// named `truncate` is the same silence (EXECUTED: the file is truncated, `deny Unknown` exits 0) — the
/// defect is the self-resolution, and the macro spelling only made it common.
///
/// SCOPING mirrors R119's for body items: a name declared in the body's own statement list covers the
/// whole body; one declared in a NESTED block is promoted only when every occurrence of the identifier in
/// the body already lies inside that block (`count_ident`, with the same macro-template reach), and a name
/// two nested blocks declare is not promoted. A refused promotion leaves today's answer for that name.
/// The direction of an over-promotion here is not silence: a call it wrongly rebinds is disclosed
/// `Unknown` instead of resolved, which withdraws a concrete answer but never certifies purity.
pub(crate) fn body_declared_externs(
    block: &syn::Block,
    local_macros: &HashMap<String, String>,
) -> std::collections::HashSet<String> {
    fn direct(stmts: &[syn::Stmt]) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        for s in stmts {
            match s {
                syn::Stmt::Item(syn::Item::ForeignMod(fm)) if !is_cfg_test(&fm.attrs) => {
                    for fi in &fm.items {
                        if let syn::ForeignItem::Fn(f) = fi {
                            if !is_cfg_test(&f.attrs) {
                                out.insert(f.sig.ident.to_string());
                            }
                        }
                    }
                }
                syn::Stmt::Item(syn::Item::Macro(m)) if m.ident.is_none() && !is_cfg_test(&m.attrs) => {
                    out.extend(crate::lang::link_macro_fn_name(&m.mac));
                }
                syn::Stmt::Macro(m) if !is_cfg_test(&m.attrs) => {
                    out.extend(crate::lang::link_macro_fn_name(&m.mac));
                }
                _ => {}
            }
        }
        out
    }
    let mut out = direct(&block.stmts);
    struct Nested<'ast> {
        out: Vec<(&'ast syn::Block, std::collections::HashSet<String>)>,
        direct: fn(&[syn::Stmt]) -> std::collections::HashSet<String>,
    }
    impl<'ast> Visit<'ast> for Nested<'ast> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let d = (self.direct)(&b.stmts);
            if !d.is_empty() {
                self.out.push((b, d));
            }
            syn::visit::visit_block(self, b);
        }
    }
    let mut n = Nested { out: Vec::new(), direct };
    syn::visit::visit_block(&mut n, block);
    let mut cand: HashMap<String, Option<usize>> = HashMap::new();
    for (i, (_, names)) in n.out.iter().enumerate() {
        for name in names {
            if !out.contains(name) {
                cand.entry(name.clone()).and_modify(|v| *v = None).or_insert(Some(i));
            }
        }
    }
    for (name, who) in cand {
        let Some(i) = who else { continue };
        if count_ident(block, &name, local_macros) == count_ident(n.out[i].0, &name, local_macros) {
            out.insert(name);
        }
    }
    out
}

/// Does the signature's PARAMETER LIST, RETURN TYPE or GENERICS mention `name`? The function's own ident
/// is deliberately not looked at — it is not a type position. Debug instrumentation only (`BODYSIG`).
fn sig_mentions(sig: &syn::Signature, name: &str) -> bool {
    struct C<'a> {
        name: &'a str,
        hit: bool,
    }
    impl<'ast, 'a> Visit<'ast> for C<'a> {
        fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
            self.hit |= i == self.name;
        }
    }
    let mut c = C { name, hit: false };
    c.visit_generics(&sig.generics);
    for a in &sig.inputs {
        c.visit_fn_arg(a);
    }
    c.visit_return_type(&sig.output);
    c.hit
}

/// How many times the identifier `name` occurs anywhere in `block`, INCLUDING inside macro token streams,
/// attribute token lists, and the TEMPLATE of any local `macro_rules!` the block invokes — none of which
/// syn's `Visit` descends into, and the last of which is not in `block` at all.
///
/// **THE COUNT MUST REACH EVERY IDENT THE `CallCollector` WILL RESOLVE THROUGH THE `uses` MAP WHILE
/// WALKING THIS BODY.** That, not "every position an identifier can occupy", is the property, and it is
/// the one the caller depends on: an ident the collector resolves but this function cannot see makes the
/// outer and inner counts equal, promotes a nested shadow function-wide, and rebinds that ident to the
/// sentinel — a LOST EFFECT. Undercounting is the dangerous direction; an OVERCOUNT merely drops a shadow,
/// which costs precision, never soundness.
///
/// R139 — THE PROPERTY WAS ASSERTED AND FALSE, and the assertion was written by the commit (R119) that
/// needed it to be true. `CallCollector::visit_macro` inline-expands a bare `NAME!(..)` whose `NAME` is a
/// crate-local `macro_rules!` (R48, `local_macros`), and that template's tokens live at FILE level — often
/// in a different file — so no walk of `block` could ever have reached them:
///
///     use std::process::Command as Cmd;
///     macro_rules! spawn_it { ($p:expr) => { Cmd::new($p).status().is_ok() } }
///     pub fn f(p: &str) -> bool {
///         let _n = { struct Cmd { n: u32 } Cmd { n: 1 }.n };   // a SEPARATE scope
///         spawn_it!(p)
///     }
///
/// Both counts came out 2, `Cmd` was promoted function-wide, and the `Cmd::new` the expansion injects
/// resolved to `<body-item>Cmd`. EXECUTED ground truth is a spawned `/usr/bin/true`; `f` went ABSENT from
/// `functions[]` and `deny Exec` dropped exit 1 → exit 0. The cardinal sin.
///
/// WHAT REACHES THE TEMPLATE NOW, and why it is counted the way it is:
///   * A SINGLE-ARM template is walked through `collector::macro_template_blocks` — the same helper the
///     collector expands with, so the two cannot disagree about what `NAME!` injects (§G).
///   * Anything that helper leaves opaque (multi-arm, `$(..)*` repetition, an unparseable template) has
///     its RAW arm tokens counted instead. The collector injects nothing for those today, so this is a
///     pure over-count — deliberately, because the alternative couples the soundness of this count to a
///     precision decision made in another file, and a later widening there would silently turn it into an
///     undercount.
///   * An ident that merely NAMES a local macro inside an opaque token stream counts as an invocation of
///     it. `outer!(inner!(x))` is one `syn::Macro` node, so the nested invocation is only ever tokens; the
///     collector re-parses those args as expressions and does expand `inner!`, so not descending here
///     would be an undercount. A bare mention that is not an invocation over-counts. Same direction.
///
/// SYMMETRY IS WHAT KEEPS THE PRECISION. The caller compares this count over the whole body against the
/// same count over one nested block, so the template of a macro invoked INSIDE the declaring block is
/// counted on both sides and the shadow is still promoted — which is correct, because `macro_rules!` is
/// unhygienic for items and types, so the expansion really does resolve at the invocation site. The
/// counting function is monotone (a sub-block's count can never exceed the enclosing block's), so no
/// over-count can make the outer total smaller than the inner one.
///
/// THE BOUNDARY, stated rather than assumed. Positions this still does not reach are positions nothing
/// injects into the body walk: `include!`d files (an item-position `include!` contributes no unit — see
/// `scan.rs`'s item-macro handling — so its idents are never resolved against this body's `uses`), doc
/// comments and string literals (`const_strings`/`str_locals` carry literal VALUES, never code), and
/// proc-macro/derive expansions (opaque to syn and to the collector alike). `cfg_if!` arms and
/// `#[cfg]`-gated code ARE reached: both are tokens of `block` itself. `local_macros` is the only field of
/// `CallCollector` that carries token-level syntax from outside the body, which is what bounds this list.
pub(crate) fn count_ident(block: &syn::Block, name: &str, local_macros: &HashMap<String, String>) -> usize {
    struct C<'a> {
        name: &'a str,
        n: usize,
        local_macros: &'a HashMap<String, String>,
        /// Macros currently being expanded ON THIS PATH — inserted before and removed after, exactly like
        /// `CallCollector::macro_expanding`. NOT a once-per-count "seen" set: a macro invoked twice must be
        /// counted twice, or an invocation inside the declaring block and one outside it would cancel out
        /// and re-open the very hole this closes.
        expanding: std::collections::HashSet<String>,
    }
    impl<'a> C<'a> {
        fn in_tokens(&mut self, ts: &proc_macro2::TokenStream) {
            for t in ts.clone() {
                match t {
                    proc_macro2::TokenTree::Ident(i) => {
                        if i == self.name {
                            self.n += 1;
                        }
                        self.expand_local(&i.to_string());
                    }
                    proc_macro2::TokenTree::Group(g) => self.in_tokens(&g.stream()),
                    _ => {}
                }
            }
        }
        fn expand_local(&mut self, leaf: &str) {
            let Some(body) = self.local_macros.get(leaf).cloned() else { return };
            if !self.expanding.insert(leaf.to_string()) {
                return; // recursive / mutually-recursive macro
            }
            let (arms, blocks) = crate::collector::macro_template_blocks(&body);
            if arms == 1 && blocks.len() == 1 {
                // The tokens the collector really injects. `visit_block` recurses, so a template that
                // invokes another local macro reaches it through `visit_macro` below.
                Visit::visit_block(self, &blocks[0]);
            } else if let Ok(ts) = body.parse::<proc_macro2::TokenStream>() {
                self.in_tokens(&ts);
            }
            self.expanding.remove(leaf);
        }
    }
    impl<'ast, 'a> Visit<'ast> for C<'a> {
        fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
            if i == self.name {
                self.n += 1;
            }
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            syn::visit::visit_macro(self, m);
            self.in_tokens(&m.tokens);
            // The macro's own name, by LEAF — a deliberately wider test than the collector's
            // `!mpath.contains("::")`, since this has no `uses` map to expand the path with. Wider means
            // it may count a template the collector would not inject; that is the over-count direction.
            if let Some(seg) = m.path.segments.last() {
                self.expand_local(&seg.ident.to_string());
            }
        }
        fn visit_meta_list(&mut self, m: &'ast syn::MetaList) {
            syn::visit::visit_meta_list(self, m);
            self.in_tokens(&m.tokens);
        }
    }
    let mut c = C { name, n: 0, local_macros, expanding: Default::default() };
    c.visit_block(block);
    c.n
}

// ── SUBMODULE-LEVEL RE-EXPORTS ────────────────────────────────────────────────────────────────────
//
// `collect_root_reexports` answers "what does the CRATE ROOT re-export", because a submodule's
// `use crate::net` cannot see the root's `pub use x::net` from its own file. The mirror-image question —
// "what does THIS module re-export, so that a call written ELSEWHERE and qualified by this module names
// it" — had no answer at all, and the intra-crate call graph keys on the last TWO segments, so the two
// spellings of one function never met:
//
//     src/lib.rs            mod imp;  pub fn go() { imp::doit(); }         call tail2:  imp::doit
//     src/imp/mod.rs        mod platform;  pub use self::platform::*;
//     src/imp/platform.rs   pub fn doit() { Command::new("sh").spawn(); }  def  tail2:  platform::doit
//
// `go` reported NOTHING. The named spelling (`pub use self::platform::doit;`) missed identically, so the
// failure is the submodule re-export and not the glob. `collect_reexports` records the edge; scan.rs
// turns the crate's edges into an ALIAS index and consults it only where a qualified tail names no
// definition at all (see `reexport_aliases` / `reexport_target`).

/// The `#[path = "…"]` values on a `mod` declaration, including the ones carried by a
/// `#[cfg_attr(COND, path = "…")]`. SEVERAL are normal and are all kept: the platform-module idiom
/// (`#[cfg_attr(unix, path = "unix.rs")] #[cfg_attr(windows, path = "windows.rs")] mod platform;`, which
/// is tempfile's `src/file/imp/mod.rs` verbatim) names a different file per target, and the scanner
/// analyses EVERY `#[cfg]` branch — so the module has several bodies here, exactly as `cfg_if` arms do.
fn mod_path_attrs(attrs: &[syn::Attribute]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    fn take(m: &syn::Meta, out: &mut Vec<String>) {
        let syn::Meta::NameValue(nv) = m else { return };
        if !nv.path.is_ident("path") {
            return;
        }
        if let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) = &nv.value {
            let v = s.value();
            if !v.trim().is_empty() && !out.contains(&v) {
                out.push(v);
            }
        }
    }
    for a in attrs {
        if a.path().is_ident("path") {
            take(&a.meta, &mut out);
        } else if a.path().is_ident("cfg_attr") {
            // `#[cfg_attr(COND, attr, …)]` — the first element is the condition, the rest are the
            // attributes it would apply. Only the `path = "…"` ones matter here; the CONDITION is
            // deliberately discarded, matching how every other `#[cfg]` branch is treated.
            if let Ok(items) = a.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) {
                for m in items.iter().skip(1) {
                    take(m, &mut out);
                }
            }
        }
    }
    out
}

/// R459 — the memo for the mod-site walk, owned by the file walk and threaded through it.
///
/// R457 asked the mod site only for the ~365 files whose STEM looked like a test; R459 asks it for
/// every file, which turns one parse per candidate into one per source file. Parent module files are
/// parsed once each and reused — `src/lib.rs` answers for every file in `src/`, so the parse count is
/// bounded by the number of MODULE files rather than the number of files. `verdict` memoises the whole
/// answer, which is what makes the ancestor walk (below) free after the first file in a directory.
///
/// Single-threaded, and the COMPILER enforces that rather than this sentence: the cached `syn::File`s
/// are held in `Rc`, which is `!Send`, so moving this cache into the rayon parse phase below does not
/// compile. The walk loop that owns it finishes before that phase begins.
#[derive(Default)]
pub(crate) struct ModSiteCache {
    parsed: HashMap<std::path::PathBuf, Option<std::rc::Rc<syn::File>>>,
    verdict: HashMap<std::path::PathBuf, (Option<bool>, &'static str)>,
    /// SOUNDNESS R977 — the memo for `file_module_cfg_off`, beside the test verdict's.
    cfg_off: HashMap<std::path::PathBuf, bool>,
}

/// R457 — IS A FILE WHOSE NAME LOOKS LIKE A TEST MODULE ACTUALLY ONE? Look for the EVIDENCE.
///
/// (The R457 record, kept verbatim: this function was `test_stem_file_is_test_module` and answered
/// only for files whose STEM matched. R459 below generalises the same evidence to every file.)
///
/// The file walk used to answer this from the NAME alone (`tests.rs`/`test.rs`/`*_test.rs`/`*_tests.rs`),
/// and the reason text it printed named its own hazard: *"test-ness is declared at the `mod` site,
/// invisible when walking files."* It is not invisible — the walk has the whole tree on disk — and the
/// consequence of trusting the name was that `regex-cli`'s `cmd/compile_test.rs`, the real source of that
/// binary, was dropped wholesale and the crate's `cmds` shrank from `[cargo, git, rustfmt, ucd-generate]`
/// to `[rustfmt, ucd-generate]`.
///
/// So: EXCLUDE only on positive evidence of test-ness, and otherwise scan. Three sources, in order:
///
///   1. the file's OWN inner attribute — `#![cfg(test)]` at the top of `tests.rs` is the whole
///      declaration and is visible right here;
///   2. the declaring `mod` item's `#[cfg(...)]`, read from the parent module file (`<dir>/mod.rs`,
///      `<dir>.rs`, `<dir>/lib.rs`, `<dir>/main.rs`) with `is_cfg_test` — the SAME authority every other
///      site in this engine uses, so R122's `any(test, feature = "x")` correction is inherited rather
///      than re-derived (`value-bag`'s `#[cfg(any(test, feature = "test"))] pub mod test;` is one of the
///      files this moves, and a hand-rolled "does the attr mention test" check gets it backwards);
///   3. no declaration found in any of those -> keep the old answer (EXCLUDE). The `mod` site can sit
///      somewhere this lookup does not reach — an inline `mod client { … }` in a distant file (rustls),
///      a `#[path]` redirect from a sibling that is not a parent (aws-lc-sys, trybuild, rustls-webpki),
///      or a `[[bin]]` target (phf_generator) — and guessing PRODUCTION there would charge a real test
///      tree.
///
/// MEASURED over the 1,608-crate registry corpus, by the probe below rather than by argument — 365
/// files match the stem and the routes split:
///
///     309  exclude  cfg-test-mod-site       the declaring `mod` is `#[cfg(test)]`
///      25  exclude  inner-cfg-test          only the file's own `#![cfg(test)]` says so
///      14  exclude  no-declaration-found    the conservative default; all 14 audited, all real tests
///      17  SCAN     production-mod-site     R457 — production source the old rule dropped
///
/// The 17 are real public surface: `aws_lc_rs::test`, `ring::deprecated_test`, ratatui's `TestBackend`
/// (`pub use self::test::TestBackend`), `rusty_fork::fork_test` (which really does SPAWN), criterion's
/// `t_test` plotting, ureq's `#[cfg(feature = "_test")]` transport, `value_bag::test`, arc-swap's
/// `compile_fail_tests`. Corpus A/B: ADDED 37 · REMOVED 24 · CHANGED 98, reach 365 across 188 entries,
/// and 0 of the 98 changed rows loses an effect. Deleting the rule outright instead measures ADDED
/// 5,638 — 152x — which is what the exclusion is FOR, and why this narrows rather than removes.
///
/// THE 24 REMOVED ARE NOT THIS CHANGE'S, AND THAT WAS MEASURED RATHER THAN ARGUED. All 24 sit in
/// `ratatui-core-0.1.2` and all 24 lose `['Unknown']`: `Terminal<B>::size` is `self.backend.size()` on
/// a type PARAMETER, which had nothing in-crate to resolve to while `src/backend/test.rs` was excluded.
/// Admitting that file gives the crate its only `impl Backend` — `TestBackend`, pure — and the engine
/// resolves the generic onto it and certifies purity with no disclosure. The control holds everything
/// constant but the FILENAME: copy the crate, rename `src/backend/test.rs` to `membackend.rs`, fix the
/// one `mod` line, and the PRE binary produces the POST answer exactly (analyzed 455, 90 rows,
/// `Terminal::size` absent); delete the file instead and the PRE binary reproduces PRE exactly
/// (analyzed 426, 111 rows, `Terminal::size` = `Unknown`). So this is a pre-existing resolution defect
/// the old exclusion happened to be masking, filed as R458 — not a silence bought by this fix.
///
/// The direction is deliberate and is this family's denylist rule: the change only ever scans MORE, so
/// its failure mode is an over-charge that a reader can see, never a silent shrink.
///
/// R459 — **THE MIRROR OF R457, AND THE REASON THE FILENAME CANNOT BE THE QUESTION IN EITHER
/// DIRECTION.** R457 fixed a production file EXCLUDED for looking like a test. This is the same
/// heuristic failing the other way: a `#[cfg(test)] mod X;` file module whose filename does NOT match
/// the convention was scanned as PRODUCTION, so test code was charged into the crate's report —
/// hyper's `src/mock.rs`, tokio's `src/fs/mocks.rs`, tower-http's and diesel's `src/test_helpers.rs`,
/// futures-rustls' `src/common/test_stream.rs`, axum 0.7's whole `src/test_helpers/` directory. A
/// FABRICATION, which this family ranks above the R457 direction.
///
/// `Some(true)` exclude · `Some(false)` scan · `None` no declaration found — and the three-valued
/// return is the whole change. The old `bool` could not distinguish "declared production" from "no
/// evidence", so the caller had to supply a default, and the only default that was safe for a stem
/// candidate (EXCLUDE) is exactly wrong for every other file. The caller now applies the filename rule
/// ONLY on `None`, which is where it belongs: as the fallback for absent evidence, not as the question.
///
/// Evidence, in order:
///
///   1. the file's OWN `#![cfg(test)]` inner attribute;
///   2. the declaring `mod` item's `#[cfg(...)]`, via `is_cfg_test` — the engine's own authority, so
///      R122's `any(test, feature = "x")` correction is inherited rather than re-derived. **That
///      inheritance is load-bearing here and not a formality: `axum-0.8.9` declares
///      `#[cfg(any(test, feature = "__private"))] pub mod test_helpers;`, which compiles into an
///      ordinary build and MUST keep being scanned, while `axum-0.7.9`'s plain `#[cfg(test)] mod
///      test_helpers;` must not.** A census written against a regex that asks "does the attr mention
///      `test`" calls both of them test — measured, this one did — which is why the verdict comes from
///      the engine;
///   3. an ANCESTOR module's `#[cfg(test)]`. A directory module is declared once, at the `mod` site of
///      the directory, and everything beneath it inherits: axum's `#[cfg(test)] mod test_helpers;`
///      makes `src/test_helpers/test_client.rs` test even though `mod.rs` declares that child plainly.
///      Without this step the fix would reach the `mod.rs` and none of its siblings;
///   4. nothing found -> `None`, and the caller keeps today's answer for this file.
///
/// The `mod.rs` normalisation in `module_site` is what makes step 3 work: a `<dir>/mod.rs` is not the
/// module `mod`, it IS the module `<dir>`, and its declaration lives one level further up.
pub(crate) fn file_module_test_verdict(
    root: &Path,
    rel: &Path,
    cache: &mut ModSiteCache,
) -> Option<bool> {
    let (verdict, route) = file_module_test_verdict_inner(root, rel, cache, 0);
    // REACH, not a report diff. `CANDOR_TESTMOD_DEBUG=1` prints one line per FILE with the verdict, so
    // "0 changed rows" can be told apart from "the code never ran" — SOUNDNESS §E1, and the reason this
    // fix is not another inert clause. `R459PROBE` fires once per FILE, so it measures the WALK — the
    // marker to count a corpus A/B on is `R459MOVE` (scan.rs), which fires only where the evidence
    // DISAGREED with the filename. The R457 line is still printed for stem candidates, so that row's
    // 365-file census stays reproducible.
    if candor_report::env::trace("CANDOR_TESTMOD_DEBUG") {
        let v = match verdict { Some(true) => "exclude", Some(false) => "SCAN", None => "no-evidence" };
        eprintln!("R459PROBE {v} {route} {}", rel.display());
        if rel.file_stem().and_then(|s| s.to_str()).is_some_and(crate::lang::is_test_file_stem) {
            eprintln!("R457PROBE {} {route} {}",
                      if verdict.unwrap_or(true) { "exclude" } else { "SCAN" }, rel.display());
        }
    }
    verdict
}

/// `(verdict, which evidence route decided it)` — the route is reported by the probe so the population
/// can be counted per source rather than asserted from one sample.
fn file_module_test_verdict_inner(
    root: &Path,
    rel: &Path,
    cache: &mut ModSiteCache,
    depth: usize,
) -> (Option<bool>, &'static str) {
    if let Some(hit) = cache.verdict.get(rel) {
        return *hit;
    }
    // A cycle cannot happen through well-formed module paths (each step strictly shortens the path),
    // but a `#[path]` redirect can make two files declare each other. Bound it rather than trust that.
    if depth > 16 {
        return (None, "depth-limit");
    }
    let out = compute_file_module_test_verdict(root, rel, cache, depth);
    cache.verdict.insert(rel.to_path_buf(), out);
    out
}

fn compute_file_module_test_verdict(
    root: &Path,
    rel: &Path,
    cache: &mut ModSiteCache,
    depth: usize,
) -> (Option<bool>, &'static str) {
    // 1. the file's own `#![cfg(test)]`. Gated on a cheap textual necessary condition so the common
    //    case — a source file with no inner attribute at all — costs a read and not a full `syn` parse.
    //    An inner attribute is spelled `#` then `!`, optionally separated by whitespace; nothing else in
    //    the language produces that pair at the start of an item, and a file that has no such pair
    //    cannot carry one. (The pair also appears inside string literals and comments, which only ever
    //    costs a parse that then finds nothing.)
    if let Ok(txt) = std::fs::read_to_string(root.join(rel)) {
        if has_inner_attr_marker(&txt) {
            if let Ok(f) = syn::parse_file(&txt) {
                if crate::lang::is_cfg_test(&f.attrs) {
                    return (Some(true), "inner-cfg-test");
                }
            }
        }
    }
    // 2/3. the declaring `mod` item, then the ancestors it hangs from.
    let Some((name, dir)) = module_site(rel) else { return (None, "no-stem") };
    let parents = [
        dir.join("mod.rs"),
        // the 2018 sibling form: `a/b.rs` declares the children of `a/b/`
        if dir.as_os_str().is_empty() { std::path::PathBuf::new() } else { dir.with_extension("rs") },
        dir.join("lib.rs"),
        dir.join("main.rs"),
    ];
    let mut first_existing: Option<std::path::PathBuf> = None;
    for prel in parents.iter() {
        if prel.as_os_str().is_empty() || prel == rel {
            continue;
        }
        let Some(f) = parse_module_file(root, prel, cache) else { continue };
        if first_existing.is_none() {
            first_existing = Some(prel.clone());
        }
        if let Some(is_test) = declaring_mod_is_cfg_test(&f.items, &name) {
            if is_test {
                return (Some(true), "cfg-test-mod-site");
            }
            // Declared plainly HERE — but the module this file hangs from may itself be test-only, and
            // then so is every file under it. This is the step that reaches a directory module's
            // children; without it `src/test_helpers/mod.rs` is excluded and its four siblings are not.
            if let (Some(true), _) = file_module_test_verdict_inner(root, prel, cache, depth + 1) {
                return (Some(true), "cfg-test-ancestor");
            }
            return (Some(false), "production-mod-site");
        }
    }
    // No declaration names this file. If it nonetheless sits under a module file that is itself
    // test-only, it is test-only too — a stray file in a `#[cfg(test)]` directory is either declared
    // somewhere this lookup cannot see, or dead. Excluding it is the direction this fix is FOR.
    if let Some(prel) = first_existing {
        if let (Some(true), _) = file_module_test_verdict_inner(root, &prel, cache, depth + 1) {
            return (Some(true), "cfg-test-ancestor");
        }
    }
    (None, "no-declaration-found")
}

/// SOUNDNESS R977 — is this FILE a module the default build does not compile? True when the file's own
/// `#![cfg(..)]`, its declaring `mod`'s `#[cfg(..)]` (or an inline `mod` around that declaration), or any
/// ANCESTOR module's is KNOWN-FALSE under the crate's default features (`lang::is_cfg_inactive`). The
/// caller opens a `lang::CfgOffScope` for the file's walks, so a nested `#[cfg(feature = ..)]` inside it
/// keeps every arm instead of being decided against a default build the file is not part of.
///
/// The same evidence route as `file_module_test_verdict` — own inner attribute, declaring `mod` site, then
/// the ancestors — with one difference in the default: no declaration found means `false` (scan with the
/// filter, today's behaviour), because this verdict only ever WIDENS what is kept.
///
/// Must be asked while no `CfgOffScope` is open (the walk, before any pass), or `is_cfg_inactive` answers
/// `false` and every file reads as default-build — which is the pre-fix behaviour, not a wrong one.
pub(crate) fn file_module_cfg_off(root: &Path, rel: &Path, cache: &mut ModSiteCache) -> bool {
    file_module_cfg_off_inner(root, rel, cache, 0)
}

fn file_module_cfg_off_inner(root: &Path, rel: &Path, cache: &mut ModSiteCache, depth: usize) -> bool {
    if let Some(hit) = cache.cfg_off.get(rel) {
        return *hit;
    }
    if depth > 16 {
        return false;
    }
    let out = compute_file_module_cfg_off(root, rel, cache, depth);
    cache.cfg_off.insert(rel.to_path_buf(), out);
    out
}

fn compute_file_module_cfg_off(root: &Path, rel: &Path, cache: &mut ModSiteCache, depth: usize) -> bool {
    if let Ok(txt) = std::fs::read_to_string(root.join(rel)) {
        if has_inner_attr_marker(&txt) {
            if let Ok(f) = syn::parse_file(&txt) {
                if crate::lang::is_cfg_inactive(&f.attrs) {
                    return true;
                }
            }
        }
    }
    let Some((name, dir)) = module_site(rel) else { return false };
    let parents = [
        dir.join("mod.rs"),
        if dir.as_os_str().is_empty() { std::path::PathBuf::new() } else { dir.with_extension("rs") },
        dir.join("lib.rs"),
        dir.join("main.rs"),
    ];
    for prel in parents.iter() {
        if prel.as_os_str().is_empty() || prel == rel {
            continue;
        }
        let Some(f) = parse_module_file(root, prel, cache) else { continue };
        if let Some(off) = declaring_mod_matches(&f.items, &name, crate::lang::is_cfg_inactive) {
            return off || file_module_cfg_off_inner(root, prel, cache, depth + 1);
        }
    }
    false
}

/// `(module name, the directory whose module file declares it)`.
///
/// The `mod.rs` case is the one that matters and the one the R457 code could not express: `a/b/mod.rs`
/// is not a module called `mod`, it IS module `b`, and `mod b;` is written one level up in `a/`. Asking
/// the old code about it searched `a/b/` for `mod mod;` and found nothing, so every directory module
/// answered "no declaration found".
fn module_site(rel: &Path) -> Option<(String, std::path::PathBuf)> {
    let stem = rel.file_stem()?.to_str()?;
    let dir = rel.parent().unwrap_or(Path::new(""));
    if stem == "mod" {
        let name = dir.file_name()?.to_str()?.to_string();
        Some((name, dir.parent().unwrap_or(Path::new("")).to_path_buf()))
    } else {
        Some((stem.to_string(), dir.to_path_buf()))
    }
}

/// Parse a parent module file once per scan. Absent / unparseable files are memoised as `None` so a
/// missing `mod.rs` is not re-`stat`ed for every file in its directory.
fn parse_module_file(
    root: &Path,
    prel: &Path,
    cache: &mut ModSiteCache,
) -> Option<std::rc::Rc<syn::File>> {
    if let Some(hit) = cache.parsed.get(prel) {
        return hit.clone();
    }
    let parsed = std::fs::read_to_string(root.join(prel))
        .ok()
        .and_then(|t| syn::parse_file(&t).ok())
        .map(std::rc::Rc::new);
    cache.parsed.insert(prel.to_path_buf(), parsed.clone());
    parsed
}

/// A `#` followed by optional whitespace and a `!` — the necessary textual shape of an inner attribute.
/// A necessary condition only: it fires on `#!/usr/bin/env` shebangs and on `#!` inside string literals
/// too, which costs a parse that finds nothing. It must never MISS one, which is why the whitespace run
/// is scanned rather than assuming the `#!` is adjacent.
fn has_inner_attr_marker(txt: &str) -> bool {
    let b = txt.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c != b'#' {
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && (b[j] as char).is_whitespace() {
            j += 1;
        }
        if j < b.len() && b[j] == b'!' {
            return true;
        }
    }
    false
}

/// `Some(is_cfg_test)` for the `mod <stem>;` FILE-module declaration naming `stem`, searched through
/// inline `mod … { … }` bodies too (rustls declares `src/client/test.rs` inside an inline `mod client`).
/// A `#[path = "…"]` redirect is matched on the TARGET's file stem, which is what actually names the
/// file — `#[path = "foo_test.rs"] mod tests;` declares `foo_test.rs`, not `tests.rs`.
fn declaring_mod_is_cfg_test(items: &[syn::Item], stem: &str) -> Option<bool> {
    declaring_mod_matches(items, stem, crate::lang::is_cfg_test)
}

/// `Some(pred(attrs))` for the `mod <stem>;` declaration naming `stem` — `declaring_mod_is_cfg_test`'s
/// search with the attribute question as a parameter, so the test verdict and R977's cfg-off verdict
/// cannot find the declaration by two different rules.
fn declaring_mod_matches(items: &[syn::Item], stem: &str, pred: fn(&[syn::Attribute]) -> bool) -> Option<bool> {
    for it in items {
        let syn::Item::Mod(m) = it else { continue };
        match &m.content {
            // an inline body — recurse; it can hold file-module declarations of its own.
            Some((_, inner)) => {
                if let Some(v) = declaring_mod_matches(inner, stem, pred) {
                    // An inline `#[cfg(test)] mod foo { mod bar; }` makes `bar` test-only too.
                    return Some(v || pred(&m.attrs));
                }
            }
            None => {
                let paths = mod_path_attrs(&m.attrs);
                let names = if paths.is_empty() {
                    vec![m.ident.to_string()]
                } else {
                    paths
                        .iter()
                        .filter_map(|p| {
                            Path::new(p).file_stem().and_then(|s| s.to_str()).map(str::to_string)
                        })
                        .collect()
                };
                if names.iter().any(|n| n == stem) {
                    return Some(pred(&m.attrs));
                }
            }
        }
    }
    None
}

/// Lexically normalise a source-relative path (`src/imp/../shared/x.rs` -> `src/shared/x.rs`) so
/// `module_path` sees the same spelling the file walk produced. Purely textual — no filesystem access,
/// so it cannot depend on what happens to exist.
fn normalize_rel(p: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// cfg-twin lane A — `mod_targets` for `mbe::arm_records`.
pub(crate) fn mod_targets_pub(items: &[syn::Item], modpath: &str, dir: &Path, include_tests: bool) -> HashMap<String, Vec<String>> {
    mod_targets(items, modpath, dir, include_tests)
}

/// `mod NAME;` / `mod NAME { … }` declarations at ONE module level -> the module path(s) their body is
/// analysed under. Without a `#[path]` redirect that is simply `<modpath>::<NAME>`, which is what
/// `module_path` yields for both `NAME.rs` and `NAME/mod.rs`. With one, the target is resolved as a FILE
/// path relative to `dir` and then run through `module_path` — the scanner names a file by where it SITS,
/// so resolving to the file and asking `module_path` is exactly right even where Rust's own module path
/// would differ (a `#[path]` on a `mod` in a non-`mod.rs` file).
fn mod_targets(
    items: &[syn::Item],
    modpath: &str,
    dir: &Path,
    include_tests: bool,
) -> HashMap<String, Vec<String>> {
    // SOUNDNESS R1475 — a name declared by SEVERAL `mod` items (`#[cfg(unix)] #[path = "sys_unix.rs"] mod imp;` beside
    // `#[cfg(not(unix))] mod imp;`) is the UNION of their targets, in source order. This used to `insert` per
    // item, so the LAST `mod` item won: with the plain twin written last the redirect vanished, R986 recorded no
    // redirected module, and `imp::go()` resolved to nothing with no disclosure (EXECUTED `fx1475/p_none_pf`: `deny Fs`
    // and `deny Unknown` both 0 over a file write). A `#[cfg]` arm is analysed like every other (R1474: the union).
    let mut m: HashMap<String, Vec<String>> = HashMap::new();
    for it in items {
        let syn::Item::Mod(md) = it else { continue };
        if !include_tests && is_cfg_test(&md.attrs) {
            continue;
        }
        let name = md.ident.to_string();
        let mut targets: Vec<String> = Vec::new();
        for p in mod_path_attrs(&md.attrs) {
            let mp = module_path(&normalize_rel(&dir.join(p)));
            if !targets.contains(&mp) {
                targets.push(mp);
            }
        }
        if targets.is_empty() {
            targets.push(if modpath.is_empty() { name.clone() } else { format!("{modpath}::{name}") });
        }
        let all = m.entry(name).or_default();
        for t in targets {
            if !all.contains(&t) {
                all.push(t);
            }
        }
    }
    m
}

/// Flatten a `use` tree into `(source module segments, source name, visible-as name)` triples. A glob
/// yields `("*", "*")` with the whole prefix as the module.
///
/// `use a::b::{self, …}` (re-exporting the MODULE `b` under its own name) is DELIBERATELY skipped: this
/// index maps NAMES to function definitions, and a module alias would need the whole path rewritten
/// rather than one name aliased. Skipping it is the under-report direction.
/// SOUNDNESS R1919 — the IDENTITY of a trait impl, `Self as Trait`, each path resolved to a crate-absolute spelling (an external
/// path keeps a leading `::`; generic arguments on a path's last segment are kept, whitespace removed). Two impls with one identity
/// are two cfg arms of ONE `impl Trait for Self`; two with different identities are different types or traits even when their
/// leaves agree (`xa::S` / `yb::S`, `W<u8>` / `W<u16>`, `ta::Tr` / `tb::Tr`). Resolved syntactically from the module's own item
/// list (`items`, at `modpath`): `crate::`/`self::`/`super::` heads, a name the module DECLARES, or a name ONE ungated named `use`
/// binds. Anything else — a glob, a prelude name, a `#[cfg]`-duplicated `use`, a non-path self type — is `None`: no identity, so
/// r2 refuses rather than guesses. One item spelled two ways (through a re-export) reads as two identities, which refuses too.
pub(crate) fn impl_identity(im: &syn::ItemImpl, modpath: &str, items: &[syn::Item]) -> Option<String> {
    let (_, tp, _) = im.trait_.as_ref()?;
    let syn::Type::Path(sp) = &*im.self_ty else { return None };
    if sp.qself.is_some() {
        return None;
    }
    let s = resolve_item_path(&sp.path, modpath, items)?;
    let t = resolve_item_path(tp, modpath, items)?;
    Some(format!("{s} as {t}"))
}

fn resolve_item_path(p: &syn::Path, modpath: &str, items: &[syn::Item]) -> Option<String> {
    let segs: Vec<String> = p.segments.iter().map(|s| s.ident.to_string()).collect();
    let args = match &p.segments.last()?.arguments {
        syn::PathArguments::None => String::new(),
        a => quote::ToTokens::to_token_stream(a).to_string().replace(' ', ""),
    };
    if p.leading_colon.is_some() {
        return Some(format!("::{}{args}", segs.join("::")));
    }
    let base = absolute_head(&segs, modpath, items, 0)?;
    Some(format!("{base}{args}"))
}

/// The crate-absolute spelling of `segs` written in `modpath` (see `impl_identity`), or `None`.
fn absolute_head(segs: &[String], modpath: &str, items: &[syn::Item], depth: usize) -> Option<String> {
    let head = segs.first()?;
    let mut mp: Vec<&str> = if modpath.is_empty() { Vec::new() } else { modpath.split("::").collect() };
    match head.as_str() {
        "crate" => return Some(segs[1..].join("::")).filter(|x| !x.is_empty()),
        "self" | "super" => {
            let mut i = 0;
            while i < segs.len() && (segs[i] == "self" || segs[i] == "super") {
                if segs[i] == "super" {
                    mp.pop()?;
                }
                i += 1;
            }
            let mut v: Vec<String> = mp.iter().map(|x| x.to_string()).collect();
            v.extend(segs[i..].iter().cloned());
            return Some(v.join("::")).filter(|x| !x.is_empty());
        }
        _ => {}
    }
    let declared = items.iter().any(|it| {
        let id = match it {
            syn::Item::Struct(x) => &x.ident,
            syn::Item::Enum(x) => &x.ident,
            syn::Item::Union(x) => &x.ident,
            syn::Item::Trait(x) => &x.ident,
            syn::Item::Type(x) => &x.ident,
            syn::Item::Mod(x) => &x.ident,
            syn::Item::TraitAlias(x) => &x.ident,
            _ => return false,
        };
        id == head
    });
    let mut bound: Vec<(Vec<String>, String)> = Vec::new();
    let mut glob = false;
    for it in items {
        let syn::Item::Use(u) = it else { continue };
        let mut leaves = Vec::new();
        use_leaves(&u.tree, Vec::new(), &mut leaves);
        for (pre, name, alias) in leaves {
            if name == "*" {
                glob = true;
            } else if alias == *head {
                if crate::lang::has_cfg(&u.attrs) {
                    return None; // a `#[cfg]`-dependent binding: the name denotes different items per configuration
                }
                let mut full = pre;
                full.push(name);
                let lead = u.leading_colon.is_some();
                bound.push((full, if lead { "::".into() } else { String::new() }));
            }
        }
    }
    if declared {
        if !bound.is_empty() {
            return None; // a declaration and an import of one name: E0255 in one namespace, or two namespaces; refuse
        }
        let mut v: Vec<String> = mp.iter().map(|x| x.to_string()).collect();
        v.extend(segs.iter().cloned());
        return Some(v.join("::"));
    }
    if bound.len() != 1 || depth > 4 {
        return None; // unbound (a glob, the prelude, an extern crate) or bound twice: no identity
    }
    let (target, lead) = bound.pop()?;
    let mut full = target;
    full.extend(segs[1..].iter().cloned());
    if !lead.is_empty() {
        return Some(format!("::{}", full.join("::")));
    }
    let th = full.first()?.clone();
    if matches!(th.as_str(), "crate" | "self" | "super") {
        return absolute_head(&full, modpath, items, depth + 1);
    }
    // a uniform-path head: a module this list declares, else an external crate
    let local_mod = items.iter().any(|it| matches!(it, syn::Item::Mod(m) if m.ident == th));
    if local_mod {
        let mut v: Vec<String> = mp.iter().map(|x| x.to_string()).collect();
        v.extend(full);
        return Some(v.join("::"));
    }
    if glob {
        return None;
    }
    Some(format!("::{}", full.join("::")))
}

fn use_leaves(tree: &syn::UseTree, prefix: Vec<String>, out: &mut Vec<(Vec<String>, String, String)>) {
    match tree {
        syn::UseTree::Path(p) => {
            let mut pf = prefix;
            pf.push(p.ident.to_string());
            use_leaves(&p.tree, pf, out);
        }
        syn::UseTree::Name(n) => {
            let id = n.ident.to_string();
            if id != "self" {
                out.push((prefix, id.clone(), id));
            }
        }
        syn::UseTree::Rename(r) => {
            let id = r.ident.to_string();
            if id != "self" {
                out.push((prefix, id, r.rename.to_string()));
            }
        }
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_leaves(t, prefix.clone(), out);
            }
        }
        syn::UseTree::Glob(_) => out.push((prefix, "*".to_string(), "*".to_string())),
    }
}

/// The module path(s) a `use` prefix names, or EMPTY when it names nothing local (an external crate).
///
/// Only `self::` / `super::` / `crate::` and the Rust-2018 UNIFORM-PATH form (a bare head segment that
/// this very module DECLARES as a `mod` — tempfile's `pub use unix::*;`) resolve. A bare head segment
/// that names no local `mod` is an EXTERNAL crate and yields nothing: assuming it were local is how an
/// alias index would start answering for paths that name no item in this crate.
fn resolve_use_base(segs: &[String], modpath: &str, mods: &HashMap<String, Vec<String>>) -> Vec<String> {
    let mut i = 0usize;
    let mut bases: Vec<String> = match segs.first().map(String::as_str) {
        Some("self") => {
            i = 1;
            vec![modpath.to_string()]
        }
        Some("crate") => {
            i = 1;
            vec![String::new()]
        }
        Some("super") => {
            let mut m = modpath.to_string();
            while segs.get(i).map(String::as_str) == Some("super") {
                match m.rsplit_once("::") {
                    Some((p, _)) => m = p.to_string(),
                    None if !m.is_empty() => m = String::new(),
                    // more `super`s than the module has ancestors — impossible in code that compiles,
                    // and answering anyway would name the wrong module.
                    None => return Vec::new(),
                }
                i += 1;
            }
            vec![m]
        }
        Some(head) if mods.contains_key(head) => {
            i = 1;
            mods[head].clone()
        }
        _ => return Vec::new(),
    };
    // Having landed on THIS module, the next segment may be one of its own `mod` declarations — and that
    // is where a `#[path]` redirect has to be honoured (`self::platform` -> `imp::unix`/`imp::windows`).
    // Only at this module's level: no other module's `mod` declarations are in `mods`.
    if bases.len() == 1 && bases[0] == modpath {
        if let Some(t) = segs.get(i).and_then(|n| mods.get(n)) {
            bases = t.clone();
            i += 1;
        }
    }
    let rest = segs[i..].join("::");
    bases
        .into_iter()
        .map(|b| match (b.is_empty(), rest.is_empty()) {
            (_, true) => b,
            (true, false) => rest.clone(),
            (false, false) => format!("{b}::{rest}"),
        })
        .collect()
}

thread_local! {
    /// SOUNDNESS R1624 — while `Some`, every struct `collect_decls` walks files its OWN `fields` / `field_elem` /
    /// `trait_fields` / `field_elem_trait` entries here under its MODULE-QUALIFIED path. Those four indexes are keyed by the
    /// type LEAF and keep the LAST same-leaf declaration, so two `struct Executor { pool: .. }` in two modules shared one
    /// answer. `cache::file_decls` turns this on for its one top-level walk and keeps the result as `FileDecls::qual`; every
    /// other walk (the block-local structs', the tests') leaves it `None` and records nothing.
    pub(crate) static QUAL_FIELDS: std::cell::RefCell<Option<crate::cache::QualIndexes>> = const { std::cell::RefCell::new(None) };
}

/// SOUNDNESS R1624 — put a leaf-keyed entry set aside before a struct's own writes back UNDER those writes, so the map
/// ends exactly as in-place inserts would have left it (the later declaration's fields win).
fn r1624_restore<V>(ix: &mut HashMap<String, HashMap<String, V>>, leaf: &str, prev: Option<HashMap<String, V>>) {
    if let Some(mut m) = prev {
        if let Some(own) = ix.remove(leaf) {
            m.extend(own);
        }
        ix.insert(leaf.to_string(), m);
    }
}

/// A name declared at `modpath`, spelled as the path a caller ELSEWHERE writes for it (`facade::Command`;
/// just `Command` at the crate root). The key shape `seed_mod_aliases` and `expand`'s multi-segment lookup
/// both agree on.
pub(crate) fn qualify(modpath: &str, name: &str) -> String {
    if modpath.is_empty() { name.to_string() } else { format!("{modpath}::{name}") }
}

/// R105 — the separator joining the SEVERAL targets one alias name can have when its declaration is
/// duplicated across `#[cfg]` arms. `\u{1}` cannot appear in a Rust path, and it is the SAME convention
/// `collect_root_reexports` already uses for the multi-glob list under `GLOB_KEY` — one spelling for
/// "this key has more than one answer", not a second one.
pub(crate) const ALIAS_ALT_SEP: char = '\u{1}';

/// R99 (SHAPE 1) — the alias key under which a SUBMODULE's single external GLOB re-export is recorded
/// (`mod glb { pub use std::fs::*; }` -> key `glb::*glob`). Deliberately NOT `lang::GLOB_KEY`: that key
/// means "a glob in THIS file's own `use` map" and is read by `unique_glob`/`root_glob`, and
/// `seed_mod_aliases` would otherwise drop a submodule's glob into a file's map under the very name those
/// two read. A leading `*` means no Rust path can spell it, so no call site can collide with it either.
pub(crate) const MOD_GLOB_KEY: &str = "*glob";

/// R99 (SHAPE 1) — separates a module glob's TARGET from the sorted list of names the module DECLARES
/// ITSELF. A glob import is shadowed by an explicit item of the same name (rustc's rule), so
/// `mod glb { pub use std::fs::*; pub fn write(..) {..} }` means `glb::write` is the LOCAL fn — rewriting
/// it to `std::fs::write` would FABRICATE an `Fs` on a path that performs none. The shadow list rides in
/// the same entry rather than in a second index, so there is one thing to seed, one thing to hash, and no
/// way for the two halves to drift apart.
pub(crate) const GLOB_SHADOW_SEP: char = '\u{2}';

/// R106 — the prefix a FUNCTION-BODY-LOCAL item's name is rebound to in that body's `use` map. A single
/// segment containing characters no Rust path can carry, so the resulting `tail2` matches no definition
/// in the crate, the classifier's head lookup finds nothing, and the κ ledger cannot read it as a
/// dependency. See `body_shadowed_uses` for why REBINDING and not removing.
pub(crate) const ITEM_SENTINEL: &str = "<body-item>";

/// R105 — record ONE crate-local alias for an external item, resolving a DUPLICATE declaration instead
/// of letting source order decide it.
///
/// THE DEFECT THIS CLOSES. All three alias-collection branches below used to end in a bare
/// `aliases.insert(..)`, so two `#[cfg]` arms declaring the same qualified name — the ordinary
/// platform/feature shim, `#[cfg(unix)] pub use std::fs::write as put;` beside `#[cfg(not(unix))] pub use
/// std::env::set_var as put;` — resolved to WHICHEVER ARM WAS WRITTEN LAST. Measured on two crates
/// identical but for arm order: one reported `go: ["Fs"]` and failed `deny Fs` (exit 1), the other
/// reported `go: ["Env"]` and PASSED it (exit 0) — a fabricated effect class and, behind it, the real
/// `Fs` unreported anywhere in the document. candor analyses every `cfg` branch everywhere else (see
/// `Reexport::from`, which is a `Vec` for exactly this reason); this map was the one place that collapsed
/// them, and it collapsed them by position.
///
/// WHY THE ARMS ARE KEPT RATHER THAN ADJUDICATED HERE. The alias target is a PREFIX — a caller appends
/// its own leaf (`Cmd::new`, `put(..)`) — so whether two arms answer the same question is a property of
/// the CALL, not of the target alone, and it is `candor_classify` that decides it. Deciding it here would
/// mean re-implementing the classifier against a leaf nobody has yet written (§G). So both arms are kept,
/// SORTED (the result no longer depends on walk order or `HashMap` iteration order, which is what the
/// decl-index digest requires), and the choice is made in scan.rs's call loop where the leaf is in hand:
/// identical classifications → charge that one effect; different → `Unknown`, the same honest signal
/// `drop_cross_ambiguous_enum_leaves`'s R90 collision already earns. Never a pick by position.
/// SOUNDNESS R986 — the `mod_aliases` key prefix marking a path-redirected module (see `collect_reexports`).
pub(crate) const REDIRECT_MOD_MARK: &str = "\u{6}redir\u{6}";

pub(crate) fn record_alias(aliases: &mut HashMap<String, String>, key: String, target: String) {
    match aliases.get_mut(&key) {
        None => {
            aliases.insert(key, target);
        }
        Some(prev) => {
            // The SAME target declared twice (the common `cfg_if` shape where both arms re-export the
            // identical item) is not an ambiguity at all — it is one answer, recorded twice.
            if prev.split(ALIAS_ALT_SEP).any(|t| t == target) {
                return;
            }
            let mut alts: Vec<&str> =
                prev.split(ALIAS_ALT_SEP).chain(std::iter::once(target.as_str())).collect();
            alts.sort_unstable();
            alts.dedup();
            *prev = alts.join(&ALIAS_ALT_SEP.to_string());
        }
    }
}

/// Collect this file's `pub use` RE-EXPORT edges, recursing into inline `mod` blocks. `modpath` is the
/// module path the items sit at and `dir` is the DIRECTORY of the source file, relative to the scan root
/// — `#[path]` targets resolve against it (Rust resolves a `#[path]` on an out-of-line `mod` relative to
/// the containing file's directory, and inside an inline `mod` block with the inline names as
/// directories, which is what the recursion below does).
///
/// R99 — the SAME walk also collects `aliases`, the MODULE-QUALIFIED name → EXTERNAL path map, from the
/// three item shapes that give a std/dependency item a second, crate-local spelling:
///
///   1. the `from.is_empty()` branch below — a `pub use` whose head names no local `mod`, i.e. a
///      re-export of a std/external item (`mod facade { pub use std::process::Command; }`). `Reexport`
///      cannot carry it: its `from` is an INTRA-crate module path feeding the tail2 call-graph index,
///      and this names nothing in the crate. It was DROPPED, and `facade::Command::new("x").status()`
///      was absent from `functions[]` under every policy form including a blanket `deny`.
///   2. a NOMINAL type alias (`pub type Cmd = std::process::Command;`). `Item::Type` was recorded only
///      when the target is NON-nominal (`prim_aliases`, a resolution SKIP); the nominal case — which is
///      what `pub type Client = reqwest::Client;` is — recorded nothing at all.
///   3. a `const`/`static` of CALLABLE type bound to a bare path (`const W: fn(&str) = writer;`).
///
/// All three are recorded exactly as the equivalent `use … as NAME` would have been, and consumed through
/// the SAME `expand`/`uses` authority — no second resolution path (§G). The direction is ADD-only: a name
/// that resolved to nothing now resolves to its declared origin.
/// R99 (SHAPE 1) — record ONE module's external GLOB re-export, with the names that shadow it.
///
/// THE DEFECT THIS CLOSES. `collect_reexports`'s external branch skipped `name == "*"`, stating the skip
/// as a residual: enumerating an external module's exports needs its source. But the glob does not have to
/// be enumerated to be USED — a caller writes the leaf, so the leaf is in hand at resolution time and only
/// the PREFIX is missing. Measured, EXECUTED, by the syscall oracle driver `pf_alias_glob`:
///
///     src/glb.rs    pub use std::fs::*;
///     src/main.rs   mod glb;  fn put() { let _ = glb::write("/tmp/…", b"x"); }
///
/// `functions: []` — the whole report EMPTY, `excluded: []`, no `Unknown`, no `unresolved`, nothing —
/// while strace watched the write and three functions sat on the stack. The paired control (the same
/// module re-exporting `write` BY NAME) reported `Fs` on all three.
///
/// THE SHADOW LIST IS THE WHOLE DIFFICULTY, and it is why this is not a one-line `name != "*"` deletion.
/// A glob import is shadowed by an explicit item of the same name, so a module that globs `std::fs` AND
/// declares its own `write` means the LOCAL one — and unlike every other alias route, rewriting is
/// FABRICATION here rather than a missed resolution, because the rewritten path leaves the crate
/// (`std::fs::write`) and `scan.rs` never tries a local link for a std-rooted path. So the module's own
/// declared names ride in the entry and `lang::qualified_alias` refuses any leaf among them.
///
/// TWO MORE REFUSALS, both in the under-report direction and both pinned by DELETING them (§C):
///  * a PRIVATE glob exports nothing, so it cannot answer a qualified `glb::write` from outside.
///  * TWO OR MORE exported globs in one module — external or crate-local — is ambiguous, and the local
///    kind is already answered by `Reexport`/`reexport_target` through the tail2 index. Never guess which
///    glob a name arrived through; that is `unique_glob`'s own rule, one level out.
///
/// AND A THIRD THAT IS NOT BEHAVIOUR-BEARING, SAID AS SUCH RATHER THAN LISTED AS A GUARD. The
/// `modpath.is_empty()` return skips the crate ROOT, and deleting it turns no test red and moves no
/// corpus row: a root entry's key is a bare `*glob`, and `module_glob_alias` only ever looks up
/// `<module-prefix>::*glob`, so the entry would be unreachable dead weight in the merged index and in its
/// digest. It stays because `collect_root_reexports` already answers the root question under `GLOB_KEY`,
/// and two indexes answering one question is how this family produced its worst defects (§G).
fn collect_module_glob(
    items: &[syn::Item],
    modpath: &str,
    mods: &HashMap<String, Vec<String>>,
    include_tests: bool,
    aliases: &mut HashMap<String, String>,
) {
    if modpath.is_empty() {
        return;
    }
    let mut exported_globs = 0usize;
    let mut external: Option<String> = None;
    let mut shadow: Vec<String> = Vec::new();
    for it in items {
        let syn::Item::Use(u) = it else {
            if let Some(n) = declared_item_name(it, include_tests) {
                shadow.push(n);
            }
            continue;
        };
        if !include_tests && is_cfg_test(&u.attrs) {
            continue;
        }
        let exported = !matches!(&u.vis, syn::Visibility::Inherited)
            && !matches!(&u.vis, syn::Visibility::Restricted(r) if r.path.is_ident("self"));
        let mut leaves = Vec::new();
        use_leaves(&u.tree, Vec::new(), &mut leaves);
        for (segs, name, alias) in leaves {
            if name != "*" {
                // A NAMED import binds the name in this module whether or not it is re-exported, and a
                // binding shadows the glob either way.
                shadow.push(alias);
                continue;
            }
            if !exported {
                continue;
            }
            exported_globs += 1;
            let head = segs.first().map(String::as_str).unwrap_or("");
            if !segs.is_empty()
                && !matches!(head, "crate" | "self" | "super")
                && resolve_use_base(&segs, modpath, mods).is_empty()
            {
                external = Some(segs.join("::"));
            }
        }
    }
    if exported_globs != 1 {
        return;
    }
    let Some(mut target) = external else { return };
    shadow.sort();
    shadow.dedup();
    for s in &shadow {
        target.push(GLOB_SHADOW_SEP);
        target.push_str(s);
    }
    record_alias(aliases, qualify(modpath, MOD_GLOB_KEY), target);
}

/// SOUNDNESS R438 — HOW MANY `#[cfg]`-GATED `use` LEAVES IN THIS MODULE DECLARE EACH ALIAS NAME.
///
/// The defect this exists for: a `#[cfg]` arm set whose arms are MIXED — one naming an external/std
/// item, the other a LOCAL one — splits across the two routes below and therefore reaches NEITHER
/// adjudicator. The external arm goes to `aliases` via `record_alias`, which joins duplicate arms with
/// `ALIAS_ALT_SEP` so `scan.rs`'s R105 branch can put "do the arms agree?" to the classifier. The local
/// arm goes to the `Reexport` list, applied later by `reexport_aliases`. With one arm in each, the
/// alias value carries NO separator, R105's branch never fires, and the external arm answers for the
/// whole set — MEASURED: `#[cfg(unix)] pub use std::fs::write as put;` beside
/// `#[cfg(not(unix))] pub use crate::loc::put;` reported the caller as `Fs` with
/// `paths: ["/tmp/allowed.txt"]` and NO `incomplete`, so `allow Fs /tmp/allowed.txt` certified a program
/// that sets an environment variable in its other configuration. `CANDOR_ALIAS_DEBUG` printed zero
/// `ALIASCOLLIDE` lines, which is how the split was confirmed rather than assumed.
///
/// WHY NOT SIMPLY "RECORD EVERY LOCAL `use` INTO `aliases`". Recording a SINGLE cfg-gated local
/// re-export there would make its key `aliased`, and `scan.rs` skips local resolution for an aliased
/// path (`if resolvable && !aliased`) — so the ordinary one-armed case would LOSE the call edge
/// `reexport_target` supplies today. That is the cardinal-sin direction, traded for a fix.
///
/// AND "DECLARED MORE THAN ONCE" WAS STILL TOO WIDE — THIS RETURNS (has_external, has_local) AND THE
/// CALLER DEMANDS BOTH. The first cut of this gate counted arms and fired on any name declared twice
/// under `#[cfg]`, which swept in the ALL-LOCAL arm set — the commonest `#[cfg]` shape in real Rust,
/// a platform module pair. Those arms all classify to `None`, so R105's branch took its
/// `(true, None) => {}` path, charged nothing, and `continue`d past the ordinary handling that used to
/// charge them. MEASURED over 1,556 crates: **8 rows DISAPPEARED from `functions[]` entirely** —
/// `openssl-sys` `build::find_normal::try_pkg_config` and `try_vcpkg` lost `["Env","Exec","Fs"]` and
/// `simdutf8`'s four `from_utf8` entry points lost their `Unknown`/`unresolved` hedge. A vanished row
/// is an affirmative purity claim, so this fix's own first cut introduced the class it was closing —
/// found ONLY because the A/B audits the REMOVED set rather than reporting the headline.
///
/// So the gate is the MIXED set and nothing else: one arm external, one arm local, which is the exact
/// shape that splits across the two routes. An all-local set never had a split — both arms are already
/// on the `Reexport` route and `reexport_aliases` already unions them — and an all-external set never
/// had one either, since `record_alias` already joins both arms. Neither needs this, and the measurement
/// above is what a fix costs when it is drawn around its trigger rather than around its mechanism.
fn cfg_gated_use_alias_counts(
    items: &[syn::Item],
    modpath: &str,
    mods: &HashMap<String, Vec<String>>,
    include_tests: bool,
) -> HashMap<String, (bool, bool, bool)> {
    let mut n: HashMap<String, (bool, bool, bool)> = HashMap::new();
    for it in items {
        let syn::Item::Use(u) = it else { continue };
        // The SAME three skips the recording loop applies, in the same order. A count taken over a
        // wider set than the one that records would gate on arms that never arrive.
        match &u.vis {
            syn::Visibility::Inherited => continue,
            syn::Visibility::Restricted(r) if r.path.is_ident("self") => continue,
            _ => {}
        }
        if !include_tests && is_cfg_test(&u.attrs) {
            continue;
        }
        if !has_cfg(&u.attrs) {
            continue;
        }
        let mut leaves = Vec::new();
        use_leaves(&u.tree, Vec::new(), &mut leaves);
        for (segs, _name, alias) in leaves {
            // THE SAME external/local test the recording loop makes, so the two cannot disagree about
            // which arm is which. `resolve_use_base` empty AND a head that is not `crate`/`self`/`super`
            // is the external arm; everything else is a local one.
            let local = !resolve_use_base(&segs, modpath, mods).is_empty();
            let e = n.entry(alias).or_insert((false, false, false));
            if local { e.1 = true } else { e.0 = true }
        }
    }
    // SOUNDNESS R438 — A `#[cfg]`-GATED DEFINITION IS AN ARM OF THE SAME SET, and it lives in neither
    // map. `simdutf8`'s `validate_utf8_basic` is the shape: an x86 `fn` DEFINITION beside
    // `#[cfg] use aarch64::validate_utf8_basic` and two more `use` arms. Joining only the `use` arms
    // makes the key aliased, and an aliased path skips the ordinary local resolution (`resolvable &&
    // !aliased`) that used to find the definition — so recording the `use` arms without this flag DROPS
    // the definition arm. MEASURED: simdutf8's four `from_utf8` entry points went from
    // `Unknown` + `unresolved` to ABSENT, which is the ⟨0.21⟩ claim. The third flag says a definition
    // exists; the caller records the alias KEY itself as an arm so that arm resolves like any other.
    for it in items {
        let syn::Item::Fn(fun) = it else { continue };
        if !include_tests && is_cfg_test(&fun.attrs) {
            continue;
        }
        if !has_cfg(&fun.attrs) {
            continue;
        }
        if let Some(e) = n.get_mut(&fun.sig.ident.to_string()) {
            e.2 = true;
        }
    }
    n
}

/// SOUNDNESS R557 — the DECLARED TYPE of every module-level `static`/`const` item, keyed by NAME.
///
/// A `static`/`const` has no BINDING SITE, so nothing in the collector ever typed one: `vars` is
/// written by `visit_local`, the signature seeding and the closure/loop/match binders, and a
/// module-level item passes through none of them. `C1.fetch()` therefore reached
/// `resolve_recv_type_for`'s `Expr::Path` arm with `vars` empty for `C1`, fell to the UNIT-STRUCT
/// fallback (an Upper-initial ident with no underscore *is* a unit-struct literal — `T0.run()`), and
/// resolved to a type literally named `C1`, which no crate declares. The `Type::method` edge it formed
/// resolved to nothing, so the CALLER was ABSENT from `functions[]` — a SPEC §2 rule 3 purity claim
/// over a body that writes (`deny Fs via_static` exit 0). The `let` control on the identical body
/// (`let c = Client{..}; c.fetch()`) reads `['Fs']`.
///
/// AMBIGUITY IS REFUSED, NOT RESOLVED (R503's rule, and R4's reason). The key is a LEAF, so two modules
/// declaring the same name with different types would otherwise let whichever file merged last decide
/// a receiver type — and a wrong receiver type is a POSITIVE claim about the wrong body, which this
/// register ranks worse than the silence it replaces. `None` marks a refused name and is sticky.
///
/// `None` is also what a type this cannot name yields — a `dyn` static (`static S: Box<dyn Sink + Sync>`,
/// where `type_path` declines a trait object) and a generic cell (`OnceLock<Client>`, which peels no
/// further than `OnceLock`). Those stay exactly as silent as they are now, and the `OnceLock` arm of the
/// row is NOT closed here and NOT static-specific: measured, the `let` twin (`let c: OnceLock<Client> =
/// …; c.get_or_init(..).fetch()`) is equally absent.
pub(crate) fn collect_static_types(
    items: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    out: &mut HashMap<String, Option<String>>,
) {
    for it in items {
        match it {
            syn::Item::Const(_) | syn::Item::Static(_) => {
                let (attrs, ident, ty) = match it {
                    syn::Item::Const(c) => (&c.attrs, &c.ident, &c.ty),
                    syn::Item::Static(s) => (&s.attrs, &s.ident, &s.ty),
                    _ => unreachable!(),
                };
                if !include_tests && is_cfg_test(attrs) {
                    continue;
                }
                let name = ident.to_string();
                // VEIN B (R568) — the ELEMENT of a static wrapper (`static C: OnceLock<Client>`), under a
                // key no identifier can spell, with the same one-answer-or-refuse rule as the type below.
                // `C.get_or_init(..).fetch()` needs it: `C`'s type is the WRAPPER.
                {
                    let ek = crate::model::static_elem_key(&name);
                    let e = crate::lang::elem_type(ty, uses);
                    match out.get(&ek) {
                        None => {
                            out.insert(ek, e);
                        }
                        Some(prev) if prev == &e => {}
                        // SOUNDNESS R1652/R1657 — one crate-local element leaf in two modules is the bare leaf.
                        Some(Some(prev)) if e.as_deref().is_some_and(|t| !candor_report::env::switch("CANDOR_R1657_OFF") && rets_leaf_join(prev, t).is_some()) => {
                            let j = e.as_deref().and_then(|t| rets_leaf_join(prev, t));
                            out.insert(ek, j);
                        }
                        Some(_) => {
                            out.insert(ek, None);
                        }
                    }
                }
                let ty = crate::lang::type_path(ty, uses);
                match out.get(&name) {
                    // First sighting — record it, INCLUDING a `None` for a type we cannot name, so a
                    // later same-named declaration we CAN name does not get to answer for both.
                    None => {
                        out.insert(name, ty);
                    }
                    // The same answer twice (the `#[cfg]`-split platform arms of one static) — keep it.
                    Some(prev) if prev == &ty => {}
                    // SOUNDNESS R1652/R1657 — one crate-local type leaf in two modules is the bare leaf, as before origin
                    // qualification (`rets_leaf_join`): jiff's two `DEFAULT_DATETIME_PARSER` statics (`fmt::rfc2822`,
                    // `fmt::temporal`) agreed as `DateTimeParser`, and withdrawing the name left `Date::from_str` untyped.
                    Some(Some(prev)) if ty.as_deref().is_some_and(|t| !candor_report::env::switch("CANDOR_R1657_OFF") && rets_leaf_join(prev, t).is_some()) => {
                        let j = ty.as_deref().and_then(|t| rets_leaf_join(prev, t));
                        out.insert(name, j);
                    }
                    // Two different answers for one leaf — refuse the name permanently.
                    Some(_) => {
                        out.insert(name, None);
                    }
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    // The inline module's OWN `use` map, exactly as `collect_reexports` takes it — a
                    // submodule that imports a different `Client` must type its statics through that one.
                    let subuses = submodule_uses(uses, inner, include_tests);
                    collect_static_types(inner, include_tests, &subuses, out);
                }
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1682 — every module scope's `#[cfg]`-DUPLICATED `use` binding (private or `pub`, `cfg_if!` arms included),
/// recorded crate-wide under its module-qualified name with EVERY arm, so a path written through it from ANOTHER
/// module names the whole arm set: `use crate::sys;` / `crate::plat::sys::f()` / `use crate::plat::sys` from a sibling
/// file. `seed_mod_aliases` seeds it into each file's map and `expand` distributes the caller's suffix over the arms
/// (`alias_join`); scan.rs's R105/R438 branch then edges every LOCAL arm and charges every classified one.
///
/// THE DEFECT. Only the crate root's bindings travelled (`collect_root_reexports`, one value per name — the arm written
/// LAST), and a non-root module's bindings did not travel at all unless they were a `pub use` of an EXTERNAL item:
/// fslock 0.2.1 (`#[cfg(unix)] use crate::unix as sys; #[cfg(windows)] use crate::windows as sys;` in lib.rs, `use
/// crate::sys;` in fmt.rs) edged only `windows::fsync` and `Adapter::drop`'s real `unix::fsync` (`Fs`) was silent; a
/// `pub mod plat { #[cfg(unix)] pub use crate::unix as sys; .. }` read from outside named NOTHING (ABSENT, no hedge).
///
/// Only names bound by ≥2 cfg-gated leaves with ≥2 DISTINCT targets, and never one an ungated `use` of the same scope
/// also binds (a namespace pair, R370). A one-armed binding is untouched: recording it here would make its key
/// `aliased` and skip the local resolution it gets today (R438's measured trap). Globs are not names and are left to
/// `collect_module_glob`. A target names no local module ⇒ it is kept as written (an external arm).
pub(crate) fn collect_cfg_arm_aliases(
    items: &[syn::Item],
    modpath: &str,
    dir: &Path,
    include_tests: bool,
    aliases: &mut HashMap<String, String>,
) {
    if crate::lang::r1682_off() {
        return;
    }
    let mods = mod_targets(items, modpath, dir, include_tests);
    let lifted = crate::lang::cfg_if_use_items(items);
    let mut gated: HashMap<String, Vec<String>> = HashMap::new();
    let mut ungated: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut local_arms: std::collections::HashSet<String> = std::collections::HashSet::new();
    let real = items.iter().filter_map(|it| if let syn::Item::Use(u) = it { Some(u) } else { None });
    for u in real.chain(lifted.iter()) {
        if !crate::lang::use_item_applies(u, include_tests) {
            continue;
        }
        let mut leaves = Vec::new();
        use_leaves(&u.tree, Vec::new(), &mut leaves);
        for (segs, name, alias) in leaves {
            if name == "*" {
                continue;
            }
            if !has_cfg(&u.attrs) {
                ungated.insert(alias);
                continue;
            }
            let bases = resolve_use_base(&segs, modpath, &mods);
            let targets: Vec<String> = if segs.is_empty() {
                // `use tu as sys;` — a one-segment target: this module's own `mod tu` (Rust 2018 uniform path), every
                // `#[path]` arm of it, else an extern crate of that name.
                match mods.get(&name) {
                    Some(t) => t.clone(),
                    None => vec![name.clone()],
                }
            } else if !bases.is_empty() {
                bases.iter().map(|b| qualify(b, &name)).collect()
            } else if segs.first().is_some_and(|h| matches!(h.as_str(), "crate" | "self" | "super")) {
                continue; // a local path this walk cannot place: no arm is better than a wrong one
            } else {
                vec![format!("{}::{name}", segs.join("::"))]
            };
            if !bases.is_empty() || (segs.is_empty() && mods.contains_key(&name)) {
                local_arms.insert(alias.clone());
            }
            let e = gated.entry(alias).or_default();
            for t in targets {
                if !e.contains(&t) {
                    e.push(t);
                }
            }
        }
    }
    for (alias, targets) in gated {
        // Only a set with a LOCAL arm — see `lang::collect_item_uses`'s twin rule: an all-external set (flate2's
        // `std::io` / `alloc::io`) types bounds through this map, where a joined value withdrew a measured disclosure.
        if targets.len() < 2 || ungated.contains(&alias) || !local_arms.contains(&alias) {
            continue;
        }
        if candor_report::env::trace("CANDOR_R1682_INSTR") {
            eprintln!("R1682ARMS\t{}\t{}", qualify(modpath, &alias), targets.join("|")); // §E1 REACH COUNTER
        }
        for t in targets {
            record_alias(aliases, qualify(modpath, &alias), t);
        }
    }
    for it in items {
        let syn::Item::Mod(m) = it else { continue };
        if !include_tests && is_cfg_test(&m.attrs) {
            continue;
        }
        if let Some((_, inner)) = &m.content {
            let name = m.ident.to_string();
            collect_cfg_arm_aliases(inner, &qualify(modpath, &name), &dir.join(&name), include_tests, aliases);
        }
    }
}

/// SOUNDNESS R1657 stage 2 — build the crate-wide RE-EXPORT TABLE `lang::REEXPORT_NAMES` (see `lang::reexport_lookup`)
/// from the merged `Reexport` edges: every LOCAL NAMED edge (`pub use a::b::X [as Y]`, any non-private visibility,
/// every `#[cfg]` arm) files `<module>::<alias> -> crate::<from>::<name>` for each `from` module, and every arm is then
/// CHASED: the longest prefix of an arm that is itself a table key (or, two segments or more, a `mod_aliases` key) is
/// replaced by what that key denotes, so `pub use io::w as root_w` over `pub use rw::w` names `crate::io::rw::w`, and
/// `pub(crate) use crate::a::sys` over a `#[cfg]` arm set names every arm.
///
/// WHAT IT REFUSES, each in the direction of "no answer here", never a guess:
///   * a GLOB edge (`*`): its names are not known at the edge; `collect_module_glob`/`reexport_aliases` own them;
///   * a key `mod_aliases` already answers (R99 external re-exports, R438 mixed sets, R1682 cfg arm sets, aliases):
///     that answer is already in every file's map and keeps its precedence;
///   * a CYCLE (`pub use b::x` in `a`, `pub use a::x` in `b` — E0432 in rustc): the arm is kept as written.
///
/// A key the module ALSO declares (a `#[cfg]` twin of an item and a re-export under one name) keeps the declaration
/// as an arm beside the re-export — the union, as R1489 does for a nominal/alias twin.
///
/// A key that is ALSO one of the crate's own MODULES (h3's `pub use builder::builder;` beside `mod builder;` in `server`)
/// names two things in two namespaces: the module (types namespace — anything written BELOW it, `server::builder::Builder`)
/// and the re-exported fn (values namespace — the name itself). Such an entry carries `REEXPORT_VALUE_ONLY` in front of its
/// value and is never used as a PREFIX, here or in `lang::qualified_alias`: the module answers a longer path, as rustc's
/// E0255 rule (one type-namespace binding per name) guarantees.
pub(crate) const REEXPORT_VALUE_ONLY: char = '\u{7}';

/// SOUNDNESS R1657 stage 2b — the `alias` of a marker edge naming an item a glob-bearing module DECLARES (see
/// `collect_private_uses_in`). No real `use` alias can contain a control character.
pub(crate) const EXT_GLOB_DECL_MARK: &str = "\u{1}declared";

/// SOUNDNESS R1697/R1702 — marker edges carrying one module's namespace (`collect_private_uses_in`): its explicit names
/// (`NS_SEP`-joined; `…OPAQUE` when an item macro or `include!` may bind more), an external glob's target, and an external
/// named `use` (`alias NS_SEP target`). Their `from` is empty, so every reader of real edges skips them.
pub(crate) const NS_NAMES_MARK: &str = "\u{1}ns-names";
pub(crate) const NS_NAMES_OPAQUE_MARK: &str = "\u{1}ns-names-opaque";
pub(crate) const NS_EXT_GLOB_MARK: &str = "\u{1}ns-ext-glob";
pub(crate) const NS_EXT_USE_MARK: &str = "\u{1}ns-ext-use";
pub(crate) const NS_SEP: char = '\u{1}';
pub(crate) const NS_TWIN_MARK: &str = "\u{1}ns-twin";
pub(crate) const NS_EXT_GLOB_PRIV_MARK: &str = "\u{1}ns-ext-glob-priv";
pub(crate) const NS_EXT_USE_PRIV_MARK: &str = "\u{1}ns-ext-use-priv";
/// RESOLVER STEP 1 — the names the module declares whose use through a cfg arm set is a MEMBER call resolved per arm: its
/// TYPE-namespace declarations (`struct`/`enum`/`union`/`type`/`trait`) and its `static`/`const` items, `NS_SEP`-joined.
pub(crate) const NS_TYPES_MARK: &str = "\u{1}ns-types";
/// SOUNDNESS R1932 — the FREE FNS a module body declares, `NS_SEP`-joined. A fn declared in module `m` beside a named `use` that binds the same
/// name in module `m` (the `#[cfg]` twin of a re-export: `#[cfg(unix)] mod m { pub fn g() {..} }` / `#[cfg(not(unix))] mod m { pub use ..::p as g; }`)
/// is an ARM of the re-export table's key `m::g`, as a declared TYPE twin already is (`build_reexport_names`, R1489's rule).
pub(crate) const NS_FNS_MARK: &str = "\u{1}ns-fns";
/// SOUNDNESS R2139 — an ENUM a module declares, as `module` = `<module>::<Enum>` and `name` = its variants (`NS_SEP`-joined, every
/// `#[cfg]` arm). A glob of the enum (`use self::E::*`) imports exactly those, and a variant resolves to its constructor, which
/// runs nothing — so the R2139 hedge can prove such a glob hides no effect. Read ONLY into `NsIndex::enum_variants`, never as
/// a module.
pub(crate) const NS_ENUM_MARK: &str = "\u{1}ns-enum";
/// SOUNDNESS R2143 (round 2) — the same enum's variant PAYLOAD types, as written (`t:<tokens>`, every variant and `#[cfg]` arm), and
/// its generic type parameters (`g:<ident>`), `NS_SEP`-joined. Read ONLY into `NsIndex::enum_payloads`: whether a value the enum's glob
/// can construct may run code when dropped (`scan.rs` `enum_drop_free`) — a payload's own drop runs when the enum's value does.
pub(crate) const NS_ENUM_PAYLOAD_MARK: &str = "\u{1}ns-enum-payload";

/// SOUNDNESS R1697/R1702 — ONE MODULE NAMESPACE PER MODULE, for the question every re-export route answers in its own slice:
/// "what does the name `x`, written in (or below) module `m`, denote?". Built once per scan from the merged edges and
/// markers (`build_reexport_names`), installed beside the re-export table (`lang::ns_resolve`).
///
/// rustc's order, read from source: an explicit binding of `m` (a declaration, a named `use`) answers; otherwise the
/// GLOBS of `m` answer, and only when exactly one distinct definition comes back through them. A placed (local) glob
/// source answers for the names IT binds explicitly, or, recursively, through its own globs. An external glob answers
/// `<target>::x` only where `m` has no local glob, no unplaced local glob, exactly one external glob, and no item macro
/// or `include!` that could bind `x` itself (OPAQUE): a name that might be local is never sent to a dependency.
/// Every refusal is "no answer", so the routes before this one stand. `CANDOR_R1697_OFF=1` disables it.
/// The arms the re-export TABLE files under `q` (a `REEXPORT_VALUE_ONLY` mark stripped), if it has the key.
pub(crate) fn table_arms(table: &HashMap<String, String>, q: &str) -> Option<Vec<String>> {
    let v = table.get(q)?;
    let v = v.strip_prefix(REEXPORT_VALUE_ONLY).unwrap_or(v);
    Some(v.split(ALIAS_ALT_SEP).filter(|a| !a.is_empty()).map(str::to_string).collect())
}

#[derive(Default, Debug)]
pub(crate) struct NsIndex {
    /// module -> explicit names (any namespace)
    pub(crate) names: HashMap<String, std::collections::HashSet<String>>,
    pub(crate) opaque: std::collections::HashSet<String>,
    /// module -> placed (local) glob source modules
    pub(crate) placed: HashMap<String, Vec<String>>,
    /// module -> external glob targets
    pub(crate) ext_globs: HashMap<String, Vec<String>>,
    /// modules with a glob this scan could not place and whose target is not external (`use crate::?::*` unresolved)
    pub(crate) unplaced_local: std::collections::HashSet<String>,
    /// `module::alias` -> external targets of a named `use`
    pub(crate) ext_uses: HashMap<String, Vec<String>>,
    /// every module path the crate is known to have
    pub(crate) mods: std::collections::HashSet<String>,
    /// `module::alias` of every LOCAL named `use` (the re-export table's raw keys)
    pub(crate) local_uses: std::collections::HashSet<String>,
    /// `module::name` a module both declares and binds by a `use` (a `#[cfg]` twin): answered for neither
    pub(crate) twins: std::collections::HashSet<String>,
    /// `module::alias` of a named `use` whose target is neither local nor a dependency (a re-exported `macro_rules!`)
    pub(crate) unknown_uses: std::collections::HashSet<String>,
    /// SOUNDNESS R1697 — PRIVATE bindings (a `use` with no `pub`), visible only to the module and its descendants
    /// (`a_private_use_does_not_reexport`): `(module, glob source)` of a private placed glob, modules whose external glob is
    /// private, and `module::alias` of a private external named `use`.
    pub(crate) private_placed: std::collections::HashSet<(String, String)>,
    pub(crate) private_ext_glob: std::collections::HashSet<String>,
    pub(crate) private_ext_use: std::collections::HashSet<String>,
    /// RESOLVER STEP 1 (SOUNDNESS R900) — `(module, glob source)` of a placed glob that is one ARM of a `#[cfg]` set: the
    /// edge carries a `#[cfg]`, or names several sources (a `#[path]`-redirected `mod` per arm).
    pub(crate) arm_placed: std::collections::HashSet<(String, String)>,
    /// RESOLVER STEP 1 — module -> the names it declares in the TYPE namespace (`NS_TYPES_MARK`).
    pub(crate) types: HashMap<String, std::collections::HashSet<String>>,
    /// SOUNDNESS R1932 — `module::name` of every FREE FN a module body declares (`NS_FNS_MARK`).
    pub(crate) declared_fns: std::collections::HashSet<String>,
    /// SOUNDNESS R2139 — `<module>::<Enum>` -> its variant names (`NS_ENUM_MARK`). Not a module: no other reader consults it.
    pub(crate) enum_variants: HashMap<String, std::collections::HashSet<String>>,
    /// SOUNDNESS R2143 — `<module>::<Enum>` -> its payload types (`t:..`) and generic parameters (`g:..`) (`NS_ENUM_PAYLOAD_MARK`).
    pub(crate) enum_payloads: HashMap<String, std::collections::HashSet<String>>,
    /// Pass B answers of `resolve_memo` (the installed table no longer changes then), by caller and key
    memo: std::sync::Mutex<HashMap<String, Option<Vec<String>>>>,
}

impl NsIndex {
    /// `deps`: the crate's manifest dependency names. An external `use` / glob counts only when its target is headed by
    /// one of them or by `std`/`core`/`alloc`: `pub(crate) use trace;` re-exports a textually scoped `macro_rules!`, not a
    /// crate named `trace` (rustls `log::trace`, x11rb `tracing::implementation::event` lost their `Log`; first A/B).
    pub(crate) fn from_edges(
        edges: &[Reexport],
        private: &[Reexport],
        local_mods: &std::collections::HashSet<String>,
        deps: &std::collections::HashSet<String>,
    ) -> NsIndex {
        let ext_head = |t: &str| {
            let h = t.split("::").next().unwrap_or(t);
            matches!(h, "std" | "core" | "alloc") || deps.contains(h)
        };
        let mut ns = NsIndex { mods: local_mods.clone(), ..Default::default() };
        let mut unplaced: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for e in edges {
            match e.alias.as_str() {
                NS_NAMES_MARK | NS_NAMES_OPAQUE_MARK => {
                    ns.mods.insert(e.module.clone());
                    let set = ns.names.entry(e.module.clone()).or_default();
                    set.extend(e.name.split(NS_SEP).filter(|n| !n.is_empty()).map(str::to_string));
                    if e.alias == NS_NAMES_OPAQUE_MARK {
                        ns.opaque.insert(e.module.clone());
                    }
                }
                NS_FNS_MARK => {
                    for n in e.name.split(NS_SEP).filter(|n| !n.is_empty()) {
                        ns.declared_fns.insert(qualify(&e.module, n));
                    }
                }
                NS_ENUM_MARK => {
                    ns.enum_variants.entry(e.module.clone()).or_default().extend(e.name.split(NS_SEP).filter(|n| !n.is_empty()).map(str::to_string));
                }
                NS_ENUM_PAYLOAD_MARK => {
                    ns.enum_payloads.entry(e.module.clone()).or_default().extend(e.name.split(NS_SEP).filter(|n| !n.is_empty()).map(str::to_string));
                }
                NS_TYPES_MARK => {
                    ns.types.entry(e.module.clone()).or_default().extend(e.name.split(NS_SEP).filter(|n| !n.is_empty()).map(str::to_string));
                }
                NS_TWIN_MARK => {
                    for n in e.name.split(NS_SEP).filter(|n| !n.is_empty()) {
                        ns.twins.insert(qualify(&e.module, n));
                    }
                }
                NS_EXT_GLOB_MARK | NS_EXT_GLOB_PRIV_MARK if !ext_head(&e.name) => {
                    // an external glob whose target this scan cannot place: the module may bind anything through it
                    ns.unplaced_local.insert(e.module.clone());
                }
                NS_EXT_GLOB_MARK | NS_EXT_GLOB_PRIV_MARK => {
                    if e.alias == NS_EXT_GLOB_PRIV_MARK && !ns.ext_globs.contains_key(&e.module) {
                        ns.private_ext_glob.insert(e.module.clone());
                    } else if e.alias == NS_EXT_GLOB_MARK {
                        ns.private_ext_glob.remove(&e.module);
                    }
                    let v = ns.ext_globs.entry(e.module.clone()).or_default();
                    if !v.contains(&e.name) {
                        v.push(e.name.clone());
                    }
                }
                NS_EXT_USE_MARK | NS_EXT_USE_PRIV_MARK => {
                    if let Some((a, _)) = e.name.split_once(NS_SEP) {
                        if e.alias == NS_EXT_USE_PRIV_MARK {
                            ns.private_ext_use.insert(qualify(&e.module, a));
                        }
                    }
                    if let Some((a, _)) = e.name.split_once(NS_SEP).filter(|(_, t)| !ext_head(t)) {
                        ns.unknown_uses.insert(qualify(&e.module, a)); // bound, but to nothing this index can name
                    }
                    if let Some((a, t)) = e.name.split_once(NS_SEP).filter(|(_, t)| ext_head(t)) {
                        let v = ns.ext_uses.entry(qualify(&e.module, a)).or_default();
                        if !v.iter().any(|x| x == t) {
                            v.push(t.to_string());
                        }
                    }
                }
                _ if e.name == "*" && e.from.is_empty() => {
                    unplaced.insert(e.module.as_str());
                }
                _ if e.name != "*" && e.alias != "*" && !e.from.is_empty() => {
                    ns.local_uses.insert(qualify(&e.module, &e.alias));
                }
                _ if e.name == "*" && !e.from.is_empty() => {
                    let v = ns.placed.entry(e.module.clone()).or_default();
                    for f in &e.from {
                        if !v.contains(f) {
                            v.push(f.clone());
                        }
                        if e.cfg_gated || e.from.len() > 1 {
                            ns.arm_placed.insert((e.module.clone(), f.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        for e in private.iter().filter(|e| e.name == "*" && !e.from.is_empty()) {
            for f in &e.from {
                ns.private_placed.insert((e.module.clone(), f.clone()));
            }
        }
        // an unplaced glob marker is one of the external globs counted above, or a local base this scan could not place
        for m in unplaced {
            if !ns.ext_globs.contains_key(m) {
                ns.unplaced_local.insert(m.to_string());
            }
        }
        ns
    }

    /// Is a PRIVATE binding of module `owner` visible to `requester` (the module itself or a descendant)? `None`: the
    /// requester is not known, and only the crate root's private bindings (visible everywhere) are.
    fn sees(owner: &str, requester: Option<&str>) -> bool {
        owner.is_empty()
            || requester.is_some_and(|r| r == owner || r.strip_prefix(owner).is_some_and(|t| t.starts_with("::")))
    }

    fn has_globs(&self, m: &str) -> bool {
        self.placed.contains_key(m) || self.ext_globs.contains_key(m) || self.unplaced_local.contains(m)
    }

    /// What `x`, NOT bound explicitly in `m`, denotes through `m`'s globs: crate-rooted local arms or external paths.
    /// `None`: no single answer (or `m` has no globs). `table` answers a source module's explicit re-export of `x`.
    fn through_globs(
        &self,
        m: &str,
        x: &str,
        table: &HashMap<String, String>,
        caller: Option<&str>,
        ext_ok: bool,
    ) -> Option<Vec<String>> {
        let mut cands: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut visited: std::collections::HashSet<String> = std::collections::HashSet::new();
        self.collect_globs(m, x, table, (caller, ext_ok), &mut visited, &mut cands).ok()?;
        if cands.len() > 1 && self.arms_supply_all(m, x, table, (caller, ext_ok), &cands) {
            if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                eprintln!("STEP1ARMS\t{m}::{x}\t{}", cands.iter().cloned().collect::<Vec<_>>().join("|")); // §E1 REACH
            }
            return Some(cands.into_iter().collect());
        }
        (cands.len() == 1).then(|| cands.into_iter().collect())
    }

    /// RESOLVER STEP 1 (SOUNDNESS R900) — CFG ARMS ARE A SET (DESIGN §2.4 rule 4). Several definitions of `x` through `m`'s globs
    /// is E0659 in ONE build — unless each comes through a different ARM of a `#[cfg]` set (jiff `tz::db::zoneinfo`: `pub(crate)
    /// use self::inner::*;` over `#[cfg(feature = ..)] #[path = "disabled.rs"] mod inner;` and its `enabled.rs` twin), which never
    /// coexist, so the answer is their UNION and the refusal hedged a call whose targets are known. True only when every source
    /// that supplies `x` is an arm glob of `m`, `m` has no external glob, and no arm is undetermined; any doubt keeps the
    /// refusal.
    fn arms_supply_all(
        &self,
        m: &str,
        x: &str,
        table: &HashMap<String, String>,
        (caller, ext_ok): (Option<&str>, bool),
        cands: &std::collections::BTreeSet<String>,
    ) -> bool {
        if step1_cfg_off() || self.ext_globs.get(m).is_some_and(|v| !v.is_empty()) || self.opaque.contains(m) {
            return false;
        }
        let sources: Vec<&String> = self
            .placed
            .get(m)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter(|s| !self.private_placed.contains(&(m.to_string(), (*s).clone())) || Self::sees(m, caller))
            .filter(|s| s.as_str() != m)
            .collect();
        let mut covered: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for s in sources {
            let mut one: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            match self.explicit(s, x, table, Some(m)) {
                Some(v) => one.extend(v),
                None => {
                    if self.opaque.contains(s.as_str()) || self.names.get(s.as_str()).is_some_and(|n| n.contains(x)) {
                        return false;
                    }
                    if self.has_globs(s) {
                        let mut visited: std::collections::HashSet<String> = [m.to_string()].into_iter().collect();
                        if self.collect_globs(s, x, table, (Some(m), ext_ok), &mut visited, &mut one).is_err() {
                            return false;
                        }
                    }
                }
            }
            if one.is_empty() {
                continue;
            }
            // a source that is not an arm supplies `x` in every build, so a second supplier is a real E0659 reading
            if !self.arm_placed.contains(&(m.to_string(), s.clone())) || one.len() != 1 {
                return false;
            }
            // A TYPE answered by several arms is not taken: a member call through it is resolved per arm downstream, and an arm
            // whose type gets the member from a trait's PROVIDED body names no unit there, so the union lost that arm (flate2
            // `ffi::{c,rust}::Deflate`: `self.inner.compress_uninit(..)` edged the `c` arm only and `invisible:[miniz_oxide]`
            // went; corpus A/B, first cut). Member resolution over an arm set is step 4's; the refusal stands for types.
            if one.iter().any(|c| {
                let q = c.strip_prefix("crate::").unwrap_or(c);
                let (m, n) = q.rsplit_once("::").unwrap_or(("", q));
                self.types.get(m).is_some_and(|t| t.contains(n))
            }) {
                return false;
            }
            covered.extend(one);
        }
        covered == *cands
    }

    /// Every definition `x` may denote through `m`'s globs, into `cands`; `Err` when one of them is undetermined (an
    /// unplaced local glob, a source that binds `x` by something this index cannot name, an OPAQUE source, or a module
    /// with an external glob beside local ones where no local source supplies `x`). Each module is visited once, so a
    /// glob CYCLE (`use super::*` / `use crate::*` between modules, legal in rustc) terminates and costs linear time —
    /// the first cut recursed per path and did not finish rav1e 0.7.1 in 300s.
    fn collect_globs(
        &self,
        m: &str,
        x: &str,
        table: &HashMap<String, String>,
        (requester, ext_ok): (Option<&str>, bool),
        visited: &mut std::collections::HashSet<String>,
        cands: &mut std::collections::BTreeSet<String>,
    ) -> Result<(), ()> {
        if !visited.insert(m.to_string()) {
            return Ok(());
        }
        if self.unplaced_local.contains(m) {
            return Err(());
        }
        let before = cands.len();
        let all_placed = self.placed.get(m).map(Vec::as_slice).unwrap_or(&[]);
        // a private glob of `m` binds its names for `m` and its descendants only
        let placed: Vec<&String> = all_placed
            .iter()
            .filter(|s| !self.private_placed.contains(&(m.to_string(), (*s).clone())) || Self::sees(m, requester))
            .collect();
        for s in placed.iter().copied() {
            if s == m {
                continue;
            }
            match self.explicit(s, x, table, Some(m)) {
                Some(v) => cands.extend(v),
                None => {
                    if self.opaque.contains(s) || self.names.get(s).is_some_and(|n| n.contains(x)) {
                        return Err(()); // `s` may bind `x` by something this index cannot name
                    }
                    if self.has_globs(s) {
                        self.collect_globs(s, x, table, (Some(m), ext_ok), visited, cands)?;
                    }
                }
            }
        }
        let ext_visible = !self.private_ext_glob.contains(m) || Self::sees(m, requester);
        match self.ext_globs.get(m).map(Vec::as_slice).filter(|_| ext_visible) {
            None | Some([]) => {}
            // an external glob answers only where no LOCAL glob exists and nothing in `m` itself may bind `x`
            // SOUNDNESS R1746 — an external glob cannot be enumerated (its source is not read here), so it answers `x` only
            // when the QUESTION is evidence that `m` binds `x` at all: a path the crate WROTE through `m` (`use crate::m::x`,
            // `crate::m::x::f()`, `m::x` from where `m` is a module), which rustc resolves in `m` alone. A bare name looked up
            // through a glob (`Some`, `usize`, a local, an extern crate in the prelude) is no such evidence: the first cut
            // answered `v_frame::plane::<name>` for 64,726 such names in rav1e (Fable review). The four rav1e `deblock` rows that
            // lost `invisible:[rayon]` were NOT this guess's doing (they stay lost with it restricted): see R1742 in the collector.
            Some([t]) if ext_ok && placed.is_empty() && !self.opaque.contains(m) => {
                cands.insert(format!("{t}::{x}"));
            }
            Some(_) if !ext_ok => return Err(()),
            // beside local globs: a local answer is rustc's only compiling reading (two globs supplying `x` is E0659);
            // no local answer means the external glob may be it, which this index cannot enumerate
            Some(_) if !placed.is_empty() && cands.len() > before => {}
            Some(_) => return Err(()),
        }
        Ok(())
    }

    /// `x` bound EXPLICITLY in `s`: a declaration (`crate::s::x`), a table key, or an external named `use`.
    fn explicit(&self, s: &str, x: &str, table: &HashMap<String, String>, requester: Option<&str>) -> Option<Vec<String>> {
        let q = qualify(s, x);
        if self.unknown_uses.contains(&q) || self.twins.contains(&q) {
            return None;
        }
        if self.local_uses.contains(&q) {
            return table_arms(table, &q);
        }
        if let Some(t) = self.ext_uses.get(&q) {
            if self.private_ext_use.contains(&q) && !Self::sees(s, requester) {
                return None;
            }
            return Some(t.clone());
        }
        if self.names.get(s).is_some_and(|n| n.contains(x)) && !self.ext_uses.contains_key(&q) {
            // declared here (a named local `use` is a table key above, so what is left is a declaration)
            return Some(vec![format!("crate::{q}")]);
        }
        None
    }

    /// `resolve` against the INSTALLED table (Pass B), memoised: `expand` asks the same keys many times.
    pub(crate) fn resolve_memo(
        &self,
        q: &str,
        table: &HashMap<String, String>,
        caller: Option<&str>,
        ext_ok: bool,
    ) -> Option<Vec<String>> {
        let mk = format!("{}\u{1}{q}\u{1}{ext_ok}", caller.unwrap_or("\u{2}"));
        if let Some(v) = self.memo.lock().ok().and_then(|m| m.get(&mk).cloned()) {
            return v;
        }
        let v = self.resolve(q, table, caller, ext_ok);
        if let Ok(mut m) = self.memo.lock() {
            m.insert(mk, v.clone());
        }
        v
    }

    /// Resolve a crate-rooted path (`q` without `crate::`) one module at a time: each segment that is not a known module
    /// is looked up in the module before it — explicit first, then its globs. Returns the resolved arms (crate-rooted or
    /// external), or `None` when no segment moved (or a lookup was undetermined).
    pub(crate) fn resolve(
        &self,
        q: &str,
        table: &HashMap<String, String>,
        caller: Option<&str>,
        ext_ok: bool,
    ) -> Option<Vec<String>> {
        let segs: Vec<&str> = q.split("::").collect();
        let mut cur = String::new();
        for (i, x) in segs.iter().enumerate() {
            let next = qualify(&cur, x);
            if self.mods.contains(&next) {
                cur = next;
                continue;
            }
            let rest = &segs[i + 1..];
            if self.twins.contains(&next) {
                return None;
            }
            if self.names.get(&cur).is_some_and(|n| n.contains(*x)) {
                // explicit in `cur`: only an external named `use` moves it (a local binding is the table's, a declaration
                // is itself)
                if !rest.is_empty() || self.private_ext_use.contains(&next) && !Self::sees(&cur, caller) {
                    return None;
                }
                return self.ext_uses.get(&next).cloned();
            }
            if !self.has_globs(&cur) || i == 0 && cur.is_empty() && !self.has_globs("") {
                return None;
            }
            // Only the LAST segment is answered here. A path continuing below a glob-resolved name is the caller's to
            // assemble: every caller asks each prefix (`qualified_alias` from the longest down), and a prefix rewrite
            // with an unresolved tail named nothing (h2: `…::peer::PollMessage::proto_err`, first A/B).
            if !rest.is_empty() {
                return None;
            }
            return self.through_globs(&cur, x, table, caller, ext_ok);
        }
        None
    }
}

pub(crate) fn build_reexport_names(
    edges: &[Reexport],
    mod_aliases: &HashMap<String, String>,
    declared: &std::collections::HashSet<String>,
    local_mods: &std::collections::HashSet<String>,
    extern_aliases: &std::collections::BTreeMap<String, String>,
    ns: Option<&NsIndex>,
) -> HashMap<String, String> {
    fn chaseable(k: &str) -> bool {
        !k.starts_with(REDIRECT_MOD_MARK) && !k.ends_with(MOD_GLOB_KEY) && !k.contains(ITEM_SENTINEL)
    }
    fn chase(
        arm: &str,
        own: &str,
        raw: &HashMap<String, String>,
        mod_aliases: &HashMap<String, String>,
        local_mods: &std::collections::HashSet<String>,
        stack: &mut Vec<String>,
        out: &mut Vec<String>,
    ) {
        let Some(rest) = arm.strip_prefix("crate::") else {
            out.push(arm.to_string());
            return;
        };
        if stack.len() >= 64 {
            out.push(arm.to_string());
            return;
        }
        let segs: Vec<&str> = rest.split("::").collect();
        for n in (1..=segs.len()).rev() {
            let key = segs[..n].join("::");
            if key == own {
                continue; // the declaration arm of a twin names itself: terminal
            }
            if n < segs.len() && local_mods.contains(&key) {
                continue; // a path BELOW a declared module is the module's (see `REEXPORT_VALUE_ONLY`)
            }
            let hit = raw.get(&key).or_else(|| if n >= 2 && chaseable(&key) { mod_aliases.get(&key) } else { None });
            let Some(v) = hit else { continue };
            if stack.contains(&key) {
                out.push(arm.to_string()); // a cycle: kept as written
                return;
            }
            stack.push(key.clone());
            for a in v.split(ALIAS_ALT_SEP).filter(|a| !a.is_empty()) {
                let mut sub = Vec::new();
                chase(a, &key, raw, mod_aliases, local_mods, stack, &mut sub);
                out.extend(sub.into_iter().map(|r| crate::lang::alias_join(&r, &segs[n..])));
            }
            stack.pop();
            return;
        }
        out.push(arm.to_string());
    }
    let mut raw: HashMap<String, String> = HashMap::new();
    // SOUNDNESS R1710 — a renamed `extern crate X as Y;` in module `M` is a TERMINAL arm: `M::Y` denotes the extern crate `X`,
    // not a local item. Without it `use crate::ffi;` (boring: 39 files) filed `aead::ffi -> crate::ffi`, an arm naming nothing,
    // and a chain through it (`pub use crate::ffi as sys;`, then `use crate::n::sys;`) lost the dependency. The chase stops
    // at `X` (not `crate::`-rooted). `extern crate self as Y` (`crate`) is left out: its paths are this crate's, and the arm
    // would name the crate root itself.
    if !crate::lang::r1710_off() {
        for (q, x) in extern_aliases {
            if x.split(ALIAS_ALT_SEP).all(|a| a != "crate") {
                raw.insert(q.clone(), x.clone());
            }
        }
    }
    for e in edges {
        if e.name == "*" || e.alias == "*" || e.from.is_empty() {
            continue;
        }
        let key = qualify(&e.module, &e.alias);
        if mod_aliases.contains_key(&key) {
            continue;
        }
        for m in &e.from {
            let t = qualify(m, &e.name);
            if t != key {
                record_alias(&mut raw, key.clone(), format!("crate::{t}"));
            }
        }
    }
    let mut keys: Vec<String> = raw.keys().cloned().collect();
    keys.sort_unstable();
    for k in &keys {
        // A declared TYPE twin is unioned in (R1489's rule); a declared MODULE is the other namespace, not an arm.
        if declared.contains(k) && !local_mods.contains(k) {
            record_alias(&mut raw, k.clone(), format!("crate::{k}"));
        } else if ns.is_some_and(|n| n.declared_fns.contains(k)) && !local_mods.contains(k) {
            // SOUNDNESS R1932 — …and a declared FREE FN twin of a re-export (a `#[cfg]` pair of modules, or of items in one): its own
            // definition is an arm of the key, `crate::m::g` beside the re-export's targets. Read by every spelling that asks the table.
            if candor_report::env::trace("CANDOR_R1932_INSTR") {
                eprintln!("R1932TWIN\t{k}\t{}", raw[k].replace(ALIAS_ALT_SEP, "|")); // §E1 REACH COUNTER
            }
            record_alias(&mut raw, k.clone(), format!("crate::{k}"));
        }
    }
    // Modules that GLOB-import (`use x::*` / `pub use x::*`, any visibility): a name such a module re-binds may sit behind
    // the glob, which this table does not enumerate. An arm that ends in one of them at a name the crate does not declare
    // as a type or module is NOT a determined definition (sea-orm: `select.rs` imports `super::consolidate_query_result_
    // quad_star`, which `executor` has only through `use consolidate::*`; the first cut answered
    // `crate::executor::consolidate_query_result_quad_star`, named no unit, and lost an edge the leaf index had). Such a
    // key is REFUSED — no answer, so the routes before this table answer exactly as they did.
    // SOUNDNESS R1657 stage 2b — a glob with no `from` (external, or a local base this scan could not place) counts too:
    // `pub use toml_datetime::*;` at the root binds `Datetime` behind a glob this table cannot enumerate.
    // `CANDOR_R1657S2B_OFF=1` ignores those markers (the stage-2 reading).
    let glob_mods: std::collections::HashSet<&str> = edges
        .iter()
        .filter(|e| e.name == "*" && !(e.from.is_empty() && crate::lang::r1657s2b_off()))
        .map(|e| e.module.as_str())
        .collect();
    let off = crate::lang::r1657s2b_off();
    // Edges whose `from` is empty are markers: `*` (an unplaced glob) or a declared-name record. A marker `*` is already
    // in `glob_mods` above; the declared names answer for a glob-bearing module that is not a PLACED-glob module.
    let placed_glob_mods: std::collections::HashSet<&str> =
        edges.iter().filter(|e| e.name == "*" && !e.from.is_empty()).map(|e| e.module.as_str()).collect();
    let ext_declared: std::collections::HashSet<String> = if off {
        std::collections::HashSet::new()
    } else {
        edges.iter().filter(|e| e.alias == EXT_GLOB_DECL_MARK).map(|e| qualify(&e.module, &e.name)).collect()
    };
    let undetermined = |arm: &str| -> bool {
        let Some(q) = arm.strip_prefix("crate::") else { return false };
        let m = q.rsplit_once("::").map_or("", |(m, _)| m);
        if !glob_mods.contains(m) || declared.contains(q) || local_mods.contains(q) {
            return false;
        }
        // A module whose ONLY globs are unplaced (external) answers for the names it declares itself.
        !(ext_declared.contains(q) && !placed_glob_mods.contains(m))
    };
    let mut table: HashMap<String, String> = HashMap::new();
    let mut all_arms: HashMap<String, Vec<String>> = HashMap::new();
    for k in &keys {
        let mut out: Vec<String> = Vec::new();
        for a in raw[k].split(ALIAS_ALT_SEP).filter(|a| !a.is_empty()) {
            let mut stack = vec![k.clone()];
            chase(a, k, &raw, mod_aliases, local_mods, &mut stack, &mut out);
        }
        let own = format!("crate::{k}");
        let mut arms: Vec<String> =
            out.iter().flat_map(|o| o.split(ALIAS_ALT_SEP)).filter(|a| !a.is_empty()).map(str::to_string).collect();
        arms.sort_unstable();
        arms.dedup();
        if arms.is_empty() || arms.iter().all(|a| *a == own) {
            continue;
        }
        all_arms.insert(k.clone(), arms.clone());
        if arms.iter().any(|a| undetermined(a)) {
            if candor_report::env::trace("CANDOR_R1657S2_INSTR") {
                eprintln!("R1657S2GLOBREFUSE\t{k}\t{}", arms.join("|")); // §E1 REACH COUNTER
            }
            continue;
        }
        if candor_report::env::trace("CANDOR_R1657S2_INSTR") {
            eprintln!("R1657S2NAME\t{k}\t{}", arms.join("|")); // §E1 REACH COUNTER
        }
        let v = arms.join(&ALIAS_ALT_SEP.to_string());
        table.insert(k.clone(), if local_mods.contains(k) { format!("{REEXPORT_VALUE_ONLY}{v}") } else { v });
    }
    // SOUNDNESS R1697/R1702 — every arm the chase left at a name the defining module binds only through a GLOB or an
    // EXTERNAL named `use` (`crate::executor::quad_zz` behind `use consolidate::*`; `crate::Datetime` behind the root's
    // `pub use toml_datetime::*`; `crate::go` behind `pub use dep::go`) is resolved through the module namespace (`NsIndex`):
    // one answer, or the key keeps its stage-2 reading (refused when undetermined). Two passes, so a key whose resolution
    // runs through another refused key settles.
    if let Some(ns) = ns {
        for _ in 0..2 {
            let mut changed = false;
            let mut ks: Vec<&String> = all_arms.keys().collect();
            ks.sort_unstable();
            let snapshot = table.clone();
            for k in ks {
                let arms = &all_arms[k];
                let mut out: Vec<String> = Vec::new();
                let mut moved = false;
                let mut refuse = false;
                for a in arms {
                    let caller = k.rsplit_once("::").map_or("", |(m, _)| m);
                    let r = a.strip_prefix("crate::").and_then(|q| ns.resolve(q, &snapshot, Some(caller), true));
                    match r {
                        Some(v) => {
                            moved = true;
                            out.extend(v);
                        }
                        None => {
                            if undetermined(a) {
                                refuse = true;
                            }
                            out.push(a.clone());
                        }
                    }
                }
                if !moved || refuse {
                    continue;
                }
                out.sort_unstable();
                out.dedup();
                let v = out.join(&ALIAS_ALT_SEP.to_string());
                let v = if local_mods.contains(k) { format!("{REEXPORT_VALUE_ONLY}{v}") } else { v };
                if table.get(k) != Some(&v) {
                    if candor_report::env::trace("CANDOR_R1697_INSTR") {
                        eprintln!("R1697NAME\t{k}\t{}", v.replace(ALIAS_ALT_SEP, "|")); // §E1 REACH COUNTER
                    }
                    table.insert(k.clone(), v);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    table
}

/// SOUNDNESS R1657 stage 2 (R1689) — the PRIVATE local named `use` bindings of every module in this file, recursing into
/// inline modules, in the `Reexport` shape. A private `use crate::tu as sys;` in `plat` is visible to `plat`'s
/// DESCENDANTS (`super::sys::fx()`, `crate::plat::sys::fx()` from `plat::child`), and those paths named nothing: ABSENT
/// over an executed write on published 0.41.3 and on aacd3880. Fed ONLY to the re-export table (never to
/// `reexport_aliases` or R959, which answer for what a module EXPORTS), and only where the head resolves locally.
/// A path through such a key from a non-descendant does not compile, so the key cannot answer a call it should not.
pub(crate) fn collect_private_uses(items: &[syn::Item], modpath: &str, dir: &Path, include_tests: bool, out: &mut Vec<Reexport>) {
    if crate::lang::r1657s2_off() {
        return;
    }
    let externs = file_extern_crates(items);
    collect_private_uses_in(items, modpath, dir, include_tests, &externs, out);
}

/// Every name an `extern crate X [as Y];` binds anywhere in this file's item tree. A `use super::libc;` of such a name
/// re-binds the EXTERN CRATE, not a local item, and is never a re-export-table edge (pnet_sys: R1657 stage 2's first cut
/// rewrote `libc::sendto` to a crate-local path and lost the classifier's `Net`).
pub(crate) fn file_extern_crates(items: &[syn::Item]) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for it in items {
        match it {
            syn::Item::ExternCrate(e) => {
                out.insert(e.ident.to_string());
                // SOUNDNESS R1710 — a RENAMED binding is no longer skipped: the re-export table carries it as a terminal arm
                // (`build_reexport_names`), so `use crate::ffi;` in `n` files `n::ffi -> crate::ffi -> X`, the dependency. Skipped,
                // `n::ffi` had no answer at all, and `PRELUDE_SHADOW` could not tell `n`'s import from a different `ffi`.
                if let Some((_, r)) = &e.rename {
                    if crate::lang::r1710_off() || crate::lang::extern_alias(e, true).is_none() {
                        out.insert(r.to_string());
                    }
                }
            }
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    out.extend(file_extern_crates(inner));
                }
            }
            _ => {}
        }
    }
    out
}

fn collect_private_uses_in(
    items: &[syn::Item],
    modpath: &str,
    dir: &Path,
    include_tests: bool,
    externs: &std::collections::HashSet<String>,
    out: &mut Vec<Reexport>,
) {
    let mods = mod_targets(items, modpath, dir, include_tests);
    let mut unplaced_glob = false;
    for it in items {
        match it {
            syn::Item::Use(u) => {
                let private = match &u.vis {
                    syn::Visibility::Inherited => true,
                    syn::Visibility::Restricted(r) => r.path.is_ident("self"),
                    _ => false,
                };
                if !include_tests && is_cfg_test(&u.attrs) {
                    continue;
                }
                let mut leaves = Vec::new();
                use_leaves(&u.tree, Vec::new(), &mut leaves);
                // SOUNDNESS R1657 stage 2b — a GLOB (`use dep::*`, `pub use dep::*`, `use std::io::*`, or a local glob whose
                // base this scan cannot place) that names NO local module has names this table does not enumerate. Recorded,
                // whatever its visibility, as a `*` edge with no `from`: `build_reexport_names` reads it as "this module may
                // bind a name behind a glob" and refuses an arm that ENDS there at a name the crate does not declare
                // (`toml_edit`: `visit::Datetime -> crate::Datetime`, though `crate::Datetime` is `pub use toml_datetime::*`'s).
                // Pass A fact: cached (rev177).
                for (segs, name, _) in &leaves {
                    if name == "*" && resolve_use_base(segs, modpath, &mods).is_empty() {
                        unplaced_glob = true;
                        out.push(Reexport {
                            module: modpath.to_string(),
                            from: Vec::new(),
                            name: "*".to_string(),
                            alias: "*".to_string(),
                            cfg_gated: has_cfg(&u.attrs),
                        });
                    }
                }
                if !private {
                    continue;
                }
                for (segs, name, alias) in leaves {
                    if externs.contains(&name) {
                        continue;
                    }
                    let mut from = resolve_use_base(&segs, modpath, &mods);
                    if from.is_empty() && segs.is_empty() && mods.contains_key(&name) {
                        from = vec![modpath.to_string()];
                    }
                    if !from.is_empty() {
                        out.push(Reexport { module: modpath.to_string(), from, name, alias, cfg_gated: has_cfg(&u.attrs) });
                    }
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    let name = m.ident.to_string();
                    collect_private_uses_in(inner, &qualify(modpath, &name), &dir.join(&name), include_tests, externs, out);
                }
            }
            _ => {}
        }
    }
    // SOUNDNESS R1697/R1702 — THE MODULE'S OWN NAMESPACE, for the re-export table's glob and external-binding resolution
    // (`build_reexport_names`, `NsIndex`): every name the module binds EXPLICITLY (a declaration in any namespace, a named
    // `use` of any visibility, an `extern crate`), whether it has an item-position macro or `include!` that may bind more
    // (OPAQUE), the target of every external glob (`use dep::*`, any visibility), and every named `use` of an EXTERNAL item
    // (`use dep::X [as Y]`, any visibility — the private ones `mod_aliases` does not carry). Pass A fact (rev183).
    if !crate::lang::r1697_off() {
        let mut names: Vec<String> = Vec::new();
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut declared: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut opaque = false;
        let mut type_names: Vec<String> = Vec::new();
        let mut fn_names: Vec<String> = Vec::new();
        for it in items {
            // A `static`/`const` counts too: `zi::DB.q()` through an arm set is a member call on the arm's declared TYPE, the same
            // per-arm member resolution a type answer needs (Fable's `static_prov`: arm b's type gets `pq` from a provided body).
            if matches!(
                it,
                syn::Item::Struct(_)
                    | syn::Item::Enum(_)
                    | syn::Item::Union(_)
                    | syn::Item::Type(_)
                    | syn::Item::Trait(_)
                    | syn::Item::Static(_)
                    | syn::Item::Const(_)
            ) {
                if let Some(n) = declared_item_name(it, include_tests) {
                    type_names.push(n);
                }
            }
            match it {
                syn::Item::Use(u) => {
                    if !include_tests && is_cfg_test(&u.attrs) {
                        continue;
                    }
                    let private = match &u.vis {
                        syn::Visibility::Inherited => true,
                        syn::Visibility::Restricted(r) => r.path.is_ident("self"),
                        _ => false,
                    };
                    let mut leaves = Vec::new();
                    use_leaves(&u.tree, Vec::new(), &mut leaves);
                    for (segs, name, alias) in leaves {
                        if name == "*" {
                            let head = segs.first().map(String::as_str).unwrap_or("");
                            if !segs.is_empty()
                                && !matches!(head, "crate" | "self" | "super")
                                && resolve_use_base(&segs, modpath, &mods).is_empty()
                            {
                                out.push(Reexport {
                                    module: modpath.to_string(),
                                    from: Vec::new(),
                                    name: segs.join("::"),
                                    alias: if private { NS_EXT_GLOB_PRIV_MARK } else { NS_EXT_GLOB_MARK }.to_string(),
                                    cfg_gated: has_cfg(&u.attrs),
                                });
                            }
                            continue;
                        }
                        if alias == "_" {
                            continue;
                        }
                        let head = segs.first().map(String::as_str).unwrap_or(name.as_str());
                        if !matches!(head, "crate" | "self" | "super")
                            && resolve_use_base(&segs, modpath, &mods).is_empty()
                            && !(segs.is_empty() && mods.contains_key(&name))
                        {
                            let target = if segs.is_empty() { name.clone() } else { format!("{}::{name}", segs.join("::")) };
                            out.push(Reexport {
                                module: modpath.to_string(),
                                from: Vec::new(),
                                name: format!("{alias}{NS_SEP}{target}"),
                                alias: if private { NS_EXT_USE_PRIV_MARK } else { NS_EXT_USE_MARK }.to_string(),
                                cfg_gated: has_cfg(&u.attrs),
                            });
                        }
                        used.insert(alias.clone());
                        names.push(alias);
                    }
                }
                syn::Item::Enum(en) if include_tests || !is_cfg_test(&en.attrs) => {
                    let n = en.ident.to_string();
                    out.push(Reexport {
                        module: qualify(modpath, &n),
                        from: Vec::new(),
                        name: en.variants.iter().map(|v| v.ident.to_string()).collect::<Vec<_>>().join(&NS_SEP.to_string()),
                        alias: NS_ENUM_MARK.to_string(),
                        cfg_gated: false,
                    });
                    {
                        use quote::ToTokens;
                        let mut parts: Vec<String> = en.generics.type_params().map(|g| format!("g:{}", g.ident)).collect();
                        for v in &en.variants {
                            for f in v.fields.iter() {
                                parts.push(format!("t:{}", f.ty.to_token_stream()));
                            }
                        }
                        out.push(Reexport {
                            module: qualify(modpath, &n),
                            from: Vec::new(),
                            // an `\u{4}` keeps the marker present for a fieldless enum (no part at all)
                            name: std::iter::once("\u{4}".to_string()).chain(parts).collect::<Vec<_>>().join(&NS_SEP.to_string()),
                            alias: NS_ENUM_PAYLOAD_MARK.to_string(),
                            cfg_gated: false,
                        });
                    }
                    declared.insert(n.clone());
                    names.push(n);
                }
                syn::Item::Macro(m) if m.ident.is_none() => opaque = true,
                // a `macro_rules!` definition is textually scoped, not a path-namespace binding: recording it would let a
                // glob lookup answer a bare macro name with a module path (h2's `proto_err!` inside a fn that globs an
                // enum's variants read as `crate::proto::peer::PollMessage::proto_err` and lost its `Log`; first A/B)
                syn::Item::Macro(_) => {}
                other => {
                    if let Some(n) = declared_item_name(other, include_tests) {
                        if matches!(other, syn::Item::Fn(_)) {
                            fn_names.push(n.clone());
                        }
                        declared.insert(n.clone());
                        names.push(n);
                    }
                }
            }
        }
        if !fn_names.is_empty() {
            fn_names.sort();
            fn_names.dedup();
            out.push(Reexport {
                module: modpath.to_string(),
                from: Vec::new(),
                name: fn_names.join(&NS_SEP.to_string()),
                alias: NS_FNS_MARK.to_string(),
                cfg_gated: false,
            });
        }
        // A name the module both DECLARES and binds by a `use` is a `#[cfg]` twin (tokio-websockets `sha`: `fn digest` in
        // the openssl/sha1_smol arms, `use ring::digest` in another): which one a path names depends on the build, so the
        // namespace answers it for neither (first A/B: the `use` arm alone was taken and `invisible:[openssl, sha1_smol]`
        // was lost).
        let mut twins: Vec<&String> = declared.intersection(&used).collect();
        if !twins.is_empty() {
            twins.sort();
            out.push(Reexport {
                module: modpath.to_string(),
                from: Vec::new(),
                name: twins.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(&NS_SEP.to_string()),
                alias: NS_TWIN_MARK.to_string(),
                cfg_gated: false,
            });
        }
        if !type_names.is_empty() && !step1_cfg_off() {
            type_names.sort();
            type_names.dedup();
            out.push(Reexport {
                module: modpath.to_string(),
                from: Vec::new(),
                name: type_names.join(&NS_SEP.to_string()),
                alias: NS_TYPES_MARK.to_string(),
                cfg_gated: false,
            });
        }
        names.sort();
        names.dedup();
        out.push(Reexport {
            module: modpath.to_string(),
            from: Vec::new(),
            name: names.join(&NS_SEP.to_string()),
            alias: if opaque { NS_NAMES_OPAQUE_MARK } else { NS_NAMES_MARK }.to_string(),
            cfg_gated: false,
        });
    }
    // SOUNDNESS R1657 stage 2b — a module with such a glob DECLARES some names itself, and a name it declares is answered by
    // the declaration, not by the glob (an own item beats a glob import). The table's `declared` set is types only, so the
    // module's other declared names (fns, consts, statics, macros, modules) ride along as `DECL_MARK` markers — only for
    // modules that have the glob, so the wire stays small. Without them, an arm ending at a fn the module declares would be
    // refused as "may sit behind the glob" (toml_edit: 26 arms of consts and fns the module plainly declares).
    if unplaced_glob {
        for it in items {
            if let Some(n) = declared_item_name(it, include_tests) {
                out.push(Reexport {
                    module: modpath.to_string(),
                    from: Vec::new(),
                    name: n,
                    alias: EXT_GLOB_DECL_MARK.to_string(),
                    cfg_gated: false,
                });
            }
        }
    }
}

pub(crate) fn collect_reexports(
    items: &[syn::Item],
    modpath: &str,
    dir: &Path,
    include_tests: bool,
    uses: &HashMap<String, String>,
    out: &mut Vec<Reexport>,
    aliases: &mut HashMap<String, String>,
) {
    let mods = mod_targets(items, modpath, dir, include_tests);
    // SOUNDNESS R986 — record (and ONLY record) every `mod NAME;` whose file a `#[path]` /
    // `#[cfg_attr(_, path = ..)]` chooses: this scanner places the file where it SITS, so a call written
    // through the module's own name (`crate::backend::c::timerfd_create`) can name no unit. The marker key
    // starts with `REDIRECT_MOD_MARK`, which no path segment can contain, so `expand` never matches it —
    // a resolution through these aliases was measured and REVERTED (96 effects lost in rustix 0.37.28).
    // SOUNDNESS R1475 — the value is every ARM's module path (`ALIAS_ALT_SEP`-joined, the twin placed at its own name
    // included), so scan.rs can resolve a call written through the module in each arm. It used to be the own name alone.
    // SOUNDNESS R1907 (a) — …and the same for a `mod` item an item-position `cfg_if!` arm hosts (`lang::cfg_if_mod_items`), unioned
    // with the module's own: the arms of one carrier are `#[cfg]` twins of each other and of any plain `mod` of that name.
    let mut redirect_mods = mods.clone();
    for (name, targets) in mod_targets(&crate::lang::cfg_if_mod_items(items), modpath, dir, include_tests) {
        let all = redirect_mods.entry(name).or_default();
        for t in targets {
            if !all.contains(&t) {
                all.push(t);
            }
        }
    }
    for (name, targets) in &redirect_mods {
        let own = qualify(modpath, name);
        if targets.iter().any(|t| *t != own) {
            for t in targets {
                record_alias(aliases, format!("{REDIRECT_MOD_MARK}{own}"), t.clone());
            }
        }
    }
    let no_bounds: HashMap<String, Vec<String>> = HashMap::new();
    collect_module_glob(items, modpath, &mods, include_tests, aliases);
    // SOUNDNESS R438 — see `cfg_gated_use_alias_counts`. Taken over the whole module BEFORE any item is
    // recorded, because the arm that decides the question may be written after the one being recorded.
    let cfg_arm_kinds = cfg_gated_use_alias_counts(items, modpath, &mods, include_tests);
    for it in items {
        match it {
            syn::Item::Use(u) => {
                // A PRIVATE `use` exports nothing — it binds a name for this module's own body. `pub(self)`
                // is spelled differently and means private too.
                match &u.vis {
                    syn::Visibility::Inherited => continue,
                    syn::Visibility::Restricted(r) if r.path.is_ident("self") => continue,
                    _ => {}
                }
                if !include_tests && is_cfg_test(&u.attrs) {
                    continue;
                }
                let mut leaves = Vec::new();
                use_leaves(&u.tree, Vec::new(), &mut leaves);
                for (segs, name, alias) in leaves {
                    let mut from = resolve_use_base(&segs, modpath, &mods);
                    // SOUNDNESS R1657 stage 2 — `pub use tu as sys;` (Rust 2018 uniform path, one segment) names this
                    // module's own `mod tu`: an edge FROM this module, so the re-export table can follow it.
                    if from.is_empty() && segs.is_empty() && name != "*" && mods.contains_key(&name) && !crate::lang::r1657s2_off() {
                        from = vec![modpath.to_string()];
                    }
                    if from.is_empty() {
                        // R99 (1): the head names no local `mod` and is not `crate`/`self`/`super`, so this
                        // re-exports an EXTERNAL/std item. A GLOB (`pub use std::process::*`) names no
                        // single item and is skipped — enumerating an external module's exports needs its
                        // source, which a syntactic scan does not have (stated residual, not a guess).
                        if name != "*" && !segs.is_empty() {
                            let head = segs[0].as_str();
                            if !matches!(head, "crate" | "self" | "super") {
                                let target = format!("{}::{name}", segs.join("::"));
                                // RESOLVER STEP 1 (SOUNDNESS R1741) — CFG ARMS ARE A SET (DESIGN §2.4 rule 4). A `#[cfg]`-gated
                                // external re-export beside a `#[cfg]`-gated DEFINITION of the same name (`#[cfg(not(target_os =
                                // "none"))] pub fn digest(..)` / `#[cfg(target_os = "none")] pub use dgdep::go as digest;`) is one
                                // name with two arms, and the external arm alone answered for both: `digest(t)` read `[]` +
                                // `invisible:[dgdep]` while the host build runs the declared arm's `Command` (EXECUTED). R438's
                                // MIXED rule recorded the definition arm only beside a LOCAL `use` arm; here the definition is
                                // recorded as the alias key itself, so scan.rs's R105 arm loop edges it beside the external arm.
                                let kinds = cfg_arm_kinds.get(&alias).copied().unwrap_or((false, false, false));
                                if has_cfg(&u.attrs) && kinds.2 && !step1_cfg_off() {
                                    if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                                        eprintln!("STEP1CFGDEF\t{}\t{target}", qualify(modpath, &alias)); // §E1 REACH
                                    }
                                    record_alias(aliases, qualify(modpath, &alias), qualify(modpath, &alias));
                                }
                                record_alias(aliases, qualify(modpath, &alias), target);
                            }
                        }
                        continue;
                    }
                    // SOUNDNESS R438 — a LOCAL arm of a MIXED `#[cfg]` arm set is ALSO recorded into
                    // `aliases`, so `record_alias` joins it with the external arm and R105's branch in
                    // `scan.rs` sees the complete set. ADDITIVE: the `Reexport` push below still happens,
                    // so nothing this route already supplied is withdrawn — the local arm keeps its
                    // `reexport_aliases` entry and gains a seat at the adjudication it was missing.
                    // Bounded to names declared more than once under `#[cfg]` in this module; the
                    // one-armed case is untouched, for the reason recorded on the counter.
                    let kinds = cfg_arm_kinds.get(&alias).copied().unwrap_or((false, false, false));
                    // MIXED means the arm set straddles the two routes: at least one arm recorded into
                    // `aliases` (an external `use`, or a `#[cfg]` DEFINITION of the same name) and at
                    // least one pushed onto the `Reexport` list. Either of the first two satisfies the
                    // first half — a definition splits the set exactly as an external `use` does.
                    if has_cfg(&u.attrs) && (kinds.0 || kinds.2) && kinds.1 {
                        // The DEFINITION arm, recorded as the alias key itself so it resolves through
                        // the ordinary local route like every other arm rather than being suppressed by
                        // the aliasing this block introduces.
                        if kinds.2 {
                            record_alias(aliases, qualify(modpath, &alias), qualify(modpath, &alias));
                        }
                        // INSTRUMENT THE PRECONDITION, NOT JUST THE OUTPUT — the standing bar in this
                        // file, and the reason R438's own corpus number is worth anything: a
                        // byte-identical A/B over a corpus that never reaches this line is the most
                        // flattering measurement available, and reads exactly like a safely-inert fix.
                        if candor_report::env::trace("CANDOR_R438_PROBE") {
                            eprintln!("R438 REACH {}", qualify(modpath, &alias));
                        }
                        for m in &from {
                            record_alias(aliases, qualify(modpath, &alias), format!("{m}::{name}"));
                        }
                    }
                    // R176 — a `#[cfg]`-gated `pub use` is one ARM of a platform split, not a shadow of
                    // its siblings. Recorded here, applied in `reexport_aliases`.
                    out.push(Reexport { module: modpath.to_string(), from, name, alias, cfg_gated: has_cfg(&u.attrs) });
                }
            }
            // R99 (2): a NOMINAL type alias is exactly a `use <target> as <ident>` for path resolution,
            // and is recorded as one. THE EXPOSURE IS THEREFORE THE SAME AS A `use`'S, not smaller —
            // stated as the assumption it is rather than as a guarantee. A same-module `use Bar;` and
            // `type Bar = …` cannot coexist (one type namespace, E0255), so no COMPILING input reaches
            // that collision and no fixture could witness it; but a VALUE-namespace name may share the
            // spelling (`type Foo = Bar;` beside `fn Foo()`), and there this entry answers for `Foo()`
            // exactly as `use x::Foo;` already does today. Converging on the `use` route means inheriting
            // its residual, deliberately, rather than opening a second one.
            //
            // SOUNDNESS R1025 — GENERIC aliases too (`type Closure<T> = ScopedClosure<'static, T>`). They were
            // skipped because "their target carries parameters this map has no way to substitute" — but this
            // map answers a PATH question, and `Closure::<T>::wrap(..)` names `ScopedClosure::wrap` whatever
            // `T` is: the generic arguments are on the type, never in the path the call resolves through.
            // Skipping them left every call through one with no edge (wasm-bindgen's `ScopedClosure::once` →
            // `Closure::wrap_maybe_aborting::<true>`, executed: ABSENT). What DOES depend on the substitution
            // is refused: a target that IS one of the alias's own parameters (`type P<T> = T`), and the R978
            // pointee below when it is one (`type A<T> = Arc<T>`).
            // SOUNDNESS R1487 — a `type` alias to a REFERENCE (`type A = &'static R;`, `&'a mut R`, `&'a &'a R`,
            // `&'a Arc<R>`). Non-nominal, so the arm below never sees it and nothing was recorded: a value typed `A`
            // named no type in any position (EXECUTED, silent at one hop). Its POINTEE is recorded under the type-only
            // key `REF_ALIAS_SUF` and nothing else — see there. A pointee that is one of the alias's own parameters
            // (`type P<'a, T> = &'a T`) names no type and is refused, as R1025 refuses it for a nominal alias.
            syn::Item::Type(t) if !crate::lang::r1487_off() && crate::lang::ref_alias_pointee(&t.ty).is_some() => {
                if !include_tests && is_cfg_test(&t.attrs) {
                    continue;
                }
                let Some((inner, refs)) = crate::lang::ref_alias_pointee(&t.ty) else { continue };
                let own_param = |p: &syn::Path| {
                    p.get_ident().is_some_and(|i| i == "Self" || t.generics.type_params().any(|tp| tp.ident == *i))
                };
                let syn::Type::Path(ip) = inner else { continue };
                if ip.qself.is_some() || own_param(&ip.path) {
                    continue;
                }
                // `&'a Arc<T>` derefs to `T` for a method but `.clone()` clones the `Arc`: the pointee is the peeled
                // leaf, the clone verdict is the written type's.
                let peeled = refs >= 2 || crate::lang::clone_peeled_ty(inner, &|p| expand(&crate::lang::path_to_string_lc(p), uses));
                let Some(mut pointee) = crate::lang::type_path(inner, uses) else { continue };
                // R181 — a bare one-segment pointee this module declares is recorded crate-rooted (see the arm below).
                if !pointee.contains("::")
                    && !modpath.is_empty()
                    && crate::lang::module_declares(uses, &pointee) == Some(true)
                {
                    pointee = format!("crate::{modpath}::{pointee}");
                }
                if candor_report::env::trace("CANDOR_R1487_INSTR") {
                    eprintln!("R1487DECL\t{}\t{pointee}\t{peeled}", qualify(modpath, &t.ident.to_string())); // §E1 REACH
                }
                let v = if peeled { format!("{}{pointee}", crate::lang::REF_ALIAS_PEELED) } else { pointee };
                record_alias(aliases, qualify(modpath, &format!("{}{}", t.ident, crate::lang::REF_ALIAS_SUF)), v);
            }
            syn::Item::Type(t) if !is_non_nominal_type(&t.ty) => {
                if !include_tests && is_cfg_test(&t.attrs) {
                    continue;
                }
                let own_param = |p: &syn::Path| {
                    p.get_ident().is_some_and(|i| t.generics.type_params().any(|tp| tp.ident == *i))
                };
                if let syn::Type::Path(p) = &*t.ty {
                    if p.qself.is_none() && !own_param(&p.path) {
                        if !t.generics.params.is_empty() && candor_report::env::trace("CANDOR_R1025_INSTR") {
                            eprintln!("R1025ALIAS\t{}", t.ident); // §E1 REACH COUNTER, CHANGED branch only
                        }
                        let mut written = path_to_string(&p.path);
                        // SOUNDNESS R181 (the double alias) — `type DoubleAlias = ModAlias;` inside
                        // `mod am` names `am::ModAlias`, and a bare one-segment target was recorded bare,
                        // so the chain stopped at a name nothing else binds. When THIS module declares
                        // the target, record it crate-rooted: the alias seed then re-resolves it through
                        // `crate::am::ModAlias` exactly like an explicitly written `crate::` path.
                        if !written.contains("::")
                            && !modpath.is_empty()
                            && crate::lang::module_declares(uses, &written) == Some(true)
                        {
                            written = format!("crate::{modpath}::{written}");
                        }
                        if written != "Self" {
                            record_alias(aliases, qualify(modpath, &t.ident.to_string()), expand(&written, uses));
                        }
                        // SOUNDNESS R978 — `type HouseKeeperArc = Arc<Housekeeper>;` was recorded as the bare
                        // WRAPPER (`path_to_string` drops the generic argument), so a receiver typed through
                        // the alias — a parameter, a field, an `if let Some(hk) = &self.housekeeper` binder —
                        // typed to `std::sync::Arc`, and `hk.run_pending_tasks()` was SILENTLY DROPPED: the
                        // same call through the written `Arc<Housekeeper>` peels to the pointee and charges.
                        // The POINTEE is recorded under a TYPE-ONLY key beside the alias (see
                        // `lang::DEREF_ALIAS_SUF`), so `type_path` can peel it the way it peels the written
                        // wrapper, while a PATH call (`HouseKeeperArc::new(..)`, which is `Arc::new`) keeps
                        // resolving to the wrapper exactly as before.
                        if let Some(inner) = crate::lang::deref_wrapper_arg(&p.path).filter(|i| {
                            !matches!(i, syn::Type::Path(ip) if ip.qself.is_none() && own_param(&ip.path))
                        }) {
                            if let Some(pointee) = crate::lang::type_path(inner, uses) {
                                record_alias(
                                    aliases,
                                    qualify(modpath, &format!("{}{}", t.ident, crate::lang::DEREF_ALIAS_SUF)),
                                    pointee,
                                );
                            }
                        }
                    }
                }
            }
            // R99 (3): `const W: fn(&str) -> R = writer;` / the `static` twin. Gated on BOTH a callable
            // declared type and a bare-path initializer, which is what keeps it narrow: the initializer of
            // a callable-typed const can only name a function item. Same residual as (2) — a TYPE of the
            // same spelling could coexist and would now expand through this entry — and the same reason
            // for accepting it: a `use std::fs::write as W;` is already recorded identically.
            syn::Item::Const(_) | syn::Item::Static(_) => {
                let (attrs, ident, ty, expr) = match it {
                    syn::Item::Const(c) => (&c.attrs, &c.ident, &c.ty, &c.expr),
                    syn::Item::Static(s) => (&s.attrs, &s.ident, &s.ty, &s.expr),
                    _ => unreachable!(),
                };
                if !include_tests && is_cfg_test(attrs) {
                    continue;
                }
                if is_callable_type(ty, &no_bounds, &std::collections::HashSet::new()) {
                    if let syn::Expr::Path(p) = &**expr {
                        if p.qself.is_none() {
                            let written = path_to_string(&p.path);
                            record_alias(aliases, qualify(modpath, &ident.to_string()), expand(&written, uses));
                        }
                    }
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    let name = m.ident.to_string();
                    let sub =
                        if modpath.is_empty() { name.clone() } else { format!("{modpath}::{name}") };
                    // The inline module's OWN `use` map — the same shadowing rule `collect_decls` and
                    // `scan_items` apply, so a submodule that declares its own `Command` is not typed
                    // through the enclosing file's import.
                    let mut subuses = submodule_uses(uses, inner, include_tests);
                    reseed_child_scope(uses, &sub, inner, include_tests, &mut subuses);
                    collect_reexports(inner, &sub, &dir.join(&name), include_tests, &subuses, out, aliases);
                }
            }
            _ => {}
        }
    }
}

/// EXACT-FIRST (Track A step 2) — every name a `use` item binds in each module of this file (`{module}::{name}`, `*`
/// for a glob), whatever its visibility and whatever `#[cfg]` it carries, inline modules included. Rust lets one module
/// bind a name by `use` in one configuration and DECLARE it in another (`#[cfg(unix)] pub use crate::a::R;` beside
/// `#[cfg(not(unix))] pub struct R;`), and this scanner reads both: there the declared unit's qual `m::R` is the
/// program's `m::R` in ONE configuration only, so an exact pick on it may choose the dead arm. `scan` refuses the pick
/// for any held qual whose module binds its name (or a glob) here. A `use` inside a fn body binds in that block, not
/// the module, and is not recorded.
/// EXACT-FIRST — the `use_bound` entry prefix marking a MODULE (not a name) whose `mod` item carries a `#[path]`.
pub(crate) const UNSETTLED_MOD_MARK: &str = "\u{6}pathmod\u{6}";

/// EXACT-FIRST — the `use_bound` entry prefix marking the SOURCE (crate-relative item or module path) of one arm of a
/// `#[cfg]`-duplicated `use` binding.
pub(crate) const ARM_SRC_MARK: &str = "\u{6}armsrc\u{6}";

/// The crate-relative path a `use` leaf names (`crate::`/`self::`/`super::` resolved against `modpath`); a path with no
/// such head is taken as written (a local module in edition 2015 spelling, or another crate — never a crate qual).
fn use_source_qual(segs: &[String], name: &str, modpath: &str) -> String {
    let mut base: Vec<String> = Vec::new();
    let mut rest = segs;
    match segs.first().map(String::as_str) {
        Some("crate") => rest = &segs[1..],
        Some("self") => {
            base.extend(modpath.split("::").filter(|x| !x.is_empty()).map(String::from));
            rest = &segs[1..];
        }
        Some("super") => {
            base.extend(modpath.split("::").filter(|x| !x.is_empty()).map(String::from));
            while rest.first().map(String::as_str) == Some("super") {
                base.pop();
                rest = &rest[1..];
            }
        }
        _ => {}
    }
    base.extend(rest.iter().cloned());
    if name != "*" {
        base.push(name.to_string());
    }
    base.join("::")
}

/// EXACT-FIRST — the `use_bound` entry prefix marking a NAME the module both DECLARES and binds by `use` (or under a
/// glob), keyed by the declared name and by every `use` source name bound as it (`use a::R as A1` beside `struct A1`
/// records `A1` and `R`). Written IN such a module, a name's `use`-map answer is one configuration's (EXECUTED:
/// `fx/adv/b7_*`, the typer held the dead `use` arm while the declared, effectful arm ran).
pub(crate) const CONTESTED_NAME_MARK: &str = "\u{6}contested\u{6}";

/// SOUNDNESS R1484 — the `mod_places` entry recorded for a file that holds an item-position macro whose text could
/// declare a module (`mod` / `path =` tokens): a placement this walk cannot see may exist, so no placement count in
/// the crate is trusted (`scan.rs` refuses every cross-arm narrowing when it is present).
pub(crate) const HIDDEN_MOD_PLACE: &str = "\u{6}hidden-mod\u{6}";

/// SOUNDNESS R1484 — every module path a `mod` item in this file PLACES a body at, paired with the item's own
/// declared path (`{modpath}::{name}`). An item with `#[path]` / `#[cfg_attr(_, path = ..)]` places each named file
/// (as `mod_targets` resolves it); an item with no PLAIN `#[path]` also places its default `{modpath}::{name}`, since a
/// `cfg_attr` path may not apply. Inline modules recurse. `scan.rs` reads the crate-wide union to prove that a caller
/// sits in exactly one compiled position, which is what licenses resolving `crate::<m>::..` written inside an arm of
/// `m` to that arm alone.
/// I1 (Fable re-check 2: the text the scan never parses) — every OUT-OF-LINE `mod NAME;` as the module path its file would
/// carry (`#[path]` read as `collect_mod_places` reads it). The merge compares these with the files the scan read: a
/// declared module with no file (generated, or under a path the walk does not reach) is text that can add an `impl`.
pub(crate) fn collect_outline_mods(items: &[syn::Item], modpath: &str, dir: &Path, include_tests: bool, out: &mut Vec<String>) {
    for it in items {
        if let syn::Item::Mod(md) = it {
            if !include_tests && is_cfg_test(&md.attrs) {
                continue;
            }
            let name = md.ident.to_string();
            let own = qualify(modpath, &name);
            match &md.content {
                Some((_, inner)) => collect_outline_mods(inner, &own, &dir.join(&name), include_tests, out),
                None => {
                    let paths = mod_path_attrs(&md.attrs);
                    if paths.is_empty() {
                        out.push(own);
                    } else {
                        for p in paths {
                            out.push(module_path(&normalize_rel(&dir.join(p))));
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn collect_mod_places(
    items: &[syn::Item],
    modpath: &str,
    dir: &Path,
    include_tests: bool,
    out: &mut Vec<(String, String)>,
) {
    for it in items {
        match it {
            syn::Item::Mod(md) => {
                if !include_tests && is_cfg_test(&md.attrs) {
                    continue;
                }
                let name = md.ident.to_string();
                let own = qualify(modpath, &name);
                let plain_path = md.attrs.iter().any(|a| a.path().is_ident("path"));
                for p in mod_path_attrs(&md.attrs) {
                    out.push((module_path(&normalize_rel(&dir.join(p))), own.clone()));
                }
                if !plain_path {
                    out.push((own.clone(), own.clone()));
                }
                if let Some((_, inner)) = &md.content {
                    collect_mod_places(inner, &own, &dir.join(&name), include_tests, out);
                }
            }
            // A `macro_rules!` DEFINITION places nothing (its invocation is its own item); any other item-position macro
            // whose tokens hold a `mod NAME;` / `mod NAME { .. }` item or a `path = ".."` attribute, or an `include!`,
            // may place a module this walk does not see.
            syn::Item::Macro(m)
                if m.ident.is_none()
                    && (m.mac.path.is_ident("include") || tokens_may_place_mod(m.mac.tokens.clone())) =>
            {
                out.push((HIDDEN_MOD_PLACE.to_string(), modpath.to_string()));
            }
            _ => {}
        }
    }
}

/// SOUNDNESS R1484 — whether a macro's tokens hold a `mod NAME;` / `mod NAME { .. }` item or a `path = "…"` attribute, at
/// any depth. Token-level, so a `path` PARAMETER or a `mod` inside a string does not count.
fn tokens_may_place_mod(ts: proc_macro2::TokenStream) -> bool {
    use proc_macro2::{Delimiter, TokenTree};
    let toks: Vec<TokenTree> = ts.into_iter().collect();
    for (i, t) in toks.iter().enumerate() {
        match t {
            TokenTree::Group(g) => {
                if tokens_may_place_mod(g.stream()) {
                    return true;
                }
            }
            TokenTree::Ident(id) if id == "mod" => {
                if let (Some(TokenTree::Ident(_)), Some(next)) = (toks.get(i + 1), toks.get(i + 2)) {
                    match next {
                        TokenTree::Punct(p) if p.as_char() == ';' => return true,
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => return true,
                        _ => {}
                    }
                }
            }
            TokenTree::Ident(id) if id == "path" => {
                if let (Some(TokenTree::Punct(p)), Some(TokenTree::Literal(l))) = (toks.get(i + 1), toks.get(i + 2)) {
                    if p.as_char() == '=' && l.to_string().starts_with('"') {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

pub(crate) fn collect_use_bound(items: &[syn::Item], modpath: &str, dir: &Path, include_tests: bool, out: &mut Vec<String>) {
    let declared: std::collections::HashSet<String> = items
        .iter()
        .filter(|it| !matches!(it, syn::Item::Use(_) | syn::Item::Macro(_) | syn::Item::ExternCrate(_)))
        .filter_map(|it| declared_item_name(it, true))
        .collect();
    let mut has_glob = false;
    let mut bound: Vec<(String, String)> = Vec::new(); // (visible-as, source name)
    let mut arms: HashMap<String, Vec<String>> = HashMap::new(); // visible-as -> every source it is bound to
    for it in items {
        let syn::Item::Use(u) = it else { continue };
        if !include_tests && is_cfg_test(&u.attrs) {
            continue;
        }
        let mut leaves = Vec::new();
        use_leaves(&u.tree, Vec::new(), &mut leaves);
        for (segs, name, alias) in leaves {
            arms.entry(alias.clone()).or_default().push(use_source_qual(&segs, &name, modpath));
            if alias == "*" {
                has_glob = true;
            } else {
                bound.push((alias, name));
            }
        }
    }
    // A name (or glob) bound by `use` more than once in one module is a `#[cfg]` arm set (it does not compile
    // otherwise). The typer answers it with ONE arm, so every arm's SOURCE is marked: a held qual under one names a
    // single configuration (EXECUTED: `fx/adv/j_modalias_lf`, `pub use crate::fs_m as imp;` beside a dead
    // `pub use crate::pure_m as imp;` held `pure_m::R`; pathfinder_simd's `pub use crate::x86 as default;`).
    for srcs in arms.values().filter(|v| v.len() >= 2) {
        for src in srcs {
            out.push(format!("{ARM_SRC_MARK}{src}"));
        }
    }
    for d in &declared {
        let named: Vec<&(String, String)> = bound.iter().filter(|(a, _)| a == d).collect();
        if has_glob || !named.is_empty() {
            out.push(format!("{CONTESTED_NAME_MARK}{}", qualify(modpath, d)));
            for (_, src) in named {
                out.push(format!("{CONTESTED_NAME_MARK}{}", qualify(modpath, src)));
            }
        }
    }
    for it in items {
        match it {
            syn::Item::Use(u) => {
                if !include_tests && is_cfg_test(&u.attrs) {
                    continue;
                }
                let mut leaves = Vec::new();
                use_leaves(&u.tree, Vec::new(), &mut leaves);
                for (_segs, _name, alias) in leaves {
                    out.push(qualify(modpath, &alias));
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                // A `mod NAME` placed by `#[path]` / `#[cfg_attr(.., path = ..)]`: this scanner places that file where
                // it SITS, so units under it do not carry the module's own name, and a cfg twin declared WITHOUT the
                // attribute then owns that name alone (`fx/adv/c6_path_nat_rev`, executed: the naturally placed twin
                // is the dead arm). Recorded as the whole module, not per name. `mod_targets` keeps one entry per
                // name and so cannot be asked (it keeps the LAST `mod` item of a twin pair).
                // The FILE's placement is marked too: a `super::`/`self::` written inside it is resolved against where
                // the file sits, not against the module tree rustc builds (`fx/adv/c8_redir_super`, executed).
                let pattrs = mod_path_attrs(&m.attrs);
                if !pattrs.is_empty() {
                    out.push(format!("{UNSETTLED_MOD_MARK}{}", qualify(modpath, &m.ident.to_string())));
                    for p in pattrs {
                        out.push(format!("{UNSETTLED_MOD_MARK}{}", module_path(&normalize_rel(&dir.join(p)))));
                    }
                }
                if let Some((_, inner)) = &m.content {
                    let name = m.ident.to_string();
                    collect_use_bound(inner, &qualify(modpath, &name), &dir.join(&name), include_tests, out);
                }
            }
            _ => {}
        }
    }
}

/// Whether a lazy-static synthetic unit will be EMITTED for `it` — a `static`/`const`/macro lazy with a
/// walkable thunk that is NOT `#[cfg(test)]`-gated (unless tests are included). The single source of
/// truth shared by `scan_items` (emits the unit) and `fn_locs` (emits its loc), so the two walks stay in
/// LOCKSTEP (the `debug_assert` count guard). Returns false for any non-lazy item.
pub(crate) fn lazy_unit_emitted(it: &syn::Item, include_tests: bool) -> bool {
    let attrs: &[syn::Attribute] = match it {
        syn::Item::Static(s) => &s.attrs,
        syn::Item::Const(c) => &c.attrs,
        syn::Item::Macro(m) => &m.attrs,
        _ => return false,
    };
    if !include_tests && is_cfg_test(attrs) {
        return false;
    }
    lazy_static_unit(it).is_some()
}

/// Pop the next pre-resolved loc for an emitted fn, advancing the cursor. `locs` is produced by `fn_locs`
/// in the SAME walk order, so the indices line up exactly. A `debug_assert!` trips if they ever drift
/// (more fns emitted than locs precomputed); in release it falls back to the bare file path with the line
/// stripped — wrong-but-not-crashing — so the scan still produces a report rather than panicking.
pub(crate) fn next_loc(locs: &[String], loc_idx: &mut usize) -> String {
    debug_assert!(*loc_idx < locs.len(), "fn_locs/scan_items walk-order drift: more fns than locs");
    let l = locs.get(*loc_idx).cloned().unwrap_or_default();
    *loc_idx += 1;
    l
}

/// Resolve `file:line:col` for every fn `scan_items` will emit, in IDENTICAL walk order — the loc
/// counterpart to `scan_items`. It MUST be called on the thread that PARSED `items`: proc-macro2's
/// `span-locations` resolves a span's line/col against a THREAD-LOCAL source map populated at parse time,
/// so a span moved to another thread (our single-threaded Pass B) resolves to nothing. Pass B can't derive
/// loc; the parse closures call this and Pass B zips the result onto each FnInfo by position.
///
/// The fn-emitting structure here mirrors `scan_items` arm-for-arm (same `#[cfg(test)]` skips, same nested
/// `mod` recursion, same impl/trait-default coverage), so the i-th loc lines up with the i-th FnInfo. A
/// `debug_assert_eq!` in Pass B guards that the two counts agree (any future drift trips the 42 tests).
/// Line is proc-macro2's 1-based line; column is its 0-based column + 1 (1-based, matching the deep
/// engine's `build.rs:10:1` baselines). The span used is the whole item/method (its first token), not just
/// the ident, so a `pub fn foo` at column 0 reports col 1, not the column of `foo`.
pub(crate) fn fn_locs(items: &[syn::Item], file: &str, include_tests: bool, out: &mut Vec<String>) {
    fn_locs_labeled(items, file, file, include_tests, out)
}

/// `fn_locs` with the LABEL a loc is printed under separated from the `file` whose test-target predicate
/// governs the walk. They differ only for items SPLICED from an `include!` (SOUNDNESS R145): the span's
/// line is the included file's, so the label must be too — while the skip predicate stays the includer's,
/// because `scan_items` (which this walk must mirror in lockstep) only ever sees the includer's `rel`.
fn fn_locs_labeled(items: &[syn::Item], file: &str, label: &str, include_tests: bool, out: &mut Vec<String>) {
    use syn::spanned::Spanned;
    // R167 -- the SAME question `scan_items` is handed as `skip_test_fns`, answered by the SAME predicate
    // over the SAME `rel`: `file` here IS that `rel` (both call sites pass it) and the recursion below
    // keeps it, so a nested `mod` answers identically. These two walks are consumed in lockstep by
    // `next_loc`, so a skip in one that is missing in the other shifts every later `loc` -- which is why
    // the predicate is SHARED rather than re-derived from `modpath` on the other side.
    let skip_test_fns = !crate::lang::is_nonlib_target_file(file);
    let loc = |label: &str, sp: proc_macro2::Span| {
        let s = sp.start();
        format!("{label}:{}:{}", s.line, s.column + 1)
    };
    for it in items {
        // SOUNDNESS R1754 — in lockstep with `scan_items`: a macro-generated trait's body marker is the trait it carries.
        let decoded;
        let it = match crate::mbe::mbe_trait_body_of(it) {
            Some(t) => {
                decoded = syn::Item::Trait(t);
                &decoded
            }
            None => it,
        };
        let spliced = match it {
            syn::Item::Fn(f) => crate::lang::included_label(&f.attrs),
            syn::Item::Impl(i) => crate::lang::included_label(&i.attrs),
            syn::Item::Mod(m) => crate::lang::included_label(&m.attrs),
            syn::Item::Trait(t) => crate::lang::included_label(&t.attrs),
            syn::Item::Static(x) => crate::lang::included_label(&x.attrs),
            syn::Item::Const(x) => crate::lang::included_label(&x.attrs),
            syn::Item::Macro(x) => crate::lang::included_label(&x.attrs),
            _ => None,
        };
        let label = spliced.as_deref().unwrap_or(label);
        match it {
            syn::Item::Fn(f) => {
                // R167 — MUST mirror `scan_items`' `Item::Fn` arm exactly: these two walks are consumed
                // in lockstep (`next_loc`), so a skip here that is missing there shifts every later loc.
                if !include_tests
                    && (is_cfg_test(&f.attrs)
                        || (skip_test_fns && crate::lang::is_test_attr_fn(&f.attrs)))
                {
                    continue;
                }
                out.push(loc(label, f.span()));
            }
            syn::Item::Impl(im) => {
                if !include_tests && is_cfg_test(&im.attrs) {
                    continue;
                }
                for ii in &im.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        if !include_tests
                            && (is_cfg_test(&m.attrs)
                                || (skip_test_fns && crate::lang::is_test_attr_fn(&m.attrs)))
                        {
                            continue;
                        }
                        out.push(loc(label, m.span()));
                    }
                }
            }
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    fn_locs_labeled(inner, file, label, include_tests, out);
                }
            }
            // SOUNDNESS R894 — in lockstep with `scan_items`' ForeignMod arm.
            syn::Item::ForeignMod(fm) => {
                for f in published_foreign_fns(fm, include_tests) {
                    out.push(loc(label, f.span()));
                }
            }
            syn::Item::Trait(tr) => {
                if !include_tests && is_cfg_test(&tr.attrs) {
                    continue;
                }
                for ti in &tr.items {
                    if let syn::TraitItem::Fn(m) = ti {
                        if m.default.is_none() {
                            continue;
                        }
                        if !include_tests && is_cfg_test(&m.attrs) {
                            continue;
                        }
                        out.push(loc(label, m.span()));
                    }
                }
            }
            _ => {}
        }
        // Mirror the synthetic LAZY-INIT UNIT loc in lockstep with `scan_items` (same `lazy_unit_emitted`
        // predicate, same walk position). The unit's loc is the static item's own span.
        if lazy_unit_emitted(it, include_tests) {
            out.push(loc(label, it.span()));
        }
    }
}

/// EVERY ident this signature and body BIND, whether or not their type could be recovered — parameters,
/// `let`s, closure params, `for` patterns, match-arm bindings. `syn::Pat::Ident` is the one node all of
/// those funnel through, so a single walk over the signature's patterns plus the body collects them all.
///
/// Its ONLY consumer is the shadow test on the lazy-static / dep-provenance forcing sites, which must
/// answer "does this name refer to a LOCAL binding rather than the static?". The typed side-tables
/// answer that only for bindings whose type resolved — `let C = "aa";` is invisible to all of them —
/// so a `use`d static shadowed by an untypable `let` was charged to the local. Over-collecting here
/// (a match arm's `Pat::Ident` that is really a unit-struct pattern, a nested item's params) costs a
/// forcing edge; UNDER-collecting fabricates an effect on a provably-unrelated local, so the walk is
/// deliberately liberal.
pub(crate) fn bound_idents(sig: &syn::Signature, block: &syn::Block) -> std::collections::HashSet<String> {
    struct V(std::collections::HashSet<String>);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
            self.0.insert(node.ident.to_string());
            syn::visit::visit_pat_ident(self, node);
        }
    }
    use syn::visit::Visit;
    let mut v = V(std::collections::HashSet::new());
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            v.visit_pat(&pt.pat);
        }
    }
    v.visit_block(block);
    v.0
}

/// SOUNDNESS R810 — how this body can CHANGE a binding after its `let`, by name, body-wide.
///
/// `str_locals` records a binding's literal at its `let` and reads it back at every later use, so it
/// is only true if nothing in between replaced or edited the value. `let mut p = "/tmp/benign"; p = user;
/// fs::write(p, ..)` published `/tmp/benign` with no `incomplete`, and `allow Fs /tmp/benign` passed
/// while the program wrote to `user` (EXECUTED). The deep engine reads MIR and never had this problem.
///
/// Rust confines every way of changing a by-value binding to a `mut` one, and each is visible in the
/// body's text: an assignment or compound assignment to a place rooted at the name, a `&mut` borrow of
/// it (a callee may assign through it), or a method call on it (`push`, `push_str`, `set_file_name`
/// take `&mut self`). A macro's arguments are parsed as expressions and searched the same way, and
/// `write!`/`writeln!` count as a method call on their first argument. FLOW-INSENSITIVE ON PURPOSE: a
/// loop-carried reassignment comes lexically AFTER the use it changes, so "was it assigned before this
/// point" is the wrong question.
#[derive(Debug, Default, Clone)]
pub(crate) struct MutUses {
    /// Assigned, compound-assigned, or `&mut`-borrowed somewhere in the body.
    pub(crate) assigned: std::collections::HashSet<String>,
    /// The methods called with the bare name as the receiver.
    pub(crate) recv: std::collections::HashMap<String, std::collections::BTreeSet<String>>,
}

pub(crate) fn mut_uses(block: &syn::Block) -> MutUses {
    /// The binding a place expression is rooted at: `p`, `*p`, `p.f`, `p[i]`, `(p)`.
    fn root(e: &syn::Expr) -> Option<String> {
        match e {
            syn::Expr::Path(p) if p.qself.is_none() => p.path.get_ident().map(|i| i.to_string()),
            syn::Expr::Paren(p) => root(&p.expr),
            syn::Expr::Group(g) => root(&g.expr),
            syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => root(&u.expr),
            syn::Expr::Field(f) => root(&f.base),
            syn::Expr::Index(i) => root(&i.expr),
            _ => None,
        }
    }
    struct V(MutUses);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
            if let Some(n) = root(&node.left) {
                self.0.assigned.insert(n);
            }
            syn::visit::visit_expr_assign(self, node);
        }
        fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
            use syn::BinOp::*;
            if matches!(
                node.op,
                AddAssign(_) | SubAssign(_) | MulAssign(_) | DivAssign(_) | RemAssign(_) | BitXorAssign(_)
                    | BitAndAssign(_) | BitOrAssign(_) | ShlAssign(_) | ShrAssign(_)
            ) {
                if let Some(n) = root(&node.left) {
                    self.0.assigned.insert(n);
                }
            }
            syn::visit::visit_expr_binary(self, node);
        }
        fn visit_expr_reference(&mut self, node: &'ast syn::ExprReference) {
            if node.mutability.is_some() {
                if let Some(n) = root(&node.expr) {
                    self.0.assigned.insert(n);
                }
            }
            syn::visit::visit_expr_reference(self, node);
        }
        fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
            if let Some(n) = root(&node.receiver) {
                self.0.recv.entry(n).or_default().insert(node.method.to_string());
            }
            syn::visit::visit_expr_method_call(self, node);
        }
        fn visit_macro(&mut self, node: &'ast syn::Macro) {
            use syn::parse::Parser;
            let parsed = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                // `respan_call_site`, NEVER the raw tokens: this runs on the collector thread over a
                // body parsed on a rayon worker, and syn's parser JOINS spans against a thread-local
                // source map (`model::respan_call_site` says why). Measured here first-hand: without it
                // getrandom's `use_file` module vanished from the report on 16 of 20 runs under load.
                .parse2(crate::model::respan_call_site(node.tokens.clone()));
            if let Ok(args) = parsed {
                let leaf = node.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                if matches!(leaf.as_str(), "write" | "writeln") {
                    if let Some(n) = args.first().and_then(root) {
                        self.0.recv.entry(n).or_default().insert("write_fmt".to_string());
                    }
                }
                for a in &args {
                    self.visit_expr(a);
                }
            }
            syn::visit::visit_macro(self, node);
        }
    }
    use syn::visit::Visit;
    let mut v = V(MutUses::default());
    v.visit_block(block);
    v.0
}

/// R100 — the idents ONE pattern binds. Same `Pat::Ident` funnel as `bound_idents` above, narrowed to a
/// single pattern: `visit_local` needs the names THIS statement binds so it can walk the statement's own
/// RHS under the state that was live before the binding took effect.
pub(crate) fn pat_bound_idents(pat: &syn::Pat) -> Vec<String> {
    struct V(Vec<String>);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
            let n = node.ident.to_string();
            if !self.0.contains(&n) {
                self.0.push(n);
            }
            syn::visit::visit_pat_ident(self, node);
        }
    }
    use syn::visit::Visit;
    let mut v = V(Vec::new());
    v.visit_pat(pat);
    v.0
}

/// Seed a function's variable→type map from its parameters (`fn h(c: &reqwest::Client)`) and, for an
/// impl method, `self` → the impl type. These are the most reliable type facts available syntactically.
pub(crate) fn seed_vars(sig: &syn::Signature, self_ty: Option<&str>, uses: &HashMap<String, String>) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    if let Some(t) = self_ty {
        vars.insert("self".to_string(), t.to_string());
    }
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            if let syn::Pat::Ident(id) = &*pt.pat {
                if let Some(ty) = type_path(&pt.ty, uses) {
                    vars.insert(id.ident.to_string(), ty);
                }
            }
        }
    }
    vars
}

/// The collection counterpart of `seed_vars`: a param whose type is a COLLECTION (`xs: &[Sender]`,
/// `xs: Vec<Sender>`) seeds `name -> element type` so a `for c in xs` / `xs[0]` / `xs.iter().for_each`
/// inside the body resolves the element. ALSO binds the single-ident elements of a TUPLE param
/// (`fn f((s, _): (Sender, usize))` → `s: Sender` into `vars`) — a destructuring param pattern that
/// `seed_vars` (Ident-only) misses. Also records the per-position types of a TUPLE-typed param into
/// `tuple_of` (`fn f(pair: (Sender, usize))` → a later `let (s, _) = pair`). Returns
/// `(elem_of, tuple_of)`; tuple-DESTRUCTURED param bindings are merged into `vars`.
#[allow(clippy::type_complexity)] // an internal multi-index return — the four maps are each meaningful and named in the doc above; a tuple-of-aliases would obscure more than it clarifies
pub(crate) fn seed_elem_of(
    sig: &syn::Signature,
    vars: &mut HashMap<String, String>,
    uses: &HashMap<String, String>,
    // R177 — the CRATE-WIDE alias set here (Pass B), not the per-file one: a parameter is resolved
    // against the merged index, exactly as `seed_fn_typed_vars` already is.
    callable_aliases: &std::collections::HashSet<String>,
) -> (HashMap<String, String>, TupleElemIndex, HashMap<String, Vec<String>>, HashMap<String, Vec<Vec<String>>>) {
    let mut elem_of = HashMap::new();
    let mut tuple_of: TupleElemIndex = HashMap::new();
    let mut tuple_trait_of: HashMap<String, Vec<Vec<String>>> = HashMap::new();
    // Element DISPATCH leaves for a param that is a COLLECTION of trait objects — `for it in items {
    // it.go() }` dispatches via bounded CHA. Covers a CONCRETE-dyn element (`items: Vec<Box<dyn Doer>>` →
    // ["Doer"]) AND a GENERIC element bound by a trait (`fn f<T: Doer>(items: Vec<T>)` → ["Doer"], via the
    // fn's generic bounds — `trait_leaves` resolves the bare `T` through them).
    let mut elem_trait_of: HashMap<String, Vec<String>> = HashMap::new();
    let gbounds = generic_bounds_of(sig);
    for arg in &sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { continue };
        match &*pt.pat {
            syn::Pat::Ident(id) => {
                if let Some(e) = elem_type(&pt.ty, uses) {
                    elem_of.insert(id.ident.to_string(), e);
                }
                let leaves = elem_trait_leaves(&pt.ty, &gbounds, callable_aliases);
                if !leaves.is_empty() {
                    elem_trait_of.insert(id.ident.to_string(), leaves);
                }
                // `fn f(pair: (Sender, usize))` — record positions for a later `let (s, _) = pair`.
                if let Some(t) = tuple_types(&pt.ty, uses) {
                    tuple_of.insert(id.ident.to_string(), t);
                }
                // `fn f(pair: (Box<dyn Doer>, u32))` — a TRAIT-OBJECT tuple position, so a later
                // `let (d, _) = pair; d.go()` dispatches (R46 tuple; `tuple_types`/`type_path` can't hold a
                // `dyn` element).
                if let Some(t) = tuple_trait_leaves(&pt.ty, &gbounds) {
                    tuple_trait_of.insert(id.ident.to_string(), t);
                }
                // SOUNDNESS R1429 — `fn f(c: Option<(u64, &dyn PacketKey)>)`: the WRAPPED tuple's dispatch positions,
                // under `model::payload_tuple_key`, for a later `if let Some((n, k)) = c { k.encrypt(..) }`.
                let inner = crate::lang::unwrap_result_option(&pt.ty);
                if !std::ptr::eq(inner, &*pt.ty) {
                    if let Some(t) = tuple_trait_leaves(inner, &gbounds) {
                        tuple_trait_of.insert(crate::model::payload_tuple_key(&id.ident.to_string()), t);
                    }
                }
            }
            // `fn f((s, n): (Sender, usize))` — a tuple-destructured param.
            syn::Pat::Tuple(tup) => {
                if let syn::Type::Tuple(tty) = &*pt.ty {
                    for (pat_el, ty_el) in tup.elems.iter().zip(tty.elems.iter()) {
                        if let Some(name) = single_pat_ident(pat_el) {
                            if let Some(ty) = type_path(ty_el, uses) {
                                vars.insert(name.clone(), ty);
                            }
                            if let Some(e) = elem_type(ty_el, uses) {
                                elem_of.insert(name, e);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (elem_of, tuple_of, elem_trait_of, tuple_trait_of)
}

/// The dispatch-typed counterpart of `seed_vars`: params whose type is a trait bound rather than a
/// concrete path (`t: &dyn Store`, `s: impl Store`, `x: X` under `X: Store`) -> their bound leaves.
pub(crate) fn seed_trait_vars(sig: &syn::Signature) -> HashMap<String, Vec<String>> {
    seed_trait_vars_by(sig, trait_leaves)
}

/// SOUNDNESS R571 — the same seed, per parameter, through `mono_trait_leaves` instead: the leaves this
/// parameter spelled in a CALLER-MONOMORPHIZED position. `dyn_sig_trait_leaves` answers the erasure
/// question for the whole SIGNATURE at once (a set, no names in it), which is correct for what it gates
/// and is exactly why the imported-trait CHA could not tell `mono_ctl(t: &impl Handler)`'s receiver from
/// the `let b: &dyn Handler` three lines above it.
///
/// One loop, two leaf functions, so the mono map and `trait_vars` cannot disagree about which parameters
/// they have entries for.
pub(crate) fn seed_mono_trait_vars(sig: &syn::Signature) -> HashMap<String, Vec<String>> {
    seed_trait_vars_by(sig, crate::lang::mono_trait_leaves)
}

fn seed_trait_vars_by(
    sig: &syn::Signature,
    leaves_of: impl Fn(&syn::Type, &HashMap<String, Vec<String>>) -> Vec<String>,
) -> HashMap<String, Vec<String>> {
    let gb = generic_bounds_of(sig);
    let mut m = HashMap::new();
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(pt) = arg {
            if let syn::Pat::Ident(id) = &*pt.pat {
                let leaves = leaves_of(&pt.ty, &gb);
                if !leaves.is_empty() {
                    m.insert(id.ident.to_string(), leaves);
                }
            }
        }
    }
    m
}

/// SOUNDNESS R2063 — a unit decorated by an ATTRIBUTE MACRO (its own attribute, or its `impl`/trait block's: `#[pm::inject] fn
/// f() {}`, `#[async_trait] impl ..`, `#[tracing::instrument]`). The macro's output is what runs, and the scan reads the body as
/// written; a body-replacing macro read ABSENT over the replacement's effect (pmfx `p_attr_e`, EXECUTED). Disclosed on the unit.
fn r2063_attr_refusal(info: &mut FnInfo, own: &[syn::Attribute], block: &[syn::Attribute]) {
    if let Some(p) = crate::mbe::attr_macro_path(own).or_else(|| crate::mbe::attr_macro_path(block)) {
        if candor_report::env::trace("CANDOR_FH3_INSTR") {
            eprintln!("R2063UNIT\t{}\t{p}", info.qual); // §E1 REACH COUNTER, on the ADDED branch only
        }
        info.refusals.push(format!("macro:attribute macro `{}` may rewrite this body", p.replace("::", "_")));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fninfo(
    leaf: &str,
    qual: &str,
    // The enclosing MODULE path (not the type path): a bare static reference in this body names this
    // module's static, so the forcing edge is built from it.
    modpath: &str,
    loc: &str,
    sig: &syn::Signature,
    block: &syn::Block,
    self_ty: Option<&str>,
    // SOUNDNESS R549 — the ENCLOSING `impl` block's generics, so `impl<T: Buf> BufList<T>` is visible
    // to `bound_trait_leaves`. `sig` alone cannot see it, which is why the trait-name index missed the
    // commonest way a bound is written. `None` for a free fn or a trait-default body.
    impl_generics: Option<&syn::Generics>,
    // SOUNDNESS R1024 — the enclosing `impl`'s WRITTEN self type, so `self` is seeded by the same
    // authority a parameter of that type is (`seed_elem_of`). `None` for a free fn or a trait default.
    impl_self: Option<&syn::Type>,
    // SOUNDNESS R373 — threaded so the two BODY-LOCAL `use` sites can ask `use_item_applies` the
    // question every module-level site already asks. `collect_root_reexports` was once "the one site
    // of the five that could not even express the question"; these were the sixth and seventh, and
    // they could not either. Four call sites, all in this file, all of which already hold the flag.
    include_tests: bool,
    uses: &HashMap<String, String>,
    // R140 — collision alternatives for `uses`; see `lang::collect_use`.
    use_alts: &HashMap<String, Vec<String>>,
    fields: &FieldIndex,
    returns: &ReturnIndex,
    traits: TraitIndexes,
    elems: ElemIndexes,
    lazy_statics: &std::collections::HashSet<String>,
    const_strings: &HashMap<String, String>,
    local_macros: &HashMap<String, String>,
    drop_relevant: &std::collections::HashSet<String>,
) -> FnInfo {
    let _ = crate::collector::fd_prov_take(); // F3 — nothing from a previous body
    let sc_mark = crate::sidecar::notes_mark(); // STEP 0b — this body's site notes start here (a nested walk nests)
    let _ = crate::collector::r1657_take(); // SOUNDNESS R1652/R1657 — nor a previous body's refused field picks
    // SOUNDNESS R1652/R1657 — a generic parameter of this fn or its impl that shadows a nominal name the module declares is
    // the PARAMETER in this scope, so origin qualification (`lang::anchor_origin`) must not name the declaration for it.
    let gen_shadow = crate::lang::shadow_generics(uses, std::iter::once(&sig.generics).chain(impl_generics));
    let uses: &HashMap<String, String> = gen_shadow.as_ref().unwrap_or(uses);
    // Function-LOCAL `use` statements (`fn f() { use rustix::time::clock_settime; … }`) are body
    // STATEMENTS, not module items, so the module-level use map misses them — every call they import then
    // fails to resolve to its crate and is under-reported (found on coreutils `date`: its rustix clock
    // read is imported by a fn-local `use`). Merge them in. This walks the WHOLE body tree, so a `use`
    // buried in a NESTED block — an inner `{ }`, an `if`/`else`/`match` arm, a loop body — is captured too
    // (found on fd `src/main.rs`: `else { use std::process::{Command, Stdio}; Command::new(..).status() }`
    // read silent-pure because the nested `use` was never collected). Scope is treated conservatively — a
    // `use` anywhere in the fn makes the binding available for the whole fn body (over-approximation, the
    // same posture the syntactic backend takes for the module fallback); the point is the ORIGIN is no
    // longer LOST, so a std/covered call classifies as it would at module level and an external crate is
    // disclosed in the ledger exactly as a module-level `use` would disclose it. Never fabrication: it only
    // resolves a name to its already-declared origin — a genuinely-local pure call stays pure.
    let mut unread_hints = unread_hints(block, modpath);
    unread_hints.extend(r2139_glob_sites(block, modpath, local_macros, uses)); // SOUNDNESS R2139 — `?` entries, see there
    let mut local_uses = HashMap::new();
    // VEIN A — a body-local `use self::a::Tx` is relative to the fn's module, and `collect_use` can only
    // anchor it if the map it writes into says which module that is. Seeded for the walk and removed
    // after, so an otherwise-empty body map stays empty for the merge decisions below.
    let anchoring = uses.contains_key(crate::lang::MODPATH_KEY);
    if anchoring {
        crate::lang::seed_modpath(modpath, &mut local_uses);
        for k in [crate::lang::MODDECL_KEY, crate::lang::MODEXTERN_KEY] {
            if let Some(d) = uses.get(k) {
                local_uses.insert(k.to_string(), d.clone());
            }
        }
    }
    {
        let mut c = LocalUseCollector { out: &mut local_uses, include_tests, seen: Default::default() };
        c.visit_block(block);
    }
    if anchoring {
        local_uses.remove(crate::lang::MODPATH_KEY);
        local_uses.remove(crate::lang::MODDECL_KEY);
        local_uses.remove(crate::lang::MODEXTERN_KEY);
    }
    // VEIN A — a body's own globs ADD to its module's: both are in scope in the body, and the merge
    // below is `extend`, which would otherwise replace the module's list with the body's.
    if let (Some(body), Some(module)) =
        (local_uses.get(crate::lang::ALLGLOB_KEY).cloned(), uses.get(crate::lang::ALLGLOB_KEY))
    {
        local_uses.insert(crate::lang::ALLGLOB_KEY.to_string(), format!("{module}\u{1}{body}"));
    }
    // R106 — …and the mirror-image adjustment, which was missing entirely: a name the body DECLARES as
    // an item shadows whatever the file imported under it (`body_shadowed_uses`' doc has the measured
    // fabrication). Applied in the same place and the same way as the additive half, so a body's `use`
    // and a body's `struct` are answered by one map rather than by one map and an omission.
    let shadowed = body_declared_items(qual, block, local_macros);
    // SOUNDNESS R754 — the body's own FOREIGN declarations. See `body_declared_externs`.
    // Carried on the collector rather than written into the `use` map: the map conflates namespaces,
    // and a body that declares `extern { fn dlsym(..); }` beside `macro_rules! dlsym` (objc2's
    // `os_version/apple.rs`) must still expand `dlsym!(..)` from its own template. Measured: the map
    // spelling withdrew that body's `macro:unreadable macro_rules! template` reason.
    let externs = body_declared_externs(block, local_macros);
    if candor_report::env::trace("CANDOR_VEINE_INSTR") {
        for n in &externs {
            eprintln!("VEINE_BODYEXTERN\t{qual}\t{n}"); // §E1 REACH PROBE
        }
    }
    // R119 — THE SIGNATURE IS NOT IN THE BODY'S SCOPE, and the first cut of R106 shadowed it too. A
    // parameter's type resolves where the function is DECLARED, so a body-local item cannot rebind it:
    //
    //     pub fn f(c: &mut Cmd) -> bool { struct Cmd { n: u32 } … c.status()… }   // legal Rust
    //
    // is a genuine `Cmd = std::process::Command` receiver. With one map for both, `seed_vars` typed `c`
    // as the sentinel and the row vanished — EXECUTED ground truth is a spawned process, and the control
    // that differs only in the body item's NAME reported `["Exec"]`. So the sig keeps the OUTER map.
    // Body-level `use`s stay merged into it: that is the pre-existing additive over-approximation, which
    // can attribute a name to its origin but never take one away.
    if !shadowed.is_empty() && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
        // The A/B's hit counter for THIS half: a shadowed name that the signature also mentions is
        // exactly where the two maps now answer differently.
        for n in &shadowed {
            if sig_mentions(sig, n) {
                eprintln!("BODYSIG {qual} :: {n}");
            }
        }
    }
    // RESOLVER STEP 1 — the map of the scope the IMPL is written in, before the body's own `use`s and items are merged.
    let impl_scope_uses: &HashMap<String, String> = uses;
    let self_rebound = self_ty.is_some_and(|st| local_uses.contains_key(st) || shadowed.contains(st));
    let sig_merged: HashMap<String, String>;
    let sig_uses: &HashMap<String, String> = if local_uses.is_empty() {
        uses
    } else {
        let mut m = uses.clone();
        m.extend(local_uses.clone());
        sig_merged = m;
        &sig_merged
    };
    // SOUNDNESS R370 — `use_alts` MUST BE SCOPED BY THE SAME RULE `uses` IS, and it was not. R106
    // makes a body-declared item shadow a file-level import, and a body-level `use` rebind one; the
    // companion map bypassed both, so the union pushed a binding the body cannot reach as a real call
    // edge. Measured: a body declaring `struct Cmd` over a cfg-gated `Cmd` pair read `["Exec"]` on a
    // body that spawns nothing — while rustc emits `warning: unused import` for the very import being
    // charged. Removal, not rebinding: an alternative for a name the body has taken over is not an
    // alternative for anything, and `uses` still carries the sentinel that makes the shadowing visible.
    let alts_scoped: HashMap<String, Vec<String>>;
    let use_alts: &HashMap<String, Vec<String>> = if use_alts.is_empty()
        || (local_uses.is_empty() && shadowed.is_empty())
    {
        use_alts
    } else {
        let mut m = use_alts.clone();
        for n in shadowed.iter().chain(local_uses.keys()) {
            if m.remove(n).is_some() && candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                // Instrument the PRECONDITION, not just the output — the standing bar, and the same
                // switch the `BODYSHADOW` counter twenty lines down uses. A removal that hits no key
                // changes nothing, so only one that took an alternative away counts as this firing.
                eprintln!("ALTSHADOW {qual} :: {n}");
            }
        }
        alts_scoped = m;
        &alts_scoped
    };
    let merged: HashMap<String, String>;
    let uses: &HashMap<String, String> = if local_uses.is_empty() && shadowed.is_empty() {
        uses
    } else {
        let mut m = uses.clone();
        for n in &shadowed {
            // Instrument the PRECONDITION, not just the output (the standing bar): a REMOVAL that hits no
            // key changes nothing, so only a removal that actually took a binding away counts as this
            // branch having fired. `CANDOR_ALIAS_DEBUG` is the same switch scan.rs's R105 counter uses.
            if m.insert(n.clone(), format!("{ITEM_SENTINEL}{n}")).is_some()
                && candor_report::env::trace("CANDOR_ALIAS_DEBUG")
            {
                eprintln!("BODYSHADOW {qual} :: {n}");
            }
        }
        // A body-level `use` is itself a body declaration, so it wins over the removal above — that is
        // what `use` means, and it is the ADD direction, which cannot lose an effect.
        m.extend(local_uses);
        merged = m;
        &merged
    };
    // Dispatch-typing WINS where both could apply: `x: X` under `X: Store` also looks like a
    // concrete type `X` to `type_path` (and `Box<dyn Store>` looks like `Box`), which would shadow
    // the CHA route with a meaningless receiver type.
    // SOUNDNESS R1140 — a `where` predicate on a CONCRETE type (`where D: Add<T>`) does not make `D` generic;
    // every TYPING seed below reads the signature without it (`lang::strip_concrete_where`). The trait-name
    // index (`bound_trait_leaves`) keeps the written signature: it only ever adds a route.
    let sig_written = sig;
    let sig_stripped = crate::lang::strip_concrete_where(sig, impl_generics, impl_generics.is_none() && self_ty.is_some());
    let sig: &syn::Signature = sig_stripped.as_ref().unwrap_or(sig);
    let mut trait_vars = seed_trait_vars(sig);
    let fn_typed_vars = seed_fn_typed_vars(sig, elems.callable_aliases);
    let mut vars = seed_vars(sig, self_ty, sig_uses);
    // RESOLVER STEP 1 (SOUNDNESS R1771) — `self` IS THE IMPL'S TYPE, NAMED IN THE IMPL'S SCOPE. `self_ty` is the impl's written
    // leaf, and every later reader expands it through THIS BODY's map, where a body-local `use crate::other::Foo;` (or a
    // body-local `struct Foo`) rebinds that leaf: `self.run()` in `impl Foo { fn go(&self) { use crate::other::Foo; .. } }`
    // edged to `other::Foo::run`, and the caller was ABSENT over an executed write. Block scopes nest INSIDE the impl, so
    // they cannot rename its self type; where the body rebinds the leaf, `self` is spelled crate-rooted from the impl's
    // own scope (its binding there, or the declaration `anchor_origin` names), which no body binding can reach. A leaf the
    // body does not rebind is left exactly as it was.
    if let Some(st) = self_ty.filter(|t| !t.contains("::") && !step1_block_off()) {
        if self_rebound && vars.get("self").map(String::as_str) == Some(st) {
            let outer = crate::lang::expand(st, impl_scope_uses);
            let anchored = if outer != st {
                (!outer.contains(ALIAS_ALT_SEP)).then_some(outer)
            } else {
                crate::lang::anchor_origin(st, impl_scope_uses)
            };
            if let Some(a) = anchored {
                if candor_report::env::trace("CANDOR_STEP1_INSTR") {
                    eprintln!("STEP1SELF\t{qual}\t{st}\t{a}"); // §E1 REACH
                }
                vars.insert("self".to_string(), a);
            }
        }
    }
    // SOUNDNESS R1169 — in `impl Tr for dep::X`, `self` is the DEPENDENCY's `X`, as written. `self_ty` is the impl's
    // unit KEY (the leaf `X`, which is how this crate's units of that impl are filed), and typing `self` by it named a
    // crate-local `X` of the same leaf when there was one: hyper-util's `impl GracefulConnection for
    // hyper::server::conn::http1::Connection` read `self` as its own `server::conn::auto::Connection`, so
    // `hyper::…::Connection::graceful_shutdown(self)` and `self.graceful_shutdown()` edged to the LOCAL twin's body
    // (EXECUTED: rustagent-v057/fx/r1169 — the dependency's `Fs` ran, the local `Env` was charged and the `Fs` was not).
    // A written path rooted at a manifest dependency types `self` by that path; the units stay keyed as they were.
    // ONLY where the leaf collides with a crate-local struct (`fields` holds every local named / tuple struct): without a
    // twin the leaf names nothing local and the old typing stands. Retyping every `impl Tr for dep::X` moved `self.f.m()`
    // on a dependency's generic field from the untyped-receiver hedge to `[]` + `invisible` (tungstenite
    // `StreamOwned::set_nodelay`, measured on the first cut), which is the dependency-field route's own residual, not this row's.
    let twin = self_ty.is_some_and(|k| fields.contains_key(k.rsplit("::").next().unwrap_or(k)));
    if let Some(w) = impl_self.filter(|_| twin).and_then(|st| crate::lang::type_path(st, sig_uses)) {
        let root = w.split("::").next().unwrap_or("");
        if w.contains("::")
            && !w.contains(crate::decls::ALIAS_ALT_SEP)
            && sig_uses.get(crate::lang::DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == root))
            && vars.contains_key("self")
        {
            if candor_report::env::trace("CANDOR_R1169_INSTR") {
                eprintln!("R1169SELF\t{}\t{w}", self_ty.unwrap_or("")); // §E1 REACH COUNTER, on the ADDED branch only
            }
            vars.insert("self".to_string(), w);
        }
    }
    // SOUNDNESS R1641 — `self` in a NON-operator trait impl on a REFERENCE to a nominal type (`impl<'a, R: Read + Seek>
    // ReadRef<'a> for &'a ReadCache<R>`, object's `read_cache.rs`) had no type: `impl_type_name` answers only a path
    // self type, so the impl is keyed at the module level (R1034, deliberately unchanged here) and `self_ty` is `None`.
    // Every call through `self` in the body then formed no edge and no disclosure — `cache.read.seek(..)` over
    // `R: Read + Seek` read `[]`, so `StringTable::get`, which CHA does edge to this unit, read pure (EXECUTED,
    // rustagent-r1641/fx/rr: V1 and the concrete `RefCell<File>` V10 seek and read a real file, both ABSENT; the same
    // body under a by-value self type (V4) or as an inherent method (V5) reads `dispatch:Seek.seek`). R1131 already types
    // an OPERATOR impl's `self` as the referent; this does the same for every other trait, by the authority a parameter
    // `this: &'a ReadCache<R>` is typed by (`type_path`). Only the TYPING moves: the unit's key, `Self`, `self_ty`'s other
    // readers (drop params, return keys) are untouched. A referent that is the impl's own type parameter (R1208/R1292's
    // forwarder), a primitive and any referent that is not a crate-local struct are excluded, and so is an impl R1034 keys `&Name` (a free-fn collision): its `self` is typed by
    // that key, which `self.m()` needs to reach the impl's own sibling units (quick-xml's `&Deserializer`; a first cut that
    // retyped it REMOVED those rows with their `invisible: [serde]`). `CANDOR_R1641_OFF=1` restores the untyped `self`.
    if !candor_report::env::switch("CANDOR_R1641_OFF") && !vars.contains_key("self") {
        if let Some(syn::Type::Reference(r)) = impl_self {
            if let syn::Type::Path(p) = crate::lang::peel_ty_refs(&r.elem) {
                let leaf = p.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                let own = p.path.segments.len() == 1
                    && impl_generics.is_some_and(|g| g.type_params().any(|t| t.ident == leaf));
                if p.qself.is_none() && !own && !crate::model::PRIMITIVE_LEAVES.contains(&leaf.as_str()) && leaf != "str" {
                    // A CRATE-LOCAL struct only. A std or dependency referent (`impl MigrationSource for &'s Path {
                    // self.to_owned().resolve() }`, sqlx-core) is the method-probe question this crate's index cannot
                    // answer — typing `self` as `Path` dropped the `untyped receiver` hedge that named the right local
                    // candidate (`PathBuf::resolve`, which reads the filesystem) and the row went ABSENT (first-cut A/B).
                    let w = crate::lang::type_path(&r.elem, sig_uses).filter(|w| {
                        let root = w.split("::").next().unwrap_or("");
                        let foreign = w.contains("::")
                            && (matches!(root, "std" | "core" | "alloc")
                                || sig_uses.get(crate::lang::DEPS_KEY).is_some_and(|d| d.split('\u{1}').any(|n| n == root)));
                        fields.contains_key(leaf.as_str()) && !foreign
                    });
                    if let Some(w) = w {
                        if candor_report::env::trace("CANDOR_R1641_INSTR") {
                            eprintln!("R1641REFSELF\t{qual}\t{w}"); // §E1 REACH COUNTER, on the ADDED branch only
                        }
                        vars.insert("self".to_string(), w);
                    }
                }
            }
        }
    }
    // SOUNDNESS R1657 stage 1b — `self` typed by the impl's WRITTEN self type, qualified at its origin, where that is proven:
    // a bare name this module declares (`lang::anchor_origin`, through `type_path`, with its cfg-only and generic-shadow
    // refusals) or a path a `use`/written path roots at the crate (`use crate::a::H; impl Tr for H`). `self_ty` is the
    // impl's unit KEY (the bare leaf), and typing the VALUE by it left every value derived from `self` — `let st = *self;`,
    // `self.as_ref().get_ref()`, a closure capture — owned by a leaf that same-leaf twins share, so a field read through it
    // was refused (R1652's rustls `client::tls13::ExpectFinished::handle`, tokio-sync `oneshot::Receiver::poll`). Only the
    // VALUE moves: the unit key, `Self`, `self_leaf` and the drop/return readers keep `self_ty`. Untouched: a `self` an
    // earlier rule retyped (R1169, R1641), a trait default body (`impl_self` None), a self type that is an impl type
    // parameter, an alias, a cfg-arm `use` (`ALIAS_ALT_SEP`) or any written type whose leaf is not the unit key's
    // (`impl Tr for Box<X>` keys `Box`). Kill switch `CANDOR_R1657B_OFF` (and `CANDOR_R1657_OFF`, which stops the anchor).
    if !candor_report::env::switch("CANDOR_R1657B_OFF") {
        if let (Some(k), Some(st)) = (self_ty, impl_self) {
            let generic = impl_generics.is_some_and(|g| g.type_params().any(|t| t.ident == k))
                || sig.generics.type_params().any(|t| t.ident == k);
            // A self type whose written head a `#[cfg]`-duplicated `use` binds (`#[cfg(unix)] use crate::a::H;
            // #[cfg(not(unix))] use crate::b::H; impl Tr for H`) is one arm per configuration, and `uses` holds whichever
            // was written LAST: typing `self` by it read the non-unix arm's pure field on a unix build and the unit went
            // ABSENT over a write (EXECUTED, lane fixture `g1`). Such a `self` keeps its bare leaf, whose field reads refuse
            // and disclose as before (R369 unions a parameter's arms; a twin owner gets no union field read, so the bare
            // leaf's refusal is the answer).
            let multi_arm = match st {
                syn::Type::Path(tp) if tp.qself.is_none() => tp
                    .path
                    .segments
                    .first()
                    .is_some_and(|h| use_alts.get(&h.ident.to_string()).is_some_and(|a| a.len() >= 2)),
                _ => true,
            };
            if !generic && !multi_arm && !k.contains("::") && vars.get("self").map(String::as_str) == Some(k) {
                if let Some(w) = crate::lang::type_path(st, sig_uses) {
                    if crate::collector::exact_anchored_ty(&w).is_some() && w.rsplit("::").next() == Some(k) {
                        if candor_report::env::trace("CANDOR_R1657_INSTR") {
                            eprintln!("R1657SELF\t{qual}\t{w}"); // §E1 REACH COUNTER, on the ADDED branch only
                        }
                        vars.insert("self".to_string(), w);
                    }
                }
            }
        }
    }
    // SOUNDNESS (v052 audit, `fxglob`) — a parameter typed by a name only a GLOB import can supply (`use cdep3::*;
    // fn g(t: &Tool) { t.run() }`) was typed by the bare `Tool`, which names no local type, so `t.run()` and `a % b`
    // formed no edge and no disclosure: ABSENT unchained (no `invisible`) and chained alike, while the explicit
    // import charged. rustc's rule (`lang::glob_candidates`): with the module's declarations complete, no `use`
    // binding the name and exactly ONE glob in scope that is external, the name IS that glob's. Only that
    // EXCLUSIVE answer retypes the parameter; a written generic parameter of the fn or its impl is never a candidate.
    {
        let generic = |n: &str| {
            sig.generics.type_params().any(|t| t.ident == n)
                || impl_generics.is_some_and(|g| g.type_params().any(|t| t.ident == n))
        };
        for arg in &sig.inputs {
            let syn::FnArg::Typed(pt) = arg else { continue };
            let syn::Pat::Ident(id) = &*pt.pat else { continue };
            let n = id.ident.to_string();
            let Some(t) = vars.get(&n) else { continue };
            if t.contains("::") || t.contains(ITEM_SENTINEL) || generic(t) {
                continue;
            }
            if let Some((cands, true)) = crate::lang::glob_candidates(&[t.as_str()], sig_uses, &generic) {
                if let [c] = cands.as_slice() {
                    if candor_report::env::trace("CANDOR_V052GLOB_INSTR") {
                        eprintln!("V052GLOBTYPE\t{t}\t{c}"); // §E1 REACH COUNTER
                    }
                    vars.insert(n, c.clone());
                }
            }
        }
    }
    // SOUNDNESS R369 — A `#[cfg]`-DUPLICATED `use` ON THE TYPE ROUTE IS THE UNION OF ITS ARMS. Two
    // `use … as A1` items under opposite `#[cfg]`s bind one name; `uses` is single-valued, so a parameter
    // `x: &A1` was typed by whichever arm was WRITTEN LAST and `x.go()` charged that arm alone —
    // measured `['Net']` over the `Fs` arm a unix build compiles, `deny Fs` exit 0. The path route has
    // pushed every arm since R140 (`use_alts`), and a multi-arm type is already a shape the typed-call
    // route carries (`ALIAS_ALT_SEP`, adjudicated per arm in `scan.rs` — R105/R438), so the parameter is
    // typed with every arm rather than the last one.
    for arg in &sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { continue };
        let syn::Pat::Ident(id) = &*pt.pat else { continue };
        let name = id.ident.to_string();
        let Some(cur) = vars.get(&name).cloned() else { continue };
        let mut inner: &syn::Type = &pt.ty;
        while let syn::Type::Reference(r) = inner {
            inner = &r.elem;
        }
        let syn::Type::Path(tp) = inner else { continue };
        let Some(head) = tp.path.segments.first().map(|s| s.ident.to_string()) else { continue };
        let Some(arms) = use_alts.get(&head) else { continue };
        let mut tys: Vec<String> = Vec::new();
        for a in arms {
            let mut u2 = sig_uses.clone();
            u2.insert(head.clone(), a.clone());
            if let Some(t) = type_path(&pt.ty, &u2) {
                if !t.contains(ALIAS_ALT_SEP) && !tys.contains(&t) {
                    tys.push(t);
                }
            }
        }
        if tys.len() >= 2 && tys.contains(&cur) {
            tys.sort();
            vars.insert(name, tys.join(&ALIAS_ALT_SEP.to_string()));
        }
    }
    for k in trait_vars.keys() {
        vars.remove(k);
    }
    // A fn-typed param (`cb: Box<dyn Fn()>` reads as `Box` via type_path; `impl Fn` lands in trait_vars)
    // must not be treated as a concrete/dispatch receiver — `cb()` is an opaque-callback invocation, not
    // a method call on it. Drop it from both so the call-site `fn_typed_vars` check owns it.
    for k in &fn_typed_vars {
        vars.remove(k);
    }
    // Seed element types for COLLECTION params (`fn f(xs: &[Sender])` → `xs`'s element is `Sender`)
    // and bind single-ident elements of a TUPLE param (`fn f((s, _): (Sender, usize))` → `s`).
    #[allow(unused_mut)]
    let (mut elem_of, tuple_of, mut elem_trait_of, tuple_trait_of) = seed_elem_of(sig, &mut vars, sig_uses, elems.callable_aliases);
    // SOUNDNESS R1024 — `self` IS A PARAMETER OF THE IMPL'S SELF TYPE, and it was the one parameter not
    // seeded by `seed_elem_of`. `vars["self"]` is the bare leaf the impl's units are KEYED under
    // (`Option` for `impl Run for Option<L>`), which says nothing about what a binder over `self` yields:
    // `match self { Some(x) => x.go() }`, `if let Ok(x) = self`, `for x in self`, `self[0]` all bound an
    // untyped name and the edge to `L::go` never formed — executed, the impl's unit had no callees and
    // the trait's union row was published `[]`. A parameter `o: &Option<L>` written in the same body
    // already resolved, through `elem_type`; `self` now asks that same function of the type the impl
    // WROTE. `vars["self"]` is unchanged, so a method call ON `self` still keys the impl's own units.
    // The element TRAIT leaves likewise, under the impl's bounds (`impl<T: Doer> Doer for Vec<T>`).
    if let Some(st) = impl_self {
        if !elem_of.contains_key("self") {
            if let Some(e) = elem_type(st, sig_uses) {
                if candor_report::env::trace("CANDOR_R1024_INSTR") {
                    eprintln!("R1024SELF\t{qual}\t{e}"); // §E1 REACH COUNTER, on the CHANGED branch only
                }
                elem_of.insert("self".to_string(), e);
            }
        }
        if !elem_trait_of.contains_key("self") {
            let mut gb = generic_bounds_of(sig);
            if let Some(g) = impl_generics {
                for (k, v) in crate::lang::generic_bounds_of_generics(g) {
                    let e = gb.entry(k).or_default();
                    for l in v {
                        if !e.contains(&l) {
                            e.push(l);
                        }
                    }
                }
            }
            let leaves = elem_trait_leaves(st, &gb, elems.callable_aliases);
            if !leaves.is_empty() {
                if candor_report::env::trace("CANDOR_R1024_INSTR") {
                    eprintln!("R1024SELF\t{qual}\t{leaves:?}");
                }
                elem_trait_of.insert("self".to_string(), leaves);
            }
        }
    }
    // SOUNDNESS R1036 — `self` in an impl for a DEREF wrapper (`Box<X>`/`Arc<X>`/`Rc<X>`/`Pin<X>`): what
    // `**self` / `self.as_ref()` / `self.deref()` evaluate to is the POINTEE, and `vars["self"]` (the
    // wrapper leaf the impl's units are keyed under) cannot say so. `impl<T: Doer + ?Sized> Doer for Box<T> {
    // fn go(&self) { (**self).go() } }` — the forwarding impl every trait-object user writes — formed no edge,
    // and neither did `impl<T: Doer> Arcer for Arc<T> { self.as_ref().go() }` (executed, fxbox: both write).
    // A parameter `b: Box<L>` is typed `L` by `type_path`; the pointee is recorded under a name no
    // identifier can spell (`SELF_DEREF_VAR`), which the receiver resolvers read for exactly those forms.
    if let Some(syn::Type::Path(tp)) = impl_self {
        if let Some(seg) = tp.path.segments.last() {
            if matches!(seg.ident.to_string().as_str(), "Box" | "Arc" | "Rc" | "Pin") {
                if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
                    if let Some(inner) = ab.args.iter().find_map(|a| match a {
                        syn::GenericArgument::Type(t) => Some(t),
                        _ => None,
                    }) {
                        let mut gb = generic_bounds_of(sig);
                        if let Some(g) = impl_generics {
                            for (k, v) in crate::lang::generic_bounds_of_generics(g) {
                                gb.entry(k).or_default().extend(v);
                            }
                        }
                        let leaves = crate::lang::trait_leaves(inner, &gb);
                        if !leaves.is_empty() {
                            trait_vars.insert(crate::collector::SELF_DEREF_VAR.to_string(), leaves);
                        } else if let Some(t) = type_path(inner, sig_uses) {
                            vars.insert(crate::collector::SELF_DEREF_VAR.to_string(), t);
                        }
                        if candor_report::env::trace("CANDOR_R1036_INSTR") {
                            eprintln!("R1036SELFDEREF\t{qual}");
                        }
                    }
                }
            }
        }
    }
    // SOUNDNESS R1292 — `self` IN A BLANKET IMPL OVER A PARAMETER (`impl<U: ComInterface> TryIntoParam for &U`, windows'
    // `core/param.rs`) is a value of that parameter, so it dispatches over the parameter's bounds exactly as a parameter
    // `u: &U` does (`seed_trait_vars`). It was untyped: `self.cast()` formed no edge, the impl's unit read pure and the
    // published `TryIntoParam::try_into_param` union read `[]` over an FFI call. Only where `self` has no type of its
    // own and the self type IS (a reference to) a bounded generic of the impl or the method.
    // SOUNDNESS R1465 — …AND WHERE `self` IS TYPED AS THAT PARAMETER'S BARE NAME. `impl<T: Visitor> Expected for T` gives
    // `self` the type `T` (the impl's key), which names no type: `self.expecting(f)` went down the typed arm as
    // `T::expecting`, resolved to nothing, disclosed nothing, and serde's `Expected::fmt` — the body behind every
    // `invalid_type` message — read PURE over a `Visitor::expecting` that runs the caller's code (EXECUTED,
    // rustagent-r1246/fx/h3_blanket: `show(&dyn Expected)` reads pure, writes a file). The bound dispatch is added BESIDE
    // the name typing, which R1318's std-I/O hedge reads. `CANDOR_R1465_OFF=1` restores the skip.
    let self_is_param_name = |gb: &HashMap<String, Vec<String>>| {
        !candor_report::env::switch("CANDOR_R1465_OFF") && vars.get("self").is_some_and(|g| gb.contains_key(g))
    };
    if let Some(st) = impl_self {
        let gb0 = {
            let mut gb = generic_bounds_of(sig);
            if let Some(g) = impl_generics {
                for (k, v) in crate::lang::generic_bounds_of_generics(g) {
                    gb.entry(k).or_default().extend(v);
                }
            }
            gb
        };
        if (!vars.contains_key("self") || self_is_param_name(&gb0)) && !trait_vars.contains_key("self") {
            let mut gb = generic_bounds_of(sig);
            if let Some(g) = impl_generics {
                for (k, v) in crate::lang::generic_bounds_of_generics(g) {
                    gb.entry(k).or_default().extend(v);
                }
            }
            let mut t = st;
            while let syn::Type::Reference(r) = t {
                t = &r.elem;
            }
            let is_param = matches!(t, syn::Type::Path(p) if p.qself.is_none()
                && p.path.get_ident().is_some_and(|i| gb.contains_key(&i.to_string())));
            if is_param && sig.receiver().is_some() {
                // The impl's OWN trait is left out: `impl<P: Policy> Policy for &mut P { fn m(&mut self) { (**self).m() } }`
                // re-dispatches the member the union already holds, and reading it here would trade that call's
                // existing disclosure for a closed-world CHA over a trait other crates implement.
                let own = uses.get(IMPL_TRAIT_KEY).cloned();
                let leaves: Vec<String> = crate::lang::trait_leaves(st, &gb)
                    .into_iter()
                    .filter(|l| own.as_deref() != Some(l.rsplit("::").next().unwrap_or(l)))
                    .collect();
                if !leaves.is_empty() {
                    if candor_report::env::trace("CANDOR_R1292_INSTR") {
                        eprintln!("R1292SELF\t{qual}\t{leaves:?}"); // §E1 REACH COUNTER
                    }
                    trait_vars.insert("self".to_string(), leaves);
                }
            }
        }
    }
    // SOUNDNESS R529c (residual) — A BODY'S OWN STRUCTS, WHERE THE CRATE-WIDE KEY IS CONTESTED. Pass A
    // joins a block-local struct's fields under `<body-item>H`, which is crate-wide; two bodies that each
    // declare `struct H` share that key and Pass A leaves it OUT, so `h.c.go()` in either typed nothing and
    // the caller read PURE over a write (EXECUTED, scratchpad `rustagent-v044/fxtwin`). The key is
    // contested only crate-wide: inside THIS body the name has one declaration, which is the one a
    // receiver typed `<body-item>H` here can mean (R106's shadow — nothing outside the body spells it). So
    // the body's own declarations are typed here, against the body's own `use` map, and overlay the
    // crate-wide index for this unit only. A name this body declares twice (two nested blocks, R119) is
    // still dropped by `block_local_field_index`. Only a key the crate-wide index LACKS is overlaid, so an
    // uncontested key keeps Pass A's answer and the common case clones nothing.
    let all_local_structs = crate::lang::collect_body_local_structs(block, include_tests);
    // SOUNDNESS R1068 — A NAME THIS BODY DECLARES IN TWO BLOCKS. Each declaration is in force in its own
    // block (and the blocks nested in it), which is exactly the scope R119 gives the body's `use` map; one
    // index for the whole unit cannot say which, so `block_local_field_index` used to drop the name and
    // `h.c.go()` in either block read ABSENT over a write (EXECUTED, scratchpad `rustagent-v044/fxtwinctl`
    // `twoblocks`). The ROOT block's declaration is the unit's default (the collector walks the root's
    // statements directly); every nested block that declares such a name gets its own index variant,
    // which the collector swaps in for that block (`CallCollector::block_field_variants`).
    let (local_structs, dup_scopes) = crate::lang::scope_duplicate_body_structs(block, &all_local_structs, include_tests);
    if candor_report::env::trace("CANDOR_R529_INSTR") {
        for (_, eff) in &dup_scopes {
            for it in eff {
                if let syn::Item::Struct(st) = it {
                    eprintln!("R1068SCOPE\t{qual}\t{}", st.ident); // §E1 REACH PROBE
                }
            }
        }
    }
    let overlaid: Option<(FieldIndex, FieldElemIndex)> = if local_structs.iter().any(|it| {
        matches!(it, syn::Item::Struct(st) if !fields.contains_key(&format!("{ITEM_SENTINEL}{}", st.ident)))
    }) {
        let (bf, be) = block_local_field_index(&local_structs, include_tests, uses, elems.callable_aliases);
        let add: Vec<(String, HashMap<String, String>)> =
            bf.into_iter().filter(|(k, _)| !fields.contains_key(k)).collect();
        if add.is_empty() {
            None
        } else {
            let mut f2 = fields.clone();
            let mut e2 = elems.field_elem.clone();
            for (k, m) in add {
                if candor_report::env::trace("CANDOR_R529_INSTR") {
                    eprintln!("R529CBODY\t{qual}\t{k}"); // §E1 REACH PROBE
                }
                if let Some(e) = be.get(&k) {
                    e2.insert(k.clone(), e.clone());
                }
                f2.insert(k, m);
            }
            Some((f2, e2))
        }
    } else {
        None
    };
    let (fields, field_elem_ix): (&FieldIndex, &FieldElemIndex) = match &overlaid {
        Some((f, e)) => (f, e),
        None => (fields, elems.field_elem),
    };
    // R1068 — one owned index pair per nested block that re-declares a duplicated name, built on top of the
    // unit's own (`fields`/`field_elem_ix` above). Owned here so the collector can borrow them for its walk.
    let own_names: HashMap<usize, Vec<String>> = dup_scopes.iter().map(|(p, _)| (*p, Vec::new())).collect();
    let own_names: HashMap<usize, Vec<String>> = crate::lang::block_own_struct_names(block, &own_names);
    let dup_variants: Vec<(usize, FieldIndex, FieldElemIndex, Vec<String>)> = dup_scopes
        .iter()
        .map(|(ptr, eff)| {
            let mut items: Vec<syn::Item> = local_structs.clone();
            let names: std::collections::HashSet<String> = eff
                .iter()
                .filter_map(|it| match it { syn::Item::Struct(st) => Some(st.ident.to_string()), _ => None })
                .collect();
            items.retain(|it| !matches!(it, syn::Item::Struct(st) if names.contains(&st.ident.to_string())));
            items.extend(eff.iter().cloned());
            let (bf, be) = block_local_field_index(&items, include_tests, uses, elems.callable_aliases);
            let mut f2 = fields.clone();
            let mut e2 = field_elem_ix.clone();
            for n in &names {
                let k = format!("{ITEM_SENTINEL}{n}");
                f2.remove(&k);
                e2.remove(&k);
                if let Some(m) = bf.get(&k) {
                    f2.insert(k.clone(), m.clone());
                }
                if let Some(m) = be.get(&k) {
                    e2.insert(k, m.clone());
                }
            }
            let own: Vec<String> = own_names.get(ptr).cloned().unwrap_or_default();
            (*ptr, f2, e2, own)
        })
        .collect();
    // SOUNDNESS R297/R195 — the assignment-drop rule's inputs. Parameters keep their DECLARED type only
    // while the body never re-binds the name (a shadowing `let`/pattern makes the name something else).
    let assign_drop = {
        // every name a pattern binds (with how often), the plain `let`s (SOUNDNESS R1207/R1208), and whether a nested fn
        // declares its own receiver
        #[derive(Default)]
        struct Bound {
            names: std::collections::HashSet<String>,
            count: HashMap<String, usize>,
            lets: HashMap<String, (Option<syn::Type>, Option<syn::Expr>)>,
            recv: bool,
            macro_idents: std::collections::HashSet<String>,
            tuple_payload: std::collections::HashSet<String>,
        }
        impl<'ast> syn::visit::Visit<'ast> for Bound {
            // lane rust-floor-hedges-3 ((B) cc `StderrForwarder::forward_available`) — every name a TUPLE nested in a std
            // `Some`/`Ok`/`Err` pattern binds (`if let Some((stderr, buffer)) = self.inner.as_mut()`): the hand typer binds no
            // tuple payload, so such a name is an untyped receiver (`CallCollector::fh3_tuple_payload_hedge`).
            fn visit_pat_tuple_struct(&mut self, n: &'ast syn::PatTupleStruct) {
                if n.path.segments.last().is_some_and(|s| matches!(s.ident.to_string().as_str(), "Some" | "Ok" | "Err")) {
                    struct Ids<'b>(&'b mut std::collections::HashSet<String>);
                    impl<'ast> syn::visit::Visit<'ast> for Ids<'_> {
                        fn visit_pat_ident(&mut self, i: &'ast syn::PatIdent) {
                            self.0.insert(i.ident.to_string());
                            syn::visit::visit_pat_ident(self, i);
                        }
                    }
                    for e in &n.elems {
                        let mut e = e;
                        while let syn::Pat::Reference(r) = e {
                            e = &r.pat;
                        }
                        if let syn::Pat::Tuple(t) = e {
                            syn::visit::Visit::visit_pat_tuple(&mut Ids(&mut self.tuple_payload), t);
                        }
                    }
                }
                syn::visit::visit_pat_tuple_struct(self, n);
            }
            fn visit_pat_ident(&mut self, n: &'ast syn::PatIdent) {
                self.names.insert(n.ident.to_string());
                *self.count.entry(n.ident.to_string()).or_default() += 1;
                syn::visit::visit_pat_ident(self, n);
            }
            // a macro may re-bind a name its tokens carry (`tokio::pin!(x)` shadows `x` as `Pin<&mut _>`): such a
            // name is not "bound once" as far as this visitor can see
            fn visit_macro(&mut self, m: &'ast syn::Macro) {
                fn idents(ts: proc_macro2::TokenStream, out: &mut std::collections::HashSet<String>) {
                    for t in ts {
                        match t {
                            proc_macro2::TokenTree::Ident(i) => { out.insert(i.to_string()); }
                            proc_macro2::TokenTree::Group(g) => idents(g.stream(), out),
                            _ => {}
                        }
                    }
                }
                idents(m.tokens.clone(), &mut self.macro_idents);
                syn::visit::visit_macro(self, m);
            }
            fn visit_receiver(&mut self, r: &'ast syn::Receiver) {
                self.recv = true;
                syn::visit::visit_receiver(self, r);
            }
            fn visit_local(&mut self, l: &'ast syn::Local) {
                let (pi, ty) = match &l.pat {
                    syn::Pat::Ident(pi) => (Some(pi), None),
                    syn::Pat::Type(pt) => match &*pt.pat {
                        syn::Pat::Ident(pi) => (Some(pi), Some((*pt.ty).clone())),
                        _ => (None, None),
                    },
                    _ => (None, None),
                };
                if let Some(pi) = pi.filter(|pi| pi.by_ref.is_none() && pi.subpat.is_none()) {
                    self.lets.insert(pi.ident.to_string(), (ty, l.init.as_ref().map(|i| (*i.expr).clone())));
                }
                syn::visit::visit_local(self, l);
            }
        }
        let mut b = Bound::default();
        syn::visit::Visit::visit_block(&mut b, block);
        let sig_names: std::collections::HashSet<String> = sig.inputs.iter().filter_map(|i| match i {
            syn::FnArg::Typed(pt) => crate::lang::single_pat_ident(&pt.pat),
            _ => None,
        }).collect();
        let let_inits: HashMap<String, (Option<syn::Type>, Option<syn::Expr>)> = std::mem::take(&mut b.lets)
            .into_iter()
            .filter(|(n, _)| b.count.get(n) == Some(&1) && !sig_names.contains(n) && !b.macro_idents.contains(n))
            .collect();
        let macro_idents = std::mem::take(&mut b.macro_idents);
        let tuple_payload = std::mem::take(&mut b.tuple_payload);
        let nested_self = b.recv;
        let mut params: HashMap<String, syn::Type> = HashMap::new();
        for input in &sig.inputs {
            match input {
                syn::FnArg::Receiver(r) => {
                    params.insert("self".to_string(), (*r.ty).clone());
                }
                syn::FnArg::Typed(pt) => {
                    if let Some(n) = crate::lang::single_pat_ident(&pt.pat) {
                        if !b.names.contains(&n) {
                            params.insert(n, (*pt.ty).clone());
                        }
                    }
                }
            }
        }
        let released = crate::lang::released_let_bindings_full(sig, block);
        crate::collector::AssignDrop {
            released_lets: released.0,
            released_tuple_lets: released.1,
            drop_types: elems.drop_types,
            local_consts: Default::default(),
            let_payload: Default::default(),
            exempt: crate::lang::assign_drop_exempt(block),
            params,
            field_borrows: elems.field_borrows,
            self_leaf: self_ty.map(|t| t.rsplit("::").next().unwrap_or(t).to_string()),
            twin_leaves: elems.twin_type_leaves,
            fields_q: elems.fields_q,
            let_inits,
            nested_self,
            macro_idents,
            tuple_payload,
        }
    };
    // SOUNDNESS R200 (caller half) — every name a parameter pattern binds: a call through one is a call
    // of a VALUE, never of a same-named unit fn item.
    let param_names: Vec<String> = {
        struct P(Vec<String>);
        impl<'x> syn::visit::Visit<'x> for P {
            fn visit_pat_ident(&mut self, i: &'x syn::PatIdent) {
                self.0.push(i.ident.to_string());
                syn::visit::visit_pat_ident(self, i);
            }
        }
        let mut p = P(Vec::new());
        for input in &sig.inputs {
            if let syn::FnArg::Typed(pt) = input {
                syn::visit::Visit::visit_pat(&mut p, &pt.pat);
            }
        }
        p.0
    };
    // SOUNDNESS R198 (collect arm) — a declared `Result`/`Option` return makes a tail `.collect()` short-circuit.
    let ret_short = matches!(&sig.output, syn::ReturnType::Type(_, t) if matches!(&**t,
        syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| matches!(s.ident.to_string().as_str(), "Result" | "Option")
            && matches!(s.arguments, syn::PathArguments::AngleBracketed(_)))));
    let future_impls: &[String] = traits.impls.get("Future").map(|v| v.as_slice()).unwrap_or(&[]);
    // SOUNDNESS R1122 — by-value parameters whose shared borrow cannot carry them out (`plain_owned_param`).
    let plain_params: Vec<String> = sig
        .inputs
        .iter()
        .filter_map(|i| match i {
            syn::FnArg::Typed(pt) if crate::lang::plain_owned_param(&pt.ty) => crate::lang::single_pat_ident(&pt.pat),
            _ => None,
        })
        .collect();
    let escapes = crate::lang::escaping_ctor_leaves(block, uses, fields, returns, local_macros, &param_names, ret_short,
        crate::lang::ret_type_drop_free(&sig.output, uses).then_some(future_impls), &plain_params);
    let mut c = CallCollector {
        modpath: modpath.to_string(),
        // R175 — borrowed; only a nested `impl`/`trait` in this body ever makes it owned.
        uses: std::borrow::Cow::Borrowed(uses),
        // R140 — the collision map for those same `use` items, so a cfg-duplicated alias can push
        // every arm as its own edge instead of being decided by source order.
        use_alts: use_alts.clone(),
        // R373 — so a body-local `use` can be judged by the same authority a module-level one is.
        include_tests,
        local_use_seen: Default::default(),
        vars,
        trait_vars,
        // The `dyn`-spelled (type-ERASED) subset of the same bounds — the imported-trait CHA (R4) fires
        // only on these, never on a caller-monomorphized generic bound / `impl Trait`.
        dyn_sig_traits: crate::lang::dyn_sig_trait_leaves(sig),
        dyn_local_traits: Default::default(),
        // R571 — …and the PER-NAME complement of the two sets above, which is what tells a
        // caller-monomorphized receiver apart from an erased one when the BODY contains both.
        mono_recv_traits: seed_mono_trait_vars(sig),
        recv_via: Default::default(),
        // SOUNDNESS R1657 (bound projection) — the WRITTEN signature's structured bounds (inline, `where`, the impl's, and
        // argument-position `impl Trait`) and the parameters holding a value of one of those generics.
        bp: crate::collector::bound_proj::BpState::new(sig_written, impl_generics),
        // The FULL bound map (not just its erased subset), for the one position Pass A cannot reach:
        // a LOCAL `let`'s type annotation.
        // SOUNDNESS R1140 — the WRITTEN signature here, not the stripped one: a path call through a concrete type
        // that a `where` predicate bounds by a trait with its OWN generic parameter (`<u8 as From<T>>::cast(x)`
        // under `where u8: From<T>`, the `cast` crate) dispatches on `T`, which a consumer can supply — its
        // `dispatchesOn` key is the ⟨0.39⟩ join, and the stripped map dropped it (measured: 14 `cast` rows).
        generic_bounds: crate::lang::generic_bounds_of(sig_written),
        // R570/R776 — the impl block's generics, read only by the trait-member path router.
        // SOUNDNESS R1279 — plus the bounds a `where` clause puts on an associated-type PROJECTION of a parameter
        // (`T::Archived: Deserialize<T, D>`), keyed by the projection's path (`T::Archived`), from the impl's and the
        // signature's own clauses: the type a payload has when the impl's self type is `ArchivedResult<T::Archived, ..>`.
        impl_generic_bounds: {
            let mut m = impl_generics.map(crate::lang::generic_bounds_of_generics).unwrap_or_default();
            for g in impl_generics.into_iter().chain(std::iter::once(&sig.generics)) {
                for (k, v) in crate::lang::projection_bounds_of_generics(g) {
                    let e = m.entry(k).or_default();
                    for l in v {
                        if !e.contains(&l) {
                            e.push(l);
                        }
                    }
                }
            }
            m
        },
        // R576(a)/R629 — a trait DEFAULT body is the one `fninfo` call with a self type and no impl
        // block (see the three call sites in `scan_items`), so this is exactly that case.
        trait_self: if impl_generics.is_none() { self_ty.map(str::to_string) } else { None },
        impl_members: traits.impl_members,
        impl_owners: traits.owners,
        mbe_traits: traits.mbe_traits,
        // The crate-qualified spelling of any bound written in full (`&dyn deplib::Handler`) — R6.
        trait_quals: crate::lang::sig_trait_quals(sig),
        bound_trait_leaves: {
            let mut v = std::collections::HashSet::new();
            crate::lang::bound_trait_leaves(&sig_written.generics, &mut v);
            if let Some(g) = impl_generics {
                crate::lang::bound_trait_leaves(g, &mut v);
            }
            // SOUNDNESS R1711 (c) — …and the associated type a bounded generic is PROJECTED to in the signature (`D::Error`
            // in `fn f<D: Deserializer>(..) -> Result<_, D::Error>`): `.map_err(serde_core::de::Error::custom)` there names
            // the trait member whose `Self` is that projection, which the caller chooses; with neither a bound nor an
            // implementor naming `Error`, no key was minted and a consumer's `Error::custom` read pure (EXECUTED).
            crate::lang::projection_assoc_leaves(sig_written, impl_generics, &mut v);
            v
        },
        trait_quals_by_param: {
            let mut m = crate::lang::sig_trait_quals_by_param(sig);
            // RESOLVER STEP 1 (SOUNDNESS R1727) — a bound written through a CRATE-LOCAL path is resolved in this scope.
            crate::lang::merge_local_bound_quals(sig, sig_uses, &mut m);
            m
        },
        // SOUNDNESS R577 — the crate-wide fallback for the three declaration sites that record only a
        // bare leaf (a FIELD, a RETURN, and a closure parameter in a scope that shadows nothing).
        written_trait_quals: traits.written_quals,
        fields,
        trait_fields: traits.fields,
        unbound_gen_fields: traits.unbound_gen_fields,
        dyn_trait_fields: traits.dyn_fields,
        trait_impls: traits.impls,
        local_traits: traits.decls,
        foreign_impls: traits.foreign_impls,
        returns,
        // Crate-wide: does any factory return a DISPATCH-typed value? Cheap `any` — keeps the
        // `resolve_recv_traits` hot-path guard closed on the overwhelming majority of crates.
        //
        // SOUNDNESS R540b — IT ASKED `ret_dyn_leaves`, AND THE ARMS IT GATES ASK
        // `ret_dispatch_leaves`, WHICH IS FOUR SENTINELS. `<elemdyn>` (a factory returning a
        // COLLECTION of trait objects), `<tupledyn>` and `RET_FN_TYPED` were all invisible to this
        // `any`, so a crate whose only dispatch source was such a factory failed the guard and every
        // receiver-position reach through it read ABSENT. MEASURED with one variable, an unused
        // parameter, in a crate with no other dyn anything:
        //
        //     pub fn mk() -> Vec<Box<dyn Sink>> { vec![Box::new(Real)] }
        //     pub fn idx_of_factory()                    { mk()[0].emit() }   -> ABSENT
        //     pub fn idx_with_dynvar(a: &dyn Sink)       { let _ = a; mk()[0].emit() }  -> ['Exec']
        //
        // R540 widened this guard from three tables to six and MISSED THIS ONE, which is §9 exactly:
        // the audit drew its boundary around its own trigger (a dyn COLLECTION reached by name) and
        // did not ask what else the gated arms read. The answer was in the arms' own source and took
        // one `grep` for `self\.` to produce.
        // SOUNDNESS R1541 / I1 — a WITHDRAWN generic-return marker is a dispatch source too: `r1609_caller_generic_bounds`
        // reads it (with `generic_bounds`) in the `Call` arm this flag gates (`resolve_recv_traits_walk`'s guard).
        has_dyn_return: returns.values().any(|t| crate::collector::ret_dispatch_leaves(t).is_some())
            || returns.keys().any(|k| k.starts_with("<retgenw>")),
        field_elem: field_elem_ix,
        field_elem_trait: elems.field_elem_trait,
        enum_variants: elems.enum_variants,
        enum_variant_traits: elems.enum_variant_traits,
        ambiguous_enum_leaves: elems.ambiguous_enum_leaves,
        callable_statics: elems.callable_statics,
        static_types: elems.static_types,
        callable_aliases: elems.callable_aliases,
        ambiguous_return_leaves: elems.ambiguous_return_leaves,
        macro_twins: elems.macro_twins,
        ambiguous_type_leaves: elems.ambiguous_type_leaves,
        veinb_off: std::cell::Cell::new(false),
        veinb_typed: HashMap::new(), std_made_vars: Default::default(), shape_vars: HashMap::new(), peeled_vars: Default::default(), err_of: HashMap::new(),
        elem_of,
        elem_trait_of,
        tuple_of,
        tuple_trait_of,
        calls: Vec::new(),
        body_externs: externs,
        closure_vars: std::collections::HashSet::new(),
        fn_typed_vars,
        // Empty at entry: filled as `let`s are visited (DEP-RECEIVER-TYPING-DESIGN.md half 1).
        dep_bound_vars: HashMap::new(),
        ctor_bound: HashMap::new(),
        fn_alias: std::collections::HashMap::new(),
        lazy_statics,
        forced_lazies: std::collections::HashSet::new(),
        unresolved: false,
        refusals: std::collections::BTreeSet::new(),
        late_refusals: Default::default(),
        err_ret_leaf: result_err_leaf(&sig.output, uses),
        const_strings,
        str_locals: std::collections::HashMap::new(),
        local_macros,
        // SOUNDNESS R142 — empty at entry and grown as the walk meets each body-local `macro_rules!`.
        body_macros: HashMap::new(),
        macro_expanding: std::collections::HashSet::new(),
        // Empty at entry: filled as body-level `use` items are visited (`visit_item_use`).
        local_uses: std::collections::HashMap::new(),
        bound_names: bound_idents(sig, block),
        // SOUNDNESS R810 — which `mut` bindings this body can change after their `let`.
        mut_uses: mut_uses(block),
        dispatch_sites: std::collections::BTreeSet::new(),
        dispatch_named: std::collections::BTreeSet::new(),
        r1748_named: None,
        r1748_err_ret: crate::collector::r1748_err_ret_callees(block),
        r1748_err_ty: crate::collector::r1748_sig_err(sig, impl_generics, uses),
        foreign_dispatch_sites: std::collections::BTreeSet::new(),
        unresolved_why: std::collections::BTreeSet::new(),
        drop_relevant,
        assign_drop,
        // Computed ONCE per body, before the walk, because the answer is a property of the whole
        // function (a value constructed on line 2 may escape through a `return` on line 40) and the
        // visitor sees each expression without its ancestors. (See `escapes`, hoisted above.)
        escaping_ctors: escapes.leaves,
        marked_ctors: std::collections::HashSet::new(),
        marked_cross_ctors: std::collections::HashSet::new(),
        opaque_ret: crate::lang::ret_mentions_opaque(&sig.output),
        ret_drops: Default::default(),
        in_pattern: false, scrut_args: None, scrut_err: None, err_closures: Default::default(),
        // SOUNDNESS R1280 — a generic fn with a non-Rust ABI (see the collector field).
        foreign_abi_generic: sig.abi.as_ref().is_some_and(|a| a.name.as_ref().is_none_or(|n| n.value() != "Rust"))
            && sig.generics.type_params().next().is_some(), untyped_methods: Default::default(), self_disp: Default::default(),
        // SOUNDNESS R1295 — see the collector field.
        io_wrapped: sig.inputs.iter().filter_map(|i| match i {
            syn::FnArg::Typed(pt) => {
                let n = crate::lang::single_pat_ident(&pt.pat)?;
                Some((n, crate::lang::wrapped_io_handle(&pt.ty, sig_uses)?))
            }
            _ => None,
        }).collect(),
        // SOUNDNESS R1286 — see the collector field.
        impl_trait_quals: impl_generics.map(crate::lang::generics_trait_quals).unwrap_or_default(),
        block_field_variants: dup_variants.iter().map(|(p, f, e, n)| (*p, (f, e, n.as_slice()))).collect(),
        r1608_stopped_vars: Default::default(),
    };
    // SOUNDNESS R1196 — a `Result` PARAMETER's error type (`CallCollector::err_of`), named by the signature; a generic
    // error type (the fn's or the enclosing impl's parameter) is the caller's choice and names nothing.
    {
        let generics = c.scope_generic_names();
        for input in &sig.inputs {
            if let syn::FnArg::Typed(pt) = input {
                if let Some(n) = crate::lang::single_pat_ident(&pt.pat) {
                    if let Some(e) = crate::lang::result_err_type(&pt.ty, uses, &generics) {
                        c.err_of.insert(n, e);
                    }
                }
            }
        }
    }
    // SOUNDNESS R1477 — a parameter DECLARED as a shared pointer (`a: Arc<R>`, `a: &Rc<R>`, `a: A2` over `type A2 =
    // Arc<R>`): seeded here and not only read off the signature at the call, because a body that re-binds the name
    // (`let a = a.clone();`) leaves `assign_drop.params` and must still find the outer `a` peeled.
    for input in &sig.inputs {
        if let syn::FnArg::Typed(pt) = input {
            if let Some(n) = crate::lang::single_pat_ident(&pt.pat) {
                if c.clone_peeled_decl(&pt.ty) {
                    c.peeled_vars.insert(n);
                }
            }
        }
    }
    // PARAMETER-OWNED DROP, marked before the walk: a by-value parameter of a drop-relevant type dies
    // in THIS scope, and no construction expression in this body says so. Same marker, same consumer —
    // the marker's meaning is "a value of this type is RELEASED here", of which construction is the
    // dominant but not the only cause.
    // SOUNDNESS R168 — through `note_owned_param_drop`, NOT `note_construction`: the leaf-keyed escape
    // gate answers a question about a CONSTRUCTION, and a by-value parameter is not constructed here.
    // Its own escape gate is the `&escapes.names` argument two lines up, which is value-keyed.
    for (leaf, spelled) in crate::lang::owned_drop_params(sig, self_ty, uses, &escapes.names, block) {
        c.note_owned_param_drop_spelled(leaf, spelled.as_deref()); // R1253 — the declared type picks a twin's `Drop`
    }
    // SOUNDNESS R1474 — a by-value parameter whose declared type is WRITTEN through a `#[cfg]`-duplicated name
    // (`fn show(_r: A1)` over `use a::R as A1` / `use b::Q as A1`): `uses` answers the arm written last, so the other
    // arm's `Drop` was never charged (EXECUTED `fx3/dropscope_param_ff`: `deny Fs` 0 over a file write). Each arm is
    // asked with the use map pinned to it — the same function, the same escape gate — and every marker it names is
    // added (a leaf already marked is deduplicated in `note_release_q`).
    // SOUNDNESS R1488 — and a name whose SEEDED alias value carries the arms (`#[cfg(unix)] type A1 = D; #[cfg(not(unix))]
    // type A1 = DQ;` — a `type` alias is a module alias, never a `use`, so `use_alts` does not list it and the joined value
    // in `uses` named no leaf at all: EXECUTED `fx2/drop_a1cfg_param`, the unix arm's `Drop` writes, `deny Fs` 0).
    let r1488 = !candor_report::env::switch("CANDOR_R1488_OFF");
    let seeded_arms = |h: &str| -> Option<Vec<String>> {
        let v = uses.get(h).filter(|v| r1488 && v.contains(ALIAS_ALT_SEP))?;
        Some(v.split(ALIAS_ALT_SEP).filter(|a| !a.is_empty()).map(String::from).collect())
    };
    if !candor_report::env::switch("CANDOR_R1474_OFF") && (!use_alts.is_empty() || r1488) {
        let mut heads: Vec<(String, Vec<String>)> = Vec::new();
        for input in &sig.inputs {
            let syn::FnArg::Typed(pt) = input else { continue };
            let mut t: &syn::Type = &pt.ty;
            while let syn::Type::Reference(r) = t {
                t = &r.elem;
            }
            if let syn::Type::Path(tp) = t {
                // The head for a `use` twin; for a seeded module alias the LONGEST written prefix it is keyed under
                // (`sy::A1` over `#[cfg(unix)] mod sy { pub type A1 = D; }` and its twin).
                let segs: Vec<String> = tp.path.segments.iter().map(|s| s.ident.to_string()).collect();
                let hit = (1..=segs.len()).rev().find_map(|n| {
                    let k = segs[..n].join("::");
                    let arms = if n == 1 { use_alts.get(&k).filter(|a| a.len() >= 2).cloned() } else { None };
                    arms.or_else(|| seeded_arms(&k)).filter(|a| a.len() >= 2).map(|a| (k, a))
                });
                if let Some((h, arms)) = hit {
                    if !heads.iter().any(|(x, _)| *x == h) {
                        heads.push((h, arms));
                    }
                }
            }
        }
        for (h, arms) in heads {
            for a in &arms {
                let mut u2 = uses.clone();
                u2.insert(h.clone(), a.clone());
                for (leaf, spelled) in crate::lang::owned_drop_params(sig, self_ty, &u2, &escapes.names, block) {
                    if candor_report::env::trace("CANDOR_R1474_INSTR") {
                        eprintln!("R1474ARMS\tparam\t{qual}\t{leaf}\t{}", spelled.as_deref().unwrap_or("-")); // §E1
                    }
                    c.note_owned_param_drop_spelled(leaf, spelled.as_deref());
                }
            }
        }
    }
    // SOUNDNESS R1116 — a by-value parameter that leaves only through FIELD PROJECTIONS (`self.file`)
    // is PARTIALLY moved: the fields not moved drop here, at the end of this frame.
    for leaf in partial_move_leaves(
        sig,
        self_ty,
        uses,
        &escapes.names,
        block,
        fields,
        field_elem_ix,
        elems.field_borrows,
        elems.drop_types,
        elems.twin_type_leaves,
    ) {
        c.note_owned_param_drop(Some(leaf));
    }
    // SOUNDNESS R1118 — a by-value parameter of a DEPENDENCY's type that this body never moves.
    for (cr, leaf) in dep_param_releases(sig, uses, &escapes.names, block) {
        c.note_cross_release(cr, leaf);
    }
    // SOUNDNESS R2187 — a by-value parameter of an OPAQUE type (`dyn`, `impl`, a generic), and one of a local struct whose
    // field is (`trait_fields`, the same index the receiver routes read): the destructor that runs is the value's, which this
    // signature does not name. Judged against the crate's escaping block-local `Drop` types in `scan.rs`.
    let mut opaque_releases = crate::lang::r2187_opaque_param_releases(sig, impl_generics, &escapes.names);
    for input in &sig.inputs {
        let syn::FnArg::Typed(pt) = input else { continue };
        let Some(name) = crate::lang::single_pat_ident(&pt.pat) else { continue };
        if escapes.names.contains(&name) || crate::lang::type_borrows(&pt.ty) {
            continue;
        }
        let Some((t, false)) = crate::lang::type_path_b(&pt.ty, uses) else { continue };
        let leaf = t.rsplit("::").next().unwrap_or(&t).to_string();
        if let Some(fs) = c.trait_fields.get(&leaf) {
            for (fname, ls) in fs {
                let borrowed = c.assign_drop.field_borrows.and_then(|fb| fb.get(&leaf)).and_then(|m| m.get(fname)).is_some_and(|b| b.leaf == Some(true) || b.elem == Some(true));
                if borrowed {
                    continue;
                }
                let mut s: Vec<String> = ls.clone();
                s.sort();
                s.dedup();
                opaque_releases.push(s.join("+"));
            }
        }
    }
    opaque_releases.sort();
    opaque_releases.dedup();
    // SOUNDNESS R2193 (drop-glue S0) — the subset of those bound sets whose parameter this body provably RELEASES: never moved,
    // stored or passed on, only borrowed or handed to `drop` (`param_never_consumed`, the named route's own test). `scan.rs`
    // (`opaque_param_released_here`: also a top-level `let _g = g;`) EDGES these to the visible module-level implementors'
    // destructors; a set whose parameter may go elsewhere (`REG.push(g)`,
    // `forget(g)`, `callee(g)`) keeps only the hedge, so no destructor is charged to a frame that does not run it.
    let opaque_unconsumed: Vec<String> = {
        let mut gone = escapes.names.clone();
        for input in &sig.inputs {
            let syn::FnArg::Typed(pt) = input else { continue };
            let Some(name) = crate::lang::single_pat_ident(&pt.pat) else { continue };
            if !crate::lang::opaque_param_released_here(&name, block) {
                gone.insert(name);
            }
        }
        let mut v = crate::lang::r2187_opaque_param_releases(sig, impl_generics, &gone);
        for input in &sig.inputs {
            let syn::FnArg::Typed(pt) = input else { continue };
            let Some(name) = crate::lang::single_pat_ident(&pt.pat) else { continue };
            if gone.contains(&name) || crate::lang::type_borrows(&pt.ty) {
                continue;
            }
            let Some((t, false)) = crate::lang::type_path_b(&pt.ty, uses) else { continue };
            let leaf = t.rsplit("::").next().unwrap_or(&t).to_string();
            if let Some(fs) = c.trait_fields.get(&leaf) {
                for (fname, ls) in fs {
                    let borrowed = c.assign_drop.field_borrows.and_then(|fb| fb.get(&leaf)).and_then(|m| m.get(fname)).is_some_and(|b| b.leaf == Some(true) || b.elem == Some(true));
                    if borrowed {
                        continue;
                    }
                    let mut s: Vec<String> = ls.clone();
                    s.sort();
                    s.dedup();
                    v.push(s.join("+"));
                }
            }
        }
        v.sort();
        v.dedup();
        v
    };
    let opaque_drives = crate::lang::r2190_opaque_drives(&sig.output, block, &c.escaping_ctors, c.trait_impls);
    let alias_prev = c.bind_block_aliases(&block.stmts); // R1143 — the body's own `type` aliases
    c.walk_stmts(&block.stmts);
    c.charge_body_expected(&sig.output, block); // SOUNDNESS R1625
    c.unbind_block_aliases(alias_prev);
    let ret_idents = match &sig.output {
        syn::ReturnType::Type(_, ty) => {
            let mut v = Vec::new();
            collect_type_idents(ty, &mut v);
            // A constructor commonly returns `Self` (`fn make(..) -> Self`, `fn new() -> Self`) — resolve it
            // to the impl's own type so the drop-glue ESCAPE GATE sees that a `Self`-returning `Stream::make`
            // returns the very Stream it built (else the FFI-Drop is fabricated onto the constructor, R49).
            if let Some(t) = self_ty {
                for id in &mut v {
                    if id == "Self" {
                        *id = t.rsplit("::").next().unwrap_or(t).to_string();
                    }
                }
            }
            v
        }
        syn::ReturnType::Default => Vec::new(),
    };
    // ⟨typeSurface.returns⟩ What a caller's `let x = f()` binding would HOLD. Not `ret_idents` (which
    // keeps the wrapper's idents beside the payload's) and not `rets`/`ReturnIndex` (leaf-keyed, and it
    // UNWRAPS `Result`/`Option` — exactly the lie the reverted attempt published across the boundary).
    let ret_bound_type = match &sig.output {
        syn::ReturnType::Type(_, ty) => bound_return_type(ty, uses, self_ty, modpath),
        syn::ReturnType::Default => None,
    };
    let ret_proto = crate::typesurf::ret_proto_ref(&sig.output, uses, modpath);
    // VEIN A — a `crate::<h>::…` call whose `<h>` the crate ROOT binds to ANOTHER crate (`extern crate`,
    // or `pub use bson3 as bson;` — see `collect_root_decls`) names that crate's item. Types reach a call
    // path already anchored — through Pass A's field/return indexes and through `use crate::{bson::X}`
    // values — without passing `absolutise`'s refusal, so the head is dropped here, once, for every call:
    // left on, mongodb's `command.body.append(..)` named no unit and no dependency and its typed
    // `dispatch:RawDocumentBuf.append` hedge vanished with nothing in its place.
    // SOUNDNESS R1652/R1657 — every ambiguous-leaf field pick this body's typers refused, disclosed on the body.
    for why in crate::collector::r1657_take() {
        c.unresolved = true;
        c.unresolved_why.insert(why);
    }
    let mut calls = c.calls;
    for call in &mut calls {
        if call.path.contains("crate::") {
            let fixed: Vec<String> = call
                .path
                .split(ALIAS_ALT_SEP)
                .map(|arm| {
                    let Some(rest) = arm.strip_prefix("crate::") else { return arm.to_string() };
                    let segs: Vec<&str> = rest.split("::").collect();
                    if segs.len() < 2 || !crate::lang::root_extern_crate(uses, segs[0]) {
                        return arm.to_string();
                    }
                    // Through the root re-export when one is seeded (`crate::http` → `reqwest`, each
                    // `#[cfg]` arm kept); bare for an `extern crate`, whose name IS the crate's.
                    match uses.get(&format!("crate::{}", segs[0])) {
                        Some(full) => crate::lang::alias_join(full, &segs[1..]),
                        None => rest.to_string(),
                    }
                })
                .collect();
            call.path = fixed.join(&ALIAS_ALT_SEP.to_string());
        }
    }
    FnInfo {
        qual: qual.to_string(),
        leaf: leaf.to_string(),
        loc: loc.to_string(),
        calls,
        unresolved: c.unresolved,
        unresolved_why: c.unresolved_why.into_iter().collect(),
        ret_idents,
        ret_bound_type,
        ret_proto,
        refusals: c.refusals.into_iter().chain(c.late_refusals.into_inner()).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        i1_cand: None,
        i1_impl_id: None,
        dispatch: c.dispatch_sites.into_iter().collect(),
        dispatch_named: c.dispatch_named.into_iter().collect(),
        foreign_dispatch: c.foreign_dispatch_sites.into_iter().collect(),
        foreign_dispatch_prov: {
            let mut v = crate::collector::fd_prov_take(); // F3
            v.sort();
            v.dedup();
            v
        },
        extern_decl: false,
        derive_synth: false,
        mbe_prim_op: false,
        mbe_op: false,
        reexport_alias: false,
        has_self: sig.receiver().is_some(),
        assoc: self_ty.is_some() || impl_generics.is_some(), // R1265 — an impl member or a trait default
        recv_rank: crate::model::recv_rank(sig),
        untyped_methods: c.untyped_methods.into_iter().collect(),
        self_disp: c.self_disp,
        inst_of: None,
        impl_kind: 0,
        impl_trait: String::new(),
        impl_trait_path: String::new(),
        impl_flags: 0,
        unread_hints,
        ret_drops: c.ret_drops.into_iter().collect(),
        opaque_releases,
        opaque_unconsumed,
        opaque_drives,
        sc_notes: crate::sidecar::take_notes_from(sc_mark),
    }
}

/// SOUNDNESS R894 — the foreign-function declarations of an `extern` block that a CONSUMER can call:
/// `pub` ones, outside `#[cfg(test)]`. ONE predicate for `scan_items` (which emits a unit for each) and
/// `fn_locs` (which must emit a loc for each, in lockstep).
pub(crate) fn published_foreign_fns(fm: &syn::ItemForeignMod, include_tests: bool) -> Vec<&syn::ForeignItemFn> {
    if !include_tests && is_cfg_test(&fm.attrs) {
        return Vec::new();
    }
    fm.items
        .iter()
        .filter_map(|fi| match fi {
            syn::ForeignItem::Fn(f)
                if matches!(f.vis, syn::Visibility::Public(_)) && (include_tests || !is_cfg_test(&f.attrs)) =>
            {
                Some(f)
            }
            _ => None,
        })
        .collect()
}

/// Collect the nominal-type IDENTS of a `syn::Type` (`Result<Compress, E>` → `[Result, Compress, E]`),
/// peeling references / tuples / slices / arrays / generic args. Used by the drop-glue escape gate to see
/// which drop-types a fn's RETURN type owns (and thus which escape the scope).
pub(crate) fn collect_type_idents(ty: &syn::Type, out: &mut Vec<String>) {
    match ty {
        syn::Type::Path(p) => {
            for seg in &p.path.segments {
                out.push(seg.ident.to_string());
                if let syn::PathArguments::AngleBracketed(a) = &seg.arguments {
                    for arg in &a.args {
                        if let syn::GenericArgument::Type(t) = arg {
                            collect_type_idents(t, out);
                        }
                    }
                }
            }
        }
        syn::Type::Reference(r) => collect_type_idents(&r.elem, out),
        syn::Type::Paren(p) => collect_type_idents(&p.elem, out),
        syn::Type::Group(g) => collect_type_idents(&g.elem, out),
        syn::Type::Tuple(t) => t.elems.iter().for_each(|e| collect_type_idents(e, out)),
        syn::Type::Slice(s) => collect_type_idents(&s.elem, out),
        syn::Type::Array(a) => collect_type_idents(&a.elem, out),
        _ => {}
    }
}

/// Record `fn-leaf -> return type` into `rets`, tracking ambiguity: a leaf seen with two different
/// return types is set to `None` (dropped later), so only UNAMBIGUOUS names survive. Result/Option are
/// unwrapped to the success type.
/// SOUNDNESS R177 — the `type NAME = <callable>` aliases declared ANYWHERE IN ONE FILE, collected
/// before `collect_decls` walks it.
///
/// WHY A SEPARATE PASS. `collect_decls` both BUILDS `callable_aliases` and CONSUMES it — for a field's
/// element leaves, a fn's return sentinel, a `static`'s payload — and it does both in source order, so an
/// alias declared BELOW the struct that uses it was invisible to that struct. R161 recorded exactly that
/// as a residual ("Pass A has no completed alias index; this walk is what builds it") and it is what made
/// `pub type Cb = Box<dyn Fn()>; struct Holder { cb: Option<Cb> }` publish a purity claim over an
/// installed callback on published 0.34.0 and on the 0.35.0 candidate alike.
///
/// THE BOUNDARY IS THE PER-FILE CACHE, NOT CONVENIENCE. `FileDecls` is keyed on ONE file's content, so a
/// fact from a DIFFERENT file may not enter it — a cross-file alias (`type Cb` in `types.rs`, the struct
/// in `holder.rs`) therefore stays a stated residual, answered only in the Pass-B positions that read the
/// merged index (`seed_fn_typed_vars`, `seed_elem_of`, the `let` annotation). Widening it would mean
/// invalidating every file's entry whenever any file's aliases change.
///
/// Runs to a FIXPOINT (bounded) so a same-file alias CHAIN resolves: `type A = fn(); type B = A;` needs
/// `A` in the set before `B` can be judged, and source order does not guarantee it.
/// SOUNDNESS R1495 — THIS FILE's `type` aliases to a trait object (`lang::alias_rhs_object_leaves`), with same-file
/// chains (`type B = B0;`) followed to a fixpoint, and the file's own module names; a leaf the file ALSO declares as a
/// struct / enum / union / trait or imports from outside the crate is left out. Pass A reads it through `trait_leaves`
/// (`lang::set_file_dyn_aliases`), so a field, a return and a parameter typed through such an alias get the dispatch
/// leaves the written `Box<dyn Tw>` gets. Same-file only, by the per-file cache boundary R177 states.
pub(crate) fn seed_dyn_aliases(
    items: &[syn::Item],
    include_tests: bool,
) -> crate::lang::DynAliasMaps {
    let mut out: crate::lang::DynAliasMaps = Default::default();
    if candor_report::env::switch("CANDOR_R1495_OFF") {
        return out;
    }
    fn walk<'a>(
        items: &'a [syn::Item],
        include_tests: bool,
        aliases: &mut Vec<(String, &'a syn::Type)>,
        other: &mut std::collections::HashSet<String>,
        mods: &mut std::collections::HashSet<String>,
    ) {
        for it in items {
            match it {
                syn::Item::Type(t) if include_tests || !is_cfg_test(&t.attrs) => aliases.push((t.ident.to_string(), &t.ty)),
                syn::Item::Struct(x) => { other.insert(x.ident.to_string()); }
                syn::Item::Enum(x) => { other.insert(x.ident.to_string()); }
                syn::Item::Union(x) => { other.insert(x.ident.to_string()); }
                syn::Item::Trait(x) => { other.insert(x.ident.to_string()); }
                syn::Item::TraitAlias(x) => { other.insert(x.ident.to_string()); }
                syn::Item::Use(u) => {
                    fn names(t: &syn::UseTree, root: Option<&str>, out: &mut Vec<(String, String)>) {
                        match t {
                            syn::UseTree::Path(p) => {
                                let r = root.map(str::to_string).unwrap_or_else(|| p.ident.to_string());
                                names(&p.tree, Some(&r), out)
                            }
                            syn::UseTree::Name(n) => out.push((root.unwrap_or("").to_string(), n.ident.to_string())),
                            syn::UseTree::Rename(r) => out.push((root.unwrap_or("").to_string(), r.rename.to_string())),
                            syn::UseTree::Group(g) => g.items.iter().for_each(|i| names(i, root, out)),
                            syn::UseTree::Glob(_) => {}
                        }
                    }
                    let mut v = Vec::new();
                    names(&u.tree, None, &mut v);
                    for (root, n) in v {
                        let sibling = items.iter().any(|o| matches!(o, syn::Item::Mod(m) if m.ident == root));
                        if !matches!(root.as_str(), "crate" | "self" | "super") && !sibling {
                            other.insert(n);
                        }
                    }
                }
                syn::Item::Mod(m) if include_tests || !is_cfg_test(&m.attrs) => {
                    mods.insert(m.ident.to_string());
                    if let Some((_, inner)) = &m.content {
                        walk(inner, include_tests, aliases, other, mods);
                    }
                }
                _ => {}
            }
        }
    }
    let mut aliases = Vec::new();
    let mut other = std::collections::HashSet::new();
    walk(items, include_tests, &mut aliases, &mut other, &mut out.1);
    // Two aliases of one leaf that disagree (a `#[cfg]` twin to an object and to a struct) name no one object.
    let mut conflicted: std::collections::HashSet<String> = std::collections::HashSet::new();
    for _ in 0..8 {
        let before = out.0.clone();
        crate::lang::set_file_dyn_aliases(out.clone());
        let mut next: HashMap<String, Vec<String>> = HashMap::new();
        for (n, ty) in &aliases {
            let l = crate::lang::alias_rhs_object_leaves(ty);
            match next.get(n) {
                Some(prev) if *prev != l => { conflicted.insert(n.clone()); }
                _ => { next.insert(n.clone(), l); }
            }
        }
        next.retain(|n, l| !l.is_empty() && !other.contains(n) && !conflicted.contains(n));
        out.0 = next;
        if out.0 == before {
            break;
        }
    }
    crate::lang::set_file_dyn_aliases(Default::default());
    out
}

pub(crate) fn seed_callable_aliases(
    items: &[syn::Item],
    include_tests: bool,
    out: &mut std::collections::HashSet<String>,
) {
    for _ in 0..CALLABLE_ALIAS_CHAIN_MAX {
        let before = out.len();
        seed_callable_aliases_once(items, include_tests, out);
        if out.len() == before {
            return;
        }
    }
}

/// How many times `seed_callable_aliases` re-walks a file to resolve alias CHAINS. Four is a bound, not
/// a measurement: a chain longer than this stops resolving, which is the pre-R177 behaviour and the safe
/// direction (a missed alias is a silence this code already had, never a fabricated effect).
const CALLABLE_ALIAS_CHAIN_MAX: usize = 4;

fn seed_callable_aliases_once(
    items: &[syn::Item],
    include_tests: bool,
    out: &mut std::collections::HashSet<String>,
) {
    for it in items {
        match it {
            syn::Item::Type(t) => {
                if !include_tests && is_cfg_test(&t.attrs) {
                    continue;
                }
                if crate::lang::is_callable_type(&t.ty, &HashMap::new(), out) {
                    out.insert(t.ident.to_string());
                }
            }
            // An INLINE module's aliases are part of the same file and reach the same `collect_decls`
            // recursion, so they are collected here too — by LEAF name, which is the key space
            // `callable_aliases` has always used.
            syn::Item::Mod(m) => {
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    seed_callable_aliases_once(inner, include_tests, out);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn record_return(
    sig: &syn::Signature,
    uses: &HashMap<String, String>,
    rets: &mut HashMap<String, Option<String>>,
    self_ty: Option<&str>,
    // SOUNDNESS R177 — this file's `type NAME = <callable>` aliases, collected by
    // `seed_callable_aliases` BEFORE this walk starts. See the residual note below, which this closes
    // for a same-file alias and leaves standing for a cross-file one.
    callable_aliases: &std::collections::HashSet<String>,
    // SOUNDNESS R451 — the enclosing `impl`'s type LEAF and its own generic type-param names, or `None`
    // for a free fn. Present only so the NOMINAL branch at the bottom can file a second, IMPL-QUALIFIED
    // entry; nothing above it reads this, because every sentinel shape up there is already leaf-keyed by
    // a reader that wants the leaf answer.
    impl_key: Option<(&str, &std::collections::HashSet<String>)>,
    // SOUNDNESS R1652/R1657 — the impl's self type QUALIFIED AT ITS ORIGIN (`lang::anchor_origin`), when it is written as a
    // bare name this module declares: the type a `-> Self` return hands the caller. `None` keeps `self_ty`'s leaf.
    self_origin: Option<&str>,
) {
    // SOUNDNESS R893 — the crate-anchored qual of a FREE fn, when this pass knows its module (Pass A seeds
    // `MODPATH_KEY` for every file and, since R898, every inline module).
    let free_qual: Option<String> = (self_ty.is_none() && impl_key.is_none())
        .then(|| uses.get(crate::lang::MODPATH_KEY))
        .flatten()
        .map(|m| if m.is_empty() { format!("crate::{}", sig.ident) } else { format!("crate::{m}::{}", sig.ident) });
    // VEIN B (R197) — WHICH generic parameter, if any, the return NAMES. Filed for EVERY fn before any
    // branch below can return, so a same-leaf fn with a non-generic return (or none) withdraws the fact:
    // `type_of` reads a turbofish through it only when every contributor agrees.
    {
        let pos = match &sig.output {
            syn::ReturnType::Type(_, ty) => ret_generic_position(sig, unwrap_result_option(ty)),
            syn::ReturnType::Default => None,
        };
        file_decl_fact(
            rets,
            crate::model::ret_generic_key(&sig.ident.to_string()),
            pos.map_or_else(|| crate::model::RET_GENERIC_NONE.to_string(), |i| i.to_string()),
        );
    }
    // SOUNDNESS R200 (caller half) — "some fn of this leaf returns a value". An explicit `-> ()` files
    // neither this nor `unit_twin_key` (exactly as before: it never reached the unit branch), so such a
    // leaf is simply not provably unit — the refusing direction.
    let unit_ty = matches!(&sig.output, syn::ReturnType::Type(_, t) if matches!(&**t, syn::Type::Tuple(tt) if tt.elems.is_empty()));
    if !unit_ty && matches!(&sig.output, syn::ReturnType::Type(..)) {
        rets.insert(crate::model::ret_value_key(&sig.ident.to_string()), Some("1".to_string()));
    }
    // SOUNDNESS R1123 — the owned drop-relevant leaves the return hands the caller (`ret_owned_key`). Filed for
    // EVERY fn of the leaf, unit included (as `""`), so a same-leaf fn that disagrees withdraws the fact.
    {
        let mut generics: std::collections::HashSet<String> = sig
            .generics
            .params
            .iter()
            .filter_map(|g| match g {
                syn::GenericParam::Type(t) => Some(t.ident.to_string()),
                _ => None,
            })
            .collect();
        if let Some((_, ig)) = impl_key {
            generics.extend(ig.iter().cloned());
        }
        let enc = match &sig.output {
            syn::ReturnType::Type(_, t) => crate::lang::owned_result_encoding(t, uses, &generics, self_ty),
            syn::ReturnType::Default => String::new(),
        };
        file_decl_fact(rets, crate::model::ret_owned_key(&sig.ident.to_string()), enc.clone());
        if let Some((impl_ty, _)) = impl_key {
            file_decl_fact(rets, crate::model::impl_owned_key(impl_ty, &sig.ident.to_string()), enc);
        }
    }
    // SOUNDNESS R1129 — see `param_opaque_key`. Free fns only: a method's argument list is offset by its receiver.
    {
        let has_recv = sig.inputs.iter().any(|i| matches!(i, syn::FnArg::Receiver(_)));
        let enc = if has_recv || impl_key.is_some() || self_ty.is_some() {
            None
        } else {
            Some(crate::lang::opaque_param_positions(sig).iter().map(|p| p.to_string()).collect::<Vec<_>>().join(","))
        };
        if let Some(e) = enc {
            file_decl_fact(rets, crate::model::param_opaque_key(&sig.ident.to_string()), e);
        }
    }
    // SOUNDNESS R1122 — see `ret_shared_key`.
    if let syn::ReturnType::Type(_, t) = &sig.output {
        if crate::lang::type_mentions_shared_owner(t) {
            rets.insert(crate::model::ret_shared_key(&sig.ident.to_string()), Some("1".to_string()));
        }
    }
    let syn::ReturnType::Type(_, ty) = &sig.output else {
        // SOUNDNESS R174(b) — A UNIT RETURN IS A CONFLICTING DEFINITION, not an absence of one. This
        // used to `return` before recording anything, so the ambiguity rule below could not see the
        // commonest collision there is: git2's free `pub fn init()` beside `Repository::init() ->
        // Repository` left the leaf `init` unambiguously typed `Repository`, and every `crate::init()`
        // call site read as constructing one.
        //
        // SOUNDNESS R188 — RECORDED UNDER ITS OWN KEY, NOT UNDER THE LEAF. Writing the sentinel under
        // the leaf made the twin ambiguate that leaf for every reader of the index, and the `let`-typing
        // reader is the one that must not be: `net::connect(addr) -> Conn` beside an unrelated unit
        // `ui::Ui::connect(&mut self)` left `let c = net::connect(addr); c.send(b)` with an untyped `c`
        // and no receiver — `['Net']` → ABSENT with no `Unknown`, a REGRESSION against published 0.34.0
        // on a module-qualified call that is not ambiguous at all. `()` has no INHERENT methods, so a
        // body that resolves `c.send(b)` through this index could not have called the unit twin,
        // whereas the drop route reads a call in STATEMENT position, where it could have. So the
        // conflict is filed under `unit_twin_key` and read by `ctor_leaf_from_call_returns` alone; the
        // leaf's own entry keeps exactly the answer published 0.34.0 gave it — including the stated
        // limit in `RET_UNIT`'s doc, a blanket TRAIT method called on a `()` binding.
        rets.insert(unit_twin_key(&sig.ident.to_string()), Some(RET_UNIT.to_string()));
        return;
    };
    // A factory that returns a CALLABLE (`fn make_cb() -> Box<dyn Fn()>` / `-> fn()` / `-> impl Fn()`):
    // record the FN-TYPED sentinel under its leaf so `let g = make_cb(); g()` reads the honest opaque
    // call (Unknown), not a phantom free-fn `g`. A bare `fn()`/`impl Fn` has no path so `type_path` would
    // drop it entirely (silent-pure); `Box<dyn Fn>` would record as "Box" and mis-resolve `g.method()`.
    // The sentinel rides the SAME ambiguity rule as a type (a leaf seen callable AND non-callable, or two
    // shapes, collapses to None → no claim) and is filtered out of var-typing in `ctor_type`. Over-
    // approximating toward fn-typed only ever marks the binding Unknown — the safe direction.
    // R161 said: "Pass A has no completed alias index (this walk is what builds it), so an alias-typed
    // RETURN (`fn make() -> Alias`) records no `RET_FN_TYPED` sentinel." R177 closes half of that.
    // `seed_callable_aliases` now runs over THIS FILE's items before the walk, so a same-file alias is
    // known here; a CROSS-FILE one still is not, and that half stays a stated residual. The boundary is
    // the per-file cache: `FileDecls` is keyed on one file's content, so a fact from another file cannot
    // enter it without making the cache unsound.
    if is_callable_type(unwrap_result_option(ty), &generic_bounds_of(sig), callable_aliases) {
        let leaf = sig.ident.to_string();
        match rets.get(&leaf) {
            None => { rets.insert(leaf, Some(RET_FN_TYPED.to_string())); }
            Some(Some(prev)) if prev != RET_FN_TYPED => { rets.insert(leaf, None); }
            _ => {}
        }
        return;
    }
    // A DISPATCH trait-object return (`-> Box<dyn Task>` / `-> impl Task` / `-> &dyn Task`): `type_path`
    // drops it (no nominal type), so `get().run()` on the factory typed to nothing and dropped SILENT-
    // PURE. Record the trait bound leaves under a `<dyn>` sentinel so the call-site runs the same
    // bounded-CHA the direct trait-object receiver does — edging to every local implementor, or Unknown.
    // Rides the SAME ambiguity rule as a nominal type (a leaf recorded with two different shapes → None).
    // `trait_leaves` peels the Box/Rc/Arc/&/impl/dyn wrapper; empty = not a dispatch object (fall through).
    let dyn_leaves = trait_leaves(unwrap_result_option(ty), &generic_bounds_of(sig));
    if !dyn_leaves.is_empty() {
        let sentinel = ret_dyn_encode(&dyn_leaves);
        let leaf = sig.ident.to_string();
        match rets.get(&leaf) {
            None => {
                rets.insert(leaf, Some(sentinel));
            }
            Some(Some(prev)) if *prev != sentinel => {
                rets.insert(leaf, None);
            }
            _ => {}
        }
        return;
    }
    // A COLLECTION-OF-TRAIT-OBJECTS return (`fn all() -> Vec<Box<dyn Task>>`): `type_path` records it as
    // the useless "Vec", so `for d in all() { d.run() }` dropped the element dispatch. Record the ELEMENT
    // bound leaves under the distinct `<elemdyn>` sentinel (decoded by `resolve_elem_trait_leaves`); the
    // scalar-`<dyn>` check above already claimed a direct `-> Box<dyn>` return, so this only sees genuine
    // collections. Rides the same ambiguity rule (two shapes for a leaf → None).
    let elem_dyn = elem_trait_leaves(unwrap_result_option(ty), &generic_bounds_of(sig), callable_aliases);
    if !elem_dyn.is_empty() {
        let sentinel = ret_elem_dyn_encode(&elem_dyn);
        let leaf = sig.ident.to_string();
        match rets.get(&leaf) {
            None => {
                rets.insert(leaf, Some(sentinel));
            }
            Some(Some(prev)) if *prev != sentinel => {
                rets.insert(leaf, None);
            }
            _ => {}
        }
        return;
    }
    // A TUPLE-WITH-TRAIT-OBJECT return (`fn make() -> (Box<dyn Doer>, u32)`): `type_path` drops it (a tuple
    // has no nominal path), so `let (d, _) = make(); d.go()` dropped SILENT-PURE. Record the per-position
    // bound leaves under a `<tupledyn>` sentinel so the destructure binds each dyn position into
    // `trait_vars` (R46 tuple). Rides the same ambiguity rule (two shapes for a leaf → None).
    if let Some(positions) = tuple_trait_leaves(unwrap_result_option(ty), &generic_bounds_of(sig)) {
        let sentinel = ret_tuple_dyn_encode(&positions);
        let leaf = sig.ident.to_string();
        match rets.get(&leaf) {
            None => {
                rets.insert(leaf, Some(sentinel));
            }
            Some(Some(prev)) if *prev != sentinel => {
                rets.insert(leaf, None);
            }
            _ => {}
        }
        return;
    }
    // VEIN B (R542) — the CONCRETE element of a collection return (`-> Vec<G>`, `-> &[G]`), the concrete
    // twin of the `<elemdyn>` sentinel above, filed before the nominal read below can return (a slice
    // has no `type_path`). A generic element names no type and is not filed. The leaf-keyed entry is
    // read only beside an UNAMBIGUOUS plain entry for the same leaf (see `Collector::type_of_call_elem`).
    {
        let leaf = sig.ident.to_string();
        let sig_generic =
            |n: &str| sig.generics.params.iter().any(|g| matches!(g, syn::GenericParam::Type(t) if t.ident == n));
        let elem = crate::lang::elem_type(unwrap_result_option(ty), uses)
            .filter(|e| {
                let e = crate::lang::strip_wrapped(e); // R893 — a marked element is judged as its type
                !sig_generic(e) && !impl_key.is_some_and(|(_, ig)| ig.contains(e)) && e != "Self"
            });
        if let Some(e) = &elem {
            file_decl_fact(rets, crate::model::elem_ret_key(&leaf), e.clone());
            if let Some(q) = &free_qual {
                file_decl_fact(rets, crate::model::qual_elem_ret_key(q), e.clone());
            }
            if let Some((impl_ty, _)) = impl_key {
                file_decl_fact(rets, crate::model::impl_elem_ret_key(impl_ty, &leaf), e.clone());
            }
        }
    }
    let Some((mut tp, borrowed)) = crate::lang::type_path_b(unwrap_result_option(ty), uses) else { return };
    // SOUNDNESS R1120 — and WHETHER that type is reached through a borrow, under its own key, so the drop
    // route can tell `fn globals() -> &'static G` (hands out a reference; nothing dies in the caller) from
    // `fn mk() -> G` (hands out the value). Asked of the SAME walk that produced `tp` (§G, R718's argument).
    file_decl_fact(
        rets,
        crate::model::ret_borrow_key(&sig.ident.to_string()),
        if borrowed { crate::model::RET_BORROWED } else { crate::model::RET_OWNED }.to_string(),
    );
    // An impl method returning `Self` (`fn new_with_defaults() -> Self`) must index its IMPL type,
    // not the literal "Self": vars typed "Self" form `Self::method` calls that resolve to no local
    // def — so an ordinary `let agent = Agent::new_with_defaults(); agent.run(..)` silently dropped
    // its edge (found by the PROVE-IT dogfood on ureq: 3 public API entry points missing from a
    // blast radius). Worse, two same-named ctors on DIFFERENT types both recording "Self" defeated
    // the ambiguity check. `Result<Self>`/`Option<Self>` arrive here already unwrapped.
    if tp == "Self" {
        match self_ty {
            Some(s) => tp = self_origin.filter(|o| o.rsplit("::").next() == Some(s)).unwrap_or(s).to_string(),
            None => return, // `Self` outside an impl — nothing safe to record
        }
    }
    let leaf = sig.ident.to_string();
    // SOUNDNESS R893 — and the QUALIFIED twin for a free fn, unless the return names one of the fn's own
    // type parameters (a bound, not a type — the turbofish route owns that).
    if let Some(q) = &free_qual {
        let generic = sig.generics.params.iter().any(|g| matches!(g, syn::GenericParam::Type(t) if t.ident == tp));
        if !generic {
            file_decl_fact(rets, crate::model::qual_ret_key(q), tp.clone());
        }
    }
    // SOUNDNESS R451 — FILE THE IMPL-QUALIFIED TWIN. `resolve_recv_type` walks a method CHAIN to the base
    // receiver's type on the builder-chain assumption, and for a method the crate itself declares to
    // return a DIFFERENT type that assumption FABRICATES: `impl Cfg { fn get(&self,k) -> Calm; fn
    // run(&self) { spawn } }` with `c.get("x").run()` walked past `get` to `Cfg` and charged the caller
    // `['Exec']` through a phantom `Cfg::run`, over a body that spawns nothing. The leaf-keyed entry
    // beside this one CANNOT be used there — that is `resolve_recv_type`'s own documented refusal, and
    // it is right: one crate-wide `fn conn() -> Connection` would hijack every `x.conn()`. Keyed on
    // (TYPE, method) it is not a guess at all but the declaration the receiver's own type carries.
    //
    // THREE REFUSALS, each closing a way the key could name something it does not:
    //   * a BLANKET impl (`impl<T> Trait for T`) — its self type IS a generic param, so the key would
    //     claim a return for every type at once; the caller passes `None` for those.
    //   * a GENERIC return (`fn get(&self) -> T`) — `type_path` yields the bogus param name, which is a
    //     type no receiver has.
    //   * a return of the impl type ITSELF (`fn arg(self) -> Self`) — the fluent builder step, where the
    //     chain walk is already right and the reader would decline anyway. Not recorded, so the index
    //     stays the size of the question.
    if let Some((impl_ty, impl_generics)) = impl_key {
        let tp_leaf = tp.rsplit("::").next().unwrap_or(&tp);
        let is_generic = impl_generics.contains(&tp)
            || sig.generics.params.iter().any(|g| matches!(g, syn::GenericParam::Type(t) if t.ident == tp));
        // VEIN B — `-> Self` / `-> T` inside `impl T`: the method RETURNS ITS RECEIVER'S TYPE, as a
        // declared fact, filed under its own key so the refusal described above stands for `impl_ret_key`.
        // Without it an absent `impl_ret_key` cannot tell "returns its receiver" from "the index knows
        // nothing" — and reading those two alike is the builder-chain guess (R861, and the mysql_async
        // `get_conn` cardinal sin the first vein-B probe produced).
        if !is_generic && tp_leaf == impl_ty {
            file_decl_fact(rets, crate::model::impl_self_ret_key(impl_ty, &leaf), tp.clone());
        }
        if !is_generic && tp_leaf != impl_ty {
            let k = crate::model::impl_ret_key(impl_ty, &leaf);
            file_payload(rets, k, tp.clone()); // SOUNDNESS R1652/R1657 — the same leaf join as the leaf entry
        }
    }
    match rets.get(&leaf) {
        None => {
            rets.insert(leaf, Some(tp));
        }
        // SOUNDNESS R1652/R1657 — one leaf in two modules is the bare leaf, not a conflict (`rets_leaf_join`).
        Some(Some(prev)) if !candor_report::env::switch("CANDOR_R1657_OFF") && rets_leaf_join(prev, &tp).is_some() => {
            let j = rets_leaf_join(prev, &tp);
            rets.insert(leaf, j);
        }
        Some(Some(prev)) if *prev != tp => {
            // SOUNDNESS R182 — record BOTH candidates before the withdrawal, so the drop route can
            // DISCLOSE instead of certifying. Written only here, at a detected conflict, so an
            // unambiguous leaf costs nothing. See `amb_ret_key` for why the key carries the type.
            let prev = prev.clone();
            note_amb_ret(rets, &leaf, &prev);
            note_amb_ret(rets, &leaf, &tp);
            rets.insert(leaf, None); // conflicting return types — ambiguous, drop
        }
        Some(None) => {
            // Already ambiguous from an earlier definition — keep collecting, or the THIRD and later
            // definitions of a colliding leaf would be invisible to the disclosure.
            note_amb_ret(rets, &leaf, &tp);
        }
        _ => {}
    }
}

/// An enum payload type under `key` with the index's conflict rule (a disagreeing contributor withdraws), except that one
/// crate-local leaf in two modules is the bare leaf (SOUNDNESS R1652/R1657, `rets_leaf_join`): same-leaf payloads
/// (`map::Entry::Occupied(OccupiedEntry)`, `set::Entry::Occupied(OccupiedEntry)`) agreed as bare strings before origin
/// qualification, and withdrawing them untyped the binding — measured on hashbrown, `Entry::insert` lost its edge.
fn file_payload(m: &mut HashMap<String, Option<String>>, key: String, tp: String) {
    match m.get(&key) {
        None => {
            m.insert(key, Some(tp));
        }
        Some(Some(prev)) if !candor_report::env::switch("CANDOR_R1657_OFF") && rets_leaf_join(prev, &tp).is_some() => {
            let j = rets_leaf_join(prev, &tp);
            m.insert(key, j);
        }
        Some(Some(prev)) if *prev != tp => {
            m.insert(key, None);
        }
        _ => {}
    }
}

/// SOUNDNESS R1652/R1657 — the leaf-keyed `rets` entry for two contributors that name crate-local types of ONE leaf in
/// different modules (`crate::a::Holder`, `crate::b::Holder`), or a crate-local type and that leaf already joined: the BARE
/// LEAF. That is what the entry said before origin qualification (both were the bare `Holder`), it is module-blind, and a
/// reader that proves an owner from an anchored path (`CallCollector::owner_qual`) cannot take it as a proof — where
/// keeping one contributor's path (the cross-file rule this replaces) proved whichever file merged FIRST. `None`: the two
/// conflict as before. `CANDOR_R1657_OFF` restores the pre-change rules at both sites.
pub(crate) fn rets_leaf_join(prev: &str, tp: &str) -> Option<String> {
    let local = |s: &str| s.starts_with("crate::") && !s.contains(ALIAS_ALT_SEP) && !s.contains('<') && !s.contains(ITEM_SENTINEL);
    let leaf = |s: &str| s.rsplit("::").next().unwrap_or(s).to_string();
    let bare = |s: &str| !s.contains("::") && !s.contains(ALIAS_ALT_SEP) && !s.contains('<') && !s.starts_with('<');
    if prev == tp || !local(tp) {
        return None;
    }
    if (local(prev) || bare(prev)) && leaf(prev) == leaf(tp) {
        if candor_report::env::trace("CANDOR_R1657_INSTR") {
            eprintln!("R1657RETJOIN\t{prev}\t{tp}"); // §E1 REACH
        }
        return Some(leaf(tp));
    }
    None
}

/// VEIN B — file a declared-return FACT under a sentinel key with the index's one conflict rule: a first
/// contributor records, an agreeing one is a no-op, a DISAGREEING one withdraws (`None`) and the
/// withdrawal is permanent. `cache::merge_decls`' `merge_amb` applies the same rule across files.
/// SOUNDNESS R1168 — an `async fn` whose (`Result`/`Option`-unwrapped) value is the nominal type `L`: the return index
/// records that VALUE as the call's type, so a name bound from such a call and then awaited (`let f = mk(); f.await`) holds
/// `L`'s Output convention, not an `L` future. `model::async_ret_key(leaf)`, value `1`; read by `type_of`'s `.await`.
fn note_async_return(sig: &syn::Signature, uses_ty: &HashMap<String, String>, rets: &mut HashMap<String, Option<String>>) {
    if sig.asyncness.is_none() {
        return;
    }
    if let syn::ReturnType::Type(_, t) = &sig.output {
        if let Some(p) = r372_type_path(crate::lang::unwrap_result_option(t), uses_ty) {
            let head = p.split('<').next().unwrap_or(&p);
            let leaf = head.rsplit("::").next().unwrap_or(head);
            rets.insert(crate::model::async_ret_key(leaf), Some("1".to_string()));
        }
    }
}

/// SOUNDNESS R1196 — file the ERROR type of `sig`'s declared `Result` return (`lang::result_err_type`) under the fn
/// leaf and, for a method of a known impl type, under (type leaf, method) — `model::ret_err_key` / `impl_err_key`. A
/// UNION, never withdrawn (see `model::RET_ERR`); a generic error type (the fn's or the impl's own parameter) is not
/// filed.
fn note_err_return(
    sig: &syn::Signature,
    uses_ty: &HashMap<String, String>,
    rets: &mut HashMap<String, Option<String>>,
    impl_ty: Option<&str>,
    impl_generics: &std::collections::HashSet<String>,
) {
    let syn::ReturnType::Type(_, t) = &sig.output else { return };
    let mut generics: std::collections::HashSet<String> = sig
        .generics
        .params
        .iter()
        .filter_map(|g| match g {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            _ => None,
        })
        .collect();
    generics.extend(impl_generics.iter().cloned());
    // SOUNDNESS R2194 — the error type's DISPATCH leaves (`Result<_, Box<dyn Error>>` / `impl Error` / `E: Display`), filed beside
    // the outer-nominal name below (which reads `Box` for a `Box<dyn ..>` and names nothing for `impl ..`).
    if let Some(et) = crate::lang::result_err_syn_type(t) {
        let leaves = crate::lang::trait_leaves(et, &crate::lang::generic_bounds_of(sig));
        if !leaves.is_empty() {
            let leaf = sig.ident.to_string();
            let mut keys = vec![crate::model::ret_errdyn_key(&leaf)];
            if let Some(ty) = impl_ty {
                keys.push(crate::model::impl_errdyn_key(ty.rsplit("::").next().unwrap_or(ty), &leaf));
            }
            let joined = leaves.join(&crate::model::RET_ERR_SEP.to_string());
            for k in keys {
                let v = match rets.get(&k) {
                    Some(Some(prev)) => crate::model::union_err_types(prev, &joined),
                    _ => joined.clone(),
                };
                rets.insert(k, Some(v));
            }
        }
    }
    let Some(e) = crate::lang::result_err_type(t, uses_ty, &generics) else { return };
    let leaf = sig.ident.to_string();
    let mut keys = vec![crate::model::ret_err_key(&leaf)];
    if let Some(ty) = impl_ty {
        keys.push(crate::model::impl_err_key(ty.rsplit("::").next().unwrap_or(ty), &leaf));
    }
    for k in keys {
        let v = match rets.get(&k) {
            Some(Some(prev)) => crate::model::union_err_types(prev, &e),
            _ => e.clone(),
        };
        rets.insert(k, Some(v));
    }
}

/// SOUNDNESS R1197(b) — a crate-local `Result` alias (`type Result<T> = std::result::Result<T, Error>`, or with a defaulted
/// error parameter, `type Result<T, E = Error> = ..`): file its ERROR type under `model::result_alias_key(alias)`, so a
/// return or binding written `Result<T>` names it (`lang::result_err_type` leaves an alias marker that
/// `CallCollector::arg_err_types` resolves through this). A UNION across same-name aliases, like `ret_err_key`.
fn note_result_alias(it: &syn::ItemType, uses_ty: &HashMap<String, String>, rets: &mut HashMap<String, Option<String>>) {
    let mut generics: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut defaults: HashMap<String, &syn::Type> = HashMap::new();
    for g in &it.generics.params {
        if let syn::GenericParam::Type(t) = g {
            match &t.default {
                Some(d) => {
                    defaults.insert(t.ident.to_string(), d);
                }
                None => {
                    generics.insert(t.ident.to_string());
                }
            }
        }
    }
    // a defaulted parameter in the error position stands for its default
    let ty = match &*it.ty {
        syn::Type::Path(p) if p.qself.is_none() => {
            let mut p = p.clone();
            if let Some(seg) = p.path.segments.last_mut() {
                if let syn::PathArguments::AngleBracketed(a) = &mut seg.arguments {
                    for ga in a.args.iter_mut() {
                        if let syn::GenericArgument::Type(syn::Type::Path(tp)) = ga {
                            if tp.qself.is_none() && tp.path.segments.len() == 1 {
                                if let Some(d) = defaults.get(&tp.path.segments[0].ident.to_string()) {
                                    *ga = syn::GenericArgument::Type((*d).clone());
                                }
                            }
                        }
                    }
                }
            }
            syn::Type::Path(p)
        }
        _ => return,
    };
    let Some(e) = crate::lang::result_err_type(&ty, uses_ty, &generics) else { return };
    // SOUNDNESS R1748 (b) — is the error type a name THIS module declares (or a `crate::`/`self::`/`super::` path)? Only then
    // is it this crate's type rather than whatever a glob or a dependency `use` supplies under that name.
    if !candor_report::env::switch("CANDOR_R1748B_OFF") {
        let anchored = match &ty {
            syn::Type::Path(p) => p.path.segments.last().and_then(|s| match &s.arguments {
                syn::PathArguments::AngleBracketed(a) => a.args.iter().filter_map(|g| match g {
                    syn::GenericArgument::Type(t) => Some(t),
                    _ => None,
                }).nth(1),
                _ => None,
            // STRICT here: Pass A has no dependency list, so only a name the alias's own module DECLARES counts.
            }).is_some_and(|et| matches!(et, syn::Type::Path(tp) if tp.qself.is_none() && tp.path.leading_colon.is_none()
                && tp.path.segments.len() == 1
                && uses_ty.get(crate::lang::MODDECL_KEY).is_some_and(|d| d.split('\u{1}').any(|x| tp.path.segments[0].ident == x)))),
            _ => false,
        };
        let ak = crate::model::r1748_alias_anchor_key(&it.ident.to_string());
        let v = if anchored { "1" } else { "0" };
        match rets.get(&ak) {
            Some(Some(prev)) if prev != v => { rets.insert(ak, Some("0".to_string())); }
            _ => { rets.insert(ak, Some(v.to_string())); }
        }
    }
    let k = crate::model::result_alias_key(&it.ident.to_string());
    let v = match rets.get(&k) {
        Some(Some(prev)) => crate::model::union_err_types(prev, &e),
        _ => e,
    };
    rets.insert(k, Some(v));
}

/// SOUNDNESS R1279/R1281 — the projection type names a pin-project item declares for itself (`#[project = P]`,
/// `#[project_ref = P]`, `#[project_replace = P]`).
/// Both spellings: pin-project-lite's `#[project = P]` inside `pin_project!`, and pin-project's attribute macro
/// `#[pin_project(project = P, project_ref = Q)]`.
fn projection_names(attrs: &[syn::Attribute]) -> Vec<String> {
    let named = |nv: &syn::MetaNameValue| -> Option<String> {
        if !(nv.path.is_ident("project") || nv.path.is_ident("project_ref") || nv.path.is_ident("project_replace")) {
            return None;
        }
        match &nv.value {
            syn::Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for a in attrs {
        match &a.meta {
            syn::Meta::NameValue(nv) => out.extend(named(nv)),
            syn::Meta::List(l) if l.path.segments.last().is_some_and(|s| s.ident == "pin_project") => {
                use syn::parse::Parser;
                if let Ok(items) =
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated.parse2(l.tokens.clone())
                {
                    for m in items {
                        if let syn::Meta::NameValue(nv) = m {
                            out.extend(named(&nv));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn file_decl_fact(rets: &mut HashMap<String, Option<String>>, key: String, val: String) {
    match rets.get(&key) {
        None => {
            rets.insert(key, Some(val));
        }
        // SOUNDNESS R1652/R1657 — one crate-local leaf in two modules is the bare leaf (`rets_leaf_join`).
        Some(Some(prev)) if !candor_report::env::switch("CANDOR_R1657_OFF") && rets_leaf_join(prev, &val).is_some() => {
            let j = rets_leaf_join(prev, &val);
            rets.insert(key, j);
        }
        Some(Some(prev)) if *prev != val => {
            rets.insert(key, None);
        }
        _ => {}
    }
}

/// VEIN B (R197) — the position, among the fn's OWN type parameters, of the one the (already
/// `Result`/`Option`-unwrapped) return type IS. `fn mk<T: Default>() -> T` is `Some(0)`; a concrete
/// return, a reference to a generic, or an impl-level generic (which no call-site turbofish supplies) is
/// `None`.
/// SOUNDNESS R979 — the position in the impl's self-type arguments (`self_args`, `None` where an argument
/// is not one of the impl's own type parameters) of the parameter `sig`'s return names, after unwrapping
/// `Result`/`Option` and peeling references and `Box`. A method-level generic of the same name shadows.
fn impl_return_param_position(sig: &syn::Signature, self_args: &[Option<String>]) -> Option<usize> {
    let syn::ReturnType::Type(_, ty) = &sig.output else { return None };
    let mut t: &syn::Type = crate::lang::unwrap_result_option(ty);
    loop {
        match t {
            syn::Type::Reference(r) => t = &r.elem,
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            syn::Type::Path(p) => match crate::lang::deref_wrapper_arg(&p.path) {
                Some(inner) => t = inner,
                None => break,
            },
            _ => break,
        }
    }
    let syn::Type::Path(p) = t else { return None };
    if p.qself.is_some() {
        return None;
    }
    let id = p.path.get_ident()?.to_string();
    if sig.generics.type_params().any(|g| g.ident == id) {
        return None;
    }
    self_args.iter().position(|a| a.as_deref() == Some(id.as_str()))
}

/// SOUNDNESS R979 — a field type's written ARGUMENTS, positionally encoded for `model::field_args_key`,
/// plus — when the type is a GENERIC `type` alias declared in this same item list — the alias's TARGET
/// path (the `fields` entry must name `PollState`, not the alias). `Box`/`Arc`/`Rc` and references are
/// peeled first, as `type_path` peels them. `None` when the type carries no arguments.
fn field_type_args(
    ty: &syn::Type,
    uses_ty: &HashMap<String, String>,
    items: &[syn::Item],
) -> Option<(Option<String>, String)> {
    let mut t = ty;
    loop {
        match t {
            syn::Type::Reference(r) => t = &r.elem,
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            syn::Type::Path(p) => match crate::lang::deref_wrapper_arg(&p.path) {
                Some(inner) => t = inner,
                None => break,
            },
            _ => break,
        }
    }
    let syn::Type::Path(p) = t else { return None };
    if p.qself.is_some() {
        return None;
    }
    let seg = p.path.segments.last()?;
    let written: Vec<&syn::GenericArgument> = match &seg.arguments {
        syn::PathArguments::AngleBracketed(a) => a.args.iter().collect(),
        _ => Vec::new(),
    };
    let enc = |a: &syn::GenericArgument, subst: &HashMap<String, String>| -> String {
        match a {
            syn::GenericArgument::Lifetime(_) => "'".to_string(),
            syn::GenericArgument::Type(at) => {
                if let syn::Type::Path(ap) = at {
                    if let Some(id) = ap.path.get_ident() {
                        if let Some(v) = subst.get(&id.to_string()) {
                            return v.clone();
                        }
                    }
                }
                crate::lang::type_path(at, uses_ty)
                    .filter(|v| !v.contains(crate::decls::ALIAS_ALT_SEP))
                    .unwrap_or_else(|| "_".to_string())
            }
            _ => "_".to_string(),
        }
    };
    // A same-item-list `type` alias (generic or not): substitute its parameters with the written arguments.
    // SOUNDNESS R1489 — NOT when the same item list also declares a STRUCT/ENUM/UNION of that name: that is a mixed `#[cfg]`
    // twin, and substituting the alias arm here typed the field by that arm alone (`fallback: Fallback<E>` over
    // `#[cfg(..)] enum Fallback<E>` / `#[cfg(not(..))] type Fallback<E> = PhantomData<E>;`), so the nominal arm's methods
    // were unreachable through the field (EXECUTED `rustagent-aliasres/sib/hy2`). The written name is kept and the
    // crate-wide alias map gives it both arms (`cache::add_nominal_twin_arms`).
    let nominal_twin = !candor_report::env::switch("CANDOR_R1489_OFF")
        && items.iter().any(|it| match it {
            syn::Item::Struct(x) => x.ident == seg.ident,
            syn::Item::Enum(x) => x.ident == seg.ident,
            syn::Item::Union(x) => x.ident == seg.ident,
            _ => false,
        });
    if p.path.segments.len() == 1 && !nominal_twin {
        let alias = items.iter().find_map(|it| match it {
            syn::Item::Type(ta) if ta.ident == seg.ident && (written.is_empty() == ta.generics.type_params().next().is_none()) => Some(ta),
            _ => None,
        });
        if let Some(ta) = alias {
            let mut subst: HashMap<String, String> = HashMap::new();
            for (i, gp) in ta.generics.params.iter().enumerate() {
                if let syn::GenericParam::Type(tp) = gp {
                    let v = written.get(i).map(|a| enc(a, &HashMap::new())).unwrap_or_else(|| "_".to_string());
                    subst.insert(tp.ident.to_string(), v);
                }
            }
            let mut tt: &syn::Type = &ta.ty;
            loop {
                match tt {
                    syn::Type::Paren(x) => tt = &x.elem,
                    syn::Type::Group(x) => tt = &x.elem,
                    syn::Type::Path(x) => match crate::lang::deref_wrapper_arg(&x.path) {
                        Some(inner) => tt = inner,
                        None => break,
                    },
                    _ => break,
                }
            }
            let syn::Type::Path(tp) = tt else { return None };
            let tseg = tp.path.segments.last()?;
            let syn::PathArguments::AngleBracketed(targs) = &tseg.arguments else { return None };
            let args: Vec<String> = targs.args.iter().map(|a| enc(a, &subst)).collect();
            let target = crate::lang::type_path(tt, uses_ty)?;
            return Some((Some(target), args.join("\u{1}")));
        }
    }
    if written.is_empty() {
        return None;
    }
    let none = HashMap::new();
    Some((None, written.iter().map(|a| enc(a, &none)).collect::<Vec<_>>().join("\u{1}")))
}

fn ret_generic_position(sig: &syn::Signature, ty: &syn::Type) -> Option<usize> {
    let syn::Type::Path(p) = ty else { return None };
    if p.qself.is_some() {
        return None;
    }
    let id = p.path.get_ident()?;
    // SOUNDNESS R1609 — the position among the params a TURBOFISH supplies, i.e. type AND const (a lifetime is never
    // written there). Counting type params only mis-aligned `r.read_unsigned_counted::<MAX, S::Unsigned>(..)` over
    // `fn read_unsigned_counted<const BITS: u32, U>(..) -> Result<U>`: position 0 read the const `MAX` as the type
    // (measured in the corpus A/B: bitstream-io's `read_signed_counted` lost its `dispatch:` disclosure).
    sig.generics
        .params
        .iter()
        .filter_map(|g| match g {
            syn::GenericParam::Type(t) => Some(Some(&t.ident)),
            syn::GenericParam::Const(_) => Some(None),
            syn::GenericParam::Lifetime(_) => None,
        })
        .position(|t| t == Some(id))
}

/// SOUNDNESS R182 — file one WITHDRAWN candidate return type under `amb_ret_key`. Only a LOCAL nominal
/// type is recorded: `local_type_leaf` is the same refusal the drop route applies (a `std`/`core`/
/// `alloc`-rooted path names no local type, so a collision with one could never have been charged
/// anything), and recording what could not be charged is exactly the false uncertainty the 8-25% flood
/// measurement rejected.
/// SOUNDNESS R372 — `type_path` against the decl map's JOINED view, with the §E1 REACH COUNTER on the
/// CHANGED branch. An unchanged corpus row is not evidence the code ran, and the open question here is
/// how often a TYPE is resolved through a `#[cfg]`-twinned `use` at all — so it is counted, not assumed.
fn r372_type_path(ty: &syn::Type, uses_ty: &HashMap<String, String>) -> Option<String> {
    let tp = type_path(ty, uses_ty);
    if tp.as_deref().is_some_and(|t| t.contains(ALIAS_ALT_SEP))
        && candor_report::env::trace("CANDOR_ALIAS_DEBUG")
    {
        eprintln!("R372TY");
    }
    tp
}

/// SOUNDNESS R718 — the ownership fact for each index a field declaration can land in, read off the
/// SAME walk that produces the index entry (`type_path_b` for `fields`, `elem_type_b` for
/// `field_elem`), so the fact is about the leaf the index holds and cannot drift from it (§G).
fn field_borrow_of(ty: &syn::Type, uses_ty: &HashMap<String, String>) -> crate::model::FieldBorrow {
    let fb = crate::model::FieldBorrow {
        leaf: crate::lang::type_path_b(ty, uses_ty).map(|(_, b)| b),
        elem: crate::lang::elem_type_b(ty, uses_ty).map(|(_, b)| b),
        shared: Some(crate::lang::clone_peeled_ty(ty, &|p: &syn::Path| {
            crate::lang::expand(&crate::lang::path_to_string_lc(p), uses_ty)
        })),
    };
    // §E1 REACH COUNTER, on the CHANGED branch only: the whole-type test said BORROWED and at least one
    // index's own walk says OWNED — exactly the declarations whose answer this change moves.
    if candor_report::env::trace("CANDOR_ALIAS_DEBUG")
        && crate::lang::type_borrows(ty)
        && (fb.leaf == Some(false) || fb.elem == Some(false))
    {
        eprintln!("R718OWNB {}", crate::lang::type_path_b(ty, uses_ty).map(|(t, _)| t).unwrap_or_default());
    }
    fb
}

pub(crate) fn note_amb_ret(rets: &mut HashMap<String, Option<String>>, fn_leaf: &str, tp: &str) {
    if let Some(ty_leaf) = crate::lang::local_type_leaf(tp) {
        rets.insert(
            crate::model::amb_ret_key(fn_leaf, &ty_leaf),
            Some(crate::model::RET_AMB.to_string()),
        );
    }
}

/// SOUNDNESS R529c — THE FIELD MAPS OF BLOCK-LOCAL STRUCTS, keyed as the BODY sees each name
/// (`ITEM_SENTINEL + name`, R106's spelling — what a receiver of the body-local struct types as, a key no
/// module-level `H` can share). One authority for both callers: Pass A (`cache.rs`, over every block-local
/// struct of a FILE, typed against the file's top-level `use` map) and Pass B (`fninfo`, over ONE BODY's
/// structs, typed against that body's own map). A leaf `locals` declares more than once is DROPPED, never
/// merged: `collect_decls` would union two field maps into one entry and type a receiver of one struct by
/// the other's fields. A field typed by ANOTHER struct of `locals` is bound to that struct's sentinel
/// spelling, as its body sees it. Every other output of the walk is a throwaway.
pub(crate) fn block_local_field_index(
    locals: &[syn::Item],
    include_tests: bool,
    uses: &HashMap<String, String>,
    callable_aliases: &std::collections::HashSet<String>,
) -> (FieldIndex, FieldElemIndex) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for it in locals {
        if let syn::Item::Struct(st) = it {
            *seen.entry(st.ident.to_string()).or_default() += 1;
        }
    }
    let mut block_fields: FieldIndex = HashMap::new();
    let mut block_field_elem: FieldElemIndex = HashMap::new();
    if locals.is_empty() {
        return (block_fields, block_field_elem);
    }
    let mut u = uses.clone();
    for k in seen.keys() {
        u.insert(k.clone(), format!("{ITEM_SENTINEL}{k}"));
    }
    let mut cal = callable_aliases.clone();
    let mut twins: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let (mut fet, mut rets_, mut enum_, mut evt, mut timpl, mut tdecl, mut tf, mut dtf) = (
        HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(),
        HashMap::new(), HashMap::new(), HashMap::new());
    let (mut prim, mut ext, mut drops, mut lazy, mut stat) = (
        std::collections::HashSet::new(), std::collections::HashSet::new(),
        std::collections::HashSet::new(), std::collections::HashSet::new(),
        std::collections::HashSet::new());
    let (mut deref, mut consts, mut lmac, mut blanket, mut fbor) =
        (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    collect_decls(locals, include_tests, &mut u, &mut block_fields, &mut block_field_elem, &mut fet,
                  &mut rets_, &mut enum_, &mut evt, &mut timpl, &mut tdecl, &mut tf, &mut dtf, &mut prim,
                  &mut ext, &mut drops, &mut deref, &mut lazy, &mut consts, &mut lmac, &mut twins,
                  &mut blanket, &mut stat, &mut cal, &mut fbor);
    block_fields.retain(|k, _| seen.get(k) == Some(&1));
    block_field_elem.retain(|k, _| seen.get(k) == Some(&1));
    let tag = |m: &mut HashMap<String, HashMap<String, String>>| {
        *m = std::mem::take(m)
            .into_iter()
            .map(|(k, v)| (format!("{ITEM_SENTINEL}{k}"), v))
            .collect();
    };
    tag(&mut block_fields);
    tag(&mut block_field_elem);
    (block_fields, block_field_elem)
}

/// SOUNDNESS R474 — record a `#[macro_use] extern crate log` (see `model::MACRO_USE_LOG_PREFIX`).
///
/// THE DEFECT. `#[macro_use] extern crate log;` binds `trace!`..`error!` as BARE names, and a bare macro has no
/// `::`, so `visit_macro` formed no edge: tokio-reactor 0.1.12 `registration::Inner::poll_ready` logs through a
/// bare `debug!` (registration.rs:91) and read Log-silent on every arm, while the `use log::debug;` and
/// `log::debug!` spellings of the same call charge Log. Rustc accepts the attribute only at the crate root
/// (E0468), so any file reaching here with one is the root; it is also read inside a root `cfg_if!` arm, where
/// getrandom 0.1 writes it.
///
/// The cfg predicates are recorded, not evaluated: a cached Pass A fact cannot depend on the feature set.
fn record_macro_use_log(items: &[syn::Item], include_tests: bool, out: &mut std::collections::BTreeSet<String>) {
    fn one(e: &syn::ItemExternCrate, include_tests: bool, out: &mut std::collections::BTreeSet<String>) {
        use quote::ToTokens;
        // SOUNDNESS R2143 — any other crate's `#[macro_use]` (`cfg_attr` spellings included), recorded by name only
        if (include_tests || !is_cfg_test(&e.attrs))
            && !matches!(e.ident.to_string().as_str(), "log" | "std" | "core" | "alloc")
            && e.attrs.iter().any(|a| a.path().is_ident("macro_use") || a.path().is_ident("cfg_attr") && a.to_token_stream().to_string().contains("macro_use"))
        {
            out.insert(format!("{}{}", crate::model::MACRO_USE_DEP_PREFIX, e.ident));
        }
        if e.ident != "log" || (!include_tests && is_cfg_test(&e.attrs)) {
            return;
        }
        let Some(mu) = e.attrs.iter().find(|a| a.path().is_ident("macro_use")) else { return };
        let names = match &mu.meta {
            syn::Meta::List(l) => l
                .tokens
                .to_string()
                .split(',')
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(","),
            _ => "*".to_string(),
        };
        let cfgs: Vec<String> = e
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("cfg"))
            .filter_map(|a| match &a.meta {
                syn::Meta::List(l) => Some(l.tokens.to_string()),
                _ => None,
            })
            .collect();
        out.insert(format!("{}{names}\u{3}{}", crate::model::MACRO_USE_LOG_PREFIX, cfgs.join("\u{3}")));
    }
    for it in items {
        match it {
            syn::Item::ExternCrate(e) => one(e, include_tests, out),
            // `cfg_if! { if #[cfg(feature = "log")] { #[macro_use] extern crate log; } else { .. } }` — every arm is
            // read, and an arm's own cfg is not recorded: an arm this scan cannot place counts as present.
            syn::Item::Macro(m)
                if m.ident.is_none() && m.mac.path.segments.last().is_some_and(|s| s.ident == "cfg_if") =>
            {
                if let Ok(arms) =
                    syn::parse2::<crate::collector::CfgIfArms>(crate::model::respan_call_site(m.mac.tokens.clone()))
                {
                    for b in &arms.0 {
                        for st in &b.stmts {
                            if let syn::Stmt::Item(syn::Item::ExternCrate(e)) = st {
                                one(e, include_tests, out);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Pre-pass: index struct field types (`App -> { http: reqwest::Client }`) AND function return types
/// (`create_pool -> sqlx::Pool`), expanded via each module's `use` map. Recurses into modules like
/// `scan_items`. Field index keyed by struct leaf; return map keyed by fn leaf (ambiguous names dropped
/// by the caller). A name collision is rare and at worst yields a wrong (still verb-gated) classify.
#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_decls(
    items: &[syn::Item],
    include_tests: bool,
    uses: &mut HashMap<String, String>,
    fields: &mut FieldIndex,
    field_elem: &mut FieldElemIndex,
    field_elem_trait: &mut FieldElemTraitIndex,
    rets: &mut HashMap<String, Option<String>>,
    enum_tmp: &mut HashMap<String, Option<String>>,
    enum_variant_traits: &mut HashMap<String, Option<Vec<String>>>,
    trait_impls: &mut TraitImplIndex,
    local_traits: &mut HashMap<String, LocalTrait>,
    trait_fields: &mut TraitFieldIndex,
    // SOUNDNESS R562 — the `dyn`-only twin of `trait_fields`, same key space. See the write site.
    dyn_trait_fields: &mut TraitFieldIndex,
    prim_aliases: &mut std::collections::HashSet<String>,
    extern_fns: &mut std::collections::HashSet<String>,
    drop_types: &mut std::collections::HashSet<String>,
    deref_target: &mut HashMap<String, String>,
    lazy_statics: &mut std::collections::HashSet<String>,
    const_strings: &mut HashMap<String, String>,
    local_macros: &mut HashMap<String, String>,
    // SOUNDNESS R208 — the names this file defines MORE THAN ONCE with different templates. See
    // `FileDecls::macro_twins`; the cross-file half is in `merge_decls`.
    macro_twins: &mut std::collections::BTreeSet<String>,
    blanket_methods: &mut HashMap<String, String>,
    callable_statics: &mut std::collections::HashSet<String>,
    // R161 — `type NAME = <callable>` alias leaves. Collected in the SAME walk and the SAME arm as
    // `prim_aliases` (a `BareFn` RHS is non-nominal, so it already passes through there) so the two
    // questions about a `type` item cannot drift apart.
    callable_aliases: &mut std::collections::HashSet<String>,
    // SOUNDNESS R718 — `fields`' ownership twin. See `FileDecls::field_borrows`. Written at the two
    // arms that write `fields`/`field_elem` and nowhere else, so the key spaces cannot drift.
    field_borrows: &mut HashMap<String, HashMap<String, crate::model::FieldBorrow>>,
) {
    // R123: same one authority as `scan_items` — see `use_item_applies`.
    // SOUNDNESS R372 — THE SENTENCE THAT USED TO BE HERE WAS FALSE, and it is what licensed this
    // throwaway: "call paths are built from `scan_items`' map, which is where the collision matters."
    // NINE consumers read THIS map — `type_path` at named-field, tuple-field, enum tuple-variant
    // payload, enum struct-variant field and assoc-type positions, `elem_type` twice, and
    // `record_return` for free fns and for methods — and every one resolves a TYPE, which decides
    // receiver resolution, which decides dispatch, which decides whose effects attach to the caller.
    // Measured on two fixtures differing only in the ORDER of two cfg-gated `use` lines: with the `Fs`
    // arm first, both the `returns` route (`fn make() -> A`) and the `fields` route (`struct H { h: A }`)
    // are ABSENT; swapped, both charge `["Fs"]`. The uncollided control charges `["Fs"]` in every cell.
    // Still a throwaway, now with the reason stated honestly: the CONSUMER design is open, because
    // "push an extra edge" is right for a CALL and not obviously right for a TYPE — a receiver has one
    // type, not a set. R372 owns that question; this line is not evidence that it does not exist.
    let mut decl_use_alts: HashMap<String, Vec<String>> = HashMap::new();
    crate::lang::collect_item_uses(items, include_tests, uses, &mut decl_use_alts);
    // SOUNDNESS R372 — AND THE MAP IS NO LONGER A THROWAWAY. A name bound twice under `#[cfg]` leaves
    // `uses` holding whichever arm was written LAST, so the nine type consumers below resolved a TYPE by
    // SOURCE ORDER. Measured on two fixtures byte-identical except the order of the two `use` lines:
    // with the `Fs` arm first, `caller` (the `returns` route) and `field_caller` (the `fields` route) are
    // both ABSENT; swapped, both charge `["Fs"]`; the uncollided control charges in every cell. A §4
    // purity claim decided by which line the author happened to write first.
    //
    // `uses_ty` is the SAME map with every collided name replaced by its `ALIAS_ALT_SEP`-joined arm set —
    // the spelling R105 already gave the alias route, so the receiver-typing arm in `collector.rs`
    // (`any_arm_recordable` + `alias_join`) and `scan.rs`'s collision branch adjudicate the arms they are
    // handed instead of this pass silently picking one. It is passed ONLY to the type consumers: `uses`
    // itself also names the units this pass DECLARES, and a joined value there is what made R372's first
    // recorded attempt strictly WORSE than the defect (`make` vanished from the report entirely).
    let uses_ty_owned = decl_use_alts.values().any(|a| a.len() > 1).then(|| {
        let mut m = uses.clone();
        for (k, a) in &decl_use_alts {
            if a.len() > 1 {
                m.insert(k.clone(), a.join(&ALIAS_ALT_SEP.to_string()));
            }
        }
        m
    });
    let uses_ty: &HashMap<String, String> = uses_ty_owned.as_ref().unwrap_or(&*uses);
    record_macro_use_log(items, include_tests, macro_twins);
    // SOUNDNESS R1128 — an operator impl a MACRO generates (`forward_all_binop_to_ref_ref!(impl Rem for BigInt,
    // rem)`, num-bigint) has no `impl` item this pass can read its `Rhs` from, so a refusal keyed on the
    // visible impls alone would refuse the edge a macro-made `Rem<BigInt>` justifies. Any item-position macro
    // whose tokens name an operator trait files `*` (any `Rhs`) for every type-like ident beside it.
    for it in items {
        let syn::Item::Macro(im) = it else { continue };
        fn idents(ts: proc_macro2::TokenStream, out: &mut Vec<String>) {
            for t in ts {
                match t {
                    proc_macro2::TokenTree::Ident(i) => out.push(i.to_string()),
                    proc_macro2::TokenTree::Group(g) => idents(g.stream(), out),
                    _ => {}
                }
            }
        }
        let mut ids = Vec::new();
        idents(im.mac.tokens.clone(), &mut ids);
        const OPS: &[&str] = &["PartialEq", "PartialOrd", "Add", "Sub", "Mul", "Div", "Rem", "BitAnd", "BitOr", "BitXor", "Shl", "Shr",
            "AddAssign", "SubAssign", "MulAssign", "DivAssign", "RemAssign", "BitAndAssign", "BitOrAssign", "BitXorAssign", "ShlAssign", "ShrAssign"]; // R1177
        for tr in ids.iter().filter(|i| OPS.contains(&i.as_str())) {
            for ty in ids.iter().filter(|i| i.chars().next().is_some_and(|c| c.is_uppercase()) && !OPS.contains(&i.as_str())) {
                let k = crate::model::impl_rhs_key(tr, ty);
                if !matches!(rets.get(&k), Some(None)) {
                    rets.insert(k, Some("*".to_string()));
                }
            }
        }
    }
    for it in items {
        // LAZY/deferred static NAME collection (crate-wide) — a forcing site (any fn naming the static)
        // edges to its synthetic init unit, and the forcing site lives anywhere, so the name set must be
        // crate-wide (Pass A), exactly like the trait/return/extern indexes. The synthetic UNIT itself is
        // emitted in `scan_items`; this only records WHICH names are lazy statics so `CallCollector` can
        // recognise a force. `#[cfg(test)]`-gated statics are excluded unless tests are included.
        if lazy_unit_emitted(it, include_tests) {
            if let Some((name, _)) = lazy_static_unit(it) {
                lazy_statics.insert(name);
            }
        }
        // CONST-STRING index (crate-wide, Pass A) — `const NAME: &str = "lit"` / `static NAME: … = "lit"`
        // whose initializer is a PLAIN string literal (or a trivial `concat!` of literals). Keyed by NAME
        // (leaf); a later `client.post(format!("{}/x", NAME))` / `post(NAME)` resolves the host from this
        // map, feeding the SAME §1 host refinement as an inline literal (SPEC §1: a statically-known host,
        // even via a const, classifies Llm — parity with candor-java, where javac inlines a `static final
        // String`). ONLY literal-valued consts land here — a runtime-valued const contributes nothing, so
        // its call stays bare Net with the host masked (no fabrication). `#[cfg(test)]`-gated consts are
        // excluded from a production scan, matching the lazy-static / field discipline above.
        match it {
            // R101 — CALLABLE-STATIC index (crate-wide, Pass A), collected in the same walk and under the
            // same `#[cfg(test)]` discipline as the const-string index above. A `static`/`const` whose
            // declared type holds an `Fn`/`FnMut`/`FnOnce` inside a container or cell is an EXTERNALLY
            // INSTALLABLE callback: `static CB: OnceLock<Box<dyn Fn()>>` + `pub fn install(f) { CB.set(f) }`
            // is the canonical shape. The static itself has no binding site, so nothing typed it and
            // `if let Some(f) = CB.get() { f() }` bound `f` to no leaves at all — `leaves_are_callable` was
            // false, `f` was never hedged into `fn_typed_vars`, and `f()` resolved as a phantom free-fn and
            // disappeared: `fire` was ABSENT from `functions[]` while the program wrote a file (SOUNDNESS
            // R101, driver `pf_oncelock_cb`, strace ground truth). The paired control — the SAME callable
            // reached through a fn-typed PARAMETER — has always answered `Unknown`/`callback:unresolved
            // call` correctly; this converges the static path onto that answer rather than writing a
            // second one (§F1 item 3).
            syn::Item::Const(c) if include_tests || !is_cfg_test(&c.attrs) => {
                if let Some(v) = const_str_value(&c.expr) {
                    const_strings.insert(c.ident.to_string(), v);
                }
                if static_holds_callable(&c.ty, callable_aliases) {
                    callable_statics.insert(c.ident.to_string());
                }
            }
            syn::Item::Static(s) if include_tests || !is_cfg_test(&s.attrs) => {
                // SOUNDNESS R810's item-level twin: a `static mut` is assigned at run time
                // (`unsafe { P = user }`), so its initialiser is not its value at a use. Measured: the
                // initialiser was published as the write's path with no `incomplete`.
                let value = match s.mutability {
                    syn::StaticMutability::Mut(_) => {
                        if candor_report::env::trace("CANDOR_R810_DEBUG") && const_str_value(&s.expr).is_some() {
                            eprintln!("R810STATICMUT");
                        }
                        None
                    }
                    _ => const_str_value(&s.expr),
                };
                if let Some(v) = value {
                    const_strings.insert(s.ident.to_string(), v);
                }
                if static_holds_callable(&s.ty, callable_aliases) {
                    callable_statics.insert(s.ident.to_string());
                }
            }
            // LOCAL `macro_rules! NAME { (..) => { TEMPLATE }; .. }` — record NAME → the arm TOKENS (as a
            // string, cacheable) so a bare `NAME!(..)` can INLINE-EXPAND the template and see any I/O / local
            // call hidden in it. Without this a metavar-free effectful macro (`macro_rules! do_io { () => {
            // fs::write(..) } }`) read silent-pure (R48). Only a `macro_rules!` DEFINITION (which carries an
            // `ident`); an item-position macro INVOCATION (`foo!();`) has `ident: None` and is skipped.
            syn::Item::Macro(m)
                if (include_tests || !is_cfg_test(&m.attrs))
                    && m.ident.is_some()
                    && m.mac.path.is_ident("macro_rules") =>
            {
                if let Some(name) = &m.ident {
                    // I1 stage 3 (R1784) — a definition an expansion emitted is keyed apart (`model::EMITTED_MACRO_PREFIX`): it
                    // must not become an R208 twin of a source definition of the name in another module, and the collector
                    // reads it only for a name no source definition has.
                    let bare = name.to_string();
                    let emitted = m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_EMITTED_DEF_ATTR));
                    let name = if emitted { format!("{}{name}", crate::model::EMITTED_MACRO_PREFIX) } else { bare.clone() };
                    let tokens = m.mac.tokens.to_string();
                    // I1 stage 3 (D3) — a source and an emitted definition of one name in ONE file (`model::EMITTED_SHADOW_PREFIX`).
                    let other = if emitted { bare.clone() } else { format!("{}{bare}", crate::model::EMITTED_MACRO_PREFIX) };
                    if local_macros.get(&other).is_some_and(|t| *t != tokens) && !candor_report::env::switch("CANDOR_I1S3_SHADOW_OFF") {
                        macro_twins.insert(format!("{}{bare}", crate::model::EMITTED_SHADOW_PREFIX));
                    }
                    // SOUNDNESS R208 — two `#[cfg]`-gated definitions of one name are the commonest
                    // spelling of this, and within ONE file they are the ONLY spelling of it. A plain
                    // sequential redefinition (`macro_rules! go { .. }` twice, no attribute) is NOT
                    // ambiguous: Rust's textual shadowing makes the later definition the one an
                    // invocation below it expands, which is exactly what last-writer-wins already does.
                    // MEASURED — `r139_a_local_macro_template_counts_toward_the_body_shadow`'s
                    // "redefined-macro" case went ['Exec'] -> ['Exec','Unknown'] on the ungated rule,
                    // an `Unknown` over a program with one correct answer. `#[cfg]` twins have no
                    // textual order that means anything: only one arm compiles and this scan walks both.
                    //
                    // The `cfg\u{1f}` entries are this file's own bookkeeping (which names it has seen
                    // gated); `file_decls` strips them, so `FileDecls::macro_twins` carries names only.
                    let gate_key = format!("cfg\u{1f}{name}");
                    // SOUNDNESS R1919 — …and a definition inside a `#[cfg]`-gated inline module is gated through it, exactly as an impl
                    // there is an arm (R1897, `GatedModScope`): `#[cfg(unix)] mod a { macro_rules! k { W } }` beside `#[cfg(not(unix))]
                    // mod a { macro_rules! k {} }` with `#[macro_use]` and a bare `k!()` read the LAST arm alone, ABSENT over an executed
                    // write (cfgtwin `d1v7`, hand-written or produced). The pair now discloses as R208's own-attribute pair does.
                    let gated = crate::lang::has_cfg(&m.attrs) || (GatedModScope::active() && !crate::lang::r1919_off());
                    // I1 stage 3 (R1784) — a produced arm whose twin may be in hidden text (`mbe::cover_arm`) is a twin already.
                    if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_TWIN_DEF_ATTR)) {
                        macro_twins.insert(name.clone());
                    }
                    // cfg-twin lane A — a hand-written arm: the disclosure only, the expansion untouched.
                    if m.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_TWIN_HAND_DEF_ATTR)) {
                        macro_twins.insert(format!("{}{name}", crate::model::MACRO_TWIN_DISCLOSE_PREFIX));
                    }
                    if gated {
                        macro_twins.insert(gate_key.clone());
                    }
                    if local_macros.get(name.as_str()).is_some_and(|prev| *prev != tokens)
                        && (gated || macro_twins.contains(&gate_key))
                    {
                        macro_twins.insert(name.clone());
                    }
                    // SOUNDNESS R1144 (v052 audit) — ANY second, different definition of the name in this file (a
                    // sibling module's same-named macro, a textual redefinition): which one an invocation expands
                    // depends on module scope and textual order, which `local_macros` (one entry per name) does
                    // not hold. Recorded under `model::MACRO_REDEF_PREFIX`, which R208's disclosure never reads,
                    // so only the R1144 expansion consults it — and declines.
                    if local_macros.get(name.as_str()).is_some_and(|prev| *prev != tokens) {
                        macro_twins.insert(format!("{}{name}", crate::model::MACRO_REDEF_PREFIX));
                    }
                    local_macros.insert(name, tokens);
                }
            }
            // SOUNDNESS R1907 (b) — the `macro_rules!` NAMES an item-position `cfg_if!` arm writes (at any inline-module depth, nested
            // carriers included). Nothing above reads inside a carrier, so a definition there reached no index: a body `k!()` bound
            // to no visible definition and expanded to nothing (cfgtwin `d8v7`: the unix arm's macro, which a sibling hidden text
            // supplies, writes; the other arm's visible `macro_rules! k` is invisible to the engine). Filed under
            // `model::MACRO_HIDDEN_DEF_PREFIX`; the collector discloses a bare invocation of such a name that no visible definition binds.
            syn::Item::Macro(m)
                if (include_tests || !is_cfg_test(&m.attrs))
                    && m.ident.is_none()
                    && m.mac.path.segments.last().is_some_and(|s| s.ident == "cfg_if") =>
            {
                fn names(m: &syn::ItemMacro, depth: usize, out: &mut Vec<String>) {
                    let Ok(arms) = syn::parse2::<crate::collector::CfgIfArms>(crate::model::respan_call_site(m.mac.tokens.clone())) else {
                        return;
                    };
                    fn walk(items: &[syn::Item], depth: usize, out: &mut Vec<String>) {
                        for it in items {
                            match it {
                                syn::Item::Macro(x) if x.ident.is_some() && x.mac.path.is_ident("macro_rules") => {
                                    // An INERT definition (no ident followed by a call group or `!`, anywhere in its text: `=> ()`, `=> {}`) can
                                    // contribute no effect itself; where a `#[macro_use]` import binds the same name (the `warn!` no-op beside a
                                    // `#[macro_use] extern crate log;` arm, R474's shape) the import's charge is the other arm and nothing is hidden.
                                    fn acts(ts: proc_macro2::TokenStream) -> bool {
                                        use proc_macro2::TokenTree as T;
                                        let v: Vec<T> = ts.into_iter().collect();
                                        v.iter().enumerate().any(|(i, t)| match t {
                                            T::Group(g) => acts(g.stream()),
                                            T::Ident(_) => matches!(v.get(i + 1), Some(T::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis)
                                                || matches!(v.get(i + 1), Some(T::Punct(p)) if p.as_char() == '!'),
                                            _ => false,
                                        })
                                    }
                                    if let Some(n) = &x.ident {
                                        // an inert one is filed apart: the collector counts it unless a `#[macro_use]` import already binds the name
                                        out.push(if acts(x.mac.tokens.clone()) { n.to_string() } else { format!("\u{1}inert\u{1}{n}") });
                                    }
                                }
                                syn::Item::Macro(x)
                                    if x.ident.is_none() && depth < 8 && x.mac.path.segments.last().is_some_and(|s| s.ident == "cfg_if") =>
                                {
                                    names(x, depth + 1, out)
                                }
                                syn::Item::Mod(md) => {
                                    if let Some((_, inner)) = &md.content {
                                        walk(inner, depth, out);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    for b in &arms.0 {
                        let items: Vec<syn::Item> =
                            b.stmts.iter().filter_map(|st| if let syn::Stmt::Item(i) = st { Some(i.clone()) } else { None }).collect();
                        walk(&items, depth, out);
                    }
                }
                let mut v = Vec::new();
                names(m, 0, &mut v);
                for n in v {
                    match n.strip_prefix("\u{1}inert\u{1}") {
                        Some(i) => macro_twins.insert(format!("{}{i}", crate::model::MACRO_HIDDEN_INERT_PREFIX)),
                        None => macro_twins.insert(format!("{}{n}", crate::model::MACRO_HIDDEN_DEF_PREFIX)),
                    };
                }
            }
            _ => {}
        }
        // SOUNDNESS R1137/R1139 (v051 audit) — a crate TYPE declared under a primitive's name (`pub struct u8(i64)`):
        // from here on a typer answer of `u8` no longer identifies the primitive (`model::PRIM_SHADOW_KEY`).
        let shadow_ident = match it {
            syn::Item::Struct(x) => Some(&x.ident),
            syn::Item::Enum(x) => Some(&x.ident),
            syn::Item::Union(x) => Some(&x.ident),
            syn::Item::Type(x) => Some(&x.ident),
            _ => None,
        };
        if shadow_ident.is_some_and(|i| {
            let n = i.to_string();
            crate::model::PRIMITIVE_LEAVES.contains(&n.as_str()) || n == "str"
        }) {
            rets.insert(crate::model::PRIM_SHADOW_KEY.to_string(), Some("1".to_string()));
        }
        // SOUNDNESS R1186 — a nominal type this crate DECLARES (not a `type` alias, which may name a dependency's type).
        if let Some(i) = shadow_ident.filter(|_| !matches!(it, syn::Item::Type(_))) {
            rets.insert(crate::model::nominal_key(&i.to_string()), Some("1".to_string()));
        }
        // SOUNDNESS R1130 — the COMPARISON PAYLOAD of what the field indexes cannot hold: a struct field of TUPLE
        // type (`p: (Guard, i32)`, which `type_path` names nothing for) and every payload of an ENUM's variants
        // (`enum E { A(Guard), B { g: Guard } }`, which no per-enum field index records). A derived or
        // structural comparison runs each component's own impl; the collector reads these at `a.p == b.p` and
        // in the derive route. Walked by the collector's own `cmp_walk_decl`, under this file's `uses`.
        match it {
            syn::Item::Struct(s) if include_tests || !is_cfg_test(&s.attrs) => {
                let own: Vec<String> = s.generics.type_params().map(|t| t.ident.to_string()).collect();
                let is_param = |n: &str| own.iter().any(|o| o == n);
                let mut all = Vec::new();
                for (i, f) in s.fields.iter().enumerate() {
                    if has_cfg(&f.attrs) || !matches!(crate::lang::peel_ty_refs(&f.ty), syn::Type::Tuple(_)) {
                        continue;
                    }
                    let mut out = Vec::new();
                    crate::collector::cmp_walk_decl(&f.ty, uses, &is_param, &is_param, crate::collector::CmpRole::Value, &mut out, 0);
                    if out.is_empty() {
                        continue;
                    }
                    let fname = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_else(|| i.to_string());
                    file_decl_fact(rets, crate::model::cmp_field_key(&s.ident.to_string(), &fname), crate::collector::encode_cmp_payload(&out));
                    all.extend(out);
                }
                if !all.is_empty() {
                    all.sort_by(|a, b| a.0.cmp(&b.0));
                    all.dedup();
                    file_decl_fact(rets, crate::model::cmp_type_key(&s.ident.to_string()), crate::collector::encode_cmp_payload(&all));
                }
            }
            syn::Item::Enum(en) if include_tests || !is_cfg_test(&en.attrs) => {
                let own: Vec<String> = en.generics.type_params().map(|t| t.ident.to_string()).collect();
                let is_param = |n: &str| own.iter().any(|o| o == n);
                let mut all = Vec::new();
                for v in &en.variants {
                    if has_cfg(&v.attrs) {
                        continue;
                    }
                    for f in v.fields.iter().filter(|f| !has_cfg(&f.attrs)) {
                        crate::collector::cmp_walk_decl(&f.ty, uses, &is_param, &is_param, crate::collector::CmpRole::Value, &mut all, 0);
                    }
                }
                if !all.is_empty() {
                    all.sort_by(|a, b| a.0.cmp(&b.0));
                    all.dedup();
                    file_decl_fact(rets, crate::model::cmp_type_key(&en.ident.to_string()), crate::collector::encode_cmp_payload(&all));
                }
            }
            _ => {}
        }
        // SOUNDNESS R1495 — the facts `lang::dyn_alias_cell` is built from: an alias to a trait object files its leaves,
        // every OTHER type-namespace name files `""` (so the conflict rule withdraws a leaf that names anything else
        // anywhere in the crate), and the crate's own module names. See `lang::DYN_ALIASES`.
        if !candor_report::env::switch("CANDOR_R1495_OFF") {
            let other = |rets: &mut HashMap<String, Option<String>>, n: String| {
                file_decl_fact(rets, format!("{}{n}", crate::lang::DYN_ALIAS_PREFIX), String::new())
            };
            match it {
                syn::Item::Type(t) if include_tests || !is_cfg_test(&t.attrs) => {
                    let l = crate::lang::alias_rhs_object_leaves(&t.ty);
                    file_decl_fact(rets, format!("{}{}", crate::lang::DYN_ALIAS_PREFIX, t.ident), l.join(","));
                }
                syn::Item::Struct(x) => other(rets, x.ident.to_string()),
                syn::Item::Enum(x) => other(rets, x.ident.to_string()),
                syn::Item::Union(x) => other(rets, x.ident.to_string()),
                syn::Item::Trait(x) => other(rets, x.ident.to_string()),
                syn::Item::TraitAlias(x) => other(rets, x.ident.to_string()),
                syn::Item::Mod(m) => file_decl_fact(rets, format!("{}{}", crate::lang::LOCAL_MOD_PREFIX, m.ident), "1".to_string()),
                syn::Item::Use(u) => {
                    // A name a `use` binds from OUTSIDE the crate (not `crate`/`self`/`super`, not a sibling module).
                    let sibling = |r: &str| items.iter().any(|o| matches!(o, syn::Item::Mod(m) if m.ident == r));
                    fn walk(t: &syn::UseTree, root: Option<&str>, out: &mut Vec<(String, String)>) {
                        match t {
                            syn::UseTree::Path(p) => {
                                let r = root.map(str::to_string).unwrap_or_else(|| p.ident.to_string());
                                walk(&p.tree, Some(&r), out)
                            }
                            syn::UseTree::Name(n) => out.push((root.unwrap_or("").to_string(), n.ident.to_string())),
                            syn::UseTree::Rename(r) => out.push((root.unwrap_or("").to_string(), r.rename.to_string())),
                            syn::UseTree::Group(g) => g.items.iter().for_each(|i| walk(i, root, out)),
                            syn::UseTree::Glob(_) => {}
                        }
                    }
                    let mut bound = Vec::new();
                    walk(&u.tree, None, &mut bound);
                    for (root, name) in bound {
                        if !matches!(root.as_str(), "crate" | "self" | "super") && !sibling(&root) {
                            other(rets, name);
                        }
                    }
                }
                _ => {}
            }
        }
        match it {
            syn::Item::Struct(s) => {
                // SOUNDNESS R1624 — this declaration's OWN field entries, recorded beside the leaf-keyed ones under its
                // module-qualified path (see `QUAL_FIELDS`). The leaf entries already hold any same-leaf twin this file
                // declared earlier, so they are set aside, the arm below writes into fresh ones, and `r1624_restore` puts them
                // back exactly as the in-place inserts would have left them.
                let r1624_leaf = s.ident.to_string();
                let r1624_prev = QUAL_FIELDS.with(|c| c.borrow().is_some()).then(|| {
                    (fields.remove(&r1624_leaf), field_elem.remove(&r1624_leaf),
                     trait_fields.remove(&r1624_leaf), field_elem_trait.remove(&r1624_leaf))
                });
                // SOUNDNESS R1279/R1281 — the struct's type parameters, by position (`model::type_params_key`).
                file_decl_fact(rets, crate::model::type_params_key(&s.ident.to_string()),
                    s.generics.type_params().map(|t| t.ident.to_string()).collect::<Vec<_>>().join(","));
                for p in projection_names(&s.attrs) {
                    file_decl_fact(rets, crate::model::projection_of_key(&p), s.ident.to_string());
                }
                // SOUNDNESS R1281 — each named field's written type leaf and type arguments (`model::field_targs_key`).
                if let syn::Fields::Named(named) = &s.fields {
                    for f in named.named.iter().filter(|f| !has_cfg(&f.attrs)) {
                        let Some(fname) = &f.ident else { continue };
                        let mut t = &f.ty;
                        while let syn::Type::Reference(r) = t {
                            t = &r.elem;
                        }
                        let syn::Type::Path(tp) = t else { continue };
                        let Some(last) = tp.path.segments.last().filter(|_| tp.qself.is_none()) else { continue };
                        let syn::PathArguments::AngleBracketed(ab) = &last.arguments else { continue };
                        let args: Vec<String> = ab.args.iter().filter_map(|a| match a {
                            syn::GenericArgument::Type(syn::Type::Path(t)) if t.qself.is_none() => Some(
                                t.path.segments.iter().map(|s| s.ident.to_string()).collect::<Vec<_>>().join("::")),
                            syn::GenericArgument::Type(_) => Some("_".into()),
                            _ => None,
                        }).collect();
                        file_decl_fact(rets, crate::model::field_targs_key(&s.ident.to_string(), &fname.to_string()),
                            format!("{}|{}", last.ident, args.join(",")));
                    }
                }
                // VEIN A — A STRUCT'S GENERIC PARAMETER SHADOWS AN IMPORT OF THE SAME NAME. tower-http
                // declares `struct Trace<S, M, MakeSpan = DefaultMakeSpan, ..> { make_span: MakeSpan }`
                // beside `use super::MakeSpan;` (the TRAIT): the field's type is the PARAMETER, and
                // typing it through the `use` gave it the trait's path as a concrete type. That only
                // went unnoticed while the `use` value was the unusable literal `super::MakeSpan`; once
                // `self::`/`super::` values are anchored it became a real path, shadowed R476's
                // dispatch join, and `Trace::call` lost its `Log` (measured on the corpus A/B). Typing
                // the field with the parameter names unbound is what the no-collision spelling already
                // does, and it is rustc's scoping.
                let gen_shadowed: Vec<String> = s
                    .generics
                    .type_params()
                    .map(|t| t.ident.to_string())
                    .filter(|n| uses_ty.contains_key(n))
                    .collect();
                let uses_gen_owned = (!gen_shadowed.is_empty()).then(|| {
                    let mut m = uses_ty.clone();
                    for n in &gen_shadowed {
                        m.remove(n);
                    }
                    m
                });
                let uses_ty: &HashMap<String, String> = uses_gen_owned.as_ref().unwrap_or(uses_ty);
                // SOUNDNESS R1652/R1657 — and a parameter shadowing a nominal name this module DECLARES is the parameter too.
                let s_gen = crate::lang::shadow_generics(uses_ty, [&s.generics]);
                let uses_ty: &HashMap<String, String> = s_gen.as_ref().unwrap_or(uses_ty);
                // the struct's OWN generic bounds (`struct Pipe<T: Saver>` / `where T: Saver`) — so a field
                // typed as a bounded param resolves to its trait bound and dispatches (R31).
                let struct_bounds = generic_bounds_of_generics(&s.generics);
                // SOUNDNESS R476 — the POSITION probe. `struct_bounds` above carries only the bounds the
                // STRUCT wrote; a bound on the `impl` block is invisible here and lives in another item
                // (often another file). So each param is mapped to a marker naming its own POSITION and
                // `trait_leaves` is asked the SAME question with that map: whatever comes back names the
                // positions this field's type dispatches on. Asking the real resolver rather than
                // re-deriving "is this a bare param / `&B` / `Box<B>` / `Option<B>`" is the point — a
                // second copy of those rules is exactly how the two halves drift apart (§G).
                //
                // The position is the index in `generics.params` INCLUDING lifetimes and consts, because
                // that is what an impl's self-type argument list is positional against; a trailing
                // DEFAULTED param may be omitted there, and omitting a trailing one cannot shift a
                // preceding index. Lifetimes cannot be elided in an impl header, so the prefix aligns.
                let gen_probe: HashMap<String, Vec<String>> = s
                    .generics
                    .params
                    .iter()
                    .enumerate()
                    .filter_map(|(i, g)| match g {
                        // The marker carries the param's NAME as well as its position, because the join
                        // needs BOTH: the position to find the bound, and the name to tell a `fields`
                        // entry that is merely the parameter's own spelling (`"B"` — useless, and the
                        // thing that shadows the dispatch route) from one naming a REAL type reached by
                        // peeling a wrapper (`RwLock<T>` -> `loom::sync::RwLock`), which must be left
                        // alone. See `resolve_impl_bound_fields`; the 1,608-crate A/B is what
                        // distinguished them.
                        syn::GenericParam::Type(t) => Some((
                            t.ident.to_string(),
                            vec![format!("{i}\u{1f}{}", t.ident)],
                        )),
                        _ => None,
                    })
                    .collect();
                match &s.fields {
                    syn::Fields::Named(named) => {
                        let entry = fields.entry(s.ident.to_string()).or_default();
                        // SOUNDNESS R1464 — a field declared ONCE PER `#[cfg]` ARM with ONE type (tracing-futures'
                        // `#[cfg(feature = "std-future")] #[pin] inner: T` beside `#[cfg(not(..))] inner: T`) is
                        // present in every build with that type, so the skip below does not apply to it. Skipped,
                        // `self.inner` typed to nothing and `self.inner.spawn_obj(..)` on the `T: Spawn` it holds
                        // formed no edge, no key and no disclosure (EXECUTED, rustagent-r1246/fx/r1464; the one-arm
                        // control `fx/r1464c` charges the dispatch key). Admitted only where every arm wrote the SAME
                        // type (syn equality, spans ignored) — then whichever arm is built, the field is that type.
                        let cfg_twins: std::collections::HashSet<String> = {
                            let mut by: HashMap<String, Vec<&syn::Field>> = HashMap::new();
                            for f in named.named.iter() {
                                if let Some(n) = &f.ident {
                                    by.entry(n.to_string()).or_default().push(f);
                                }
                            }
                            by.into_iter()
                                .filter(|(_, v)| v.len() >= 2 && v.iter().all(|f| has_cfg(&f.attrs)) && v.iter().all(|f| f.ty == v[0].ty))
                                .map(|(n, _)| n)
                                .collect()
                        };
                        let mut cfg_twin_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
                        for f in &named.named {
                            // Skip `#[cfg(...)]`-gated fields: they aren't unconditionally present, so
                            // inferring effects through them mis-fires. (tokio's `resource_span:
                            // tracing::Span`, gated on the off-by-default `tracing` feature, otherwise made
                            // every `self.resource_span.in_scope(..)` read as Log — 452 phantom functions.)
                            if has_cfg(&f.attrs) {
                                let twin = f.ident.as_ref().map(|i| i.to_string())
                                    .filter(|n| cfg_twins.contains(n) && !candor_report::env::switch("CANDOR_R1464_OFF"));
                                match twin {
                                    Some(n) if cfg_twin_seen.insert(n.clone()) => {}
                                    _ => continue,
                                }
                            }
                            if let Some(name) = &f.ident {
                                // SOUNDNESS R718 — the ownership fact, recorded BEFORE the
                                // dispatch/concrete branch below chooses which index the TYPE lands in,
                                // because the question is about the DECLARATION and every branch below
                                // loses the `&`. Unconditional: a field the `trait_fields` route claims
                                // is still a field `resolve_impl_bound_fields` can later join INTO
                                // `fields`, and a key missing from here reads as owned.
                                //
                                // AND ASKED ALONG EACH INDEX'S OWN WALK, not of the whole type: the
                                // `&` in `HashMap<&'static str, Guard>` or `TempFile<&'a Path>` sits
                                // where neither walk goes, and a whole-type test WITHDREW the owned
                                // value's drop (EXECUTED: 1 drop each). See `model::FieldBorrow`.
                                field_borrows
                                    .entry(s.ident.to_string())
                                    .or_default()
                                    .entry(name.to_string())
                                    .or_default()
                                    .merge(field_borrow_of(&f.ty, uses_ty));
                                // Dispatch-typing first: `store: Box<dyn Store>` reads as concrete
                                // `Box` to `type_path`, which would shadow the CHA route.
                                let leaves = trait_leaves(&f.ty, &struct_bounds);
                                let had_trait_leaves = !leaves.is_empty();
                                if !leaves.is_empty() {
                                    // SOUNDNESS R562 — …AND, FROM THE SAME DECLARATION, WHETHER THE
                                    // BOUND WAS SPELLED `dyn`. `trait_leaves` collapses `dyn T`,
                                    // `impl T` and `T: Bound` into one list on purpose (every receiver
                                    // resolver wants all three); the imported-trait CHA is the one
                                    // consumer that must tell them apart. A SEPARATE index, keyed the
                                    // SAME WAY as `trait_fields` — (struct leaf, field name) — so the
                                    // erasure fact lives in the same key space as the resolution and
                                    // one struct's `dyn Serializer` field can NEVER license CHA on an
                                    // unrelated `T: Serializer` receiver. That is the R4 fabrication
                                    // door a crate-wide leaf-keyed union would have opened, and it is
                                    // the reason this is a twin index rather than a union into
                                    // `dyn_local_traits`.
                                    let dynl = crate::lang::dyn_trait_leaves_of(&f.ty);
                                    if !dynl.is_empty() {
                                        dyn_trait_fields
                                            .entry(s.ident.to_string())
                                            .or_default()
                                            .insert(name.to_string(), dynl);
                                    }
                                    // SOUNDNESS R1321 — the bound's WRITTEN qualification, which the leaf list drops.
                                    for (l, w) in crate::lang::written_bound_paths(&f.ty) {
                                        file_decl_fact(
                                            rets,
                                            crate::model::field_trait_qual_key(&s.ident.to_string(), &name.to_string(), &l),
                                            crate::lang::expand(&w, uses_ty),
                                        );
                                    }
                                    trait_fields
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(name.to_string(), leaves);
                                } else if let Some(ty) = r372_type_path(&f.ty, uses_ty) {
                                    entry.insert(name.to_string(), ty);
                                }
                                // SOUNDNESS R979 — the field's written type ARGUMENTS (through a same-module
                                // GENERIC alias, which the alias map skips), so `self.f.state_mut()?.go()`
                                // can type an accessor that returns the impl's type parameter.
                                if !had_trait_leaves {
                                    if let Some((target, args)) = field_type_args(&f.ty, uses_ty, items) {
                                        if let Some(t) = target {
                                            entry.insert(name.to_string(), t);
                                        }
                                        // SOUNDNESS R1630/R1631 — and under the struct's MODULE-QUALIFIED path, beside R1624's
                                        // qualified field types: the leaf-keyed fact is withdrawn as soon as a same-leaf twin
                                        // writes different arguments for the same field name (flate2's three `DeflateDecoder
                                        // { inner }`), which is exactly where R1624's proven owner has to read its OWN.
                                        QUAL_FIELDS.with(|c| {
                                            if let Some(q) = c.borrow_mut().as_mut() {
                                                let qual = qualify(uses.get(crate::lang::MODPATH_KEY).map_or("", String::as_str), &s.ident.to_string());
                                                q.file_args(&qual, &name.to_string(), &args);
                                            }
                                        });
                                        file_decl_fact(rets, crate::model::field_args_key(&s.ident.to_string(), &name.to_string()), args);
                                    }
                                }
                                // SOUNDNESS R238 — A FIELD-HELD CALLBACK IS A CALLBACK. `trait_leaves`
                                // above already records `handler: Box<dyn Fn()>` (a `Fn*` BOUND is a trait
                                // leaf), but the shapes that carry NO trait in their syntax — a bare
                                // `cb: fn(&i32) -> bool` pointer, a callable type ALIAS (`cb: Pred`), an
                                // `Option<fn(..)>` — recorded nothing here, so `v.retain(h.cb)` handed a
                                // caller-supplied body to an invoking adapter and the enclosing fn was
                                // ABSENT from `functions[]` entirely. `is_callable_type` is the ONE
                                // authority for that question (`seed_fn_typed_vars` asks it for
                                // PARAMETERS, which is why the parameter spelling of the same program
                                // already disclosed) — asked here so the field spelling gets the same
                                // answer instead of a second copy of the rule drifting from it.
                                //
                                // ADDITIVE, and that is load-bearing, not defensive: it runs only where
                                // `trait_leaves` found NOTHING, and it writes the synthetic `"Fn"` leaf
                                // into `trait_fields` while the `fields` entry above stays exactly as it
                                // was. R177 is the measured reason — the hedge DISPLACING a concrete
                                // element type took `h.run(p)` from `["Fs"]` to ABSENT — so this never
                                // replaces a leaf, it only supplies one where there was none.
                                //
                                // `"Fn"` matches no local trait — GIVEN no crate in scope defines one
                                // itself — so `dispatch_calls_for_trait_method` returns false for it and
                                // the only thing this entry can do is make `expr_is_fn_typed` answer true
                                // for `h.cb`, i.e. turn an omission into an `Unknown`. SOUNDNESS R272:
                                // that sentence was written here as a GUARANTEE and it is an ASSUMPTION;
                                // the condition, the executed counter-example and the reason the hedge is
                                // not simply re-spelled are stated once at `lang::leaves_are_callable`.
                                if !had_trait_leaves
                                    && crate::lang::is_callable_type(&f.ty, &struct_bounds, callable_aliases)
                                {
                                    // §E1 HIT COUNTER — an unchanged row is not evidence the new code
                                    // ran, and the two halves of R238 are reached by DIFFERENT routes:
                                    // this index entry feeds the pre-existing dispatch/`let` binders,
                                    // while the collector's own `Expr::Field` arm feeds the HOF-argument
                                    // position. They must be counted separately or a zero on one is read
                                    // as a zero on both.
                                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                        eprintln!("R238DECL {}.{}", s.ident, name);
                                    }
                                    trait_fields
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(name.to_string(), vec!["Fn".to_string()]);
                                }
                                // SOUNDNESS R476 — A BOUND ON THE `impl` BLOCK IS STILL A BOUND, and
                                // this records the half of that join the STRUCT knows. `Terminal<B>`
                                // with `impl<B: Backend> Terminal<B> { fn dims(&self) {
                                // self.backend.size() } }` produced NOTHING here: `struct_bounds` is
                                // empty, so `trait_leaves` returned empty, so `backend` never entered
                                // `trait_fields` and `resolve_recv_traits`' `Expr::Field` arm resolved
                                // to nothing — the dispatch machinery was never ENTERED. That is why
                                // it was silent at ZERO implementors too, where
                                // `dispatch_calls_for_trait_method` hedges `Unknown` by design and
                                // SPEC §4 requires it ("a local abstraction with no visible
                                // implementor … is disclosed indeterminacy, never silent purity").
                                // Measured pre-fix on a 6-cell matrix: the impl-bound spelling was
                                // ABSENT at 0, 1 AND 2 implementors while the struct-bound spelling
                                // hedged `Unknown` at 0 and charged `Fs` at 2.
                                //
                                // Only the POSITIONS are recorded; the bounds are elsewhere and the
                                // join is `resolve_impl_bound_fields`, after the crate-wide merge.
                                // Guarded on `!had_trait_leaves` for the R177 reason the R238 block
                                // above states: this may only SUPPLY a leaf where there was none, never
                                // displace one.
                                if !had_trait_leaves && !gen_probe.is_empty() {
                                    let at = gen_probe_positions(&f.ty, &gen_probe);
                                    if !at.is_empty() {
                                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                            eprintln!("R476GEN {}.{}", s.ident, name); // §E1 HIT COUNTER
                                        }
                                        trait_fields
                                            .entry(s.ident.to_string())
                                            .or_default()
                                            .insert(crate::model::tf_gen_field_key(&name.to_string()), at);
                                    }
                                }
                                // A COLLECTION-OF-TRAIT-OBJECTS field (`handlers: Vec<Box<dyn Handler>>`, or
                                // `Vec<T>` on `struct Registry<T: Handler>`) records its element DISPATCH
                                // leaves so `self.handlers.iter().for_each(|h| h.handle())` dispatches (R37
                                // field form). Uses the struct's own generic bounds for a bounded element.
                                let leaves = elem_trait_leaves(&f.ty, &struct_bounds, callable_aliases);
                                let had_elem_leaves = !leaves.is_empty();
                                if !leaves.is_empty() {
                                    field_elem_trait
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(name.to_string(), leaves);
                                }
                                // A COLLECTION field (`senders: Vec<Sender>`) records its element type so
                                // `self.senders[0].send()` / `for c in &self.senders` resolve the element.
                                // SOUNDNESS R482 — and NOT when that "type" is the struct's own generic
                                // PARAMETER while the element dispatches. See `elem_param_shadow`.
                                if let Some(e) = elem_type(&f.ty, uses_ty) {
                                    if had_elem_leaves && elem_param_shadow(crate::lang::strip_wrapped(&e), &gen_probe) {
                                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                            eprintln!("R482SHADOW {}.{} {e}", s.ident, name); // §E1
                                        }
                                    } else {
                                        field_elem
                                            .entry(s.ident.to_string())
                                            .or_default()
                                            .insert(name.to_string(), e);
                                    }
                                }
                                // SOUNDNESS R478 — THE ELEMENT ROUTE HAS R476's BLIND SPOT. `leaves` above
                                // is computed from `struct_bounds`, so `struct Reg<B> { bs: Vec<B> }` whose
                                // bound is written `impl<B: Backend> Reg<B>` records NOTHING, and every
                                // container spelling is silent at EVERY implementor count — including
                                // ZERO, the cell that makes it a resolution gap rather than a CHA-bound
                                // decision. Same probe, same join, one index over: ask the REAL resolver
                                // (`elem_trait_leaves` — never a second copy of its container/wrapper
                                // rules, §G) which generic POSITIONS this field's ELEMENT dispatches on,
                                // and let `resolve_impl_bound_fields` pair them with the impl blocks'
                                // bounds after the crate-wide merge. Additive exactly as R476 is: recorded
                                // only where the struct's own bounds answered nothing.
                                if !had_elem_leaves && !gen_probe.is_empty() {
                                    let at = gen_probe_elem_positions(&f.ty, &gen_probe, callable_aliases);
                                    if !at.is_empty() {
                                        if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                            eprintln!("R478ELEM {}.{}", s.ident, name); // §E1 HIT COUNTER
                                        }
                                        field_elem_trait
                                            .entry(s.ident.to_string())
                                            .or_default()
                                            .insert(crate::model::tf_gen_field_key(&name.to_string()), at);
                                    }
                                }
                            }
                        }
                    }
                    // TUPLE structs index by position (`"0"`, `"1"`), so a newtype-wrapped receiver
                    // (`self.0.run()`, chained `self.0.0`) resolves like a named field. Same
                    // `#[cfg]` rule.
                    syn::Fields::Unnamed(unnamed) => {
                        let entry = fields.entry(s.ident.to_string()).or_default();
                        for (i, f) in unnamed.unnamed.iter().enumerate() {
                            if has_cfg(&f.attrs) {
                                continue;
                            }
                            // SOUNDNESS R718 — the tuple position's half, keyed by the same string form
                            // (`"0"`) `fields`/`field_elem` use. `struct TupRef<'a>(pub &'a G)` is the
                            // newtype-over-a-borrow shape and fabricated `G::drop` at every `TupRef(r)`.
                            field_borrows
                                .entry(s.ident.to_string())
                                .or_default()
                                .entry(i.to_string())
                                .or_default()
                                .merge(field_borrow_of(&f.ty, uses_ty));
                            // SOUNDNESS R479 — THE TUPLE POSITION HAD NO GENERAL DISPATCH ROUTE AT ALL.
                            // The comment this replaces said `trait_fields` has no `Unnamed` arm and
                            // called that deliberate; the measurement says the deliberate part was the
                            // R238 narrowing, and the cost is a silence: `struct TupT<B>(pub B)` with
                            // `impl<B: Backend> TupT<B> { fn go(&self) { self.0.size() } }` was ABSENT
                            // from `functions[]` at every implementor count, and so was the plainest
                            // spelling of all — `struct T(pub Box<dyn Backend>)`, a newtype over a trait
                            // OBJECT, which needs no generics and no bound anywhere. `self.0` and
                            // `self.name` reach the SAME `resolve_recv_traits` `Expr::Field` arm keyed by
                            // the member's string form (`"0"`), so the only thing between them was this
                            // missing insert. Dispatch-typing FIRST, exactly as the `Named` arm does it:
                            // a `Box<dyn Backend>` reads as concrete `Box` to `type_path`, which would
                            // shadow the CHA route.
                            let leaves = trait_leaves(&f.ty, &struct_bounds);
                            let had_trait_leaves = !leaves.is_empty();
                            if had_trait_leaves {
                                if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                    eprintln!("R479TUP {}.{}", s.ident, i); // §E1 HIT COUNTER
                                }
                                trait_fields
                                    .entry(s.ident.to_string())
                                    .or_default()
                                    .insert(i.to_string(), leaves);
                            } else if let Some(ty) = r372_type_path(&f.ty, uses_ty) {
                                entry.insert(i.to_string(), ty);
                            }
                            // SOUNDNESS R1638 — the position's written type ARGUMENTS, under the struct's QUALIFIED path
                            // only (`QualIndexes::field_args`; the leaf-keyed R979 fact stays named-field-only), so a proven
                            // owner's `self.0` over `struct TlsStream<S>(ssl::SslStream<S>)` can say what it was instantiated with.
                            if !had_trait_leaves {
                                if let Some((_, args)) = field_type_args(&f.ty, uses_ty, items) {
                                    QUAL_FIELDS.with(|c| {
                                        if let Some(q) = c.borrow_mut().as_mut() {
                                            let qual = qualify(uses.get(crate::lang::MODPATH_KEY).map_or("", String::as_str), &s.ident.to_string());
                                            q.file_args(&qual, &i.to_string(), &args);
                                        }
                                    });
                                }
                            }
                            // SOUNDNESS R238 — the TUPLE-struct position of the named-field rule above;
                            // `struct Tup(fn(&i32) -> bool)` and `t.0` handed to an invoking adapter is
                            // the same program as `h.cb`. Keyed by POSITION, exactly as `fields` and
                            // `field_elem` are here. Additive over the general route just added, for the
                            // R177 reason the `Named` arm states: it may only supply a leaf where there
                            // is none.
                            if !had_trait_leaves
                                && crate::lang::is_callable_type(&f.ty, &struct_bounds, callable_aliases)
                            {
                                if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                    eprintln!("R238DECL {}.{}", s.ident, i); // §E1 HIT COUNTER
                                }
                                trait_fields
                                    .entry(s.ident.to_string())
                                    .or_default()
                                    .insert(i.to_string(), vec!["Fn".to_string()]);
                            }
                            // SOUNDNESS R479 — the impl-block half for a tuple position, the R476 probe
                            // against the same key space. `trait_fields` is keyed by the member's string
                            // form here too, so the join needs nothing tuple-specific.
                            if !had_trait_leaves && !gen_probe.is_empty() {
                                let at = gen_probe_positions(&f.ty, &gen_probe);
                                if !at.is_empty() {
                                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                        eprintln!("R479GEN {}.{}", s.ident, i); // §E1 HIT COUNTER
                                    }
                                    trait_fields
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(crate::model::tf_gen_field_key(&i.to_string()), at);
                                }
                            }
                            let leaves = elem_trait_leaves(&f.ty, &struct_bounds, callable_aliases);
                            let had_elem_leaves = !leaves.is_empty();
                            if !leaves.is_empty() {
                                field_elem_trait
                                    .entry(s.ident.to_string())
                                    .or_default()
                                    .insert(i.to_string(), leaves);
                            }
                            // SOUNDNESS R482 — see the `Named` arm and `elem_param_shadow`.
                            if let Some(e) = elem_type(&f.ty, uses_ty) {
                                if had_elem_leaves && elem_param_shadow(crate::lang::strip_wrapped(&e), &gen_probe) {
                                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                        eprintln!("R482SHADOW {}.{} {e}", s.ident, i); // §E1
                                    }
                                } else {
                                    field_elem
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(i.to_string(), e);
                                }
                            }
                            // SOUNDNESS R478 — the element route's impl-block half, tuple position.
                            if !had_elem_leaves && !gen_probe.is_empty() {
                                let at = gen_probe_elem_positions(&f.ty, &gen_probe, callable_aliases);
                                if !at.is_empty() {
                                    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                                        eprintln!("R478ELEM {}.{}", s.ident, i); // §E1 HIT COUNTER
                                    }
                                    field_elem_trait
                                        .entry(s.ident.to_string())
                                        .or_default()
                                        .insert(crate::model::tf_gen_field_key(&i.to_string()), at);
                                }
                            }
                        }
                    }
                    syn::Fields::Unit => {}
                }
                if let Some((pf, pe, pt, pet)) = r1624_prev {
                    let qual = qualify(uses.get(crate::lang::MODPATH_KEY).map_or("", String::as_str), &r1624_leaf);
                    QUAL_FIELDS.with(|c| {
                        if let Some(q) = c.borrow_mut().as_mut() {
                            q.file(&qual, fields.get(&r1624_leaf), field_elem.get(&r1624_leaf),
                                   trait_fields.get(&r1624_leaf), field_elem_trait.get(&r1624_leaf));
                            // SOUNDNESS R1723 — a declaration the default build does not compile (see `QualIndexes::cfg_off`).
                            if crate::lang::cfg_off_active() || crate::lang::is_cfg_inactive(&s.attrs) {
                                q.cfg_off.insert(qual.clone());
                            }
                            let e = q.params.entry(qual.clone()).or_default();
                            for t in s.generics.type_params() {
                                let n = t.ident.to_string();
                                if !e.contains(&n) {
                                    e.push(n);
                                }
                            }
                        }
                    });
                    r1624_restore(fields, &r1624_leaf, pf);
                    r1624_restore(field_elem, &r1624_leaf, pe);
                    r1624_restore(trait_fields, &r1624_leaf, pt);
                    r1624_restore(field_elem_trait, &r1624_leaf, pet);
                }
            }
            syn::Item::Fn(f) => {
                // SOUNDNESS R1652/R1657 — the fn's generics shadow a same-named declaration.
                let f_gen = crate::lang::shadow_generics(uses_ty, [&f.sig.generics]);
                let uses_ty: &HashMap<String, String> = f_gen.as_ref().unwrap_or(uses_ty);
                record_return(&f.sig, uses_ty, rets, None, callable_aliases, None, None);
                note_async_return(&f.sig, uses_ty, rets); // SOUNDNESS R1168
                note_err_return(&f.sig, uses_ty, rets, None, &Default::default()); // SOUNDNESS R1196
                // SOUNDNESS R1145 — see `model::gen_op_key`. Filed for every free fn, so a same-leaf twin withdraws it.
                let g = crate::lang::generic_operator_uses(&f.sig, &f.block, &Default::default(), None);
                file_decl_fact(rets, crate::model::gen_op_key(&f.sig.ident.to_string()), g.join(","));
            }
            // Enum SINGLE-PAYLOAD tuple variants (`enum Conn { Active(Sender) }`) — index `variant
            // leaf -> payload type` so a match arm `Conn::Active(s) => s.send()` types `s`. Only the
            // single-field tuple form is recorded; a leaf two enums share with conflicting payloads is
            // marked ambiguous (None) and dropped by the caller — never guess (the return-index rule).
            // STRUCT variants (`enum Msg { CbField { f: T } }`) are indexed too, per FIELD, under a
            // composite `"VariantLeaf::field"` key in these SAME two maps — see the `Fields::Named` arm
            // below (R77 residual).
            syn::Item::Enum(en) => {
                // SOUNDNESS R1652/R1657 — the enum's generics shadow a same-named declaration in its payload types.
                let en_gen = crate::lang::shadow_generics(uses_ty, [&en.generics]);
                let uses_ty: &HashMap<String, String> = en_gen.as_ref().unwrap_or(uses_ty);
                // SOUNDNESS R1279/R1281 — the enum's type parameters, by position (`model::type_params_key`).
                file_decl_fact(rets, crate::model::type_params_key(&en.ident.to_string()),
                    en.generics.type_params().map(|t| t.ident.to_string()).collect::<Vec<_>>().join(","));
                for p in projection_names(&en.attrs) {
                    file_decl_fact(rets, crate::model::projection_of_key(&p), en.ident.to_string());
                }
                // R77: the enum's OWN generic bounds (`enum Msg<T: Doer> { Cb(T) }`), mirroring the
                // struct field route just above — a bounded-generic single-field payload dispatches too.
                let enum_bounds = generic_bounds_of_generics(&en.generics);
                for v in &en.variants {
                    if has_cfg(&v.attrs) {
                        continue;
                    }
                    file_decl_fact(rets, crate::model::unit_variant_key(&en.ident.to_string(), &v.ident.to_string()),
                        if matches!(v.fields, syn::Fields::Unit) { "1" } else { "0" }.to_string());
                    match &v.fields {
                        syn::Fields::Unnamed(unnamed) if unnamed.unnamed.len() == 1 => {
                            let payload_ty = &unnamed.unnamed[0].ty;
                            let leaf = v.ident.to_string();
                            // R77: DISPATCH-TYPING FIRST — same precedence as the struct-field route just
                            // above ("Dispatch-typing first: `store: Box<dyn Store>` reads as concrete
                            // `Box` to `type_path`"). A BOUNDED GENERIC payload (`enum Msg<F: FnOnce() ->
                            // V> { Function(F) }`) is worse than that struct case: `type_path` doesn't
                            // just mis-name it, it SUCCEEDS — a bare generic ident IS a `Type::Path`, so
                            // `type_path` returns the literal, USELESS string `"F"` as if it were a real
                            // nominal type. Recording that into `enum_tmp` alongside the correct
                            // `enum_variant_traits` entry made this ONE variant collide with ITSELF
                            // crate-wide once R77's cross-index ambiguity guard shipped (moka's
                            // `ValueOrFunction::Function(F: FnOnce() -> V)`, measured in the 256-crate
                            // A/B): both maps had "Function", so the guard — designed for two DIFFERENT
                            // enums sharing a leaf — dropped a single variant's own correct dispatch claim
                            // as if it were a foreign collision. `else if` (not two independent `if`s)
                            // makes them mutually exclusive PER OCCURRENCE, exactly like the struct-field
                            // route, so a bounded-generic payload only ever contributes to
                            // `enum_variant_traits`, never also to `enum_tmp`.
                            let leaves = trait_leaves(payload_ty, &enum_bounds);
                            if !leaves.is_empty() {
                                match enum_variant_traits.get(&leaf) {
                                    None => {
                                        enum_variant_traits.insert(leaf, Some(leaves));
                                    }
                                    Some(Some(prev)) if *prev != leaves => {
                                        enum_variant_traits.insert(leaf, None); // conflicting leaf sets — ambiguous, drop
                                    }
                                    _ => {}
                                }
                            } else if let Some(tp) = r372_type_path(payload_ty, uses_ty) {
                                // VEIN A — ALSO under the ENUM-QUALIFIED key (`Enum\u{1e}Variant`), so a
                                // pattern that names its enum (`Self::Command(s)`, `E4::Command(s)`) is typed
                                // by ITS enum even when another enum's same-named variant carries a different
                                // payload and the leaf key below is withdrawn as ambiguous. Measured
                                // (hyper-util's socks v4/v5 `Command(Status)`): the two payloads only ever
                                // "agreed" because both were spelled `super::Status`; anchoring that spelling
                                // made them differ, the leaf was withdrawn, `status.fmt(f)` went untyped and
                                // the caller ABSENT over an executed write. `\u{1e}` cannot appear in an
                                // identifier, so this key space cannot meet the leaf keys or R77's
                                // `Variant::field` struct-variant keys.
                                // NOT for a payload that is one of the enum's own generic parameters
                                // (`enum Inner<R> { PassThrough(R) }`): `type_path` returns the useless
                                // literal `"R"` for it (the R77 note above), and typing the binding with it
                                // would only replace the leaf route's disclosure with a typed call to
                                // nothing. Measured on ureq's `CharsetDecoder::read`.
                                let qk = format!("{}\u{1e}{leaf}", en.ident);
                                let generic_payload = en.generics.type_params().any(|g| g.ident == tp.as_str());
                                if generic_payload {
                                    // fall through to the leaf key only
                                } else {
                                    file_payload(enum_tmp, qk, tp.clone());
                                }
                                file_payload(enum_tmp, leaf.clone(), tp); // conflicting payloads — ambiguous, drop
                            }
                        }
                        // R77 STRUCT-VARIANT FIELDS (the remaining half of the vein — SOUNDNESS.md R77):
                        // `enum Msg { CbField { f: Box<dyn Fn()> } }`. No binder mechanism existed for
                        // ANY struct-variant field before this, callable or concrete. Rather than a THIRD
                        // index, this writes into the SAME `enum_tmp`/`enum_variant_traits` maps the
                        // tuple-variant route above uses, under the composite key `"VariantLeaf::field"`
                        // — a Rust identifier can never contain `::`, so this key space is provably
                        // disjoint from every bare tuple-variant leaf already stored there (no new
                        // collision surface, and the EXISTING `drop_cross_ambiguous_enum_leaves` guard —
                        // and the EXISTING digest/merge/cache plumbing — cover it for free; see
                        // `lang::struct_variant_field_bindings` and `collector::enum_struct_variant_bindings`
                        // for the read side). Per-field, same dispatch-typing-first / `else if`
                        // mutual-exclusion precedence as every other route in this function; a `#[cfg]`
                        // field is skipped, matching the struct-field discipline above.
                        syn::Fields::Named(named) => {
                            let leaf = v.ident.to_string();
                            for f in &named.named {
                                if has_cfg(&f.attrs) {
                                    continue;
                                }
                                let Some(field_name) = &f.ident else { continue };
                                let key = format!("{leaf}::{field_name}");
                                let leaves = trait_leaves(&f.ty, &enum_bounds);
                                if !leaves.is_empty() {
                                    match enum_variant_traits.get(&key) {
                                        None => {
                                            enum_variant_traits.insert(key, Some(leaves));
                                        }
                                        Some(Some(prev)) if *prev != leaves => {
                                            enum_variant_traits.insert(key, None); // conflicting leaf sets — ambiguous, drop
                                        }
                                        _ => {}
                                    }
                                } else if let Some(tp) = r372_type_path(&f.ty, uses_ty) {
                                    file_payload(enum_tmp, key.clone(), tp); // conflicting payloads — ambiguous, drop
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            syn::Item::Type(it) => {
                note_result_alias(it, uses_ty, rets); // SOUNDNESS R1197(b)
                // A type alias to a NON-NOMINAL type (`type Inner = [u8; N]`, a slice/tuple/ptr/ref/fn,
                // or a bare primitive) names a type that has NO local impl block — so a call
                // `Inner::assoc()` resolves through the std/core inherent impl, NOT a same-named local
                // STRUCT's associated fn. Recording the alias lets resolution SKIP the local link, which
                // would otherwise fabricate the struct's effect: sled's `type Inner = [u8; CUTOFF]`
                // collided with `struct Inner`'s effectful `Default` (gen_temp_path → Clock+Env), so the
                // pure `IVec::inline`/`subslice` (calling the array's `Inner::default()`) inherited both.
                if is_non_nominal_type(&it.ty) {
                    prim_aliases.insert(it.ident.to_string());
                }
                // SOUNDNESS R1139 — and WHICH primitive, for a bare primitive alias (`type Word = u64`), so an
                // operator over a `Word`-typed value also reaches the crate's own `impl Add<D> for u64`
                // (`model::prim_alias_key`). One key per (alias, primitive), so two files that alias the name to
                // different primitives keep both instead of withdrawing the fact.
                if it.generics.params.is_empty() {
                    if let syn::Type::Path(tp) = &*it.ty {
                        if let Some(id) = tp.path.get_ident().filter(|_| tp.qself.is_none()) {
                            let p = id.to_string();
                            if crate::model::PRIMITIVE_LEAVES.contains(&p.as_str()) {
                                rets.insert(crate::model::prim_alias_key(&it.ident.to_string(), &p), Some("1".to_string()));
                            }
                        }
                    }
                }
                // SOUNDNESS R161 — and, independently, whether the alias names a CALLABLE. The two
                // questions overlap but neither implies the other: `type Inner = [u8; N]` is
                // non-nominal and not callable; `type Cb = Box<dyn Fn()>` is NOMINAL and callable, so
                // the `prim_aliases` arm above never sees it. Generic aliases are kept (unlike the
                // `mod_aliases` recorder, which skips them because it must substitute a PATH): whether
                // a `type Cb<T> = fn(T)` is invokable does not depend on the substitution.
                //
                // The empty `callable_aliases` argument is not an oversight: this is Pass A, the walk
                // that BUILDS the set, and an alias whose RHS is itself another alias would need a
                // completed index to resolve. Stated as the residual it is — a double alias
                // (`type A = fn(); type B = A;`) still reads pure through `B`.
                // R177 — the set is PRE-SEEDED for this file by `seed_callable_aliases`, so the
                // consult below sees a same-file chain (`type A = fn(); type B = A;`) and this insert is
                // idempotent for everything the pre-pass already found. Kept rather than deleted: the
                // pre-pass and this arm read the same `is_callable_type`, and leaving the walk's own
                // recorder in place means a shape the pre-pass ever fails to reach still lands here.
                if crate::lang::is_callable_type(&it.ty, &HashMap::new(), callable_aliases) {
                    callable_aliases.insert(it.ident.to_string());
                }
            }
            syn::Item::Trait(t) => {
                // SOUNDNESS R1151 — a `pub` trait can be implemented by a type this scan never sees
                // (`model::pub_trait_key`).
                if matches!(t.vis, syn::Visibility::Public(_)) {
                    rets.insert(crate::model::pub_trait_key(&t.ident.to_string()), Some("1".to_string()));
                }
                let e = local_traits.entry(t.ident.to_string()).or_default();
                e.count += 1;
                // SOUNDNESS R1957/R1958 (round 3) — where this trait is declared, crate-root-absolute (`inner::Sup`)
                let decl_mod = uses.get(crate::lang::MODPATH_KEY).cloned().unwrap_or_default();
                let dq = qualify(&decl_mod, &t.ident.to_string());
                if !e.decl_quals.contains(&dq) {
                    e.decl_quals.push(dq);
                }
                for ti in &t.items {
                    // R1037 — an associated type's bounds (`type Tf: Conv;`).
                    if let syn::TraitItem::Type(at) = ti {
                        let b = bound_leaves(&at.bounds);
                        let slot = e.assoc_types.entry(at.ident.to_string()).or_default();
                        for l in b {
                            if !slot.contains(&l) {
                                slot.push(l);
                            }
                        }
                    }
                    if let syn::TraitItem::Fn(m) = ti {
                        // `methods` holds only `&self`/`self` DISPATCH methods (its two uses — CHA on
                        // `t.method()` and the R36 trait-default fallback — are both receiver calls). An
                        // ASSOCIATED fn (`fn new()`, no receiver) is excluded, so the UFCS resolver (R53)
                        // never mis-reads `Trait::assoc(&x)` as a receiver call on `x`.
                        if matches!(m.sig.inputs.first(), Some(syn::FnArg::Receiver(_))) {
                            e.methods.insert(m.sig.ident.to_string());
                            // lane rust-floor-hedges-3 ((B) sqlx-core `BufferedSocket::flush`) — the nominal return a local trait DECLARES for a receiver member (`fn flush(&mut self) ->
                            // Flush<'_, Self>`), read only by `.await` over a call whose callee the bound formed (`model::local_trait_ret_key`).
                            if let (syn::ReturnType::Type(_, rt), None) = (&m.sig.output, m.sig.asyncness) {
                                if let Some(tp) = crate::lang::type_path(rt, uses_ty) {
                                    file_decl_fact(rets, crate::model::local_trait_ret_key(&t.ident.to_string(), &m.sig.ident.to_string()), tp);
                                }
                            }
                            // SOUNDNESS R1347 — a receiver method declared `-> Self::<Assoc>` (`model::trait_ret_assoc_key`).
                            if let syn::ReturnType::Type(_, rt) = &m.sig.output {
                                if let syn::Type::Path(tp) = &**rt {
                                    let segs: Vec<String> = tp.path.segments.iter().map(|x| x.ident.to_string()).collect();
                                    if tp.qself.is_none() && segs.len() == 2 && segs[0] == "Self" {
                                        let slot = e.assoc_types.entry(crate::model::trait_ret_assoc_key(&m.sig.ident.to_string())).or_default();
                                        if !slot.contains(&segs[1]) {
                                            slot.push(segs[1].clone());
                                        }
                                    }
                                }
                            }
                            // SOUNDNESS R1208 — the DECLARED receiver rank, for a member with no default body (its
                            // only units are impls, which no `<Trait>::<member>` key names); a conflict reads "".
                            let k = crate::model::trait_rank_key(&t.ident.to_string(), &m.sig.ident.to_string());
                            let r = crate::model::recv_rank(&m.sig).to_string();
                            match blanket_methods.get(&k) {
                                Some(prev) if *prev != r => { blanket_methods.insert(k, String::new()); }
                                Some(_) => {}
                                None => { blanket_methods.insert(k, r); }
                            }
                        } else {
                            // R776 — recorded in its OWN set; see `LocalTrait::assoc` for why the two
                            // must not mix.
                            e.assoc.insert(m.sig.ident.to_string());
                        }
                    }
                }
                // Supertrait bounds (`trait Sub: Super`) — a Super method is callable on a Sub receiver.
                for s in bound_leaves(&t.supertraits) {
                    if !e.supertraits.contains(&s) {
                        e.supertraits.push(s);
                    }
                }
                // SOUNDNESS R1957/R1958 (round 2) — and each one's written path, expanded where it was written
                for b in &t.supertraits {
                    let syn::TypeParamBound::Trait(tb) = b else { continue };
                    if matches!(tb.modifier, syn::TraitBoundModifier::Maybe(_)) {
                        continue;
                    }
                    let Some(l) = tb.path.segments.last().map(|x| x.ident.to_string()) else { continue };
                    let w = tb.path.segments.iter().map(|x| x.ident.to_string()).collect::<Vec<_>>().join("::");
                    // round 3 — two readings of the written path, `\u{2}`-joined: as `expand` answers it, and taken RELATIVE to the
                    // declaring module (the 2018 uniform-path rule: `id_private::IdPrivate` names this module's `id_private`). A
                    // supertrait is the crate-local trait of its leaf only when one reading names that trait's DECLARATION exactly
                    // (`super_local`); a re-export, an alias, a glob-reached or otherwise unproven path is not.
                    // a LEADING `::` is kept on the recorded path: in edition 2018+ it names an extern crate, never a local module
                    // (`super_origins`); readers that do not decide the origin strip it (`super_written`, `super_local_r3`).
                    let full = if tb.path.leading_colon.is_some() {
                        format!("::{w}")
                    } else {
                        let x = crate::lang::expand(&w, uses);
                        let rel = qualify(&decl_mod, &x);
                        format!("{x}\u{2}{rel}")
                    };
                    let pair = (l, full);
                    if !e.super_paths.contains(&pair) {
                        e.super_paths.push(pair);
                    }
                }
            }
            // A foreign (`extern "C" { fn system(..); }`) function declaration: the body lives in
            // another language and is the canonical unknowable boundary. Record every declared name so a
            // safe-wrapper call to it (`unsafe { system(cmd) }`) DISCLOSES Unknown instead of reading
            // silent-pure — a bare leaf with no local def and no classification would otherwise fall
            // through to pure (the FFI safe-wrapper under-report). We can't know the effect (Fs vs Net vs
            // Exec), so Unknown is the honest signal, exactly as for an unresolved callback.
            syn::Item::ForeignMod(fm) => {
                for fi in &fm.items {
                    if let syn::ForeignItem::Fn(f) = fi {
                        extern_fns.insert(f.sig.ident.to_string());
                    }
                }
            }
            // SOUNDNESS R732 — THE SAME DECLARATION IN A MACRO'S SPELLING. `windows_targets::link!(
            // "kernel32.dll" "system" fn F(..))` expands to exactly the `extern` block the arm above
            // reads, and an item-position invocation of it recorded nothing, so a safe wrapper calling
            // `F` read silent-pure. Item level only: a `link!` inside a FUNCTION BODY is scoped to that
            // body, and is answered there — see `body_declared_externs` (R754) — rather than by widening
            // this crate-wide leaf set to a name no other body can reach.
            syn::Item::Macro(m) if m.ident.is_none() && (include_tests || !is_cfg_test(&m.attrs)) => {
                if let Some(n) = crate::lang::link_macro_fn_name(&m.mac) {
                    if candor_report::env::trace("CANDOR_VEINE_INSTR") {
                        eprintln!("VEINE_LINKITEM\t{n}"); // §E1 REACH PROBE
                    }
                    extern_fns.insert(n);
                }
            }
            syn::Item::Impl(im) if crate::model::is_derive_synth(&im.attrs) => {} // R1146: published only, no Pass A fact
            syn::Item::Impl(im) => {
                let self_ty = crate::lang::impl_key_avoiding_free_fns(im, items, uses); // R1034
                // SOUNDNESS R1652/R1657 — the impl's generics shadow a same-named declaration in every type it writes.
                let im_gen = crate::lang::shadow_generics(uses_ty, [&im.generics]);
                let uses_ty: &HashMap<String, String> = im_gen.as_ref().unwrap_or(uses_ty);
                // SOUNDNESS R1652/R1657 — a `-> Self` return's type, qualified at its origin: only for a self type written as
                // ONE bare segment this module declares (`impl Holder`), never `impl super::Holder` or a generic.
                let self_origin: Option<String> = match &*im.self_ty {
                    syn::Type::Path(sp) if sp.qself.is_none() && sp.path.leading_colon.is_none() && sp.path.segments.len() == 1 => {
                        crate::lang::anchor_origin(&sp.path.segments[0].ident.to_string(), uses_ty)
                    }
                    _ => None,
                };
                // SOUNDNESS R451 — the impl's own generic type-param names, and the self type LEAF only
                // when it is NOT one of them. A blanket `impl<T> Trait for T` names every type at once,
                // so an impl-qualified return key written from it would claim `T::get -> R` for whatever
                // the receiver happened to be; `record_return` gets `None` and the chain walk is left
                // exactly as it was. Computed once per impl, not per method.
                let impl_generic_params: std::collections::HashSet<String> = im
                    .generics
                    .params
                    .iter()
                    .filter_map(|g| match g {
                        syn::GenericParam::Type(t) => Some(t.ident.to_string()),
                        _ => None,
                    })
                    .collect();
                let impl_key_ty = self_ty
                    .clone()
                    .filter(|t| !impl_generic_params.contains(t));
                // SOUNDNESS R476 — the OTHER half of the impl-bound join: for `impl<B: Backend>
                // Terminal<B>`, record that generic POSITION 0 of `Terminal` is bounded by `Backend`.
                // Every impl block counts, inherent or trait: inside either, `self.backend` really is
                // `B: Backend` and the method really does compile, which is the only question. The
                // trait leaf is part of the KEY so that two files bounding one position union rather
                // than the later file's entry winning (`merge_decls` inserts per key), and because a
                // repeated bound is then idempotent rather than order-dependent.
                if let (Some(sty), syn::Type::Path(sp)) = (&self_ty, &*im.self_ty) {
                    let impl_bounds = generic_bounds_of_generics(&im.generics);
                    if !impl_bounds.is_empty() {
                        if let Some(syn::PathArguments::AngleBracketed(args)) =
                            sp.path.segments.last().map(|seg| &seg.arguments)
                        {
                            for (i, a) in args.args.iter().enumerate() {
                                let syn::GenericArgument::Type(syn::Type::Path(ap)) = a else { continue };
                                let Some(id) = ap.path.get_ident() else { continue };
                                let Some(bounds) = impl_bounds.get(&id.to_string()) else { continue };
                                for tr in bounds {
                                    trait_fields
                                        .entry(sty.clone())
                                        .or_default()
                                        .insert(crate::model::tf_impl_bound_key(i, tr), vec![tr.clone()]);
                                }
                            }
                        }
                    }
                }
                // BLANKET impl (`impl<T> Trait for T` / `impl<T: Bound> Trait for T`): the self type IS one of
                // the impl's own generic type params, so the impl provides `Trait`'s methods for EVERY type
                // (bounded → every type meeting the bound). A `x.method()` that resolves to no CONCRETE
                // `X::method` is then this blanket body — but its qual is `<param>::method` (`T::method`), so
                // a keyed lookup on the receiver's type missed it silent-pure (R45). Record `method-leaf ->
                // the blanket self-param name` so scan.rs can edge an unresolved call to the blanket body via
                // `by_tail2["<param>::method"]`. Ambiguous (two blankets share a leaf) → "" sentinel, dropped.
                if let (Some((None, _, _)), Some(sty)) = (&im.trait_, &self_ty) {
                    let is_blanket = matches!(&*im.self_ty, syn::Type::Path(p)
                        if p.qself.is_none()
                            && p.path.get_ident().is_some_and(|id| im.generics.params.iter().any(|g|
                                matches!(g, syn::GenericParam::Type(t) if &t.ident == id))));
                    if is_blanket {
                        // SOUNDNESS R1202 — and WHICH TRAIT has a blanket impl, under a reserved key no method leaf
                        // can equal: a method of it is a candidate at every method-call site with the trait in scope.
                        if let Some((_, tp, _)) = &im.trait_ {
                            if let Some(seg) = tp.segments.last() {
                                blanket_methods.insert(crate::model::blanket_trait_key(&seg.ident.to_string()), sty.clone());
                            }
                        }
                        for ii in &im.items {
                            if let syn::ImplItem::Fn(m) = ii {
                                let leaf = m.sig.ident.to_string();
                                match blanket_methods.get(&leaf) {
                                    Some(prev) if prev != sty => { blanket_methods.insert(leaf, String::new()); }
                                    Some(_) => {}
                                    None => { blanket_methods.insert(leaf, sty.clone()); }
                                }
                            }
                        }
                    }
                }
                // SOUNDNESS R1208 — a blanket impl for every REFERENCE (`impl<T> Tr for &T`, `for &mut T`) is a blanket
                // too: it supplies `Tr`'s methods to `&x` / `&mut x` of every type, one autoref step later than the plain
                // form, so a method-call site must see it. Recorded under its own reserved key with the reference form.
                if let (Some((None, tp, _)), syn::Type::Reference(rf)) = (&im.trait_, &*im.self_ty) {
                    let over_param = matches!(&*rf.elem, syn::Type::Path(p)
                        if p.qself.is_none()
                            && p.path.get_ident().is_some_and(|id| im.generics.params.iter().any(|g|
                                matches!(g, syn::GenericParam::Type(t) if &t.ident == id))));
                    if let (true, Some(seg)) = (over_param, tp.segments.last()) {
                        let form = if rf.mutability.is_some() { "2" } else { "1" };
                        let k = crate::model::blanket_ref_trait_key(&seg.ident.to_string());
                        match blanket_methods.get(&k) {
                            Some(prev) if prev != form => { blanket_methods.insert(k, String::new()); }
                            Some(_) => {}
                            None => { blanket_methods.insert(k, form.to_string()); }
                        }
                    }
                }
                // SOUNDNESS R1131 — an operator impl on `&Name`, whose methods are keyed `&Name::m`
                // (`lang::operator_ref_self`): filed so the operator site can reach it ADDITIVELY. Keyed by the
                // trait's resolved leaf, as `trait_impls` is.
                if let (Some((_, tr, _)), Some((_, ty))) = (&im.trait_, crate::lang::operator_ref_self(im, uses)) {
                    if let Some(leaf) = tr.segments.last() {
                        let key = crate::lang::impl_trait_leaf(tr, uses).unwrap_or_else(|| leaf.ident.to_string());
                        let k = crate::model::impl_ref_self_key(&key, &ty);
                        if !matches!(rets.get(&k), Some(None)) {
                            rets.insert(k, Some("&".to_string()));
                        }
                    }
                }
                if let Some((_, tr, _)) = &im.trait_ {
                    if let Some(leaf) = tr.segments.last() {
                        // SOUNDNESS R1128 — an operator trait's written `Rhs` (`model::impl_rhs_key`), keyed by the
                        // self type with REFERENCES PEELED: `impl Rem<&BigInt> for &BigInt` is the `BigInt % BigInt`
                        // impl, and leaving it out (its own unit is not even `BigInt::rem`) read every `a % b` over
                        // BigInt as having only the scalar `Rhs`es — a real edge refused (num-bigint, measured).
                        let key = crate::lang::impl_trait_leaf(tr, uses).unwrap_or_else(|| leaf.ident.to_string());
                        let peeled_self = match crate::lang::peel_ty_refs(&im.self_ty) {
                            syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().map(|s| s.ident.to_string()),
                            _ => None,
                        };
                        if let (Some(ty), true) = (peeled_self.as_ref(), matches!(key.as_str(), "PartialEq" | "PartialOrd" | "Add" | "Sub" | "Mul" | "Div" | "Rem"
                            | "BitAnd" | "BitOr" | "BitXor" | "Shl" | "Shr"
                            // SOUNDNESS R1177 — the compound-assignment family: its `Rhs` and its primitive impls (R1157) too.
                            | "AddAssign" | "SubAssign" | "MulAssign" | "DivAssign" | "RemAssign" | "BitAndAssign" | "BitOrAssign"
                            | "BitXorAssign" | "ShlAssign" | "ShrAssign"))
                        {
                            let tyl = ty.rsplit("::").next().unwrap_or(ty).to_string();
                            let rhs = match &leaf.arguments {
                                syn::PathArguments::AngleBracketed(a) => a.args.iter().find_map(|g| match g {
                                    syn::GenericArgument::Type(t) => Some(t),
                                    _ => None,
                                }),
                                _ => None,
                            };
                            let r = match rhs {
                                None => "Self".to_string(),
                                Some(t) => {
                                    let t = crate::lang::peel_ty_refs(t);
                                    match t {
                                        syn::Type::Path(p) if p.qself.is_none() => {
                                            let l = p.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                                            let generic = p.path.get_ident().is_some_and(|id| im.generics.params.iter().any(|g|
                                                matches!(g, syn::GenericParam::Type(gt) if &gt.ident == id)));
                                            if generic { "*".to_string() } else if l == "Self" || l == tyl { "Self".to_string() } else { l }
                                        }
                                        _ => "*".to_string(),
                                    }
                                }
                            };
                            // Filed in `rets` (a string fact), NOT `trait_impls`, whose every key is read as a trait
                            // name by the CHA and local-type passes. One file unions its own impls; a second file's
                            // different set withdraws the key at the merge, which reads as today's edge.
                            // SOUNDNESS R1157 — a primitive self type: macro-made (`MBE_PRIM_ATTR`) or hand-written.
                            if crate::model::PRIMITIVE_LEAVES.contains(&tyl.as_str()) {
                                let mbe = im.attrs.iter().any(|a| a.path().is_ident(crate::model::MBE_PRIM_ATTR));
                                rets.insert(crate::model::prim_op_key(&key, &tyl, mbe), Some("1".to_string()));
                            }
                            let k = crate::model::impl_rhs_key(&key, &tyl);
                            let mut set: Vec<String> = match rets.get(&k) {
                                Some(Some(v)) => v.split(',').map(str::to_string).collect(),
                                _ => Vec::new(),
                            };
                            if !set.contains(&r) {
                                set.push(r);
                                set.sort();
                            }
                            if !matches!(rets.get(&k), Some(None)) {
                                rets.insert(k, Some(set.join(",")));
                            }
                        }
                    }
                }
                // `impl Trait for Type` — a CHA edge from the trait leaf to the implementing type.
                if let (Some((_, tr, _)), Some(ty)) = (&im.trait_, &self_ty) {
                    if let Some(leaf) = tr.segments.last() {
                        // SOUNDNESS R828 — keyed by the trait's REAL leaf: a renamed import
                        // (`use super::T10 as Renamed; impl Renamed for M10`) is filed under `T10`.
                        let key = crate::lang::impl_trait_leaf(tr, uses).unwrap_or_else(|| leaf.ident.to_string());
                        trait_impls.entry(key.clone()).or_default().push(ty.clone());
                        // SOUNDNESS R1723 (exposed blanket) — see `model::blanket_impl_key`.
                        if im.generics.type_params().any(|g| g.ident == ty.as_str()) {
                            rets.insert(crate::model::blanket_impl_key(&key), Some("1".to_string()));
                            // SOUNDNESS R1657 (bound projection) — the blanket's own bound LEAVES on its self parameter, one
                            // `+`-joined list per impl (`;` between impls), so a bounded generic can be told it CANNOT be
                            // covered (`model::blanket_bounds_key`).
                            let b = crate::lang::generic_bounds_of_generics(&im.generics).get(ty.as_str()).cloned().unwrap_or_default();
                            let k = crate::model::blanket_bounds_key(&key);
                            let joined = b.join("+");
                            let v = match rets.get(&k).cloned().flatten() {
                                Some(prev) => format!("{prev};{joined}"),
                                None => joined,
                            };
                            rets.insert(k, Some(v));
                        }
                        // SOUNDNESS R1186 — a hand-written conversion: filed under its SOURCE type (`model::from_impl_key`).
                        if matches!(key.as_str(), "From" | "TryFrom") {
                            for (src, tgt, bare) in crate::lang::from_impl_facts(im, leaf, ty, uses) {
                                rets.insert(crate::model::from_impl_key(&src, &key, &tgt, bare), Some("1".to_string()));
                                rets.insert(crate::model::from_src_key(&src), Some("1".to_string()));
                                rets.insert(crate::model::FROM_ANY_KEY.to_string(), Some("1".to_string())); // R1196
                            }
                        }

                        // A LOCAL `impl Drop for Type` — its `drop` body runs at scope exit, an implicit
                        // edge the syntactic call graph doesn't otherwise model. Record the type leaf so a
                        // fn that BINDS a value of this type inherits the (already-scanned) `Type::drop`
                        // body's effects (drop-glue under-report). LOCAL types only — never fabricate a drop
                        // edge for an external type whose Drop we can't see.
                        if leaf.ident == "Drop" {
                            drop_types.insert(ty.clone());
                        }
                        // A LOCAL `impl Deref for T { type Target = U }` — `t.method()` AUTO-DEREFS to U's
                        // method (Rust auto-deref). Record T-leaf -> U-leaf so a method that resolves on no
                        // `T::method` retries on `U::method` (the user-Deref analog of the Box/Arc/Rc peel; a
                        // newtype `impl Deref` dropped `wrapper.method()` to silent-pure — corpus find).
                        // `.clone()` stays guarded elsewhere, so the pointer-clone fabrication can't recur.
                        // SOUNDNESS R1168 — a LOCAL `impl Future for T { type Output = O }`: what `t.await` evaluates to
                        // (`Result`/`Option`-unwrapped, as the return index records an `async fn`'s value), so the strict
                        // typer answers `x.await` with `O` and not with `x`'s own type (`model::future_output_key`).
                        if leaf.ident == "Future" {
                            for it in &im.items {
                                if let syn::ImplItem::Type(at) = it {
                                    if at.ident == "Output" {
                                        let kl = ty.rsplit("::").next().unwrap_or(ty).to_string();
                                        let o = r372_type_path(crate::lang::unwrap_result_option(&at.ty), uses_ty).unwrap_or_default();
                                        file_decl_fact(rets, crate::model::future_output_key(&kl), o);
                                    }
                                }
                            }
                        }
                        if leaf.ident == "Deref" {
                            for it in &im.items {
                                if let syn::ImplItem::Type(at) = it {
                                    if at.ident == "Target" {
                                        // SOUNDNESS R1630 — `impl<T> Deref for DontDrop<T> { type Target = T; }`: the target is
                                        // the impl's own type PARAMETER, so `r372_type_path` below names no type (`T`) and the
                                        // auto-deref chase stopped there. File the parameter's POSITION in the impl's written
                                        // self-type arguments; the call site reads the instantiation off the receiver FIELD's
                                        // written arguments (`model::deref_param_key`). Twins that disagree withdraw it.
                                        if let (syn::Type::Path(tp), syn::Type::Path(sp)) = (&at.ty, &*im.self_ty) {
                                            let param = tp.qself.is_none().then(|| tp.path.get_ident()).flatten().map(|i| i.to_string())
                                                .filter(|n| im.generics.type_params().any(|g| g.ident == n));
                                            let pos = param.and_then(|n| match sp.path.segments.last().map(|seg| &seg.arguments) {
                                                Some(syn::PathArguments::AngleBracketed(a)) => a.args.iter().position(|g| matches!(g,
                                                    syn::GenericArgument::Type(syn::Type::Path(ap)) if ap.qself.is_none() && ap.path.is_ident(&n))),
                                                _ => None,
                                            });
                                            let kl = ty.rsplit("::").next().unwrap_or(ty).to_string();
                                            file_decl_fact(rets, crate::model::deref_param_key(&kl),
                                                pos.map_or_else(|| crate::model::RET_GENERIC_NONE.to_string(), |i| i.to_string()));
                                        }
                                        if let Some(tp) = r372_type_path(&at.ty, uses_ty) {
                                            let tl = tp.rsplit("::").next().unwrap_or(&tp).to_string();
                                            let kl = ty.rsplit("::").next().unwrap_or(ty).to_string();
                                            deref_target.insert(kl, tl);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // SOUNDNESS R979 — the impl's written self-type arguments, by position (see
                // `model::impl_retgen_key`).
                let self_arg_names: Vec<Option<String>> = match &*im.self_ty {
                    syn::Type::Path(sp) => match sp.path.segments.last().map(|seg| &seg.arguments) {
                        Some(syn::PathArguments::AngleBracketed(args)) => args
                            .args
                            .iter()
                            .map(|a| match a {
                                syn::GenericArgument::Type(syn::Type::Path(ap)) => {
                                    ap.path.get_ident().map(|i| i.to_string()).filter(|n| impl_generic_params.contains(n))
                                }
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                // SOUNDNESS R1648 — which of those arguments are TYPE arguments (not lifetimes, not consts), so the
                // position can also be filed counting types only: an impl that elides a lifetime the accessor's impl
                // writes (`impl<F: Read> Read for W<'_, F>` beside `impl<'a, F> W<'a, F>`) keeps the type positions.
                let self_arg_is_type: Vec<bool> = match &*im.self_ty {
                    syn::Type::Path(sp) => match sp.path.segments.last().map(|seg| &seg.arguments) {
                        Some(syn::PathArguments::AngleBracketed(args)) => {
                            args.args.iter().map(|a| matches!(a, syn::GenericArgument::Type(_))).collect()
                        }
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                for ii in &im.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        if let (Some(ty), false) = (&impl_key_ty, self_arg_names.is_empty()) {
                            let pos = impl_return_param_position(&m.sig, &self_arg_names);
                            let tl = ty.rsplit("::").next().unwrap_or(ty);
                            file_decl_fact(
                                rets,
                                crate::model::impl_retgen_key(tl, &m.sig.ident.to_string()),
                                pos.map_or_else(|| crate::model::RET_GENERIC_NONE.to_string(), |i| i.to_string()),
                            );
                            // SOUNDNESS R1648 — the same position among the TYPE arguments only (`model::impl_retgen_tpos_key`).
                            let tpos = pos.map(|p| self_arg_is_type.iter().take(p).filter(|t| **t).count());
                            file_decl_fact(
                                rets,
                                crate::model::impl_retgen_tpos_key(tl, &m.sig.ident.to_string()),
                                tpos.map_or_else(|| crate::model::RET_GENERIC_NONE.to_string(), |i| i.to_string()),
                            );
                        }
                        // SOUNDNESS R1652/R1657 — the impl's and the method's generics shadow a same-named declaration.
                        let m_gen = crate::lang::shadow_generics(uses_ty, [&m.sig.generics]);
                        let uses_ty: &HashMap<String, String> = m_gen.as_ref().unwrap_or(uses_ty);
                        record_return(&m.sig, uses_ty, rets, self_ty.as_deref(), callable_aliases,
                            impl_key_ty.as_ref().map(|t| (t.as_str(), &impl_generic_params)), self_origin.as_deref());
                        note_async_return(&m.sig, uses_ty, rets); // SOUNDNESS R1168
                        // SOUNDNESS R1196 — with the impl's own generics, which name no type either.
                        note_err_return(&m.sig, uses_ty, rets, impl_key_ty.as_deref(), &impl_generic_params);
                        // SOUNDNESS R1145 — see `model::impl_gen_op_key`.
                        if let Some(ty) = &impl_key_ty {
                            let tl = ty.rsplit("::").next().unwrap_or(ty);
                            let g = crate::lang::generic_operator_uses(&m.sig, &m.block, &impl_generic_params, Some(tl));
                            file_decl_fact(rets, crate::model::impl_gen_op_key(tl, &m.sig.ident.to_string()), g.join(","));
                        }
                        // SOUNDNESS R1494 — a slice / array / tuple impl's summary under the receiver key the collector
                        // forms for it (`lang::nonpath_impl_recv_key`: `[u8]`, `[_]`, `(u8,u8)`), which a non-colliding
                        // such impl had no key for at all. See `CallCollector::nonpath_recv_calls`.
                        if let Some(k) = crate::lang::nonpath_impl_recv_key(im)
                            .filter(|k| impl_key_ty.as_deref() != Some(k.as_str()) && !candor_report::env::switch("CANDOR_R1494_OFF"))
                        {
                            let g = crate::lang::generic_operator_uses(&m.sig, &m.block, &impl_generic_params, Some(&k));
                            file_decl_fact(rets, crate::model::impl_gen_op_key(&k, &m.sig.ident.to_string()), g.join(","));
                        }
                        // SOUNDNESS R451 — record that `Type::method` EXISTS, for EVERY impl method
                        // whatever it returns (inherent or trait impl). `record_return` above cannot
                        // carry this: it files the impl-qualified RETURN only from its nominal branch,
                        // so a `-> ()` / `-> Box<dyn _>` / `-> impl Fn()` method would be missing from
                        // the very set the R447 correction has to consult. One constant VALUE, so two
                        // contributors can never conflict and `merge_amb` has nothing to withdraw.
                        // A SECOND declaration of the same `Type::method` — a `#[cfg]` twin, or two
                        // impl blocks — makes the `tail2` resolution AMBIGUOUS, and an ambiguous typed
                        // call is dropped as silently as an unresolvable one. So the second occurrence
                        // WITHDRAWS the key rather than re-affirming it; the cross-file half of the
                        // same rule is in `cache::merge_decls`.
                        // SOUNDNESS R1136 — and, under a key that never conflicts, that SOME crate impl defines a
                        // method of this name: a receiver the typer answers wrongly as a std type
                        // (`x.leaf_decor()`, typed `str`) must not read as a dependency extension method.
                        rets.insert(crate::model::any_method_key(&m.sig.ident.to_string()), Some("1".to_string()));
                        if let Some(ty) = &impl_key_ty {
                            let k = crate::model::impl_fn_key(ty, &m.sig.ident.to_string());
                            match rets.get(&k) {
                                None => { rets.insert(k, Some(crate::model::RET_IMPL_FN.to_string())); }
                                Some(Some(_)) => { rets.insert(k, None); }
                                Some(None) => {}
                            }
                        }
                    }
                    // `impl X { const BASE: &str = "https://api.openai.com/v1"; }` — an associated const
                    // string. Indexed by its LEAF (`BASE`) exactly like a module const, so a body's
                    // `format!("{}/chat", Self::BASE)` / `format!("{}/chat", X::BASE)` (both resolve by
                    // leaf) picks it up. Literal-valued only, same soundness gate.
                    if let syn::ImplItem::Const(cst) = ii {
                        if let Some(v) = const_str_value(&cst.expr) {
                            const_strings.insert(cst.ident.to_string(), v);
                        }
                    }
                }
            }
            syn::Item::Mod(m) => {
                // Skip `#[cfg(test)]` modules here too (Pass B / scan_items already does): otherwise a
                // test module's struct fields and fn return types leak into the crate-wide index and get
                // used to type PRODUCTION code (e.g. `struct App { http: MockClient }` in `mod tests`
                // colliding with the real App).
                if !include_tests && is_cfg_test(&m.attrs) {
                    continue;
                }
                if let Some((_, inner)) = &m.content {
                    // SOUNDNESS R977 — the same scope `scan_items` opens, so Pass A's decl indexes read an
                    // inline module the default build does not have with the same `use` arms Pass B does.
                    let _cfg_off = crate::lang::CfgOffScope::enter_if(&m.attrs);
                    // SOUNDNESS R1919 — a `macro_rules!` inside a gated inline module is a cfg arm (see the R208 arm above).
                    let _gm = GatedModScope::enter_if(crate::mbe::is_gated(&m.attrs) && !crate::lang::r1919_off());
                    // Same shadowing rule as `scan_items` — the DECL indexes (field types, return types)
                    // are built through this map too, so leaving it un-shadowed would type a submodule's
                    // own `Command` FIELD as std's even after Pass B stopped doing it for parameters.
                    let mut subuses = submodule_uses(uses, inner, include_tests);
                    // SOUNDNESS R898 — the child's OWN module path and declarations, as Pass B's
                    // `scan_items` has given it since vein A. Without them an inline module's
                    // `use self::ydep::Conn` / `use super::ydep::Conn` stayed the raw relative string in
                    // `fields` (`self::ydep::Conn`), named no type, and `h.c.send()` was ABSENT
                    // (executed, `deny Fs` 0) while a PARAMETER of the same type, typed in Pass B, charged.
                    if let Some(parent) = uses.get(crate::lang::MODPATH_KEY).cloned() {
                        let sub = if parent.is_empty() { m.ident.to_string() } else { format!("{parent}::{}", m.ident) };
                        reseed_child_scope(uses, &sub, inner, include_tests, &mut subuses);
                    }
                    collect_decls(inner, include_tests, &mut subuses, fields, field_elem, field_elem_trait, rets, enum_tmp, enum_variant_traits, trait_impls, local_traits, trait_fields, dyn_trait_fields, prim_aliases, extern_fns, drop_types, deref_target, lazy_statics, const_strings, local_macros, macro_twins, blanket_methods, callable_statics, callable_aliases, field_borrows);
                }
            }
            _ => {}
        }
    }
}

/// The POSITION probe's answer for a field's own type (R476: `backend: B`, `Box<B>`, `&B`), filtered
/// to answers the probe map actually produced. A `<position>\u{1f}<param>` marker is one; anything
/// else is a SYNTHETIC leaf the resolver adds on its own (R161/R177's `"Fn"` for a bare fn-pointer or
/// a callable alias), which the `struct_bounds` call has already had its chance to record and which
/// the join cannot pair with a position — recording it would put a literal `"Fn"` into the pending
/// entry and, worse, could make the join supply a leaf the struct-bound spelling would not.
fn gen_probe_positions(ty: &syn::Type, gen_probe: &HashMap<String, Vec<String>>) -> Vec<String> {
    crate::lang::trait_leaves(ty, gen_probe).into_iter().filter(|l| l.contains('\u{1f}')).collect()
}

/// The same probe one container deep — `bs: Vec<B>`, `b: Option<B>`, `HashMap<K, B>` (R478).
fn gen_probe_elem_positions(
    ty: &syn::Type,
    gen_probe: &HashMap<String, Vec<String>>,
    callable_aliases: &std::collections::HashSet<String>,
) -> Vec<String> {
    crate::lang::elem_trait_leaves(ty, gen_probe, callable_aliases)
        .into_iter()
        .filter(|l| l.contains('\u{1f}'))
        .collect()
}

/// SOUNDNESS R482 — IS THIS `field_elem` ENTRY THE STRUCT'S OWN GENERIC PARAMETER, SHADOWING THE
/// ELEMENT DISPATCH ROUTE? `elem_type` answers `Vec<B>` with the string `"B"`, and `"B"` is not a
/// type: inside the struct's own definition a generic parameter shadows any type of that name, so the
/// entry can never resolve to anything. It is not harmless, because `resolve_recv_type`'s `Index` arm
/// consults `resolve_elem_type` (hence `field_elem`) and RETURNS EARLY — `self.bs[0].size()` typed to
/// the phantom `"B"` and the dispatch route beside it was never reached. Measured pre-fix, and NOT
/// only on the R476/R478 impl-block spelling: `struct VecIdxS<B: Backend> { bs: Vec<B> }` — the bound
/// on the STRUCT, where every other spelling already worked — was ABSENT at 0, 1 and 2 implementors
/// while the for-loop and `if let` spellings of the same field hedged `Unknown` and charged `['Fs']`.
/// The for-loop binder goes through `resolve_elem_trait_leaves` and never asks `field_elem`, which is
/// why one spelling of one field disagreed with the other three.
///
/// NARROW, for R476's measured reason: its first cut removed whatever the shadowing entry happened to
/// be and cost 12 rows in the cardinal-sin direction, because these resolvers PEEL wrappers and a
/// `Vec<RwLock<T>>` answers `"RwLock"` — a REAL type whose method was resolving. This fires only when
/// the string IS one of the struct's own type-parameter names AND the element dispatches, so the
/// entry it drops is useless by the language's own shadowing rule and a dispatch answer replaces it.
fn elem_param_shadow(elem: &str, gen_probe: &HashMap<String, Vec<String>>) -> bool {
    gen_probe.contains_key(elem)
}

/// SOUNDNESS R476 — THE CRATE-WIDE JOIN, and the reason it cannot happen in `collect_decls`: Pass A
/// walks ONE file and is cached by that file's content hash, while a struct and the `impl` block that
/// bounds its generic params are routinely in different files. So the struct records which generic
/// POSITIONS each of its fields dispatches on (`TF_GEN_FIELD`), every impl block records which
/// positions it BOUNDS and with what (`TF_IMPL_BOUND`), and this runs once over the merged index to
/// turn the pairs into ordinary `trait_fields` entries — after which both reserved key spaces are
/// GONE, so every consumer reads exactly the index shape it always did.
///
/// ADDITIVE, and that is load-bearing rather than defensive (the R177/R238 rule one row on): a field
/// that already has leaves — from the struct's own bound, or from R238's synthetic `"Fn"` — is left
/// exactly as it was. This may only supply a leaf where there was none.
///
/// The union is SORTED because it is assembled from `HashMap` iteration order, and a report whose row
/// order depends on a hash seed is not reproducible.
///
/// SOUNDNESS R478 — the ELEMENT route (`bs: Vec<B>`, `b: Option<B>`) has the identical blind spot and
/// is joined here too, from the SAME bounds half. `field_elem_trait` is a parallel index with the same
/// shape and the same keys, so it carries the `<gen-field>` key space unchanged; only the bounds half
/// (`<impl-bound>`, written by the impl blocks) is single-sourced in `trait_fields`, which is why it is
/// collected ONCE, before either join removes it, rather than recorded twice and left to drift (§G).
pub(crate) fn resolve_impl_bound_fields(
    tf: &mut crate::model::TraitFieldIndex,
    fields: &mut crate::model::FieldIndex,
    fet: &mut crate::model::FieldElemTraitIndex,
    field_elem: &mut crate::model::FieldIndex,
    unbound: &mut crate::model::TraitFieldIndex,
) {
    // The BOUNDS half, for every type, taken BEFORE any join strips it: `trait_fields` is the only
    // place an impl block records it, and both routes read it.
    let mut by_ty: HashMap<String, HashMap<usize, Vec<String>>> = HashMap::new();
    for (ty_leaf, m) in tf.iter() {
        for k in m.keys() {
            if let Some((pos, tr)) = crate::model::split_tf_impl_bound_key(k) {
                by_ty
                    .entry(ty_leaf.clone())
                    .or_default()
                    .entry(pos)
                    .or_default()
                    .push(tr.to_string());
            }
        }
    }
    join_impl_bound_pending(tf, fields, &by_ty, "R476JOIN", Some(unbound));
    join_impl_bound_pending(fet, field_elem, &by_ty, "R478JOIN", None);
}

/// One join, run over `trait_fields`/`fields` (R476, the field's OWN type) and over
/// `field_elem_trait`/`field_elem` (R478, its ELEMENT). `concrete` is the index whose entry can shadow
/// the dispatch route for that pair — see the `displaced` note below.
fn join_impl_bound_pending(
    idx: &mut HashMap<String, HashMap<String, Vec<String>>>,
    concrete: &mut crate::model::FieldIndex,
    by_ty: &HashMap<String, HashMap<usize, Vec<String>>>,
    tag: &str,
    mut unbound: Option<&mut crate::model::TraitFieldIndex>,
) {
    for (ty_leaf, m) in idx.iter_mut() {
        if !m.keys().any(|k| crate::model::split_tf_gen_field_key(k).is_some()) {
            // No pending field for this type — but its reserved impl-bound keys still must go.
            m.retain(|k, _| crate::model::split_tf_impl_bound_key(k).is_none());
            continue;
        }
        let empty = HashMap::new();
        let by_pos: &HashMap<usize, Vec<String>> = by_ty.get(ty_leaf).unwrap_or(&empty);
        let mut pending: Vec<(String, Vec<String>)> = Vec::new();
        for (k, v) in m.iter() {
            if let Some(field) = crate::model::split_tf_gen_field_key(k) {
                pending.push((field.to_string(), v.clone()));
            }
        }
        m.retain(|k, _| {
            crate::model::split_tf_impl_bound_key(k).is_none()
                && crate::model::split_tf_gen_field_key(k).is_none()
        });
        for (field, positions) in pending {
            if m.contains_key(&field) {
                continue; // never displace a leaf the struct's own bound (or R238) already supplied
            }
            // Each pending entry is `<position>\u{1f}<param name>` — see the probe in `collect_decls`.
            let split: Vec<(usize, &str)> = positions
                .iter()
                .filter_map(|p| p.split_once('\u{1f}'))
                .filter_map(|(i, n)| i.parse::<usize>().ok().map(|i| (i, n)))
                .collect();
            let mut leaves: Vec<String> = split
                .iter()
                .filter_map(|(i, _)| by_pos.get(i))
                .flatten()
                .cloned()
                .collect();
            if leaves.is_empty() {
                // an UNBOUNDED generic field stays exactly as silent as it was HERE — R217's
                // +1,697-row over-charge shape is not what this row buys. SOUNDNESS R897: but a METHOD
                // may bound the parameter in its own `where` clause (`impl<S> W<S> { fn run(&self)
                // where S: Sink { self.s.emit() } }`), and inside that method the field dispatches.
                // The positions are kept so the collector can ask THAT method's bounds — never the
                // crate's — which keeps the bound scoped exactly as Rust scopes it.
                if let Some(u) = unbound.as_deref_mut() {
                    u.entry(ty_leaf.clone()).or_default().insert(field.clone(), positions.clone());
                }
                continue;
            }
            leaves.sort();
            leaves.dedup();
            // DISPATCH-TYPING FIRST — the same mutual exclusion the struct-bound spelling gets for
            // free from the `else if` in the `Fields::Named` arm, and WITHOUT IT THIS FIX IS INERT.
            // Measured: with the bound on the impl block `trait_leaves` returns empty, so the field
            // ALSO lands in `fields` as the literal, useless string `"B"` — and `resolve_recv_type_for`
            // is consulted BEFORE the CHA route (`if let Some(ty) = … { … } else { /* dispatch */ }`),
            // so a concrete "type" named after a generic parameter shadowed the dispatch entirely. The
            // join fired, `trait_fields` held `["Backend"]`, and the row was still ABSENT.
            //
            // AND THE REMOVAL IS NARROWED TO EXACTLY THAT ENTRY — the first cut removed whatever was
            // there, and the 1,608-crate A/B's REMOVED column is what caught it: 12 rows lost, in the
            // cardinal-sin direction. `trait_leaves` PEELS a wrapper, so a field written `value:
            // RwLock<T>` also answers the probe — but its `fields` entry is `loom::sync::RwLock`, a
            // REAL type whose `read()` was resolving. Removing it took tokio's
            // `watch::Receiver::borrow`, `borrow_and_update` and `Sender::borrow` from a disclosed
            // `Unknown` to ABSENT, on a bound (`impl<T: Debug> … Shared<T>`) that dispatches nothing at
            // all. So: remove ONLY where the entry is the parameter's own name, which is useless by
            // construction and is the only spelling that can shadow this route. Same reason the
            // wrapper case still WORKS: `Box<B>`/`Option<B>` record `fields` as `"B"` too, because
            // `type_path` peels the same pointers.
            let param_named = concrete
                .get(ty_leaf)
                .and_then(|f| f.get(&field))
                .is_some_and(|v| split.iter().any(|(_, n)| *n == v.as_str()));
            let displaced = param_named
                .then(|| concrete.get_mut(ty_leaf).and_then(|f| f.remove(&field)))
                .flatten();
            if candor_report::env::trace("CANDOR_ALIAS_DEBUG") {
                // §E1 HIT COUNTER, on the CHANGED branch — and it prints what was DISPLACED, because
                // that is the only thing this change can take away from a report.
                eprintln!("{tag} {ty_leaf}.{field} {leaves:?} displaced={displaced:?}");
            }
            m.insert(field, leaves);
        }
    }
    // A type whose ONLY entries were reserved would otherwise leave an empty inner map behind, which
    // flips `resolve_recv_traits`' `trait_fields.is_empty()` hot-path guard open for nothing.
    idx.retain(|_, m| !m.is_empty());
}

/// SOUNDNESS R1116 — the drop-relevant leaves left behind when a by-value parameter is PARTIALLY MOVED.
///
///     pub fn into_file(self) -> F { self.file }        // tempfile's `NamedTempFile`
///
/// `self.path` (a `TempPath`, whose `Drop` deletes the file) is not moved and drops at the end of this
/// frame — EXECUTED: the temp file is gone after `into_file` returns. `owned_drop_params` refuses the
/// whole parameter because its NAME reaches the tail (`mark_escape` counts a field projection as handing
/// the name's storage outward, which is right for the projected field and wrong for the rest), so the
/// unit read pure and `deny Fs Unknown NamedTempFile::into_file` exited 0.
///
/// The rule, and every refusal reads as "nothing left behind" (the shipped answer):
///   · the parameter is owned (by-value `self` without a reference in its type; a typed parameter whose
///     `type_path_b` leaf is not borrowed) and its name is in `escaping_names`;
///   · EVERY mention of the name in the body is the base of a field projection (`n.f`, `n.f.g`,
///     `n.f.m()`). A bare mention anywhere — returned, passed, a method receiver, destructured
///     (`let S { a, b } = self`), or any appearance in macro tokens — reads as the whole value leaving;
///   · the fields left behind are the type's indexed fields minus EVERY field projected anywhere (a
///     projection that only borrows is still counted as a move — the under-charging side), minus a field
///     declared through a reference (R718's index);
///   · if the type has its OWN `Drop`, no field can be moved out of it at all, so a projection is a copy
///     or a borrow and the whole value drops here: its own leaf is returned;
///   · a type leaf declared twice with different fields is refused outright (see the parameter).
#[allow(clippy::too_many_arguments)]
pub(crate) fn partial_move_leaves(
    sig: &syn::Signature,
    self_ty: Option<&str>,
    uses: &HashMap<String, String>,
    escaping_names: &std::collections::HashSet<String>,
    block: &syn::Block,
    fields: &FieldIndex,
    field_elem: &FieldElemIndex,
    field_borrows: Option<&HashMap<String, HashMap<String, crate::model::FieldBorrow>>>,
    drop_types: Option<&std::collections::HashSet<String>>,
    // Type leaves this crate declares at two or more quals. Every input above is LEAF-keyed, so for such
    // a leaf the field list and the own-`Drop` fact may be another twin's — measured on tokio, where
    // `sync::oneshot::State(usize)` (a `Copy` newtype) read `time_alt::entry::State`'s fields, and
    // `as_usize(self) { self.0 }` was charged through a `Sender` it does not own. Refused for such a
    // leaf: the shipped (silent) answer, stated.
    twin_type_leaves: Option<&std::collections::HashSet<String>>,
) -> Vec<String> {
    let mut owned: Vec<(String, String)> = Vec::new(); // (name, type leaf)
    for input in &sig.inputs {
        match input {
            syn::FnArg::Receiver(r) if r.reference.is_none() && !crate::lang::type_borrows(&r.ty) => {
                if let Some(t) = self_ty {
                    owned.push(("self".to_string(), t.rsplit("::").next().unwrap_or(t).to_string()));
                }
            }
            syn::FnArg::Typed(pt) => {
                let Some((t, borrowed)) = crate::lang::type_path_b(&pt.ty, uses) else { continue };
                if borrowed {
                    continue;
                }
                if let Some(n) = crate::lang::single_pat_ident(&pt.pat) {
                    owned.push((n, t.rsplit("::").next().unwrap_or(&t).to_string()));
                }
            }
            _ => {}
        }
    }
    owned.retain(|(n, _)| escaping_names.contains(n));
    if owned.is_empty() {
        return Vec::new();
    }
    struct Uses<'n> {
        names: std::collections::HashSet<&'n str>,
        whole: std::collections::HashSet<String>,
        projected: HashMap<String, std::collections::HashSet<String>>,
    }
    impl<'ast> syn::visit::Visit<'ast> for Uses<'_> {
        fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
            if let syn::Expr::Path(p) = &*f.base {
                if let Some(id) = p.path.get_ident() {
                    let id = id.to_string();
                    if self.names.contains(id.as_str()) {
                        let key = match &f.member {
                            syn::Member::Named(m) => m.to_string(),
                            syn::Member::Unnamed(i) => i.index.to_string(),
                        };
                        self.projected.entry(id).or_default().insert(key);
                        return;
                    }
                }
            }
            syn::visit::visit_expr_field(self, f);
        }
        fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
            if let Some(id) = p.path.get_ident() {
                self.whole.insert(id.to_string());
            }
            syn::visit::visit_expr_path(self, p);
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            fn idents(ts: proc_macro2::TokenStream, out: &mut std::collections::HashSet<String>) {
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
            idents(m.tokens.clone(), &mut self.whole);
        }
    }
    let mut v = Uses {
        names: owned.iter().map(|(n, _)| n.as_str()).collect(),
        whole: Default::default(),
        projected: HashMap::new(),
    };
    syn::visit::Visit::visit_block(&mut v, block);
    let mut out = Vec::new();
    for (n, t) in &owned {
        if v.whole.contains(n) {
            continue;
        }
        let Some(moved) = v.projected.get(n) else { continue };
        if twin_type_leaves.is_some_and(|tw| tw.contains(t)) {
            continue;
        }
        if drop_types.is_some_and(|d| d.contains(t)) {
            out.push(t.clone());
            continue;
        }
        let borrow = |field: &str, elem: bool| -> bool {
            field_borrows
                .and_then(|fb| fb.get(t))
                .and_then(|m| m.get(field))
                .and_then(|b| if elem { b.elem } else { b.leaf })
                .unwrap_or(false)
        };
        for (elem, idx) in [(false, fields.get(t)), (true, field_elem.get(t))] {
            let Some(idx) = idx else { continue };
            for (f, ft) in idx {
                if moved.contains(f) || borrow(f, elem) {
                    continue;
                }
                let ft = crate::lang::strip_wrapped(ft);
                out.push(ft.rsplit("::").next().unwrap_or(ft).to_string());
            }
        }
    }
    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") && !out.is_empty() {
        eprintln!("R1116PARTIAL {} -> {:?}", sig.ident, out); // §E1 REACH COUNTER
    }
    out.sort();
    out.dedup();
    out
}

/// SOUNDNESS R1118 — `(crate, leaf)` for each by-value parameter whose declared type holds a
/// DEPENDENCY's type and whose value provably dies in this frame. `owned_drop_params` answers only for
/// types with a LOCAL `impl Drop` (`drop_relevant` is built from this scan's own items), so
/// `fn eat(_g: dgdep::G) {}` read pure in a chained scan whose dependency report publishes `G::drop`
/// (EXECUTED: 1 drop).
///
/// STRICTER than the in-crate rule, on purpose: R230 measured that `owned_drop_params` charges a
/// parameter that is only STORED (`v.push(h)`), a fabrication, and this must not copy it across the
/// boundary. So the parameter is charged only when its name never appears except under `&`/`&mut` —
/// no move, no method receiver (a consuming method is indistinguishable from a borrowing one here), no
/// field projection, no macro token. Anything else reads as "the value went somewhere" and is not
/// charged, which is the shipped answer.
pub(crate) fn dep_param_releases(
    sig: &syn::Signature,
    uses: &HashMap<String, String>,
    escaping_names: &std::collections::HashSet<String>,
    block: &syn::Block,
) -> Vec<(String, String)> {
    let mut cands: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for input in &sig.inputs {
        let syn::FnArg::Typed(pt) = input else { continue };
        let Some(n) = crate::lang::single_pat_ident(&pt.pat) else {
            // `_` binds nothing: the argument is dropped at the end of the call, in this frame.
            if matches!(&*pt.pat, syn::Pat::Wild(_)) {
                let x: Vec<(String, String)> = crate::lang::owned_type_paths(&pt.ty, uses, None)
                    .iter()
                    .filter_map(|p| crate::lang::cross_type(p))
                    .collect();
                if !x.is_empty() {
                    cands.push((String::new(), x));
                }
            }
            continue;
        };
        if escaping_names.contains(&n) {
            continue;
        }
        let x: Vec<(String, String)> = crate::lang::owned_type_paths(&pt.ty, uses, None)
            .iter()
            .filter_map(|p| crate::lang::cross_type(p))
            .collect();
        if !x.is_empty() {
            cands.push((n, x));
        }
    }
    if cands.is_empty() {
        return Vec::new();
    }
    struct Moves {
        used: std::collections::HashSet<String>,
    }
    impl<'ast> syn::visit::Visit<'ast> for Moves {
        fn visit_expr_reference(&mut self, r: &'ast syn::ExprReference) {
            if let syn::Expr::Path(p) = &*r.expr {
                if p.path.get_ident().is_some() {
                    return; // `&n` / `&mut n` — a borrow
                }
            }
            syn::visit::visit_expr_reference(self, r);
        }
        fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
            if let Some(id) = p.path.get_ident() {
                self.used.insert(id.to_string());
            }
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            fn idents(ts: proc_macro2::TokenStream, out: &mut std::collections::HashSet<String>) {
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
            idents(m.tokens.clone(), &mut self.used);
        }
    }
    let mut mv = Moves { used: Default::default() };
    syn::visit::Visit::visit_block(&mut mv, block);
    let mut out: Vec<(String, String)> = cands
        .into_iter()
        .filter(|(n, _)| n.is_empty() || !mv.used.contains(n))
        .flat_map(|(_, x)| x)
        .collect();
    if candor_report::env::trace("CANDOR_ALIAS_DEBUG") && !out.is_empty() {
        eprintln!("R1118PARAM {} -> {:?}", sig.ident, out); // §E1 REACH COUNTER
    }
    out.sort();
    out.dedup();
    out
}

thread_local! {
    static GATED_MOD_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// I1 stage 2c — open while `scan_items` walks the body of a cfg-gated inline module (see the `Item::Mod` arm).
struct GatedModScope(bool);

impl GatedModScope {
    fn enter_if(gated: bool) -> Self {
        if gated && !candor_report::env::switch("CANDOR_I1S2C_XMOD_OFF") {
            GATED_MOD_DEPTH.with(|c| c.set(c.get() + 1));
            return GatedModScope(true);
        }
        GatedModScope(false)
    }
    fn active() -> bool {
        GATED_MOD_DEPTH.with(|c| c.get() > 0)
    }
}

impl Drop for GatedModScope {
    fn drop(&mut self) {
        if self.0 {
            GATED_MOD_DEPTH.with(|c| c.set(c.get() - 1));
        }
    }
}

/// SOUNDNESS R2130 — `FnInfo::unread_hints`: the modules this body's OWN text puts in scope for a one-segment call, read off the
/// syntax (nothing resolved, nothing narrowed): every BODY-level glob `use` (`*<module>`, both readings of a relative head,
/// `lang::glob_targets`), and every call path written with a `crate::`/`self::`/`super::` head whose owner is the crate ROOT
/// (`^<leaf>`). A nested item's body is walked too, which can only widen. The hedge it feeds fires only where a file went
/// unread, and only on a call nothing resolved, so the list is inert in a complete scan.
pub(crate) fn unread_hints(block: &syn::Block, modpath: &str) -> Vec<String> {
    use syn::visit::Visit;
    struct V<'m> {
        modpath: &'m str,
        out: std::collections::BTreeSet<String>,
    }
    impl V<'_> {
        fn glob(&mut self, t: &syn::UseTree, prefix: &mut Vec<String>) {
            match t {
                syn::UseTree::Path(p) => {
                    prefix.push(p.ident.to_string());
                    self.glob(&p.tree, prefix);
                    prefix.pop();
                }
                syn::UseTree::Group(g) => {
                    for x in &g.items {
                        self.glob(x, prefix);
                    }
                }
                syn::UseTree::Glob(_) => {
                    for tg in crate::lang::glob_targets(prefix, self.modpath) {
                        self.out.insert(format!("*{tg}"));
                    }
                }
                _ => {}
            }
        }
    }
    impl<'ast> Visit<'ast> for V<'_> {
        fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
            self.glob(&u.tree, &mut Vec::new());
        }
        fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = &*c.func {
                let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                if p.qself.is_none() && p.path.leading_colon.is_none() && segs.len() >= 2 {
                    let mut base: Vec<&str> = if self.modpath.is_empty() { vec![] } else { self.modpath.split("::").collect() };
                    let mut i = 0;
                    let mut rooted = false;
                    while let Some(h) = segs.get(i).map(String::as_str) {
                        match h {
                            "crate" => base.clear(),
                            "self" => {}
                            "super" => {
                                base.pop();
                            }
                            _ => break,
                        }
                        rooted = true;
                        i += 1;
                    }
                    if rooted && base.is_empty() && i + 1 == segs.len() {
                        self.out.insert(format!("^{}", segs[i]));
                    }
                }
            }
            syn::visit::visit_expr_call(self, c);
        }
    }
    let mut v = V { modpath, out: Default::default() };
    v.visit_block(block);
    v.out.extend(glob_shadow_hints(block, modpath));
    v.out.into_iter().collect()
}

/// SOUNDNESS R2135 — `!<module>\u{1}<name>`: a ONE-SEGMENT call `name(..)` written under a BODY-level glob of `<module>`, with
/// no explicit binding of `name` (an item, or a named or renamed `use`) in any block from the call's own out to the glob's.
/// A block's glob is an INNER scope relative to everything the enclosing module binds, so rustc resolves `name` INTO the
/// glob whenever the glob supplies it — over the module's own `fn name`, a module-level `use a::name`, a module-level glob,
/// and the prelude alike (EXECUTED, `soundness/unread-leaf/fxS`: fourteen spellings, every one ran the glob's body). Only a
/// binding in the glob's block, or a block nested inside it, beats the glob. `!<module>\u{1}` (empty name) marks a macro
/// invocation under the glob: its tokens are not parsed here, and a call in them is under the same glob.
///
/// The scopes are lexical and nothing is resolved: every glob of every enclosing block is listed (an inner glob of a READ
/// module that does not supply `name` leaves the outer one live; one that does is listed anyway, which can only widen), and a
/// `let`/closure binding of `name` is not an exclusion (it shadows only after it, so leaving it in can only widen).
pub(crate) fn glob_shadow_hints(block: &syn::Block, modpath: &str) -> Vec<String> {
    use syn::visit::Visit;
    struct Scope {
        globs: Vec<String>,
        names: std::collections::HashSet<String>,
    }
    struct V<'m> {
        modpath: &'m str,
        scopes: Vec<Scope>,
        out: std::collections::BTreeSet<String>,
    }
    fn use_tree(t: &syn::UseTree, prefix: &mut Vec<String>, modpath: &str, sc: &mut Scope) {
        match t {
            syn::UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                use_tree(&p.tree, prefix, modpath, sc);
                prefix.pop();
            }
            syn::UseTree::Group(g) => {
                for x in &g.items {
                    use_tree(x, prefix, modpath, sc);
                }
            }
            syn::UseTree::Glob(_) => sc.globs.extend(crate::lang::glob_targets(prefix, modpath)),
            syn::UseTree::Name(n) => {
                sc.names.insert(n.ident.to_string());
            }
            syn::UseTree::Rename(r) => {
                sc.names.insert(r.rename.to_string());
            }
        }
    }
    impl V<'_> {
        fn under_globs(&mut self, name: Option<&str>) {
            let V { scopes, out, .. } = self;
            for sc in scopes.iter().rev() {
                if name.is_some_and(|n| sc.names.contains(n)) {
                    break;
                }
                for g in &sc.globs {
                    out.insert(format!("!{g}\u{1}{}", name.unwrap_or("")));
                }
            }
        }
    }
    impl<'ast> Visit<'ast> for V<'_> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let mut sc = Scope { globs: Vec::new(), names: Default::default() };
            for st in &b.stmts {
                let syn::Stmt::Item(it) = st else { continue };
                let id = match it {
                    syn::Item::Use(u) => {
                        if u.leading_colon.is_none() {
                            use_tree(&u.tree, &mut Vec::new(), self.modpath, &mut sc);
                        }
                        None
                    }
                    syn::Item::Fn(x) => Some(&x.sig.ident),
                    syn::Item::Const(x) => Some(&x.ident),
                    syn::Item::Static(x) => Some(&x.ident),
                    syn::Item::Struct(x) => Some(&x.ident),
                    _ => None,
                };
                if let Some(id) = id {
                    sc.names.insert(id.to_string());
                }
            }
            self.scopes.push(sc);
            syn::visit::visit_block(self, b);
            self.scopes.pop();
        }
        fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = &*c.func {
                if p.qself.is_none() && p.path.leading_colon.is_none() && p.path.segments.len() == 1 {
                    let name = p.path.segments[0].ident.to_string();
                    self.under_globs(Some(&name));
                }
            }
            syn::visit::visit_expr_call(self, c);
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            self.under_globs(None);
            syn::visit::visit_macro(self, m);
        }
    }
    let mut v = V { modpath, scopes: Vec::new(), out: Default::default() };
    v.visit_block(block);
    v.out.into_iter().collect()
}

/// SOUNDNESS R2139 — `?<glob>\u{1}<readings>\u{1}<name>\u{1}<ns>\u{1}<stoppers>`: a name this body RESOLVES BY SCOPE (the head
/// of a call path, `g(..)` or `m::g(..)`, or a call head found in a macro's tokens) written under a BODY-level glob `use
/// <glob>::*`, with no binding that provably beats the glob between them. rustc resolves such a name INTO the glob whenever the
/// glob supplies it, over every binding outside the glob's block: module items, named, renamed and glob `use`s of the module,
/// `use`s and `let`s of an enclosing block, the fn's parameters, the prelude and module heads (EXECUTED,
/// `soundness/glob-shadow/fxG`). The engine follows the outer binding; `scan.rs` hedges the unit wherever the glob may supply
/// the name (`may_supply_through_glob`). Nothing here is resolved: this is the syntax, read in the over-approximating direction.
///
/// * `<readings>`: `=` and the crate-root-relative module(s) the glob may name (`lang::glob_targets`, `\u{2}`-joined; the root
///   is the empty path) — one for a `crate::`/`self::`/`super::` head, two for a relative head; EMPTY when this walk cannot
///   place the path at all (a nested `mod`, a `::`-anchored path, a head a block rebinds), which the consumer reads as unproven.
/// * `<ns>`: `v` when the name is used as a VALUE (a one-segment call), `t` when it heads a longer path (types namespace).
///   SOUNDNESS R2143 — and the same name in EVERY other position the glob may supply it to: `V` a value (a fn item or unit
///   struct used as a value, a format capture, a macro token), `T` the types namespace (a type, a struct literal, a trait bound,
///   a qualified path's trait, a non-call path head), `m` a macro's own name, `M` a macro whose template this crate does not hold
///   (`name` = its path): its expansion may name anything the glob supplies. Patterns are not read: they run nothing.
/// * `<stoppers>`: the targets (`\u{2}`-joined, each `\u{3}`-joined readings) of every named `use` of the name between the
///   call and the glob. A `use` beats the glob only in the namespace its target occupies, which is not known here, so the
///   consumer counts a stopper only where the target is PROVEN to bind that namespace.
///
/// What provably beats the glob, and so ends the walk (each EXECUTED in `fxG`): an item of the right namespace in the glob's
/// block or a block nested in it (`fn`/`const`/`static`/tuple or unit `struct` for a value; `mod`/`struct`/`enum`/`union`/
/// `type`/`trait` for a path head), a `let` or closure parameter in such a block before the use (values only, and not across a
/// nested `fn`, which cannot see locals), and a nested fn's own parameters. Anything else — a `match`/`if let` binding, a
/// generic parameter, a type-only item over a value — does not end it, which can only widen the hedge.
pub(crate) fn r2139_glob_sites(
    block: &syn::Block,
    modpath: &str,
    local_macros: &HashMap<String, String>,
    uses: &HashMap<String, String>,
) -> Vec<String> {
    use std::collections::{BTreeSet, HashSet};
    use syn::visit::Visit;
    #[derive(Default)]
    struct Scope {
        /// (written prefix, readings)
        globs: Vec<(String, Vec<String>)>,
        values: HashSet<String>,
        types: HashSet<String>,
        /// a local (`let`, closure or fn parameter): a VALUE binding that a nested `fn` cannot see
        locals: HashSet<String>,
        /// alias -> target readings, each `\u{3}`-joined
        uses: HashMap<String, Vec<String>>,
        /// a nested `fn`/`impl` body starts here: locals of the scopes OUTSIDE it are not visible inside
        item_boundary: bool,
        /// an inline `mod` starts here: nothing of the enclosing blocks is visible inside it
        mod_barrier: bool,
    }
    struct V<'m> {
        modpath: &'m str,
        local_macros: &'m HashMap<String, String>,
        /// the module's `use` map at this fn (named imports by alias; `model::SCOPE_MACRO_PREFIX` the `macro_rules!` in textual scope)
        uses: &'m HashMap<String, String>,
        scopes: Vec<Scope>,
        out: BTreeSet<String>,
        in_mod: usize,
        /// the callee of the `ExprCall` being visited, so its path is recorded as a CALL head (`v`/`t`) and not again as a value
        call_path: Option<*const syn::ExprPath>,
        /// inside a pattern (`visit_pat`): its paths run nothing
        in_pat: usize,
    }
    const KW: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if",
        "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
        "super", "trait", "true", "type", "unsafe", "use", "where", "while", "yield", "box", "try", "union", "macro_rules",
    ];
    /// SOUNDNESS R2143 — std's macros (the prelude names, and any `std::`/`core::`/`alloc::` path but `include!`): their templates
    /// reach everything through `$crate::`/`::core::` paths, so they name nothing at the call site beyond the invocation's own
    /// tokens, which are read. `include!` splices a file's tokens there and is not among them.
    const STD_MACROS: &[&str] = &[
        "assert", "assert_eq", "assert_ne", "cfg", "column", "compile_error", "concat", "dbg", "debug_assert", "debug_assert_eq",
        "debug_assert_ne", "env", "eprint", "eprintln", "file", "format", "format_args", "include_bytes", "include_str", "line",
        "matches", "module_path", "option_env", "panic", "print", "println", "stringify", "thread_local", "todo", "unimplemented",
        "unreachable", "vec", "write", "writeln", "try",
    ];
    /// SOUNDNESS R2143 — the identifiers an implicit format capture names in a string literal token: `"{x}"`, `"{x:?}"`, and a
    /// width or precision `"{:w$}"`/`"{:.p$}"` (`format_args!` resolves each in the caller's scope). `{{` is a literal brace.
    fn format_captures(lit: &str, out: &mut Vec<(String, char)>) {
        let is_ident = |x: &str| x.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && x.chars().all(|c| c.is_alphanumeric() || c == '_') && x != "_";
        let body = lit.strip_prefix('r').map(|r| r.trim_matches('#')).unwrap_or(lit);
        let Some(body) = body.strip_prefix('"').and_then(|b| b.strip_suffix('"')) else { return };
        let mut rest = body;
        while let Some(o) = rest.find('{') {
            let after = &rest[o + 1..];
            if let Some(a) = after.strip_prefix('{') {
                rest = a;
                continue;
            }
            let Some(c) = after.find('}') else { return };
            let inner = &after[..c];
            let (arg, spec) = inner.split_once(':').unwrap_or((inner, ""));
            if is_ident(arg.trim()) {
                out.push((arg.trim().to_string(), 'V'));
            }
            let mut run = String::new();
            for ch in spec.chars() {
                if ch.is_alphanumeric() || ch == '_' {
                    run.push(ch);
                } else {
                    if ch == '$' && is_ident(&run) {
                        out.push((run.clone(), 'V'));
                    }
                    run.clear();
                }
            }
            rest = &after[c + 1..];
        }
    }
    /// a glob or `use` written where this walk cannot say which module a relative path starts from (inside a nested `mod`):
    /// its readings are left EMPTY, which the consumer reads as "unproven"
    const NO_READING: &str = "\u{0}";
    fn use_tree(t: &syn::UseTree, prefix: &mut Vec<String>, modpath: &str, sc: &mut Scope) {
        match t {
            syn::UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                use_tree(&p.tree, prefix, modpath, sc);
                prefix.pop();
            }
            syn::UseTree::Group(g) => {
                for x in &g.items {
                    use_tree(x, prefix, modpath, sc);
                }
            }
            syn::UseTree::Glob(_) => {
                sc.globs.push((prefix.join("::"), if modpath == NO_READING { Vec::new() } else { crate::lang::glob_targets(prefix, modpath) }));
            }
            syn::UseTree::Name(n) => {
                let (alias, full) = if n.ident == "self" {
                    (prefix.last().cloned().unwrap_or_default(), prefix.clone())
                } else {
                    let mut f = prefix.clone();
                    f.push(n.ident.to_string());
                    (n.ident.to_string(), f)
                };
                sc.uses.entry(alias).or_default().push(crate::lang::glob_targets(&full, modpath).join("\u{3}"));
            }
            syn::UseTree::Rename(r) => {
                let mut f = prefix.clone();
                if r.ident != "self" {
                    f.push(r.ident.to_string());
                }
                sc.uses.entry(r.rename.to_string()).or_default().push(crate::lang::glob_targets(&f, modpath).join("\u{3}"));
            }
        }
    }
    fn pat_idents(p: &syn::Pat, out: &mut HashSet<String>) {
        struct P<'o>(&'o mut HashSet<String>);
        impl<'ast> Visit<'ast> for P<'_> {
            fn visit_pat_ident(&mut self, i: &'ast syn::PatIdent) {
                self.0.insert(i.ident.to_string());
                syn::visit::visit_pat_ident(self, i);
            }
        }
        P(out).visit_pat(p);
    }
    impl V<'_> {
        /// `kind`: `v` a one-segment CALL head and `t` the head of a longer CALL path (R2139, the only kinds `scan.rs` may
        /// answer with "the engine already reads it as the glob's"); SOUNDNESS R2143 — `V`/`T` the same name in any OTHER value
        /// or types-namespace position (a value or fn item, a type, a struct literal, a trait, a qualified path's trait, a macro
        /// token); `m` a MACRO's own name; `M` a macro this crate does not define (`name` is its path as written), whose expansion
        /// may name anything the glob supplies.
        fn under_globs(&mut self, name: &str, kind: char) {
            if kind != 'M' && KW.contains(&name) {
                return;
            }
            let value = matches!(kind, 'v' | 'V');
            let types = matches!(kind, 't' | 'T');
            let V { scopes, out, .. } = self;
            let mut stoppers: Vec<String> = Vec::new();
            let mut locals_visible = true;
            for sc in scopes.iter().rev() {
                if value && (sc.values.contains(name) || locals_visible && sc.locals.contains(name)) {
                    return;
                }
                if types && sc.types.contains(name) {
                    return;
                }
                if kind != 'M' {
                    if let Some(t) = sc.uses.get(name) {
                        stoppers.extend(t.iter().cloned());
                    }
                }
                for (w, rs) in &sc.globs {
                    out.insert(format!(
                        "?{w}\u{1}{}\u{1}{name}\u{1}{kind}\u{1}{}",
                        // `=` marks the field PRESENT, so the crate root's reading (the empty path) is not read as "none"
                        if rs.is_empty() { String::new() } else { format!("={}", rs.join("\u{2}")) },
                        stoppers.join("\u{2}")
                    ));
                }
                if sc.item_boundary {
                    locals_visible = false;
                }
                if sc.mod_barrier {
                    return;
                }
            }
        }
        fn any_glob(&self) -> bool {
            for sc in self.scopes.iter().rev() {
                if !sc.globs.is_empty() {
                    return true;
                }
                if sc.mod_barrier {
                    return false;
                }
            }
            false
        }
        /// SOUNDNESS R2143 — a macro invoked by path `segs`: its name (one segment) or path head is resolved by scope, so either may
        /// come from the glob (`m`, `T`). Its TEMPLATE is read only where the scan can pin which definition the name binds; any
        /// other macro is recorded as `M` (its expansion may name anything the glob supplies). For a one-segment name, rustc's
        /// order is: a `macro_rules!` in textual scope, then a path-based binding (a named `use`, the glob itself), then the
        /// `#[macro_use] extern crate` prelude, then std's prelude. So (round 2, Fable R2143 `r1`/`r2`, EXECUTED):
        /// * a named `use` of the name in this module or an enclosing block competes with every known reading -> `M` (a `use` of
        ///   a std path keeps std's reading);
        /// * a definition in textual scope here (`SCOPE_MACRO_PREFIX`) is expanded — it outranks everything else;
        /// * a crate-local definition NOT in textual scope here (`local_macros` is crate-wide) is expanded and recorded `L`: `scan.rs`
        ///   reads it as `M` when the name is defined twice (`MACRO_REDEF_PREFIX`) or a `#[macro_use]` crate may bind it;
        /// * a std prelude name is recorded `S`: `scan.rs` reads it as `M` when a `#[macro_use]` crate may bind it.
        ///
        /// std's own templates reach everything through `$crate::`/`::core::`; a `std::`/`core::`/`alloc::` path but `include!` is
        /// std's. A `crate::`/`self::`/`super::` path to a crate-local name is expanded as `L`.
        fn macro_path(&mut self, segs: &[String], leading_colon: bool, expanding: &mut HashSet<String>, out: &mut Vec<(String, char)>) {
            let Some(last) = segs.last() else { return };
            if segs.len() == 1 && !leading_colon {
                if last == "macro_rules" {
                    return; // a definition: its template is read where it is invoked
                }
                out.push((last.clone(), 'm'));
                let std_name = STD_MACROS.contains(&last.as_str());
                match self.named_use(last) {
                    Some(true) if std_name => out.push((last.clone(), 'S')),
                    Some(_) => out.push((last.clone(), 'M')),
                    None => {
                        let scoped = self.uses.get(&format!("{}{last}", crate::model::SCOPE_MACRO_PREFIX)).cloned();
                        if let Some(t) = scoped {
                            self.expand_tokens(last, &t, expanding, out);
                        } else if self.local_macros.contains_key(last) {
                            out.push((last.clone(), 'L'));
                            self.expand_local(last, expanding, out);
                        } else if std_name {
                            out.push((last.clone(), 'S'));
                        } else {
                            out.push((last.clone(), 'M'));
                        }
                    }
                }
                return;
            }
            if !leading_colon {
                out.push((segs[0].clone(), 'T'));
            }
            match segs[0].as_str() {
                "std" | "core" | "alloc" if last != "include" => {}
                "crate" | "self" | "super" if !leading_colon && self.local_macros.contains_key(last) => {
                    out.push((last.clone(), 'L'));
                    self.expand_local(last, expanding, out)
                }
                _ => out.push((segs.join("::"), 'M')),
            }
        }
        /// A named `use` binding `name` in an enclosing block or in this module: `Some(true)` when every such import is of a
        /// `std`/`core`/`alloc` path, `Some(false)` when any is not, `None` when there is none.
        fn named_use(&self, name: &str) -> Option<bool> {
            let mut targets: Vec<String> = Vec::new();
            for sc in self.scopes.iter().rev() {
                if let Some(t) = sc.uses.get(name) {
                    targets.extend(t.iter().cloned());
                }
                if sc.mod_barrier {
                    break;
                }
            }
            if let Some(t) = self.uses.get(name) {
                targets.extend(t.split(ALIAS_ALT_SEP).map(str::to_string));
            }
            if targets.is_empty() {
                return None;
            }
            // a block `use`'s readings are crate-root-relative (`glob_targets`); an absolute std path has no crate-local reading
            // a block `use`'s readings are `\u{3}`-joined (`glob_targets`; a relative head's LAST reading is the absolute one)
            Some(targets.iter().all(|t| {
                let r = t.rsplit('\u{3}').next().unwrap_or("");
                matches!(r.trim_start_matches("::").split("::").next(), Some("std" | "core" | "alloc"))
            }))
        }
        fn expand_tokens(&mut self, name: &str, body: &str, expanding: &mut HashSet<String>, out: &mut Vec<(String, char)>) {
            if !expanding.insert(name.to_string()) {
                return;
            }
            if let Ok(tts) = body.parse::<proc_macro2::TokenStream>() {
                self.macro_names(&tts, expanding, out);
            }
            expanding.remove(name);
        }
        fn expand_local(&mut self, name: &str, expanding: &mut HashSet<String>, out: &mut Vec<(String, char)>) {
            if !expanding.insert(name.to_string()) {
                return;
            }
            if let Some(tts) = self.local_macros.get(name).and_then(|b| b.parse::<proc_macro2::TokenStream>().ok()) {
                self.macro_names(&tts, expanding, out);
            }
            expanding.remove(name);
        }
        /// SOUNDNESS R2143 — every name a macro's tokens (or a crate-local template) may hand to the scope: an identifier not after
        /// `.` (a field or method), `::` (a later path segment), `$` (a metavariable, `$crate`), `'` (a lifetime) or `$x:`
        /// (a fragment specifier) — the template may place any token of the invocation in any position, so each counts in both
        /// namespaces, as a call head (`v`/`t`, R2139's kinds) where it is followed by `(` or `::` — plus the identifiers an
        /// implicit format capture names inside a string literal (`"{x}"`, `"{:w$}"`) and every nested macro invocation.
        fn macro_names(&mut self, ts: &proc_macro2::TokenStream, expanding: &mut HashSet<String>, out: &mut Vec<(String, char)>) {
            use proc_macro2::{Delimiter, TokenTree};
            let toks: Vec<TokenTree> = ts.clone().into_iter().collect();
            let punct = |j: usize, c: char| matches!(toks.get(j), Some(TokenTree::Punct(p)) if p.as_char() == c);
            let ident = |j: usize| match toks.get(j) {
                Some(TokenTree::Ident(x)) => Some(x.to_string()),
                _ => None,
            };
            for (i, t) in toks.iter().enumerate() {
                match t {
                    TokenTree::Group(g) => self.macro_names(&g.stream(), expanding, out),
                    TokenTree::Literal(l) => format_captures(&l.to_string(), out),
                    TokenTree::Ident(id) => {
                        let s = id.to_string();
                        let after_sep = i >= 2 && punct(i - 1, ':') && punct(i - 2, ':');
                        if punct(i + 1, '!') && matches!(toks.get(i + 2), Some(TokenTree::Group(_))) {
                            // a nested invocation: its path is the run of `ident ::` before it
                            let mut segs = vec![s.clone()];
                            let mut j = i;
                            while j >= 3 && punct(j - 1, ':') && punct(j - 2, ':') {
                                match ident(j - 3) {
                                    Some(h) => {
                                        segs.insert(0, h);
                                        j -= 3;
                                    }
                                    None => break,
                                }
                            }
                            let leading = j >= 2 && punct(j - 1, ':') && punct(j - 2, ':');
                            if j >= 1 && punct(j - 1, '$') && segs[0] == "crate" {
                                // `$crate::m!` in a crate-local template names this crate's macro
                                if self.local_macros.contains_key(segs.last().map(String::as_str).unwrap_or("")) {
                                    let last = segs.last().cloned().unwrap_or_default();
                                    out.push((last.clone(), 'L'));
                                    self.expand_local(&last, expanding, out);
                                } else {
                                    out.push((segs.join("::"), 'M'));
                                }
                            } else {
                                self.macro_path(&segs, leading, expanding, out);
                            }
                            continue;
                        }
                        let skip = after_sep
                            || i >= 1 && (punct(i - 1, '.') || punct(i - 1, '$') || punct(i - 1, '\''))
                            || i >= 3 && punct(i - 1, ':') && !punct(i - 2, ':') && ident(i - 2).is_some() && punct(i - 3, '$');
                        if skip {
                            continue;
                        }
                        let paren = matches!(toks.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis);
                        let path = punct(i + 1, ':') && punct(i + 2, ':');
                        if paren {
                            out.push((s.clone(), 'v'));
                        }
                        if path {
                            out.push((s.clone(), 't'));
                        }
                        out.push((s.clone(), 'V'));
                        out.push((s, 'T'));
                    }
                    _ => {}
                }
            }
        }
        /// The head of a path written in the body. `call`: it is an `ExprCall`'s callee (R2139's `v`/`t`); `ty`: a types-namespace
        /// position (a type, a struct literal, a trait bound). `<X as Tr>::m` resolves the TRAIT `Tr` by scope (`X` is visited
        /// as a type of its own); a `::`-anchored path does not resolve by scope.
        fn path_head(&mut self, qself: Option<&syn::QSelf>, path: &syn::Path, call: bool, ty: bool) {
            if path.leading_colon.is_some() {
                return;
            }
            let Some(head) = path.segments.first().map(|s| s.ident.to_string()) else { return };
            if let Some(q) = qself {
                if q.position > 0 {
                    self.under_globs(&head, 'T');
                }
                return;
            }
            let kind = match (path.segments.len() == 1 && !ty, call) {
                (true, true) => 'v',
                (true, false) => 'V',
                (false, true) => 't',
                (false, false) => 'T',
            };
            self.under_globs(&head, kind);
        }
        fn item_scope(&self, it: &syn::Item, sc: &mut Scope) {
            match it {
                syn::Item::Use(u) => {
                    // `use ::dep::*` names an external crate whatever the module: its readings are not crate-local
                    let mp = if self.in_mod > 0 || u.leading_colon.is_some() { NO_READING } else { self.modpath };
                    use_tree(&u.tree, &mut Vec::new(), mp, sc);
                }
                syn::Item::Fn(x) => {
                    sc.values.insert(x.sig.ident.to_string());
                }
                syn::Item::Const(x) => {
                    sc.values.insert(x.ident.to_string());
                }
                syn::Item::Static(x) => {
                    sc.values.insert(x.ident.to_string());
                }
                syn::Item::Struct(x) => {
                    sc.types.insert(x.ident.to_string());
                    if !matches!(x.fields, syn::Fields::Named(_)) {
                        sc.values.insert(x.ident.to_string());
                    }
                }
                syn::Item::Enum(x) => {
                    sc.types.insert(x.ident.to_string());
                }
                syn::Item::Union(x) => {
                    sc.types.insert(x.ident.to_string());
                }
                syn::Item::Type(x) => {
                    sc.types.insert(x.ident.to_string());
                }
                syn::Item::Trait(x) => {
                    sc.types.insert(x.ident.to_string());
                }
                syn::Item::Mod(x) => {
                    sc.types.insert(x.ident.to_string());
                }
                _ => {}
            }
        }
    }
    impl<'ast> Visit<'ast> for V<'_> {
        fn visit_block(&mut self, b: &'ast syn::Block) {
            let mut sc = Scope::default();
            for st in &b.stmts {
                if let syn::Stmt::Item(it) = st {
                    self.item_scope(it, &mut sc);
                }
            }
            // A RELATIVE glob head (`use zz::*`, `use E::*`) that a block binds itself (`use crate::x as zz;`, a block `mod`/`enum`)
            // names what that binding names, not either reading: unproven.
            let rebound = |h: &str, sc: &Scope, outer: &[Scope]| {
                let hit = |s: &Scope| s.uses.contains_key(h) || s.types.contains(h);
                if hit(sc) {
                    return true;
                }
                for o in outer.iter().rev() {
                    if hit(o) {
                        return true;
                    }
                    if o.mod_barrier {
                        break;
                    }
                }
                false
            };
            let heads: Vec<(usize, String)> = sc
                .globs
                .iter()
                .enumerate()
                .filter_map(|(i, (w, _))| w.split("::").next().filter(|h| !matches!(*h, "crate" | "self" | "super")).map(|h| (i, h.to_string())))
                .collect();
            for (i, h) in heads {
                if h.is_empty() || rebound(&h, &sc, &self.scopes) {
                    sc.globs[i].1.clear();
                }
            }
            self.scopes.push(sc);
            for st in &b.stmts {
                match st {
                    syn::Stmt::Local(l) => {
                        if let Some(init) = &l.init {
                            self.visit_expr(&init.expr);
                            if let Some((_, e)) = &init.diverge {
                                self.visit_expr(e);
                            }
                        }
                        for a in &l.attrs {
                            self.visit_attribute(a);
                        }
                        self.visit_pat(&l.pat); // SOUNDNESS R2143 — `let d: D11 = ..`: the annotation is a type position
                        let mut ids = HashSet::new();
                        pat_idents(&l.pat, &mut ids);
                        if let Some(sc) = self.scopes.last_mut() {
                            sc.locals.extend(ids);
                        }
                    }
                    other => self.visit_stmt(other),
                }
            }
            self.scopes.pop();
        }
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            let mut sc = Scope { item_boundary: true, ..Default::default() };
            for i in &f.sig.inputs {
                if let syn::FnArg::Typed(t) = i {
                    pat_idents(&t.pat, &mut sc.locals);
                }
            }
            self.scopes.push(sc);
            syn::visit::visit_item_fn(self, f);
            self.scopes.pop();
        }
        fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
            // SOUNDNESS R2143 — a body-local `impl Tr for Y {}` implements whichever `Tr` the glob supplies (its provided methods
            // are then `Y`'s); the trait path is not a type, so `visit_type_path` does not see it
            if let Some((_, tr, _)) = &i.trait_ {
                self.path_head(None, tr, false, true);
            }
            self.scopes.push(Scope { item_boundary: true, ..Default::default() });
            syn::visit::visit_item_impl(self, i);
            self.scopes.pop();
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            let mut sc = Scope { item_boundary: true, ..Default::default() };
            for i in &f.sig.inputs {
                if let syn::FnArg::Typed(t) = i {
                    pat_idents(&t.pat, &mut sc.locals);
                }
            }
            self.scopes.push(sc);
            syn::visit::visit_impl_item_fn(self, f);
            self.scopes.pop();
        }
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            self.scopes.push(Scope { mod_barrier: true, item_boundary: true, ..Default::default() });
            self.in_mod += 1;
            syn::visit::visit_item_mod(self, m);
            self.in_mod -= 1;
            self.scopes.pop();
        }
        fn visit_expr_closure(&mut self, c: &'ast syn::ExprClosure) {
            let mut sc = Scope::default();
            for p in &c.inputs {
                pat_idents(p, &mut sc.locals);
            }
            self.scopes.push(sc);
            syn::visit::visit_expr_closure(self, c);
            self.scopes.pop();
        }
        fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = &*c.func {
                self.call_path = Some(p as *const syn::ExprPath);
            }
            syn::visit::visit_expr_call(self, c);
        }
        fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
            let call = self.call_path.take().is_some_and(|q| std::ptr::eq(q, p));
            // SOUNDNESS R2143 — a path in a PATTERN (`match k { A => .. }`, a range bound) runs nothing: matching a unit struct,
            // a variant or a constant calls no user code, so whichever binding it names cannot hide an effect. A pattern's
            // TYPE (`let d: D = ..`) is a type position and is recorded by `visit_type_path`.
            if self.in_pat == 0 {
                self.path_head(p.qself.as_ref(), &p.path, call, false);
            }
            syn::visit::visit_expr_path(self, p);
        }
        fn visit_type_path(&mut self, t: &'ast syn::TypePath) {
            self.path_head(t.qself.as_ref(), &t.path, false, true);
            syn::visit::visit_type_path(self, t);
        }
        fn visit_expr_struct(&mut self, e: &'ast syn::ExprStruct) {
            self.path_head(e.qself.as_ref(), &e.path, false, true);
            syn::visit::visit_expr_struct(self, e);
        }
        fn visit_trait_bound(&mut self, b: &'ast syn::TraitBound) {
            self.path_head(None, &b.path, false, true);
            syn::visit::visit_trait_bound(self, b);
        }
        fn visit_pat(&mut self, p: &'ast syn::Pat) {
            self.in_pat += 1;
            syn::visit::visit_pat(self, p);
            self.in_pat -= 1;
        }
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            if self.any_glob() {
                let mut names = Vec::new();
                let mut expanding = HashSet::new();
                let segs: Vec<String> = m.path.segments.iter().map(|s| s.ident.to_string()).collect();
                self.macro_path(&segs, m.path.leading_colon.is_some(), &mut expanding, &mut names);
                self.macro_names(&m.tokens, &mut expanding, &mut names);
                for (h, kind) in names {
                    self.under_globs(&h, kind);
                }
            }
            // a macro in a pattern position still expands to code: its tokens are read above whatever the position
            let in_pat = std::mem::take(&mut self.in_pat);
            syn::visit::visit_macro(self, m);
            self.in_pat = in_pat;
        }
    }
    let mut v = V { modpath, local_macros, uses, scopes: Vec::new(), out: Default::default(), in_mod: 0, call_path: None, in_pat: 0 };
    v.visit_block(block);
    v.out.into_iter().collect()
}

/// SOUNDNESS R2130 / R2131 — `FileDecls::unread_seams`. Two seams through which a file the scan may fail to read reaches a
/// module of this file:
///   * `I\u{1}<module>\u{1}<path>` — an item-position `include!` R145 left in place because its target is a file the walk
///     reads as its own (`lang::splice_includes`; an unreadable one carries `OPAQUE_INCLUDE_ATTR` and R145 owns it). If that
///     file then fails to parse, the including module's namespace is missing its items. `<path>` is the target relative to
///     the scan root, as `unanalyzed` spells it; a `concat!(env!("CARGO_MANIFEST_DIR"), "/x.rs")` target is kept as the
///     suffix `…/x.rs` (the manifest's place under the root is not known here), which can only widen the match.
///   * `M\u{1}<module>` — an out-of-line `mod NAME;` written only inside an unexpanded item macro's tokens (`cfg_if! { mod
///     zz; }`, at any depth), qualified by the macro's module, and the module a `path = "…"` token there names. Read off the
///     text, not expanded, as `collect_mod_places` (R1484) reads the same tokens; a `macro_rules!` DEFINITION places nothing.
pub(crate) fn collect_unread_seams(items: &[syn::Item], modpath: &str, dir: &Path, include_tests: bool, out: &mut Vec<String>) {
    fn mods_in(ts: proc_macro2::TokenStream, modpath: &str, dir: &Path, out: &mut Vec<String>) {
        use proc_macro2::TokenTree;
        let toks: Vec<TokenTree> = ts.into_iter().collect();
        for (i, t) in toks.iter().enumerate() {
            match t {
                TokenTree::Group(g) => mods_in(g.stream(), modpath, dir, out),
                TokenTree::Ident(id) if id == "mod" => {
                    if let (Some(TokenTree::Ident(n)), Some(TokenTree::Punct(p))) = (toks.get(i + 1), toks.get(i + 2)) {
                        if p.as_char() == ';' {
                            out.push(format!("M\u{1}{}", qualify(modpath, &n.to_string())));
                        }
                    }
                }
                TokenTree::Ident(id) if id == "path" => {
                    if let (Some(TokenTree::Punct(p)), Some(TokenTree::Literal(l))) = (toks.get(i + 1), toks.get(i + 2)) {
                        let lit = l.to_string();
                        if p.as_char() == '=' && lit.len() >= 2 && lit.starts_with('"') && lit.ends_with('"') {
                            let v = &lit[1..lit.len() - 1];
                            out.push(format!("M\u{1}{}", module_path(&normalize_rel(&dir.join(v)))));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for it in items {
        match it {
            syn::Item::Mod(md) if include_tests || !is_cfg_test(&md.attrs) => {
                if let Some((_, inner)) = &md.content {
                    collect_unread_seams(inner, &qualify(modpath, &md.ident.to_string()), dir, include_tests, out);
                }
            }
            syn::Item::Macro(m) if m.ident.is_none() && (include_tests || !is_cfg_test(&m.attrs)) => {
                if crate::lang::is_include_macro(&m.mac) {
                    if crate::lang::has_marker(&m.attrs, crate::lang::OPAQUE_INCLUDE_ATTR) {
                        continue;
                    }
                    if let Some(t) = crate::lang::include_target(&m.mac, dir, Path::new("")) {
                        let rel = if t.is_absolute() {
                            format!("…{}", t.to_string_lossy())
                        } else {
                            normalize_rel(&t).to_string_lossy().into_owned()
                        };
                        out.push(format!("I\u{1}{modpath}\u{1}{rel}"));
                    }
                } else if !m.mac.path.is_ident("macro_rules") {
                    mods_in(m.mac.tokens.clone(), modpath, dir, out);
                }
            }
            _ => {}
        }
    }
}
