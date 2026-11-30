//! Deferred-init bodies: `lazy_static!`/`once_cell`/`LazyLock`/`thread_local!` statics,
//! surfaced as `<lazy>` units so their effects aren't silently dropped.

use crate::*;

/// The synthetic-unit qual PREFIX for a LAZY/deferred static's init body. A deferred static
/// (`static X: Lazy<_> = Lazy::new(|| ..effect..)`, `thread_local!`, `lazy_static!`) attaches an init
/// CLOSURE that runs at FIRST USE, not at definition — so the closure body is reachable from no fn yet
/// performs the effect. We synthesize a unit per such static (`<lazy>::NAME`, the closure body walked
/// as a normal FnInfo) so the existing classifier/propagation charge it, then edge every FORCING site
/// (a fn that names the static) to it. A `<` in a path never collides with a real crate path (and a
/// resolved-local edge suppresses the classifier anyway), so the unit is never mis-classified. The
/// per-static keying is what prevents flooding: a PURE-init lazy's unit carries no effect, so its
/// forcing sites stay pure — only a genuinely-effectful init lights its accessors up.
pub(crate) const LAZY_UNIT_PREFIX: &str = "<lazy>";

/// Marker segment for a speculative cross-crate DROP-GLUE edge (`cr::<drop>::Type`). Like the lazy marker
/// it is consumed ONLY by the cross-crate join and skipped everywhere else, so it can never reach local
/// resolution, the classifier, or the κ ledger — an earlier attempt used a plain `cr::Type::drop` path and
/// inflated the coverage ledger's call counts, which the envelope test caught.
pub(crate) const DROP_MARKER: &str = "<drop>";

/// SOUNDNESS R1701 — `cr::<await>::Type`: a `.await` on a value of the dependency type `Type`. Same containment as `DROP_MARKER`:
/// joined against the chained report's `Type::into_future` and `Type::poll` rows only, never resolved locally or classified.
pub(crate) const AWAIT_MARKER: &str = "<await>";

/// `Type::<construct>` — a LOCAL construction of a type whose `Drop` is effectful (or that transitively
/// owns one through a field), emitted by `CallCollector::note_construction` at the construction
/// EXPRESSION and consumed only by scan.rs's drop-glue block. Same containment as the markers above:
/// the angle-bracket leaf cannot collide with a real fn name or a crate root.
pub(crate) const CONSTRUCT_MARKER: &str = "<construct>";

/// `cr::<untyped>::method` — a method call on a local bound from a call into `cr` whose return type we
/// could not determine (`let c = deplib::build(); c.fetch()`). Same containment rules as `DROP_MARKER`:
/// consumed by the call loop and skipped everywhere else. UNLIKE the other markers this one resolves to
/// nothing — it exists so the engine DISCLOSES that it never formed a key, rather than to carry an
/// effect across. See candor-spec/DEP-RECEIVER-TYPING-DESIGN.md (half 1).
pub(crate) const UNTYPED_RECV_MARKER: &str = "<untyped>";
/// SOUNDNESS R1663 — the prefix of an `untyped_methods` entry that is NOT a method leaf but a guessed chain hop's typed tail
/// (`<base leaf>::<method>`); `scan.rs` reads it against `by_tail2` and skips it in the leaf judge.
pub(crate) const HOP_GUESS_PREFIX: &str = "\u{1}hop:";
/// SOUNDNESS R1665 — the prefix of an `untyped_methods` entry that is a method leaf called on a DEPENDENCY wrapper field whose written
/// argument is a crate-local type declaring it; the judge counts an `Unknown`-only candidate for it, as for `HOP_GUESS_PREFIX`.
pub(crate) const WRAP_PREFIX: &str = "\u{1}wrap:";
/// SOUNDNESS R1747 — an `untyped_methods` site whose name std has, called at an arity no std method of that name takes.
pub(crate) const NONSTD_ARITY_PREFIX: &str = "\u{1}nsa:";
/// SOUNDNESS R1692 — the prefix of an `untyped_methods` entry `<roots>\u{1}<leaf>`: a method called on a receiver whose only
/// typing was an `<untyped>` marker with these (comma-joined) roots, which collection cannot tell from a dependency. `scan.rs`
/// judges it as an untyped receiver of `<leaf>` only when no root is a declared dependency (the marker is then inert).
pub(crate) const INERT_MARK_PREFIX: &str = "\u{1}imark:";
/// SOUNDNESS R1657 stage 1b — the prefix of an `untyped_methods` entry naming a typed tail (`<base leaf>::<method>`) the chain
/// walk formed by ASSUMING a step returns its receiver's type, where no step's declared return backs that. Where such a tail
/// settles on the calling unit itself, `scan.rs` judges the site as an untyped receiver (the self-edge carries nothing). Not a
/// method leaf; the leaf judge never matches it.
pub(crate) const GUESS_TAIL_PREFIX: &str = "\u{1}gtail:";
/// SOUNDNESS R1587 — a provenance segment: the value is a dependency FACTORY's return peeled by `unwrap`/`expect`
/// (`let js = dep::f(c).unwrap()`), so the callee path names no function whose return the value IS. A chained `returns`
/// lookup on it misses by construction and the consumer discloses; only `scan::r1578_resolve` reads the peel, from
/// `Call::prov`.
pub(crate) const PEELED_SEG: &str = "<peeled>";

/// SOUNDNESS R1136 — `cr::<extmethod>::leaf`: a method call on a std-typed receiver that no std method and no
/// crate definition answers (`collector::note_dep_ext_method`), so it is an extension-trait method of a
/// dependency the module imports. Consumed only by the ledger, which records `cr` as reached-and-unseen; it
/// resolves to nothing, and the angle-bracket segment keeps it out of every key lookup.
pub(crate) const EXT_METHOD_MARKER: &str = "<extmethod>";

/// SOUNDNESS R1153 — `cr::<globcand>::<Type path>::leaf`: a method call on a receiver whose bare type name an
/// EXTERNAL glob in scope may supply but is not proven to (a second glob, a crate-local glob, a `#[cfg]`-only
/// local declaration, or a prelude type a glob can shadow). Consumed only by the call loop: chained, it joins the
/// dependency's own `Type::leaf` entry where one exists and adds nothing on a miss (the glob may not be the
/// origin, so a miss is not the dependency's purity claim and not a reason to hedge); unchained, it is a κ ledger
/// entry for `cr`. The angle-bracket segment keeps it out of every local key lookup.
pub(crate) const GLOB_CAND_MARKER: &str = "<globcand>";

/// SOUNDNESS R2139 — `cr::<globshadow>::<path>`: a call written under a BODY-level glob of a DEPENDENCY module, where the name is
/// bound outside the glob's block and no rule confirms the module exports it (`decls::r2139_glob_calls`). Consumed only by the
/// call loop: chained, it joins the dependency's own unit at exactly `<path>` (then its tail2) and adds nothing on a miss (the
/// glob may not supply the name); unchained, it is a κ ledger entry for `cr`. Never classified: a classifier PREFIX rule would
/// charge a name the module may not export.
pub(crate) const GLOB_SHADOW_MARKER: &str = "<globshadow>";

/// SOUNDNESS R1157 — `<primop>::<prim>::<method>`: an operator on a primitive whose only impl of that operator in the crate
/// is macro-made (`collector::charge_coercion_ty_at`). Consumed only by the call loop, which records the site for the
/// post-fixpoint disclosure; it forms no edge.
pub(crate) const PRIM_OP_MARKER: &str = "<primop>";

/// SOUNDNESS R1540 — `<stdrecv>::<TypeLeaf>::<method>`: a method call on a receiver typed as a std/core/alloc type,
/// whose name a std method of that arity ALSO has, where this crate implements one of its own traits for that std
/// type with a member of that name (`collector::std_recv_impl_calls`). Which one runs — std's inherent/trait method
/// or the crate's impl — is not decidable here (no per-type table of std's inherent surface), so the call loop
/// records the site for the post-fixpoint `ambiguous:` disclosure and forms no edge.
pub(crate) const STD_RECV_AMBIG_MARKER: &str = "<stdrecv>";

/// SOUNDNESS R1540 — `cr::<stdrecvjoin>::<TypeLeaf>::<method>`: the same call where the impl may live in the
/// dependency `cr` (a trait-shaped import of `cr` is in scope, as for `EXT_METHOD_MARKER`). Consumed only by the
/// call loop: chained, the dependency's own `TypeLeaf::method` entry is joined (the orphan rule puts `impl
/// cr::Trait for <std type>` in `cr`); anything else adds nothing here.
pub(crate) const STD_RECV_JOIN_MARKER: &str = "<stdrecvjoin>";

/// SOUNDNESS R1757 — `cr::<stdpathjoin>::<traits>::<TypeLeaf>::<member>`: a PATH call naming a member on a std type
/// (`Duration::deserialize(d)`, `<Duration as Deserialize>::deserialize(d)`, `u64::deserialize(d)`) where the body may be a
/// dependency's `impl cr::Tr for <std type>` (`collector::r1757_std_type_dep_path`). Consumed only at the top of the call
/// loop: where `cr` is chained and its report HAS the `TypeLeaf::member` entry, the call is rewritten to the plain
/// dependency call `cr::TypeLeaf::member` and goes down the ordinary chained join (its `dispatchesOn` followed); anything
/// else is dropped here (the `STD_RECV_JOIN_MARKER` formed beside it owns the miss). SOUNDNESS R1951: `<traits>` may open with
/// `@<edition>|` — a std trait applicable to the call is in the prelude only from that edition (`TryFrom`, 2021), so the marker is joined
/// only in a package whose manifest proves an older edition.
pub(crate) const STD_PATH_JOIN_MARKER: &str = "<stdpathjoin>";

/// SOUNDNESS R1754 (B) — `<depdefault>::<TypeLeaf>::<member>`: a TYPE-PATH call (`V::visit_string(V, s)`) naming a member
/// the crate-local type inherits from a DEPENDENCY trait's provided body (`collector::route_trait_member_path`). Consumed
/// only at the top of the call loop: where a chained report has that trait member's entry (VEIN C's lookup), the call is
/// rewritten into the trait-member path the UFCS spelling forms (`serde_core::de::Visitor::visit_string`) and joined;
/// otherwise it is nothing. Never a typed call, so no other typed-call fallback can read it.
pub(crate) const DEP_DEFAULT_PATH_MARKER: &str = "<depdefault>";

/// SOUNDNESS R1540 — `<stdrecvmac>::<TypeLeaf>::<method>`: a std-typed receiver's method that neither std (by name and
/// arity) nor any crate unit answers. A `macro_rules!`-generated trait impl is never expanded (`mbe::Ctx::splice`), so
/// where `fn <method>` appears inside unexpanded macro text the call loop discloses `macro:` (R452 (b)'s evidence;
/// a std type is never in `macro_hidden_types`, so that arm cannot see this receiver).
pub(crate) const STD_RECV_MACRO_MARKER: &str = "<stdrecvmac>";

/// SOUNDNESS R1164 — `cr::<oprhs>::<Self>::<method>` (also `&<Self>::<method>` and `<prim>::<mbe>::<method>`): an
/// operator whose RIGHT operand is a value of the dependency `cr`'s type while the LEFT operand is not (a primitive,
/// `str`, a std or third-crate type, or a value no route typed). Such an impl (`impl Add<cr::D> for u32`) can only
/// live in `cr` — the orphan rule needs a local type, and `D` is the only one — so `cr`'s report is asked for each
/// candidate `Self` key (`collector::charge_dep_rhs_operator`). Consumed only by the call loop: the dependency's own
/// entry is joined where one exists (a miss in a covered report is its purity claim), and the site is a κ ledger
/// entry for `cr` either way, so an unchained (or uncovered) `cr` is disclosed `invisible`. The angle-bracket
/// segment keeps it out of every local key lookup.
pub(crate) const OP_RHS_MARKER: &str = "<oprhs>";

/// CALL-TARGET ROUND 2 — `cr::<hookjoin>::<Type leaf>::<member>`: a member the std bound table licenses on a value of a
/// SYSCALL-TABLE dependency `cr`'s type (libc / nix / rustix; every other dependency's hook edge is spelled plainly) (`{:?}` of `vec![ctlib::S]`, `hg(ctlib::S)` over `hg<X: Clone>`). Consumed exactly as
/// `OP_RHS_MARKER` is: `cr`'s own entry is joined where one exists (a miss in a covered report is its purity claim), and
/// the site is a κ ledger entry for `cr` either way — NEVER handed to the classifier, which judged the plain spelling
/// `rustix::PollFlags::clone` by its crate prefix and fabricated `Exec` (polling `Events::iter`, EXECUTED pure).
pub(crate) const HOOK_JOIN_MARKER: &str = "<hookjoin>";

/// SOUNDNESS R1165 — `cr::<witness>::<Type leaf>::<arg position>::<callee rest>`: a call into the dependency `cr`
/// (a path call, or a method on a value of `cr`'s type) that hands it a value of a CRATE-LOCAL type carrying a
/// hand-written impl of a std trait (`model::STD_WITNESS_TRAITS`). A generic body in `cr` may run that impl
/// (`fn same_eq<T: PartialEq>(a: T, b: T) { a == b }`), and `cr`'s report cannot say so: the body's own row is pure
/// (SPEC §4, R1126) and ⟨0.39⟩ `dispatchesOn` has no spelling for a std-owned member. Consumed only by the call loop,
/// which records the site for a post-fixpoint DISCLOSURE when `cr` is chained; it forms no edge.
pub(crate) const WITNESS_MARKER: &str = "<witness>";

/// SOUNDNESS R856/R857 — the PROVENANCE segments a `<untyped>` marker's callee path may carry when the
/// receiver did not come from a factory CALL but from a dependency VALUE: `cr::<value>::SHARED` (a
/// `pub static`/`const` reached by path), `cr::<type>::Node` (a value whose type resolved to a
/// dependency type whose fields the scan cannot see), and `…::<field>::parent` (a field hop off either).
/// The angle-bracket segments are the containment: no published `typeSurface.returns` key and no entry
/// hash can contain one, so the consumer's `returns` lookup on such a callee MISSES BY CONSTRUCTION and
/// falls through to the disclosure. That is the only answer a consumer reading reports can give: a
/// dependency's static and field types are on no wire (SPEC §2 ⟨0.23⟩ publishes `returns` only), so the
/// miss rule — "a miss falls back to the disclosure of the unformed key, never to silence" — applies.
/// The resolution needs the pending R843 rung.
pub(crate) const VALUE_PROV_SEG: &str = "<value>";
pub(crate) const TYPE_PROV_SEG: &str = "<type>";
pub(crate) const FIELD_HOP_SEG: &str = "<field>";

/// ⟨0.40⟩ SOUNDNESS R861 — `cr::<chain>::<step>.<step>::<base type rest>::<method>`: a typed method call
/// whose receiver type came from the builder-chain walk's "every step returns its receiver" assumption.
/// Emitted BESIDE the typed call (which keeps the guess); consumed only by scan.rs, which re-types the
/// chain from the dependency's published `returns`/`returnsProtocol` or, where a step is unanswered,
/// discloses. Same containment as the other markers: the angle-bracket segment reaches no classifier.
pub(crate) const CHAIN_GUESS_MARKER: &str = "<chain>";
/// SOUNDNESS R1617(4) — the FIRST step of a `<chain>` marker whose steps pass through an element-yielding accessor the chain
/// walk went through (`c.get(u).send()`): read only by the unchained re-typing; R861's chained consumer skips such a marker.
pub(crate) const R1617_ACCESSOR_STEP: &str = "<acc>";

/// The qual of a lazy-init unit, MODULE-QUALIFIED. Two modules may each declare a `static CFG`, and the
/// unqualified `<lazy>::CFG` made them one unit carrying the union of both initializers' effects — while
/// `resolve_target`'s tail2 lookup, now ambiguous, dropped the forcing edge and every reader read
/// sound-complete pure. The module path goes INSIDE the prefix so that tail2 stays discriminating
/// (`<mod>::<NAME>`); appending it after the name would leave tail2 identical and fix nothing.
/// java and ts already qualify their module-scope units this way.
pub(crate) fn lazy_qual(modpath: &str, name: &str) -> String {
    if modpath.is_empty() {
        format!("{LAZY_UNIT_PREFIX}::{name}")
    } else {
        format!("{LAZY_UNIT_PREFIX}::{modpath}::{name}")
    }
}

/// Recognize the LAZY/deferred CONTAINER constructors whose argument is an init thunk run on first use.
/// A `Container::new(|| body)` defers the `body` to first use. Matched on the TYPE leaf of a `Type::new`
/// associated call so a
/// `use once_cell::sync::Lazy;` rename still hits. `OnceCell`/`OnceLock` are DELIBERATELY ABSENT: their
/// `get_or_init(|| ..)` already passes the closure at a normal reachable CALL SITE (the forcing site IS
/// the call), so the existing closure-arg walking already charges it — adding them would double-count.
pub(crate) fn is_lazy_container_new(path: &str) -> bool {
    // `Lazy::new`, `LazyLock::new`, `LazyCell::new` (once_cell sync/unsync + std). The penultimate
    // segment is the container TYPE; the last must be `new`.
    let Some(t2) = tail2(path) else { return false };
    let mut it = t2.split("::");
    let ty = it.next().unwrap_or("");
    let m = it.next().unwrap_or("");
    m == "new" && matches!(ty, "Lazy" | "LazyLock" | "LazyCell")
}

/// Extract the deferred INIT BODY (a block of statements) from a lazy-container `new` call's first
/// argument — a closure (`Lazy::new(|| { .. })`, `Lazy::new(|| expr)`) or a bare block
/// (`LazyLock::new(|| ..)` is the norm; a non-closure arg is not deferred). Returns the closure body as
/// statements to walk. A non-closure first arg (a function path `Lazy::new(load)`) is NOT inlined here —
/// it would be an ordinary reachable call if it appeared at a call site; the deferred-static seam is
/// specifically the inline CLOSURE/BLOCK, which is reachable from nowhere.
pub(crate) fn lazy_init_body(call: &syn::ExprCall) -> Option<Vec<syn::Stmt>> {
    if !matches!(&*call.func, syn::Expr::Path(p) if is_lazy_container_new(&path_to_string(&p.path))) {
        return None;
    }
    let first = call.args.first()?;
    closure_or_block_stmts(first)
}

/// The statements of an init thunk expression: a closure's body (block or single expr), or a bare block.
pub(crate) fn closure_or_block_stmts(e: &syn::Expr) -> Option<Vec<syn::Stmt>> {
    match e {
        syn::Expr::Closure(cl) => match &*cl.body {
            syn::Expr::Block(b) => Some(b.block.stmts.clone()),
            other => Some(vec![syn::Stmt::Expr(other.clone(), None)]),
        },
        syn::Expr::Block(b) => Some(b.block.stmts.clone()),
        syn::Expr::Paren(p) => closure_or_block_stmts(&p.expr),
        _ => None,
    }
}

/// If `it` is a LAZY/deferred static whose init has a walkable thunk body, return `(static_name, body)`.
/// Covers the four idioms:
///   - `static X: Lazy<_> = Lazy::new(|| ..)` / `LazyLock` / `LazyCell` — an `Item::Static`/`Item::Const`
///     whose init expr is a lazy-container `new` call (handles the `?`-free common form);
///   - `lazy_static! { static ref X: T = effectful(); }` — an `Item::Macro` (`lazy_static`), body parsed;
///   - `thread_local! { static T: Ty = effectful(); }` — an `Item::Macro` (`thread_local`), body parsed.
///
/// A PURE init is still returned (its synthetic unit will simply carry no effect) — purity is decided by
/// the classifier downstream, NOT here; returning it unconditionally is what keeps the keying per-static.
pub(crate) fn lazy_static_unit(it: &syn::Item) -> Option<(String, Vec<syn::Stmt>)> {
    match it {
        syn::Item::Static(s) => {
            let syn::Expr::Call(call) = &*s.expr else { return None };
            let body = lazy_init_body(call)?;
            Some((s.ident.to_string(), body))
        }
        // A `const X: Lazy<_> = Lazy::new(|| ..)` is unusual but legal and behaves identically.
        syn::Item::Const(c) => {
            let syn::Expr::Call(call) = &*c.expr else { return None };
            let body = lazy_init_body(call)?;
            Some((c.ident.to_string(), body))
        }
        syn::Item::Macro(m) => {
            let mname = path_to_string(&m.mac.path);
            let mname = mname.rsplit("::").next().unwrap_or(&mname);
            match mname {
                "lazy_static" => lazy_static_macro_body(&m.mac.tokens),
                "thread_local" => thread_local_macro_body(&m.mac.tokens),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Parse a `lazy_static! { static ref NAME: T = EXPR; }` body: the init EXPR runs lazily on first deref,
/// so its effects are deferred exactly like `Lazy::new`. Returns `(NAME, [EXPR;])`. Single-static bodies
/// are the dominant form; a multi-static block parses the FIRST (a rare multi-static `lazy_static!` is
/// under-approximated to its first entry — honest, never fabricated). Parsing failure → skip (only adds
/// visibility, never breaks).
///
/// `respan_call_site`: same reason as `visit_macro`'s re-parse — these tokens came off a rayon parse
/// worker and this runs on the collector thread, where their spans name no file.
pub(crate) fn lazy_static_macro_body(tokens: &proc_macro2::TokenStream) -> Option<(String, Vec<syn::Stmt>)> {
    syn::parse2::<LazyStaticDecl>(respan_call_site(tokens.clone()))
        .ok()
        .map(|d| (d.name, vec![syn::Stmt::Expr(d.init, None)]))
}

/// Parse a `thread_local! { static NAME: Ty = EXPR; }` body the same way — the per-thread init EXPR runs
/// on first `.with(..)`, a deferred thunk. Returns `(NAME, [EXPR;])`.
pub(crate) fn thread_local_macro_body(tokens: &proc_macro2::TokenStream) -> Option<(String, Vec<syn::Stmt>)> {
    syn::parse2::<ThreadLocalDecl>(respan_call_site(tokens.clone()))
        .ok()
        .map(|d| (d.name, vec![syn::Stmt::Expr(d.init, None)]))
}

/// `[pub] static [ref] NAME: T = INIT;` — the single-static shape inside `lazy_static!`. We tolerate a
/// leading visibility and the `ref` keyword, take the NAME, skip the `: T`, and parse the `= INIT` expr.
pub(crate) struct LazyStaticDecl {
    pub(crate) name: String,
    pub(crate) init: syn::Expr,
}

impl syn::parse::Parse for LazyStaticDecl {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let _attrs = input.call(syn::Attribute::parse_outer)?;
        let _vis: syn::Visibility = input.parse()?;
        let _static: syn::Token![static] = input.parse()?;
        // `lazy_static!` requires `ref`; tolerate its absence so the parser is liberal.
        if input.peek(syn::Token![ref]) {
            let _ref: syn::Token![ref] = input.parse()?;
        }
        let name: syn::Ident = input.parse()?;
        let _colon: syn::Token![:] = input.parse()?;
        let _ty: syn::Type = input.parse()?;
        let _eq: syn::Token![=] = input.parse()?;
        let init: syn::Expr = input.parse()?;
        // `syn::parse2` requires the WHOLE stream consumed — drain the trailing `;` and any further
        // statics in a multi-static block. We keep only the FIRST static (the dominant single-static
        // form); a rare multi-static `lazy_static!` under-approximates to its first entry (honest).
        let _ = input.parse::<syn::Token![;]>();
        input.parse::<proc_macro2::TokenStream>()?;
        Ok(LazyStaticDecl { name: name.to_string(), init })
    }
}

/// `[pub] static NAME: Ty = INIT;` — the single-static shape inside `thread_local!` (no `ref`).
pub(crate) struct ThreadLocalDecl {
    pub(crate) name: String,
    pub(crate) init: syn::Expr,
}

impl syn::parse::Parse for ThreadLocalDecl {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let _attrs = input.call(syn::Attribute::parse_outer)?;
        let _vis: syn::Visibility = input.parse()?;
        let _static: syn::Token![static] = input.parse()?;
        let name: syn::Ident = input.parse()?;
        let _colon: syn::Token![:] = input.parse()?;
        let _ty: syn::Type = input.parse()?;
        let _eq: syn::Token![=] = input.parse()?;
        let init: syn::Expr = input.parse()?;
        // Drain the trailing `;` + any further per-thread statics (keep the first — honest under-approx).
        let _ = input.parse::<syn::Token![;]>();
        input.parse::<proc_macro2::TokenStream>()?;
        Ok(ThreadLocalDecl { name: name.to_string(), init })
    }
}
