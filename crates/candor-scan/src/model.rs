//! The scanner's data model: a parsed call, a function's collected info, and the
//! whole-crate name indexes Pass A builds for Pass B's resolution.

use crate::*;

/// A call observed in a function body: the (use-expanded) path string and the leaf name.
//
// The serde attributes are PURELY a cache-wire-format optimization (short field names + omit the common
// defaults): they shrink the consolidated cache, which is read+written every incremental scan. They do
// NOT change any in-memory behaviour — the deserialized value is identical, and `serde(default)` restores
// the omitted fields. The equivalence fuzzer guards that this representation round-trips exactly.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Call {
    #[serde(rename = "p")]
    pub(crate) path: String,            // "std::fs::read", "compute_price", "pricing::priced"
    #[serde(rename = "l")]
    pub(crate) leaf: String,            // last segment
    #[serde(rename = "s", default, skip_serializing_if = "Option::is_none")]
    /// ⟨0.29⟩ the string literal at ARGUMENT POSITION 0 — the host, command, path or query. It was "the
    /// first literal found anywhere in the argument list", which read `fs::write(user_path, "/tmp/lit")`
    /// as writing to `/tmp/lit` when that string is the DATA, so `allow Fs /tmp/lit` certified a write to
    /// a runtime-controlled destination at exit 0.
    pub(crate) str_arg: Option<String>,
    /// Synthesized from receiver-type inference (`reqwest::Client::send` from `client.send()`). Used for
    /// external-crate classification ONLY — excluded from local call-graph edges, since its `Type::method`
    /// tail could spuriously link to a same-named LOCAL method the call doesn't actually target.
    #[serde(rename = "t", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) typed: bool,
    /// A METHOD call (`x.foo()`) vs a free-function/path call (`foo()`, `m::foo()`). When the receiver type
    /// can't be inferred, an unqualified method call has NO sound bare-leaf target — linking it to a
    /// same-named def would guess (`.bool()`→free `random::bool::bool`, `range.start()`→`Clipboard::start`),
    /// fabricating that def's effect. So such calls resolve to nothing; only the receiver-typed/qualified
    /// form (the `typed` call) links a method edge. Found on nushell (Rand/Clipboard on the random cmds).
    #[serde(rename = "m", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) method: bool,
    /// A MACRO invocation (`log::info!`, `duct::cmd!`, `crate::helpers::trace!`). Recorded so its path can
    /// be classified/builder-mapped/disclosed like an external call — but a macro is NEVER a call to a local
    /// FUNCTION, so it must be EXCLUDED from local call-graph edge resolution: a crate-local macro path
    /// (`crate::helpers::trace` after `expand`) keeps its `::` and would otherwise mis-link to a same-named
    /// local fn, fabricating that fn's effect onto a pure caller (the same hazard the `typed` flag guards).
    #[serde(rename = "mac", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_macro: bool,
    /// ⟨0.29⟩ A two-path `Fs` call (`copy`/`rename`/`hard_link`/`symlink*`) whose SECOND path argument is
    /// not a literal. Position 0 alone is not the surface for these: `fs::copy("/safe", user_path)` reads
    /// fully determined while writing somewhere nobody can see, so the marker travels with the call and
    /// the scan treats the surface as incomplete.
    #[serde(rename = "pp", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) path_lits_partial: bool,
    /// ⟨0.29⟩ The literal at the SECOND path position of a two-path Fs op (`copy`/`rename`/`symlink*`).
    /// `str_arg` carries position 0; both are destinations the gate must see. Publishing only the first
    /// while calling the surface COMPLETE certified the second: `copy("/tmp/lit", "/tmp/dst")` under
    /// `allow Fs /tmp/lit` exited 0 while writing `/tmp/dst`. candor-java and candor-swift publish both.
    #[serde(rename = "p2", default, skip_serializing_if = "Option::is_none")]
    pub(crate) path_lit2: Option<String>,
    /// SOUNDNESS R330 — HOW MANY ARGUMENTS THE CALL WAS WRITTEN WITH, receiver excluded for a method
    /// call and INCLUDED for the UFCS spelling (that is simply what `syn` hands each visitor; the
    /// `method` flag beside this field is what tells the two apart, and the consumer normalizes).
    ///
    /// **THE DEFECT THIS EXISTS FOR.** `PasswordHasher::hash_password` is ONE name with two
    /// signatures: at password-hash 0.5.0 (`traits.rs:33`) it is `(&self, password, salt)` — the caller
    /// supplies the salt, so it is deterministic recomputation and correctly PURE — and at 0.6.1
    /// (`lib.rs:107`) it is `(&self, password)`, whose body is `try_generate_salt()?`, an OS entropy
    /// draw. A rule keyed on the PATH cannot tell them apart, because the path is identical; keying on
    /// the resolved version could, but only where a lockfile is present. The arity is written at the
    /// call site and needs nothing else.
    ///
    /// **0 means NOT RECORDED**, not "no arguments" — most of the edges this scanner synthesizes
    /// (macro edges, builder edges, construction markers) have no argument list of their own, and a
    /// cache written before this field existed deserializes to 0. That sentinel is only sound because
    /// no consumer may read it as a real count: `password_hash_mints_salt` treats 0 as unknown and
    /// charges anyway, which is the under-report-safe direction, and neither of the two signatures it
    /// adjudicates is reachable with a zero-length argument list under either spelling.
    #[serde(rename = "n", default, skip_serializing_if = "crate::model::is_zero_u8")]
    pub(crate) argc: u8,
    /// SOUNDNESS R334 — an ARGUMENT of this call names the OS entropy source as a VALUE
    /// (`StdRng::try_from_rng(&mut SysRng)`, `ReseedingRng::new(1024, OsRng)`). Recorded here rather
    /// than decided in the collector because the collector does not know the callee's crate identity —
    /// that is resolved in `scan.rs` — and because a boolean travelling with the call is the same shape
    /// as `path_lits_partial` beside it: a fact read off the argument list at the only place it is
    /// visible, adjudicated later.
    ///
    /// The callee is opaque by construction, which is the whole point: `from_rng(&mut pcg)` is
    /// deterministic and `from_rng(&mut SysRng)` is an OS draw, and only the argument tells them apart.
    #[serde(rename = "er", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) entropy_arg: bool,
    /// SOUNDNESS R1202 — written as a METHOD-CALL EXPRESSION (`x.m(..)`), where Rust's autoref probe runs and a trait in
    /// scope may beat the inherent method. `method` alone does not say so: generic-parameter and default-body expansions
    /// (`T::m(..)` dispatched to every implementor) are method edges too, and no probe runs for a path call. A cache
    /// entry from before this field reads `false` (no R1202 competitor), which is why rev118 exists.
    #[serde(rename = "d", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) dot: bool,
    /// SOUNDNESS R1207/R1208 — the RECEIVER EXPRESSION's own form at a method-call expression, on the rank scale of
    /// `FnInfo::recv_rank`: 1 a value of the receiver's type, 2 `&` of it, 3 `&mut` of it; 0 NOT KNOWN, which no rule
    /// may read as any form. Known only where the expression says so by itself: `self` (its declared receiver),
    /// a parameter written as the type, `&x` / `&mut x`, and a struct literal. Rust's method probe starts at this
    /// type, so it decides which autoref step an inherent and a trait method each match at.
    #[serde(rename = "rf", default, skip_serializing_if = "crate::model::is_zero_u8")]
    pub(crate) recv_form: u8,
    /// EXACT-FIRST (Track A step 2) — the crate-anchored qual (`fallback::Ident::fmt`, `crate::` stripped) the typer
    /// HELD for this call's receiver before the edge was formed on its type LEAF (`Ident::fmt`). `path` is unchanged and
    /// every route reads it exactly as before; this is consulted at ONE place, where the leaf tail is contested, and
    /// only to take the claimant whose qual EQUALS it (`scan::exact_ty_target`). `None` everywhere else.
    #[serde(rename = "xq", default, skip_serializing_if = "Option::is_none")]
    pub(crate) exact_ty: Option<String>,
    /// SOUNDNESS R1617(4) — also on a `<chain>` guessed-owner marker (R861) with steps, in the same format, read only by
    /// `scan::r1617_chain_type`.
    /// SOUNDNESS R1578 (round 3) — on an `<untyped>` receiver marker ONLY: the value's full provenance as the source wrote
    /// it, `<base>|<step>|..`, where `<base>` is `F:<factory path>` (a dependency free fn's call) or `T:<type>:<form>`
    /// (a receiver the consumer typed; form `o` owned, `r` `&`, `m` `&mut`, `?` unknown), and each step, innermost first,
    /// is `m:<method>`, `u` (`unwrap`/`expect`), `?` (a `?`) or `a` (an `.await`). The marker's PATH is unchanged — every
    /// chained consumer reads exactly what it read before — and only `scan::r1578_type` reads this. `None` everywhere else.
    #[serde(rename = "pv", default, skip_serializing_if = "Option::is_none")]
    pub(crate) prov: Option<String>,
    /// SOUNDNESS R1537 (c) — which MEMBER of a co-path set this edge provably names, where the site says so by itself:
    /// `Some("")` a written associated path that names no trait (`S::act(&s)`, `<S>::act(&s)`, `Self::act(self)`), which
    /// Rust's path resolution answers with an applicable, visible INHERENT item before any trait's; `Some(tr)` an edge to
    /// trait `tr`'s implementation (`<S as Tr>::act(s)`, `Tr::act(&s)` with a named implementor, a trait dispatch over an
    /// implementor). `None` everywhere else, which joins the co-path set's UNION. Consulted only where the edge's target IS
    /// a co-path set (`scan.rs`, `copath_member`); no other route reads it. Cached (`cache_schema` rev170).
    #[serde(rename = "cs", default, skip_serializing_if = "Option::is_none")]
    pub(crate) cside: Option<String>,
    /// SOUNDNESS R1740 — on a DEPENDENCY trait dispatch only (`<dep trait path>::<member>`): the trait method whose return
    /// value the receiver is, where the receiver's bound was carried through that one call (`s.serialize_map(n)?.end()`, or
    /// `m.end()` after `let m = s.serialize_map(n)?;`, under `S: Serializer`) — see `CallCollector::recv_via`. Read only by the
    /// R1715 associated-type join (`scan.rs`), which then joins the ONE associated type that method returns instead of every
    /// associated type declaring the member. `None` everywhere else, which is that union. Cached (`cache_schema` rev184).
    #[serde(rename = "av", default, skip_serializing_if = "Option::is_none")]
    pub(crate) assoc_via: Option<String>,
    /// STEP 0b instrument only (`sidecar.rs`): the call SITE this call was recorded at — `[line, col, flag]`, flag 0 written
    /// code, 1 inside a macro invocation (keyed to the outermost one), 2 a non-call expression. Set only when `CANDOR_SIDECAR`
    /// is on, never read by any route, and never cached.
    #[serde(skip)]
    pub(crate) sp: Option<[u32; 3]>,
}

/// SOUNDNESS R1207/R1208 — the autoref/autoderef steps Rust's method probe tries for a receiver of `form` (1 a value,
/// 2 `&`, 3 `&mut` of the receiver's type), in order, each as its outer reference layers (2 `&`, 3 `&mut`) over the
/// type itself. A reference receiver is tried as itself, autoref'd, and then dereferenced once.
fn probe_steps(form: u8) -> &'static [&'static [u8]] {
    match form {
        1 => &[&[], &[2], &[3]],
        2 => &[&[2], &[2, 2], &[3, 2], &[], &[2], &[3]],
        _ => &[&[3], &[2, 3], &[3, 3], &[], &[2], &[3]],
    }
}

/// SOUNDNESS R1207/R1208 — can a BLANKET trait method beat an inherent method at a method-call expression? The probe
/// takes the FIRST step at which any candidate matches and prefers the inherent method only within a step. The
/// inherent method of rank `inh` (1 `self`, 2 `&self`, 3 `&mut self`) matches exactly one receiver type; the trait's
/// method of rank `tr`, implemented for every `T` (`self_form` 0), every `&T` (1) or every `&mut T` (2), matches any
/// step whose outer layers are its own receiver layer and then its impl's layer. `form` 0 (the receiver's form is not
/// known) asks all three forms: the trait may win if it wins in any of them. `self_form` 3 means "not known": both
/// reference impls and the plain one are asked.
pub(crate) fn trait_may_win(inh: u8, tr: u8, self_form: u8, form: u8) -> bool {
    let layer = |r: u8| -> Option<u8> {
        match r {
            2 => Some(2),
            3 => Some(3),
            _ => None,
        }
    };
    let inh_layers: Vec<u8> = layer(inh).into_iter().collect();
    let forms: &[u8] = if (1..=3).contains(&form) { std::slice::from_ref(&form) } else { &[1, 2, 3] };
    let self_forms: &[u8] = if self_form <= 2 { std::slice::from_ref(&self_form) } else { &[0, 1, 2] };
    forms.iter().any(|&f| {
        let steps = probe_steps(f);
        let i_at = steps.iter().position(|s| *s == inh_layers.as_slice()).unwrap_or(usize::MAX);
        self_forms.iter().any(|&sf| {
            let pat: Vec<u8> = layer(tr).into_iter().chain(match sf { 1 => Some(2), 2 => Some(3), _ => None }).collect();
            steps.iter().position(|s| s.starts_with(&pat)).is_some_and(|t_at| t_at < i_at)
        })
    })
}

/// SOUNDNESS R1537 (c) — does Rust's method probe reach an INHERENT method of rank `inh` no later than a trait method of rank
/// `tr` implemented for the SAME type (not a blanket impl), for a receiver of `form` (0 = not known: every form must agree)?
/// Each matches exactly one step, the one whose layers are its own receiver layer over the type; within one step the inherent
/// method is preferred, so a tie is the inherent's. A rank of 0 (not recorded) proves nothing.
pub(crate) fn inherent_probe_wins(inh: u8, tr: u8, form: u8) -> bool {
    if !(1..=3).contains(&inh) || !(1..=3).contains(&tr) {
        return false;
    }
    let layers = |r: u8| -> &'static [u8] {
        match r {
            2 => &[2],
            3 => &[3],
            _ => &[],
        }
    };
    let forms: &[u8] = if (1..=3).contains(&form) { std::slice::from_ref(&form) } else { &[1, 2, 3] };
    forms.iter().all(|&f| {
        let steps = probe_steps(f);
        let at = |r: u8| steps.iter().position(|s| *s == layers(r));
        matches!((at(inh), at(tr)), (Some(i), Some(t)) if i <= t)
    })
}

/// SOUNDNESS R1208 — the reserved `blanket_methods` key recording a local trait member's DECLARED receiver rank.
pub(crate) fn trait_rank_key(tr: &str, member: &str) -> String {
    format!("\u{1f}rank\u{1f}{tr}::{member}")
}

/// SOUNDNESS R1208 — the reserved `blanket_methods` key recording that trait `leaf` has a blanket impl for every
/// REFERENCE (`impl<T> Tr for &T` → "1", `for &mut T` → "2"; both, or a conflict on merge → "").
pub(crate) fn blanket_ref_trait_key(leaf: &str) -> String {
    format!("\u{1f}blanketref\u{1f}{leaf}")
}

/// SOUNDNESS R1202 — `FnInfo::recv_rank` of a signature (and of a trait method's, by the same rule).
pub(crate) fn recv_rank(sig: &syn::Signature) -> u8 {
    match sig.receiver() {
        Some(r) if r.colon_token.is_none() => match (&r.reference, &r.mutability) {
            (None, _) => 1,
            (Some(_), None) => 2,
            (Some(_), Some(_)) => 3,
        },
        _ => 0,
    }
}

/// SOUNDNESS R1202 — the reserved `blanket_methods` key recording that trait `leaf` has a BLANKET impl (`impl<T> Tr for T`).
pub(crate) fn blanket_trait_key(leaf: &str) -> String {
    format!("\u{1f}blanket\u{1f}{leaf}")
}

pub(crate) fn is_zero_u8(n: &u8) -> bool {
    *n == 0
}

/// One function the scan found: its module-qualified name, where, and the calls in its body.
// The serde attributes are a cache-wire-format optimization only (see `Call`); in-memory behaviour is
// unchanged and the equivalence fuzzer guards the round-trip.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct FnInfo {
    #[serde(rename = "q")]
    pub(crate) qual: String,
    #[serde(rename = "l")]
    pub(crate) leaf: String,
    #[serde(rename = "f")]
    pub(crate) loc: String,
    #[serde(rename = "c", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) calls: Vec<Call>,
    /// The body invoked a callable the syntactic scan can't see through — a closure / fn-pointer value
    /// (`(cb)()`, `arr[i]()`, a local bound to a closure). The target could perform ANY effect, so the
    /// function can't honestly be certified pure: it's marked `Unknown` (matching the nightly lint's
    /// soundness fallback) rather than silently reported clean.
    #[serde(rename = "u", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) unresolved: bool,
    /// SOUNDNESS R485 — the SPEC §4 `kind:detail` reason(s) BEHIND `unresolved`, one per write site,
    /// unioned. Before this field the flag was a bare bool and `scan.rs` supplied `callback:unresolved
    /// call` for every site, so a trait dispatch with no visible implementor — no function value, no
    /// owner-less anything — was published under the `callback:` kind and §6.2 class `indirect` while
    /// candor-java published `dispatch:<owner>.<member>` / class `dispatch` for the same program. Nothing
    /// about the VERDICT differed (`['Unknown']`, both gates closed) which is why it survived; `deny E
    /// Unknown[dispatch]` is reason-scoped, so it passed on rust and failed on java.
    ///
    /// Distinct from `refusals`, which carries reasons for `Unknown`s this flag does NOT raise. Kept
    /// separate rather than merged into it so that neither channel can withdraw the other's disclosure:
    /// `scan.rs` emits `Unknown` for `unresolved` and for each refusal independently, exactly as before.
    #[serde(rename = "uw", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) unresolved_why: Vec<String>,
    /// The nominal type IDENTS of this fn's RETURN type (`-> Result<Compress, E>` → `["Result","Compress",
    /// "E"]`; `-> ()` → empty). Used only by the drop-glue ESCAPE GATE: a drop-type OWNED by the return type
    /// leaves via the returned value, so its `Drop` doesn't run in THIS scope — don't charge it (else a
    /// constructor like `Compress::new` that builds an owned `Stream` and returns the `Compress` fabricates
    /// the Stream's Drop, R49). Not serialized to the report (analysis-only).
    #[serde(rename = "r", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) ret_idents: Vec<String>,
    /// ⟨typeSurface.returns⟩ The type a caller's BINDING holds for `let x = f()` — see
    /// `bound_return_type`. Distinct from `ret_idents` (the raw ident list, wrapper included) and from
    /// the crate-wide `ReturnIndex` (keyed by fn LEAF, and it UNWRAPS `Result`/`Option`, so it cannot
    /// answer "what does the binding hold"). It lives on FnInfo because the producer needs the
    /// MODULE-QUALIFIED fn qual beside it, which a leaf-keyed index does not have.
    #[serde(rename = "b", default, skip_serializing_if = "Option::is_none")]
    pub(crate) ret_bound_type: Option<String>,
    /// ⟨0.40⟩ `typeSurface.returnsProtocol` — the ONE trait this fn's declared result is (`-> impl Tr`,
    /// `-> &dyn Tr`), as a `typesurf` TyRef the crate-level producer resolves. Never in `returns`.
    #[serde(rename = "rp", default, skip_serializing_if = "Option::is_none")]
    pub(crate) ret_proto: Option<String>,
    /// SOUNDNESS R182/R196 — the REFUSAL reasons this body hit: a place where name resolution found
    /// MORE THAN ONE answer, refused to guess (correctly), and then had nothing to say. Each entry is a
    /// SPEC §4 `kind:detail` reason string, which `scan.rs` turns into a DIRECT `Unknown` beside the
    /// reason. Distinct from `unresolved` (one bool, one reason — "a callable I could not see through"):
    /// these are refusals with a NAMED cause, and one body can hit several.
    ///
    /// THE RULE THEY INSTANCE: **a refusal must disclose, not certify.** Before this the refusal simply
    /// returned `None` and the enclosing function was reported PURE — the cardinal sin's signature,
    /// because an omitted pure function and an omitted effectful one are the same bytes. Every write
    /// here can only ADD `Unknown`; none of them withdraws an answer.
    #[serde(rename = "rf", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) refusals: Vec<String>,
    /// I1 stage 2c — a member of a cfg-gated impl (block or member gated), `Tr|S|m` (`Tr` empty for an inherent impl;
    /// `||m` a gated free fn): pass B checks the crate's exported hidden keys for its twin (`mbe::twin_cand_keys`).
    #[serde(rename = "ic", default, skip_serializing_if = "Option::is_none")]
    pub(crate) i1_cand: Option<String>,
    /// SOUNDNESS R1919 — for a member of a cfg-gated TRAIT impl (`i1_cand` set), the impl's identity `Self as Trait` with both
    /// paths resolved to crate-absolute spellings by `decls::impl_identity` (generic arguments kept); `None` where either path
    /// cannot be resolved. r2's inheriting-arm lookup keys on it, never on the leaves `i1_cand` carries.
    #[serde(rename = "iid", default, skip_serializing_if = "Option::is_none")]
    pub(crate) i1_impl_id: Option<String>,
    /// ⟨peek-scope-attribution⟩ `(trait_leaf, method_leaf)` pairs this fn dispatches on through a local
    /// bounded-CHA-eligible receiver — see `CallCollector::dispatch_sites` for the full rationale. NOT
    /// part of `candor_report::ReportEntry` (the public wire schema): an ordinary scan's published report
    /// is untouched by this field's existence. It exists so `scan.rs`'s out-of-scope block can test a
    /// policy's scope against every in-scope function that could REACH a peeked (excluded) declaration
    /// through dynamic dispatch, not only the excluded declaration's own name. Cached like any other
    /// Pass-B result (`cache_schema` rev bump on this field's addition).
    #[serde(rename = "ds", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) dispatch: Vec<(String, String)>,
    /// SOUNDNESS R1748 (a) — `CallCollector::dispatch_named`: per dispatch site, the trait path the call names (`""` = the leaf
    /// spelling). Read by `scan.rs`'s `dispatchesOn` minting only. Cached (`cache_schema` rev185).
    #[serde(rename = "dn", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) dispatch_named: Vec<(String, String, String)>,
    /// SOUNDNESS R504 / SPEC §4 ⟨0.39⟩ obligation 1 — the FOREIGN abstraction members this fn dispatches
    /// on, already in the ⟨0.23⟩ wire spelling (`iface#backend::Backend::size`). See
    /// `CallCollector::foreign_dispatch_sites` for why this is a separate field from `dispatch` and for
    /// the four-package chain it was measured on. Cached like any other Pass-B result (`cache_schema`
    /// rev35).
    #[serde(rename = "fd", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) foreign_dispatch: Vec<String>,
    /// SOUNDNESS F3 (Fable REVIEW2 rust0416) — where each `foreign_dispatch` key was minted (`collector::fd_prov_push`), so a
    /// union may drop a key only on a proof about the RECEIVER. Cached (`cache_schema` rev134).
    #[serde(rename = "fdp", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) foreign_dispatch_prov: Vec<String>,
    /// SOUNDNESS R894 — a SYNTHETIC unit for a `pub` foreign-function DECLARATION (`extern "C" { pub fn
    /// creat(..); }`), so the report publishes what in-crate analysis already answers for that name:
    /// `Unknown` + `native:extern fn`. Kept out of the local resolution indexes (`by_leaf`/`by_tail2`):
    /// in-crate calls keep answering through `extern_fns`, unchanged.
    #[serde(rename = "xd", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) extern_decl: bool,
    /// SOUNDNESS R959 — a SYNTHETIC unit for a RENAMED `pub use path::f as g;` of a crate-local fn: one
    /// call edge to `f`, so the report publishes `g` with `f`'s answer and a chained consumer calling
    /// `dep::g()` finds a unit. Kept out of the local resolution indexes exactly like `extern_decl`:
    /// in-crate calls of `g` already resolve through the `use` alias, unchanged. Built in `scan.rs`
    /// after Pass B, never cached.
    #[serde(rename = "ra", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) reexport_alias: bool,
    /// SOUNDNESS R1146 (v052 audit) — a SYNTHETIC unit for a `#[derive(PartialEq/PartialOrd)]` (`mbe::
    /// splice_derived_comparisons`), so the report publishes `Type::eq` / `Type::partial_cmp` for a chained consumer.
    /// Kept out of the local resolution indexes like `extern_decl` (in-crate comparisons keep the derive route, and an
    /// in-crate call must never be redirected from a hand-written impl to it), and dropped outright where any
    /// hand-written unit shares its `Type::method` tail (auditagent-v052/fxd: a cross-module `impl PartialEq<Other> for
    /// Arch` lost its edge to the synthetic `col::Arch::eq` and `deny Fs` went 1 -> 0).
    #[serde(rename = "dv", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) derive_synth: bool,
    /// SOUNDNESS R1157 — a method of a MACRO-MADE operator impl whose self type is a primitive (`MBE_PRIM_ATTR`). Published
    /// (its own row, a chained consumer's key) but kept out of the local resolution indexes like `derive_synth`: no
    /// edge may reach it, because which impl an operator on a primitive runs depends on a right operand this typer
    /// cannot prove (R1128). Operator sites are judged against it after the fixpoint instead (`PRIM_OP_MARKER`).
    #[serde(rename = "mp", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) mbe_prim_op: bool,
    /// SOUNDNESS R1180 — a method of a MACRO-MADE operator impl whose self type is NOMINAL (`MBE_OP_ATTR`, spliced since
    /// R1146). Published and resolvable exactly as before WHERE IT IS THE ONLY CLAIMANT of its `Type::method` tail; where a
    /// HAND-WRITTEN unit claims the same tail it is kept out of the resolution indexes (`scan.rs` `mbe_side`) and judged at
    /// every site that reaches the tail instead, so it can never turn the hand-written claimant's edge into a contest.
    #[serde(rename = "mo", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) mbe_op: bool,
    /// SOUNDNESS R1095 — the unit takes a `self` receiver, so a method-call site can reach it.
    #[serde(rename = "hs", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) has_self: bool,
    /// SOUNDNESS R1265 — an ASSOCIATED fn: a member of an `impl` block or a trait default body (with or without
    /// `self`). A bare call (`main(x)`, no `::`, not a method call) cannot name one in Rust — it needs `Self::`
    /// or `Type::` — so it is not a claimant of that bare leaf (`scan.rs`, `by_leaf_call`).
    #[serde(rename = "ac", default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) assoc: bool,
    /// SOUNDNESS R1202 — the receiver's autoref RANK, the step of Rust's method probe at which a value receiver reaches
    /// this method: 1 `self`, 2 `&self`, 3 `&mut self`; 0 = not recorded or a typed receiver (`self: Box<Self>`), which
    /// no rule may read as a rank.
    #[serde(rename = "rr", default, skip_serializing_if = "crate::model::is_zero_u8")]
    pub(crate) recv_rank: u8,
    /// SOUNDNESS R1095 — method leaves called on a receiver no route typed (`CallCollector::untyped_methods`).
    #[serde(rename = "um", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) untyped_methods: Vec<String>,
    /// SOUNDNESS R1420(a) — `CallCollector::self_disp`: which of `calls` a trait DEFAULT body formed
    /// for `self.m()`, as `(index, m)`. Cached (`cache_schema` rev149).
    #[serde(rename = "sdx", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) self_disp: Vec<(u32, String)>,
    /// SOUNDNESS R1420(a) — a SYNTHETIC unit: the trait default `Some(qual)` INSTANTIATED for one
    /// concrete implementor, built in `scan.rs` after Pass B and never cached. Kept out of the resolution indexes and out of
    /// the report: a call on a receiver typed as that implementor is edged here instead of to the default's union, and the
    /// published `calls`/sidecar spell the edge as the default it instantiates.
    #[serde(skip)]
    pub(crate) inst_of: Option<String>,
    /// SOUNDNESS R1537 (c) — which kind of HAND-WRITTEN `impl` block declared this unit (`decls::scan_items`): 0 none (a free
    /// fn, a trait default, a macro-made unit), 1 an INHERENT `impl Ty`, 2 a TRAIT `impl Tr for Ty`. An inherent method and a
    /// trait implementation of one name on one type share one qual (`Ty::m`); SPEC ⟨0.42⟩ CO-PATH UNITS makes them two units,
    /// and this is what tells them apart. Cached (`cache_schema` rev170).
    #[serde(rename = "ik", default, skip_serializing_if = "crate::model::is_zero_u8")]
    pub(crate) impl_kind: u8,
    /// SOUNDNESS R1537 (c) — for `impl_kind` 2, the implemented trait's LEAF as written (`Tr` for `impl tm::Tr<A> for S`).
    #[serde(rename = "it", default, skip_serializing_if = "String::is_empty")]
    pub(crate) impl_trait: String,
    /// SOUNDNESS R1537 (c) — for `impl_kind` 2, the trait path AS WRITTEN, generic arguments included, whitespace removed
    /// (`tm::Tr<A>`). Two impls whose leaves agree but whose written paths differ (`impl a::Tr for S` + `impl b::Tr for S`,
    /// `impl Tr<A> for S` + `impl Tr<B> for S`) are two traits by this record, and the set is left merged (R1342 / the
    /// trait-args class), never split with both trait bodies under one `(Tr)` label.
    #[serde(rename = "itp", default, skip_serializing_if = "String::is_empty")]
    pub(crate) impl_trait_path: String,
    /// SOUNDNESS R1537 (c) — for `impl_kind` 1, `IMPL_UNCOND`: the inherent block applies to EVERY instance of its self type
    /// (no `where`, every self-type argument a bare unbounded parameter of the impl or a lifetime), so a call on that type
    /// can always reach it; `IMPL_PUB`: the method is visible crate-wide (`pub`, `pub(crate)`, `pub(in crate)`). Rust's
    /// method probe skips an inherent method the call site cannot see and an impl that does not apply, and then the
    /// trait's member runs — neither may be read as "the inherent method wins".
    #[serde(rename = "if", default, skip_serializing_if = "crate::model::is_zero_u8")]
    pub(crate) impl_flags: u8,
    /// SOUNDNESS R2130 — what this body's own text says about the modules a ONE-SEGMENT call in it may name, beyond its
    /// enclosing module (`decls::unread_hints`): `*<module>` for each module a BODY-level glob imports (`{ use zz::*; f() }`,
    /// both readings of a relative head), `^<leaf>` for each call WRITTEN with a `crate::`/`self::`/`super::` head that
    /// anchors at the crate ROOT (`crate::f()`, `super::f()` one level down), which the path expansion hands on as the bare
    /// leaf `f`. SOUNDNESS R2135: `!<module>\u{1}<name>` for a one-segment call written under a body glob of `<module>` with
    /// no explicit binding of `name` in between, and `!<module>\u{1}` for a macro there (`decls::glob_shadow_hints`). Read only
    /// where a file of the crate went unread or an `include!` could not be read (`scan.rs`). SOUNDNESS R2139:
    /// `?<glob>\u{1}<readings>\u{1}<name>\u{1}<v|t>\u{1}<stoppers>` for a name resolved by scope (a call head, or one in a
    /// macro's tokens) under a body glob, read in a COMPLETE scan too (`decls::r2139_glob_sites`, the scan.rs R2139 hedge).
    /// Cached (`cache_schema` rev248): a pre-rev entry would deserialize it EMPTY or without the `!`/`?` entries, which
    /// reproduces the silence.
    #[serde(rename = "uh", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) unread_hints: Vec<String>,
    /// SOUNDNESS R2169 — the drop-relevant LOCAL type leaves this fn constructs whose value leaves it through a declared
    /// return the caller cannot read the type off: one that mentions `impl Trait` or `dyn Trait` (`-> impl Sized`,
    /// `-> (u8, impl Sized)`, `-> Box<dyn Tr>`). The escape gate refuses the charge here (the destructor runs in the
    /// caller, R49), and the caller's own route reads the leaf off the callee's DECLARED return (R165), which names no
    /// type, so the drop was charged nowhere (EXECUTED `cfgtwin/fx/r2169fx`, seven spellings `deny Fs` exit 0 on 0.44.3).
    /// `scan.rs` hands each leaf's `T::drop` to every caller of this fn. Cached (`cache_schema` rev255).
    #[serde(rename = "rd", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) ret_drops: Vec<String>,
    /// SOUNDNESS R2187 — `lang::r2187_opaque_param_releases`: the bound sets of the by-value parameters of an opaque type this
    /// fn releases. `scan.rs` hedges the fn where a block-local `Drop` type that escapes its body can be one of them. Cached
    /// (`cache_schema` rev258).
    #[serde(rename = "or", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) opaque_releases: Vec<String>,
    /// SOUNDNESS R2193 (drop-glue S0) — the subset of `opaque_releases` whose parameter the body never moves, stores or passes on
    /// (`lang::param_never_consumed`): the destructor provably runs in THIS frame, so `scan.rs` may EDGE it to the visible
    /// module-level implementors' `drop`. The rest are hedged only. Cached (`cache_schema` rev260).
    #[serde(rename = "ou", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) opaque_unconsumed: Vec<String>,
    /// SOUNDNESS R2190 — `lang::r2190_opaque_drives`: the driven std traits (`Iterator`, `Future`, `Stream`) this fn returns
    /// behind `impl`/`dyn` while building a local implementor. `scan.rs` hands the member to every caller. Cached (rev258).
    #[serde(rename = "od", default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) opaque_drives: Vec<String>,
    /// STEP 0b instrument only (`sidecar.rs`): the notes the collector made at this body's call sites (refusals, dispatches,
    /// macro groups, visited call forms), each with its site. Empty unless `CANDOR_SIDECAR` is on; never read, never cached.
    #[serde(skip)]
    pub(crate) sc_notes: Vec<(String, Option<[u32; 3]>)>,
}

/// SOUNDNESS R1537 (c) — SPEC §2 ⟨0.42⟩: the BARE path of a co-path unit's `fn`, i.e. the name with its disambiguator removed —
/// a balanced parenthesised group that ENDS the name and opens directly after the last segment's name. `None` when the name
/// carries none. A group that BEGINS a segment of its own (the tuple self type in `row::(T1,T2)::from_row_opt`) is a path
/// segment, not a disambiguator, and so is a name with nothing before the group.
pub(crate) fn copath_bare(name: &str) -> Option<&str> {
    if !name.ends_with(')') {
        return None;
    }
    let mut depth = 0usize;
    for (j, ch) in name.char_indices().rev() {
        match ch {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    let head = &name[..j];
                    return (!head.is_empty() && !head.ends_with(':') && !head.ends_with('.')).then_some(head);
                }
            }
            _ => {}
        }
    }
    None
}

/// SOUNDNESS R1537 (c) — `FnInfo::impl_flags` bits.
pub(crate) const IMPL_UNCOND: u8 = 1;
pub(crate) const IMPL_PUB: u8 = 2;

/// SOUNDNESS R1537 (c) — `FnInfo::impl_flags` for a method `vis` of the inherent block `im`. `IMPL_UNCOND` only where nothing
/// can make the block inapplicable to an instance of its self type: no `#[cfg]` on the block or the method, no `where` clause,
/// and every self-type argument a lifetime
/// or a bare type/const parameter of the impl with no bound of its own (`impl<T> S<T>`, `impl S`). `impl S<u8>` or
/// `impl<T: Clone> S<T>` does not apply to every `S`, and on an instance it does not apply to the trait's member runs.
pub(crate) fn inherent_impl_flags(im: &syn::ItemImpl, vis: &syn::Visibility, method_attrs: &[syn::Attribute]) -> u8 {
    let mut f = 0;
    let crate_wide = match vis {
        syn::Visibility::Public(_) => true,
        syn::Visibility::Restricted(r) => r.path.is_ident("crate"), // `pub(crate)` and `pub(in crate)`
        syn::Visibility::Inherited => false,
    };
    if crate_wide {
        f |= IMPL_PUB;
    }
    let free_param = |id: &syn::Ident| {
        im.generics.params.iter().any(|p| match p {
            syn::GenericParam::Type(t) => t.ident == *id && t.bounds.is_empty(),
            syn::GenericParam::Const(c) => c.ident == *id,
            syn::GenericParam::Lifetime(_) => false,
        })
    };
    // A `#[cfg]` on the block or on the method: under the configuration that turns it off the inherent method does not
    // exist and the trait's member runs (Fable R1537 (c) review, F2), while the scan reads every arm (⟨0.36⟩). Not
    // applicable to every build, so no pick.
    let cfg_gated = |attrs: &[syn::Attribute]| attrs.iter().any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"));
    let uncond = !cfg_gated(&im.attrs)
        && !cfg_gated(method_attrs)
        && im.generics.where_clause.as_ref().is_none_or(|w| w.predicates.is_empty())
        && match &*im.self_ty {
            syn::Type::Path(tp) if tp.qself.is_none() => tp.path.segments.iter().all(|seg| match &seg.arguments {
                syn::PathArguments::None => true,
                syn::PathArguments::AngleBracketed(ab) => {
                    let mut seen: Vec<String> = Vec::new();
                    ab.args.iter().all(|a| match a {
                        syn::GenericArgument::Lifetime(_) => true,
                        syn::GenericArgument::Type(syn::Type::Path(t)) if t.qself.is_none() => {
                            // a parameter used twice (`impl<T> S<T, T>`) does not cover `S<A, B>`
                            t.path.get_ident().is_some_and(|i| {
                                let k = i.to_string();
                                let fresh = !seen.contains(&k);
                                seen.push(k);
                                fresh && free_param(i)
                            })
                        }
                        syn::GenericArgument::Const(syn::Expr::Path(e)) if e.qself.is_none() => {
                            e.path.get_ident().is_some_and(free_param)
                        }
                        _ => false,
                    })
                }
                syn::PathArguments::Parenthesized(_) => false,
            }),
            _ => false,
        };
    if uncond {
        f |= IMPL_UNCOND;
    }
    f
}

/// `struct-name-leaf -> { field -> expanded-type-path }`, e.g. `App -> { http: reqwest::Client }`.
/// Built crate-wide in a pre-pass so a method call on `self.http` can be resolved to its type and
/// classified by the existing per-crate method rules (`reqwest::Client::execute` -> Net).
pub(crate) type FieldIndex = HashMap<String, HashMap<String, String>>;

/// SOUNDNESS R718 — whether a field's recorded LEAVES are reached through a reference, ONE FACT PER
/// INDEX the field lands in. `leaf` qualifies the field's `fields` entry (the `type_path` walk) and
/// `elem` its `field_elem` entry (the `elem_type` walk). They were ONE bool, computed from the whole
/// declared type (`type_borrows`: "is there a `&` ANYWHERE?"), and that answered two different
/// questions with the answer to a third: `m: HashMap<&'static str, Guard>` owns its `Guard` values and
/// `t: TempFile<&'a Path>` owns its `TempFile`, yet both read as borrowed because a `&` appears in a
/// position neither walk visits — so both constructions WITHDREW a drop that EXECUTES in the frame.
/// `None` = the walk named no leaf (so that index has no entry from this declaration), which is the
/// identity for the OWNED-WINS merge: a declaration with nothing to say about an index cannot clear a
/// twin's answer in it.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct FieldBorrow {
    pub(crate) leaf: Option<bool>,
    pub(crate) elem: Option<bool>,
    /// SOUNDNESS R1477 — the field is DECLARED a shared pointer (`Arc<T>`/`Rc<T>`/`Weak<T>`, `lang::clone_peeled_ty`), so
    /// `x.f.clone()` runs the pointer's own `clone` although `fields` records the pointee. Merged like the other two: a
    /// twin declaration that is NOT a pointer clears it (the over-charge direction).
    #[serde(default)]
    pub(crate) shared: Option<bool>,
}

impl FieldBorrow {
    /// OWNED WINS per index (`&=`), with `None` as the identity. See `merge_decls`.
    pub(crate) fn merge(&mut self, o: FieldBorrow) {
        fn m(a: Option<bool>, b: Option<bool>) -> Option<bool> {
            match (a, b) {
                (Some(x), Some(y)) => Some(x && y),
                (x, None) | (None, x) => x,
            }
        }
        self.leaf = m(self.leaf, o.leaf);
        self.elem = m(self.elem, o.elem);
        self.shared = m(self.shared, o.shared);
    }
}

/// `struct-name-leaf -> { field -> ELEMENT-type-path }` for COLLECTION-typed fields, e.g.
/// `Pool -> { senders: Sender }` (the element T of `Vec<Sender>`). Lets a loop/index/closure over a
/// collection FIELD (`for c in &self.senders`, `self.senders[0].send()`) type its element so the
/// element's method calls classify, instead of silently dropping to pure (a §4 under-report).
pub(crate) type FieldElemIndex = HashMap<String, HashMap<String, String>>;

/// `Type -> { field -> element DISPATCH leaves }` — the trait-object counterpart of `FieldElemIndex`:
/// a COLLECTION field of trait objects (`handlers: Vec<Box<dyn Handler>>`, or a generic `Vec<T: Handler>`
/// on a `struct Registry<T: Handler>`). Lets a loop/`for_each` over such a FIELD (`self.handlers.iter()
/// .for_each(|h| h.handle())`) dispatch the element's method via bounded CHA, which `FieldElemIndex`
/// can't express (a `dyn` element has no nominal type). Registries/observers-as-fields are the common shape.
pub(crate) type FieldElemTraitIndex = HashMap<String, HashMap<String, Vec<String>>>;

/// `var-name -> per-position element types of a tuple binding` (`None` = position not type-resolved),
/// e.g. a `let (s, _) = pair` over a `(Sender, usize)` param records `pair -> [Some(Sender), None]`.
pub(crate) type TupleElemIndex = HashMap<String, Vec<Option<String>>>;

/// `enum-variant-leaf -> the single payload type` for SINGLE-payload tuple variants, e.g.
/// `Active -> Sender` from `enum Conn { Active(Sender) }`. Lets a match-arm binding
/// (`Conn::Active(s) => s.send()`) type `s` from the variant's payload. Only UNAMBIGUOUS variant
/// names are kept (a leaf two enums share with different payloads is dropped — never guess), mirroring
/// the return-index ambiguity rule.
pub(crate) type EnumVariantIndex = HashMap<String, String>;

/// `enum-variant-leaf -> the single payload's DISPATCH trait leaves` (R77), the trait-object counterpart
/// of `EnumVariantIndex` — `Cb -> ["Fn"]` from `enum Msg { Cb(Box<dyn Fn()>) }`. `type_path` returns
/// `None` for a `dyn`/`impl`/bounded-generic payload (no nominal path), so such a variant was ABSENT from
/// `EnumVariantIndex` entirely and a match-arm/if-let/while-let/let-else binding of it (`Msg::Cb(f) =>
/// f()`) typed `f` into NEITHER `vars` nor `trait_vars`/`fn_typed_vars` — a silent drop of the payload,
/// closures included (SOUNDNESS.md R77). Same ambiguity rule as `EnumVariantIndex`: a leaf two enums
/// share with different leaf sets is dropped (never guess).
pub(crate) type EnumVariantTraitIndex = HashMap<String, Vec<String>>;

/// R77 CROSS-INDEX AMBIGUITY GUARD. `EnumVariantIndex` and `EnumVariantTraitIndex` are both keyed by bare
/// variant LEAF, crate-wide, with no enum qualifier — the exact imprecision `EnumVariantIndex`'s own
/// same-index ambiguity rule already accepts (two enums, same leaf, different CONCRETE payloads ->
/// dropped, never guess). That rule never had to consider a leaf that is CONCRETE in one enum and
/// DISPATCH-typed in another, because a dispatch payload was invisible to any index before R77.
///
/// Measured on reqwest 0.13.4's real source in the 256-crate A/B: `enum Matcher_ { Custom(Custom) }` (a
/// concrete struct payload) and the unrelated `enum PolicyKind { Custom(Box<dyn Fn(..)->..>) }` (a
/// callable payload) share the leaf `Custom`. Without this guard, `Matcher_::Custom(ref c) =>
/// c.call(dst)` took the WRONG (dispatch) route from the unrelated enum, typed `c` as a bare `Fn` with no
/// local impl, and the call SILENTLY DROPPED — `intercept` read pure instead of inheriting the correctly
/// `Unknown` `Custom::call`, an under-report R77 itself introduced on a function nowhere near a closure.
///
/// A leaf present in BOTH indexes can't be told apart by leaf alone: drop it from both (never guess),
/// same as the existing same-index rule. This does not recover the accidental cross-enum precision the
/// pre-R77 code had here (dispatch payloads being invisible was never a designed guarantee).
///
/// R90 — SOUNDNESS, comment correction: this used to claim the drop "converts a WRONGLY-ROUTED result
/// into an HONEST unresolved-receiver one". **The first half was true and MEASURED; the second was never
/// measured and was false.** Dropping the leaf from BOTH indexes made `enum_variant_binding` /
/// `enum_struct_variant_bindings` return `(name, [], None)` — no dispatch leaves, no plain type — and
/// every consumer (match-arm/if-let/while-let/let-else) treats that exactly like a payload it could not
/// resolve at all: it binds nothing and visits the arm body with no type info, so a call on the payload
/// (`Custom::call` in the fixture above) drops SILENTLY — no `Unknown`, no disclosure, on BOTH arms whose
/// leaf collided, not just the one this doc used to describe. The collision-detection half was attacked
/// and HELD (measured on the reqwest 0.13.4 shape above, re-verified this round); only the "honest"
/// half was asserted, not measured, and cost the SOUNDNESS entry that quoted it.
///
/// The RETURNED set records exactly which leaves were dropped, so a caller can now do what the comment
/// always claimed: thread it to `CallCollector` (`ambiguous_enum_leaves`) and disclose `Unknown` at the
/// binder — the same `self.unresolved = true` an ambiguous LOCAL trait name or an unbounded dispatch fan-
/// out already uses (collector.rs's `dispatch_calls_for_trait_method`), not a new mechanism. Called from
/// every place that finalises these two indexes (the real scan path AND the test helpers that replicate
/// it), so a unit test actually exercises the same guard the CLI does.
#[must_use]
pub(crate) fn drop_cross_ambiguous_enum_leaves(
    enum_variants: &mut EnumVariantIndex,
    enum_variant_traits: &mut EnumVariantTraitIndex,
) -> HashSet<String> {
    let colliding: HashSet<String> =
        enum_variants.keys().filter(|k| enum_variant_traits.contains_key(*k)).cloned().collect();
    for leaf in &colliding {
        enum_variants.remove(leaf);
        enum_variant_traits.remove(leaf);
    }
    colliding
}

/// `fn-leaf -> expanded return-type-path`, e.g. `create_pool -> sqlx::Pool` (Result/Option unwrapped).
/// Lets type inference flow through a LOCAL factory function: `let p = create_pool()?; p.fetch_one(q)`.
/// Only UNAMBIGUOUS leaves are kept — a name with two different return types across the crate is dropped
/// (no guess), like the unique-leaf call-graph rule.
pub(crate) type ReturnIndex = HashMap<String, String>;

/// One `pub use` RE-EXPORT edge: the fact that a name defined in ANOTHER module is ALSO nameable through
/// `module`. Collected per file/inline-module by `collect_reexports`, merged crate-wide, and turned into
/// the alias index `reexport_aliases` that `reexport_target` consults.
///
/// WHY IT HAS TO EXIST SEPARATELY FROM THE `use` MAP. A file's `use` map answers "what does a name written
/// IN THIS FILE mean"; a re-export is the opposite direction — what a name written in a DIFFERENT file
/// means when it is qualified by this module. `collect_root_reexports` already covers that for the crate
/// ROOT; a re-export declared in a SUBMODULE (`mod imp { pub use self::platform::*; }`) had no such
/// channel at all, so a call `imp::doit()` — whose 2-segment tail (`imp::doit`) matches no definition's
/// tail (`platform::doit`) — resolved to nothing and every caller read silent-pure.
///
/// Private (`use …`, no `pub`) statements are NOT collected: they bind a name for the module's own body
/// and export nothing, so treating one as a re-export would answer for a path that names no item.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Reexport {
    /// The module path the name becomes visible IN (`file::imp`), in the scanner's file-derived spelling.
    pub(crate) module: String,
    /// The module path(s) the name comes FROM (`file::imp::unix`), already resolved through any
    /// `#[path]` / `#[cfg_attr(.., path = "..")]` redirect on the `mod` declaration. SEVERAL when the
    /// redirect is cfg-conditional (`unix.rs` / `windows.rs` / `other.rs`): the scanner analyses every
    /// `#[cfg]` branch, so the re-export names every branch's definition and the caller charges their
    /// union — the same over-approximation `cfg_if` arms already get.
    pub(crate) from: Vec<String>,
    /// The name in the SOURCE module, or `*` for a glob (`pub use self::platform::*`).
    pub(crate) name: String,
    /// The name it is visible AS in `module` — differs from `name` only for `pub use … as …`. `*` for a glob.
    pub(crate) alias: String,
    /// SOUNDNESS R176 — whether the `pub use` item carries a `#[cfg(..)]`. Explicit-import-beats-glob is
    /// Rust's rule WITHIN ONE CONFIGURATION; a `#[cfg(unix)] pub use unix::*` and a `#[cfg(windows)]
    /// pub use windows::size` never coexist in any build, so letting the second SHADOW the first drops
    /// the unix arm's definition behind the windows arm's positive claim. The scanner analyses every
    /// `#[cfg]` branch — that is the whole reason `from` is a `Vec` — so the arms must UNION here too.
    /// Defaults to `false` so a cache entry written before this field reads as "not gated", which is the
    /// shadowing (narrower) answer; the cache rev is bumped for exactly that reason.
    #[serde(default)]
    pub(crate) cfg_gated: bool,
}

/// Sentinel return-"type" for a fn whose return is a CALLABLE (`-> fn()`/`-> impl Fn`/`-> Box<dyn Fn>`).
/// Stored in the return index under the fn's leaf; `expr_is_fn_typed` reads it so `let g = make_cb()`
/// propagates fn-typed-ness, while `ctor_type` filters it out of var-typing (it's not a nominal type).
/// The angle brackets cannot collide with a real Rust type path.
pub(crate) const RET_FN_TYPED: &str = "<fn>";

/// SOUNDNESS R174(b) — sentinel return-"type" for a fn that returns NOTHING. It exists only to make a
/// unit-returning twin a CONFLICT: `record_return` used to bail on `ReturnType::Default` before
/// recording anything, so `fn init()` beside `fn init() -> Repository` left the leaf `init`
/// unambiguously typed `Repository` and every `crate::init()` call read as constructing one (git2: 76
/// functions per version given a phantom `Repository::drop` edge). Never a nominal type —
/// `recorded_return_type` filters it out exactly as it filters `RET_FN_TYPED`, so a leaf that reaches
/// it makes no claim at all rather than the wrong one.
///
/// SOUNDNESS R188 — IT IS ALSO THE KEY PREFIX, because the conflict belongs to ONE consumer. R174(b)
/// wrote the sentinel under the fn's own leaf, so the twin collapsed that leaf to "ambiguous" for
/// EVERY reader of the index — including `let`-typing, which is not a resolution guess at all: with
/// `net::connect(addr) -> Conn` beside an unrelated unit `ui::Ui::connect(&mut self)`, `let c =
/// net::connect(addr); c.send(b)` lost `c`'s type and went `['Net']` → ABSENT, silently, against a
/// module-qualified (unambiguous) call. `()` has no INHERENT methods, so a body that resolves
/// `c.send(b)` through this index could not have called the unit twin — which is why the conflict is
/// now recorded under `<unit><leaf>` and read by the DROP route alone (`ctor_leaf_from_call_returns`),
/// where the phantom `Repository::drop` edge actually came from. The angle brackets keep the key out of
/// the identifier space the index is otherwise keyed on.
///
/// STATED LIMIT, not a guarantee: a blanket TRAIT method IS callable on `()` (`let c = ui::mk();
/// c.clone()`), and there this index still answers with the typed twin's type. That is published
/// 0.34.0's answer and it is the over-charging direction — an edge too many, never a silence — so it
/// is left where it was rather than narrowed on the strength of this paragraph.
pub(crate) const RET_UNIT: &str = "<unit>";

/// R188 — the `rets` key under which `record_return` files "some fn with this leaf returns `()`".
/// One place, so the writer (`record_return`) and the reader (`ctor_leaf_from_call_returns`) cannot
/// spell it differently — the corpus brief's "a key two paths can spell differently" shape (§F1.7).
pub(crate) fn unit_twin_key(leaf: &str) -> String {
    format!("{RET_UNIT}{leaf}")
}

/// SOUNDNESS R182 — sentinel prefix for a CANDIDATE return type of a fn leaf the ambiguity rule
/// WITHDREW. `rets` drops a leaf recorded with two conflicting return types (right: never guess), and
/// the drop route then read that absence as "this call constructs nothing" and certified the caller
/// pure. To disclose instead, the site has to tell "this leaf named no type" apart from "this leaf's
/// type was thrown away because it collided" — and, so the disclosure does not flood, WHICH types
/// collided, because the refusal costs nothing unless one of them was drop-relevant.
///
/// Recorded in the same key-space trick `unit_twin_key` uses: every reader of `ReturnIndex` keys on a
/// plain identifier (or on `unit_twin_key`), so none of them can address one of these. THE ONE READER
/// THAT DOES NOT KEY is `decls::fninfo`'s `has_dyn_return`, which scans the index's VALUES — and the
/// value here is the constant `RET_AMB`, distinct from all three dyn prefixes; pinned by
/// `the_amb_sentinel_is_not_readable_as_any_other_return_shape`, because an assertion written by the
/// commit that needs it to be true is the one nobody checks. The candidate TYPE
/// LEAF rides in the KEY and the value is the constant prefix, which is what makes the entry
/// conflict-free under `merge_amb`'s "two values for one key ⇒ ambiguous" rule — one key can only ever
/// carry one value. Leaves, not paths, for the reason `alias_expand_decls` states about `prim_aliases`
/// and `drop_types`: a bare leaf is not something a module-alias rewrite can say anything about, so the
/// entry cannot go stale when that rewrite runs.
///
/// Written ONLY at a detected conflict (in `record_return` for an intra-file collision, in `merge_decls`
/// for a cross-file one), so an unambiguous crate adds no entries at all.
pub(crate) const RET_AMB: &str = "<amb>";

/// The `rets` key under which a WITHDRAWN candidate return type is filed. One place, so the two writers
/// (`record_return`, `merge_decls`) and the one reader (`ambiguous_return_leaves`) cannot spell it
/// differently — §F1.7's shape, the same argument as `unit_twin_key`.
pub(crate) fn amb_ret_key(fn_leaf: &str, type_leaf: &str) -> String {
    format!("{RET_AMB}{fn_leaf}\u{1f}{type_leaf}")
}

/// The inverse of `amb_ret_key`: `(fn leaf, candidate type leaf)` for a `rets` key that is one, `None`
/// for every ordinary entry.
pub(crate) fn split_amb_ret_key(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix(RET_AMB)?.split_once('\u{1f}')
}

/// SOUNDNESS R451 — sentinel prefix for an IMPL-QUALIFIED return type: the type a method declares
/// when it is called ON THE TYPE THAT DECLARES IT. The plain leaf-keyed entry beside it answers "some
/// fn called `get` returns `Calm`", which is exactly the claim `resolve_recv_type`'s own comment
/// refuses to make at a method call ("a method name doesn't identify the method"); this one answers
/// "`Cfg`'s OWN `get` returns `Calm`", which a receiver already typed `Cfg` may act on.
///
/// Rides the same key-space trick as `unit_twin_key`/`amb_ret_key` — the angle brackets keep it out of
/// the identifier space every other reader keys on, and the VALUE is an ordinary type path, so
/// `fninfo`'s `has_dyn_return` (the one reader that scans values rather than keying) cannot see it as
/// a dyn sentinel. It is recorded ONLY from the plain nominal branch of `record_return`, so the four
/// sentinel shapes above never acquire an impl-qualified twin.
pub(crate) const RET_IMPL: &str = "<implret>";

/// The `rets` key under which `impl Type { fn m() -> R }` files `R`. One place, so the writer
/// (`record_return`) and the reader (`Collector::impl_declared_return`) cannot spell it differently —
/// §F1.7's shape, the same argument as `unit_twin_key`.
pub(crate) fn impl_ret_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_IMPL}{type_leaf}\u{1f}{fn_leaf}")
}

/// VEIN B — the three DECLARED-RETURN facts `type_of` (collector.rs) needs and `impl_ret_key` does not
/// carry. Each is a fact about a declaration, never a guess about a call, and each rides the same
/// angle-bracket key space as `impl_ret_key` so no identifier-keyed reader can address one.
///
/// * `impl_self_ret_key` — `impl T { fn m(..) -> Self }` (or `-> T`, `-> &mut Self`, wrapped in
///   `Result`/`Option`). `impl_ret_key` is written only for a DIFFERENT type, so without this an absent
///   `impl_ret_key` could not tell "returns its receiver" from "says nothing" — and the builder-chain
///   walk's whole failure (R861, the mysql_async `get_conn` REMOVED) is reading those two alike.
/// * `ret_generic_key` — `fn mk<T>() -> T`: the POSITION of the generic parameter the return names, so
///   a turbofish at the call site (`mk::<Conn>()`) supplies the type (R197). A non-generic contributor
///   files `RET_GENERIC_NONE` under the same key, so two same-leaf fns that disagree withdraw it.
/// * `elem_ret_key` / `impl_elem_ret_key` — the CONCRETE element type of a collection a fn returns
///   (`fn mk() -> Vec<G>`), the concrete twin of the `<elemdyn>` sentinel (R542).
pub(crate) const RET_IMPL_SELF: &str = "<implself>";
pub(crate) const RET_GENERIC: &str = "<retgen>";
pub(crate) const RET_GENERIC_NONE: &str = "-";
pub(crate) const RET_ELEM: &str = "<retelem>";
pub(crate) const RET_IMPL_ELEM: &str = "<implelem>";

/// SOUNDNESS R1605 — the `rets` key under which the return an `R1605_TRAITS` trait's DECLARATION gives its receiver-less
/// member `m` is filed (read from the lock-pinned dependency source), for a PATH call through a generic bounded by that trait
/// (`E::find()` under `E: EntityTrait`), or by a local trait whose supertraits reach it. Angle-bracketed: no identifier
/// lookup can reach it.
/// lane rust-floor-hedges-3 ((B) sqlx-core `BufferedSocket::flush`) — the nominal return a LOCAL trait's receiver member declares (`fn flush(&mut self) -> Flush<'_, Self>`), keyed by
/// the trait leaf. Read only by `CallCollector::fh3_await_formed_callee`. Angle-bracketed: no identifier lookup can reach it.
pub(crate) fn local_trait_ret_key(trait_leaf: &str, m: &str) -> String {
    format!("<ltret>{trait_leaf}\u{1f}{m}")
}

pub(crate) fn r1605_trait_ret_key(trait_leaf: &str, m: &str) -> String {
    format!("<r1605ret>{trait_leaf}\u{1f}{m}")
}

/// SOUNDNESS R1605 — present (value: the dependency crate) for every trait leaf a generic bound may name to reach an
/// `R1605_TRAITS` trait, whether or not its members' returns could be read. Where one could not, the value the member
/// produces is typed as `R1605_UNTYPED` (`Collector::nominal_ctor_type`), which the call loop discloses.
pub(crate) fn r1605_trait_key(trait_leaf: &str) -> String {
    format!("<r1605tr>{trait_leaf}")
}

/// SOUNDNESS R1606 — the method steps a value of the dependency type `ty` (its full path, `sea_orm::query::select::Select`)
/// provably takes, `m=<full type it yields>` comma-joined (`DepSigs::step_map`); present only for a type reachable from an
/// `R1605_TRAITS` member's return and whose source was read.
pub(crate) fn r1606_steps_key(ty: &str) -> String {
    format!("<r1606steps>{ty}")
}

/// SOUNDNESS R1605 — present (value: the dependency crate, then `\u{1}` and the trait leaf) for every crate-local TYPE leaf
/// that implements an `R1605_TRAITS` trait (written, or a known derive's skeleton), whether or not its members' returns
/// could be read.
pub(crate) fn r1605_type_key(type_leaf: &str) -> String {
    format!("<r1605ty>{type_leaf}")
}

/// SOUNDNESS R1605 — the comma-joined receiver-less members the trait's lock-pinned declaration names (absent when it was
/// not read).
pub(crate) fn r1605_trait_members_key(trait_leaf: &str) -> String {
    format!("<r1605mem>{trait_leaf}")
}

/// SOUNDNESS R1605 — the root of the type given to a value an `R1605_TRAITS` member produced through a generic bound when its
/// declared return could not be read: `__candor_r1605::<crate>::<Trait>::<member>`. Not a crate any rule or report names, so a
/// call on it reaches no classifier and no join; the call loop discloses it instead (`scan.rs`).
pub(crate) const R1605_UNTYPED: &str = "__candor_r1605";

pub(crate) fn impl_self_ret_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_IMPL_SELF}{type_leaf}\u{1f}{fn_leaf}")
}

/// VEIN B (R568) — the `static_types` key under which a `static`/`const`'s ELEMENT type is filed
/// (`static C: OnceLock<Client>` -> `Client`). Angle-bracketed, so no identifier lookup can reach it.
pub(crate) fn static_elem_key(name: &str) -> String {
    format!("<elem>{name}")
}

/// SOUNDNESS R979 — `impl<S, O> PollState<S, O> { fn state_mut(&mut self) -> Result<&mut S> }`: the
/// POSITION, in the impl's written self-type argument list, of the parameter the (unwrapped,
/// reference-peeled) return names; `RET_GENERIC_NONE` for any other return, so same-leaf twins that
/// disagree withdraw it. Read with `field_args_key` — the receiver field's written arguments.
pub(crate) fn impl_retgen_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("<implretgen>{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1659 — a MARKER filed (by `scan.rs`) for every `impl_retgen_key` that `file_decl_fact` WITHDREW because same-leaf
/// twins disagree, so a reader can tell a withdrawn position from an absent one. Value `"1"`; no fact reads it as data.
pub(crate) fn withdrawn_retgen_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("<implretgenw>{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1660 — a MARKER filed (by `scan.rs`) for every `impl_ret_key` the decl index WITHDREW because same-leaf twins
/// declare different returns, so the chain walk can tell "this step's declared return is unknown" from "this step declares
/// nothing". Value `"1"`; no fact reads it as data.
pub(crate) fn withdrawn_impl_ret_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("<implretw>{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1648 — `impl_retgen_key`'s position counted over the impl's written TYPE arguments only (lifetimes and
/// consts skipped), the positions `decls::IMPL_TARGS_KEY` and `model::type_params_key` use. Read against `self`'s written
/// arguments in ANOTHER impl of the same type, which may write or elide its lifetimes differently.
pub(crate) fn impl_retgen_tpos_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("<implretgent>{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R979 — a struct field's declared type ARGUMENTS, positionally (`inner: PollState<Box<W>,
/// u8>` -> `W\u{1}u8`; a lifetime is `'`, an untypable argument `_`), so an accessor whose return is
/// the impl's type parameter can be typed at the call site. Angle-bracketed: no identifier reaches it.
/// SOUNDNESS R1321 — the WRITTEN qualification of a trait-object field's bound (`writer: &'a mut (fmt::Write + 'a)` →
/// `std::fmt::Write`), keyed like `trait_fields` plus the bound's leaf. `trait_fields` keeps the leaf only, so a
/// `fmt::Write` field in a file that globs `std::io::prelude::*` was read as `io::Write`.
pub(crate) fn field_trait_qual_key(struct_leaf: &str, field: &str, leaf: &str) -> String {
    format!("<fieldtq>{struct_leaf}\u{1f}{field}\u{1f}{leaf}")
}

/// SOUNDNESS R1630 — `impl<T> Deref for W<T> { type Target = T }`: the POSITION of `Target`'s parameter in the impl's
/// written self-type arguments (`RET_GENERIC_NONE` for any other target), so `w.m()` on a field `w: W<X>` can auto-deref
/// to `X::m`. Angle-bracketed: no identifier reaches it.
pub(crate) fn deref_param_key(type_leaf: &str) -> String {
    format!("<derefparam>{type_leaf}")
}

pub(crate) fn field_args_key(struct_leaf: &str, field: &str) -> String {
    format!("<fieldargs>{struct_leaf}\u{1f}{field}")
}

pub(crate) fn ret_generic_key(fn_leaf: &str) -> String {
    format!("{RET_GENERIC}{fn_leaf}")
}

/// SOUNDNESS R1541 / I1 (the bitflags key loss) — a marker filed beside a `ret_generic_key` that `file_decl_fact` WITHDREW
/// because same-leaf contributors disagree (a free `fn from_str<B: Flags>(..) -> Result<B, _>` beside a `FromStr::from_str`
/// method). Withdrawn is not absent; see `collector::r1609_caller_generic_bounds`.
pub(crate) fn withdrawn_ret_generic_key(fn_leaf: &str) -> String {
    format!("<retgenw>{fn_leaf}")
}

/// SOUNDNESS R1120 — whether a fn leaf's recorded return type is reached THROUGH A BORROW (`-> &G`,
/// `-> &'a mut G`, `-> Option<&G>`, `-> Result<&G, E>`, `-> MutexGuard<'_, G>`): `RET_BORROWED` when it
/// is, `RET_OWNED` when it is not. The leaf-keyed entry beside it answers `G` either way, and must —
/// `let g = globals(); g.method()` resolves `G::method` on a `&G` exactly as on a `G`, and R188 measured
/// what making that typing reader ambiguous costs. This key is read by the DROP route alone
/// (`ctor_leaf_from_call_returns`), for which a borrowed return is not a construction at all: the call
/// hands this frame a REFERENCE, and dropping a reference runs nothing.
///
/// Filed with the index's one conflict rule (`file_decl_fact`, and `merge_amb` across files): two
/// same-leaf fns that disagree WITHDRAW it, and an absent key reads as OWNED — so a leaf with one owning
/// definition anywhere keeps the charge. That is the R718 "owned wins" direction: the refusal this key
/// licenses can only fire when every definition of the leaf provably hands out a borrow.
pub(crate) const RET_BORROW: &str = "<retborrow>";
pub(crate) const RET_BORROWED: &str = "&";
pub(crate) const RET_OWNED: &str = "-";

pub(crate) fn ret_borrow_key(fn_leaf: &str) -> String {
    format!("{RET_BORROW}{fn_leaf}")
}

/// SOUNDNESS R200 (caller half) — "some fn with this leaf returns a VALUE" (anything but `()`), the
/// complement of `unit_twin_key`. The value is a constant, so it can never conflict: one value-returning
/// definition anywhere in the crate files it, and a leaf is UNIT-ONLY exactly when `unit_twin_key` is
/// present and this is not. `ReturnIndex` drops a withdrawn (`None`) leaf entry, so the leaf's own
/// absence cannot say "no value-returning definition"; this key can.
pub(crate) const RET_VALUE: &str = "<retvalue>";

/// SOUNDNESS R1122 — "some fn with this leaf declares a return that mentions a shared-ownership or
/// interior-mutability type" (`lang::type_mentions_shared_owner`). A constant value, filed by ANY such definition,
/// so it cannot conflict: a `let x = mk(); peek(&x)` is read as a plain owned value only when no `mk` in the
/// crate could hand out an `Rc`/`RefCell`-shaped one.
/// SOUNDNESS R1123 — the OWNED drop-relevant leaves a fn's declared return hands its caller, as an encoding
/// (`lang::owned_result_encoding`): `V` + comma-joined leaves for a non-tuple, `T` + `|`-joined per-position
/// leaf lists for a tuple, `""` for a unit / borrowed / shared-ownership / leafless return. Filed for EVERY
/// fn of the leaf under the index's conflict rule, so two same-leaf fns that disagree withdraw it. Read only
/// by the collector's RELEASED-RESULT rule (a discarded call result, a never-consumed binding).
pub(crate) const RET_OWNED_LEAVES: &str = "<retownedleaves>";

pub(crate) fn ret_owned_key(fn_leaf: &str) -> String {
    format!("{RET_OWNED_LEAVES}{fn_leaf}")
}

/// SOUNDNESS R1123 — `ret_owned_key`'s impl-qualified twin, for a METHOD whose receiver type the collector
/// resolved (`s.take()` over `impl Slot { fn take(&mut self) -> G }`).
pub(crate) fn impl_owned_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_OWNED_LEAVES}{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1129 — the argument positions of a FREE fn whose parameter is OPAQUE to it: a bare generic
/// `T` (or an `impl Trait`) by value, whose type parameter is named nowhere else in the signature. The callee
/// cannot name what it drops there (`fn eat<T>(_t: T, n: u32) -> Result<u32, ()>`), so its own row carries no
/// charge, and the argument cannot travel back out through its return or another parameter. Comma-joined,
/// `""` for none; filed for every fn of the leaf under the conflict rule.
pub(crate) const PARAM_OPAQUE: &str = "<paramopaque>";

pub(crate) fn param_opaque_key(fn_leaf: &str) -> String {
    format!("{PARAM_OPAQUE}{fn_leaf}")
}

/// SOUNDNESS R1144 (v052 audit) — prefix of a `macro_twins` entry naming a `macro_rules!` name defined more than once
/// with different templates anywhere (ungated too). `\u{2}` cannot begin a Rust identifier.
pub(crate) const MACRO_REDEF_PREFIX: &str = "\u{2}redef:";
/// SOUNDNESS R474 — prefix of a `macro_twins` entry recording a `#[macro_use] extern crate log` at the crate root:
/// `\u{2}macuse:log:<names>\u{3}<cfg>`, where `<names>` is `*` (bare `#[macro_use]`) or the comma-joined list of a
/// `#[macro_use(a, b)]`, and `<cfg>` is the `\u{3}`-joined token text of the item's own `#[cfg(..)]` predicates. Pass A
/// records the predicates unevaluated (a cached Pass A fact must not depend on the feature set); Pass B evaluates them.
pub(crate) const MACRO_USE_LOG_PREFIX: &str = "\u{2}macuse:log:";
/// SOUNDNESS R2143 — prefix of a `macro_twins` entry recording a crate-root `#[macro_use] extern crate <dep>` of any crate but
/// `std`/`core`/`alloc`/`log` (`\u{2}macuse:dep:<crate>`, every `#[cfg]` arm alike): the macro_use prelude it fills outranks std's
/// prelude and is outranked only by a textually scoped `macro_rules!`, so a bare macro name read with a KNOWN template (std's, or
/// a crate-local one out of textual scope) may be this crate's instead. `log`'s names are R474's (`LOG_MACRO_NAMES`).
pub(crate) const MACRO_USE_DEP_PREFIX: &str = "\u{2}macuse:dep:";
/// SOUNDNESS R474 — the macros the `log` facade exports (0.3 and 0.4). Only these names are bound by its
/// `#[macro_use]`; any other bare macro name is somebody else's.
pub(crate) const LOG_MACRO_NAMES: &[&str] = &["trace", "debug", "info", "warn", "error", "log", "log_enabled"];
/// SOUNDNESS R1156 — the `uses` key under which `decls::scan_items` records, in TEXTUAL order, the `macro_rules!`
/// definition of a name in scope at the current item (`\u{2}scopemac:<name>` -> the definition's tokens). It is
/// the module scope and order `local_macros` (one entry per name per crate) does not hold, so a name defined twice
/// (sibling modules, a textual redefinition) expands from the definition the invocation really sees. A child
/// module inherits the map by clone, which is `macro_rules!` textual scope; no path segment can spell the key.
pub(crate) const SCOPE_MACRO_PREFIX: &str = "\u{2}scopemac:";

/// SOUNDNESS R1146 (v052 audit) — the attribute `mbe::splice_derived_comparisons` puts on a synthetic derived-comparison
/// impl. No real crate can carry it (it is not a registered attribute and would not compile).
pub(crate) const DERIVE_SYNTH_ATTR: &str = "candor_derive_synth";

pub(crate) fn is_derive_synth(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident(DERIVE_SYNTH_ATTR))
}

/// SOUNDNESS R1145 — a `ReturnIndex` key: the OPERATORS a fn applies to a value of one of its GENERIC type
/// parameters (its own or its impl's), as `lang::generic_operator_uses` encodes them (`{pos}/{Trait}/{method}/{recv}`,
/// comma-joined; `""` for none). The generic body cannot name the impl (SPEC §4, R1126), but a caller that
/// instantiates the parameter with a concrete argument can, so the call site charges that argument's type.
/// `gen_op_key` is a FREE fn's (filed for every free fn of the leaf under the conflict rule), `impl_gen_op_key`
/// a method's or associated fn's, keyed by its impl's type leaf.
/// SOUNDNESS R1279/R1281 — a struct's or enum's TYPE parameters in declaration order (`<tparams>Wrap` -> `B`), filed
/// under the conflict rule so two same-leaf containers that disagree withdraw the fact. Read by the collector to map
/// a payload typed by a parameter NAME to the argument at its POSITION in the scrutinee's written type.
/// SOUNDNESS R1426 — whether `Enum::Variant` is a UNIT variant (`"1"`) or carries a payload (`"0"`), keyed by the enum's
/// LEAF (two same-leaf enums that disagree withdraw the key, `file_decl_fact`'s rule). A path to a payload variant used as
/// a value is a constructor FUNCTION (`.map(Tokio::Unix)`), not a value of the enum, so only a `"1"` licenses typing the
/// path as the enum.
/// SOUNDNESS R1429 — the `tuple_trait_of` key for the TUPLE PAYLOAD of an `Option`/`Result`-typed binding
/// (`c: Option<(u64, &dyn PacketKey)>`). `?` cannot start an identifier, so it cannot meet a binding's own key.
pub(crate) fn payload_tuple_key(name: &str) -> String {
    format!("?{name}")
}

pub(crate) fn unit_variant_key(enum_leaf: &str, variant: &str) -> String {
    format!("<unitvar>{enum_leaf}::{variant}")
}

pub(crate) fn type_params_key(type_leaf: &str) -> String {
    format!("<tparams>{type_leaf}")
}

/// SOUNDNESS R1281 — a struct field's WRITTEN type, `<leaf>|<type args>` (`<ftargs>Holder\u{1f}w` -> `Wrap|Zero`), the
/// arguments as written in the struct (its own parameters by name), filed under the conflict rule.
pub(crate) fn field_targs_key(struct_leaf: &str, field: &str) -> String {
    format!("<ftargs>{struct_leaf}\u{1f}{field}")
}

/// SOUNDNESS R1279/R1281 — a pin-project PROJECTION type's source (`#[project = BodyProj] enum Inner<B>` files
/// `<projof>BodyProj` -> `Inner`): the projection has the source's type parameters and the source's variants.
pub(crate) fn projection_of_key(proj_leaf: &str) -> String {
    format!("<projof>{proj_leaf}")
}

pub(crate) fn gen_op_key(fn_leaf: &str) -> String {
    format!("<genop>{fn_leaf}")
}

pub(crate) fn impl_gen_op_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("<genop>{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1168 — a `ReturnIndex` key: the `Output` of the crate's `impl Future for <leaf>` (type path, `""` when not
/// nominal; a second, disagreeing impl of the leaf withdraws it).
pub(crate) fn future_output_key(type_leaf: &str) -> String {
    format!("<futout>{type_leaf}")
}

/// SOUNDNESS R1168 — a `ReturnIndex` key: some crate `async fn` returns a value of the nominal type `leaf`. Value `1`.
pub(crate) fn async_ret_key(type_leaf: &str) -> String {
    format!("<asyncret>{type_leaf}")
}

/// SOUNDNESS R1128 — a `ReturnIndex` key: the comma-joined written `Rhs` leaves of every local operator impl of `trait`
/// for `ty` (`Self` for the default / the type itself, `*` for a generic parameter).
/// SOUNDNESS R1157 — the attribute `mbe::splice_local_macros` stamps on a spliced macro-made operator impl whose self type is
/// a PRIMITIVE, so Pass A can tell it from a hand-written one (`prim_op_key`).
/// I1 stage 3 (R1784) — the marker `mbe::cover_arm` puts on a produced `macro_rules!` arm whose cfg twin may be in hidden text:
/// Pass A records the name as a `#[cfg]` twin (R208), so a body-position invocation discloses instead of expanding this arm.
pub(crate) const MBE_TWIN_DEF_ATTR: &str = "__candor_i1_twin_def";
/// cfg-twin lane A — the marker for a HAND-WRITTEN `macro_rules!` arm whose cfg twin may be in hidden text. Unlike
/// `MBE_TWIN_DEF_ATTR` it must not stop the arm from expanding (a hand-written arm was always expanded, and refusing it
/// removed the calls its expansion makes: serde_core's `IpAddr::deserialize` lost two `dispatchesOn` keys in this lane's
/// A/B); Pass A files it under `MACRO_TWIN_DISCLOSE_PREFIX`, which only R208's disclosure reads.
pub(crate) const MBE_TWIN_HAND_DEF_ATTR: &str = "__candor_i1_twin_def_hand";
/// cfg-twin lane A — prefix of a `macro_twins` entry that adds R208's `ambiguous:` disclosure at an invocation and changes
/// nothing else (`MBE_TWIN_HAND_DEF_ATTR`).
pub(crate) const MACRO_TWIN_DISCLOSE_PREFIX: &str = "\u{2}twindisclose:";
/// I1 stage 3 (R1784) — the marker `mbe::Ctx::splice` puts on a `macro_rules!` definition an EXPANSION emitted. Every crate-wide
/// name-keyed table records such a definition under `EMITTED_MACRO_PREFIX` + name, read only for a name no SOURCE definition has:
/// a cfg-wrapped definition (`cfg_net! { macro_rules! syscall {..} }` in a sibling module) otherwise joined the source definition
/// of the same name as an R208 twin, and the last-writer pick lost mio's `Net` on 8 rows (measured, the first A/B).
pub(crate) const MBE_EMITTED_DEF_ATTR: &str = "__candor_i1_emitted_def";
/// I1 stage 3 — the key prefix of an emitted definition in `local_macros` / `macro_twins` / `CrateMacros`.
pub(crate) const EMITTED_MACRO_PREFIX: &str = "\u{4}emitted:";
/// I1 stage 3 (Fable stage-3 review D3) — a `macro_twins` key: ONE FILE holds both a source and an emitted definition of the
/// name, so which one a body-position invocation sees depends on textual order the crate-wide table does not keep. The collector
/// discloses `ambiguous:` at every body-position invocation of the name and still expands the source arm (nothing withdrawn).
/// SOUNDNESS R1907 (b) — a `macro_twins` key: a `macro_rules!` of this name is written inside an item-position `cfg_if!` arm, which
/// nothing reads. The collector discloses a bare invocation of the name that no visible definition binds.
pub(crate) const MACRO_HIDDEN_DEF_PREFIX: &str = "\u{5}hiddendef:";
/// SOUNDNESS R1907 (b) — the same, for a definition whose text is INERT (no call group, no `!`).
pub(crate) const MACRO_HIDDEN_INERT_PREFIX: &str = "\u{5}hiddeninert:";
pub(crate) const EMITTED_SHADOW_PREFIX: &str = "\u{4}shadow:";
pub(crate) const MBE_PRIM_ATTR: &str = "candor_mbe_prim_op";
/// SOUNDNESS R1180 — the attribute `mbe::splice_local_macros` stamps on a spliced macro-made operator impl whose self type is
/// NOMINAL (R1146), so `scan.rs` can keep its units from contesting a hand-written impl's `Type::method` tail.
pub(crate) const MBE_OP_ATTR: &str = "candor_mbe_op";
/// SOUNDNESS R1541 / I1 stage 2 — the attribute `mbe::mark_hidden_twins` stamps on a `#[cfg]`-gated fn whose name the same
/// module's UNEXPANDED macro text also defines: another cfg arm of it may be hidden. Pass A turns it into a refusal.
pub(crate) const MBE_TWIN_ATTR: &str = "candor_i1_hidden_twin";
/// SOUNDNESS R1898 (cfg-twin lane B) — the marker `mbe::Ctx` stamps on every fn an ITEM-, IMPL-ITEM- or TRAIT-ITEM-position
/// expansion makes when the invocation bound the file's own LATER definition of the name while another file defines it
/// differently. Pass A turns it into R208's `ambiguous:` refusal; the expansion itself is untouched.
pub(crate) const MBE_AMBIG_ATTR: &str = "candor_i1_ambiguous_macro";
/// The reason that refusal publishes.
pub(crate) const MBE_TWIN_WHY: &str = "macro:another cfg arm of this fn is hidden by an unexpanded macro";
/// SOUNDNESS R1157 — the qual segment that keeps such an impl's unit apart from a hand-written impl's (`decls::scan_items`).
pub(crate) const MBE_PRIM_SEG: &str = "<mbe>";

/// SOUNDNESS R1157 — a `ReturnIndex` key: the crate has an operator impl of `trait` on the primitive `ty`, `mbe` true
/// for a macro-made one (`MBE_PRIM_ATTR`) and false for a hand-written one. Value `1`.
pub(crate) fn prim_op_key(trait_leaf: &str, ty_leaf: &str, mbe: bool) -> String {
    format!("<primop{}>{trait_leaf}\u{1f}{ty_leaf}", if mbe { "m" } else { "h" })
}

/// SOUNDNESS R1151 — a `ReturnIndex` key: a local trait of this leaf is declared `pub`, so an implementor this scan
/// cannot see may exist and run the trait's provided body. Value `1`.
/// SOUNDNESS R1347 (rustagent-0415) — the reserved `LocalTrait::assoc_types` key recording that the trait's receiver
/// method `member` is declared `-> Self::<Assoc>` (gimli `fn endian(&self) -> Self::Endian`). No associated type can be
/// named with `\u{1f}`, so it never collides with R1037's real entries and rides the same cache field.
pub(crate) fn trait_ret_assoc_key(member: &str) -> String {
    format!("\u{1f}ret:{member}")
}

/// SOUNDNESS R1723 (exposed blanket) — the crate holds a BLANKET impl of local trait `trait_leaf` (`impl<T: Once> Rs for T`):
/// its `trait_impls` entry is the impl's parameter NAME, which names no type.
pub(crate) fn blanket_impl_key(trait_leaf: &str) -> String {
    format!("<blanketimpl>{trait_leaf}")
}

/// SOUNDNESS R1657 (bound projection) — the bound leaves each BLANKET impl of local trait `trait_leaf` puts on its self
/// parameter (`impl<T: Display> Ext for T` -> `Display`), `+`-joined per impl, `;` between impls; an empty list is an
/// unbounded blanket (`impl<T> Ext for T`), which covers every type.
pub(crate) fn blanket_bounds_key(trait_leaf: &str) -> String {
    format!("<blanketbounds>{trait_leaf}")
}

pub(crate) fn pub_trait_key(trait_leaf: &str) -> String {
    format!("<pubtrait>{trait_leaf}")
}

pub(crate) fn impl_rhs_key(trait_leaf: &str, ty_leaf: &str) -> String {
    format!("<rhs>{trait_leaf}\u{1f}{ty_leaf}")
}

/// SOUNDNESS R1131 — a `ReturnIndex` key: the crate has an operator impl of `trait` on `&ty` (`lang::operator_ref_self`),
/// whose methods are keyed `&ty::m`. Value `&`.
pub(crate) fn impl_ref_self_key(trait_leaf: &str, ty_leaf: &str) -> String {
    format!("<refself>{trait_leaf}\u{1f}{ty_leaf}")
}

/// The built-in primitive type names a crate can implement its own operator traits on (`impl Add<D> for u64`).
/// SOUNDNESS R1165 — the std traits a DEPENDENCY's generic body can run on a value the consumer hands it, keyed by the
/// trait's leaf as `TraitImplIndex` files it, with the members such a body can reach on the consumer's impl. Required
/// members and the provided ones an impl commonly overrides; a member the impl does not define has no unit and adds
/// nothing. `Drop` is not here: a by-value hand-off's drop is the caller's (R1126) and has its own route.
///
/// Leaf-keyed, like every trait index in this engine: a crate-local trait that shares one of these leaves is read as
/// the std trait, which can only ADD a disclosure (the over-disclosure direction), never withhold one.
pub(crate) const STD_WITNESS_TRAITS: &[(&str, &[&str])] = &[
    ("PartialEq", &["eq", "ne"]),
    ("PartialOrd", &["partial_cmp", "lt", "le", "gt", "ge"]),
    ("Ord", &["cmp", "max", "min", "clamp"]),
    ("Hash", &["hash", "hash_slice"]),
    ("Hasher", &["write", "finish", "write_u8", "write_u16", "write_u32", "write_u64", "write_u128", "write_usize", "write_i8",
        "write_i16", "write_i32", "write_i64", "write_i128", "write_isize", "write_str", "write_length_prefix"]),
    ("Display", &["fmt"]),
    ("Debug", &["fmt"]),
    ("LowerHex", &["fmt"]),
    ("UpperHex", &["fmt"]),
    ("Octal", &["fmt"]),
    ("Binary", &["fmt"]),
    ("LowerExp", &["fmt"]),
    ("UpperExp", &["fmt"]),
    ("Pointer", &["fmt"]),
    ("Clone", &["clone", "clone_from"]),
    ("Default", &["default"]),
    ("Iterator", &["next", "size_hint", "nth", "count", "last", "fold", "try_fold", "for_each", "advance_by"]),
    ("DoubleEndedIterator", &["next_back", "nth_back", "rfold", "try_rfold"]),
    ("ExactSizeIterator", &["len"]),
    ("IntoIterator", &["into_iter"]),
    ("Extend", &["extend"]),
    ("FromIterator", &["from_iter"]),
    ("Read", &["read", "read_to_end", "read_to_string", "read_exact", "read_vectored"]),
    ("Write", &["write", "flush", "write_all", "write_vectored", "write_fmt", "write_str", "write_char"]),
    ("BufRead", &["fill_buf", "consume", "read_line", "read_until"]),
    ("Seek", &["seek", "stream_position", "rewind"]),
    ("AsRef", &["as_ref"]),
    ("AsMut", &["as_mut"]),
    ("Borrow", &["borrow"]),
    ("BorrowMut", &["borrow_mut"]),
    ("Deref", &["deref"]),
    ("DerefMut", &["deref_mut"]),
    ("Into", &["into"]),
    ("TryInto", &["try_into"]),
    ("FromStr", &["from_str"]),
    ("Future", &["poll"]),
    ("Error", &["source", "description", "cause"]),
    ("Index", &["index"]),
    ("IndexMut", &["index_mut"]),
    ("Add", &["add"]),
    ("Sub", &["sub"]),
    ("Mul", &["mul"]),
    ("Div", &["div"]),
    ("Rem", &["rem"]),
    ("Neg", &["neg"]),
    ("Not", &["not"]),
    ("BitAnd", &["bitand"]),
    ("BitOr", &["bitor"]),
    ("BitXor", &["bitxor"]),
    ("Shl", &["shl"]),
    ("Shr", &["shr"]),
    ("AddAssign", &["add_assign"]),
    ("SubAssign", &["sub_assign"]),
    ("MulAssign", &["mul_assign"]),
    ("DivAssign", &["div_assign"]),
    ("RemAssign", &["rem_assign"]),
    // SOUNDNESS R1181 — the rest of the compound-assignment family. R1165 listed `AddAssign`..`RemAssign` and stopped, so
    // a local value whose effectful `BitOrAssign` impl a chained dependency's generic body applies (`a |= b` under
    // `T: BitOrAssign`) read ABSENT chained while the unchained scan carried `invisible` (EXECUTED, rustagent-v061/fx/v061).
    ("BitAndAssign", &["bitand_assign"]),
    ("BitOrAssign", &["bitor_assign"]),
    ("BitXorAssign", &["bitxor_assign"]),
    ("ShlAssign", &["shl_assign"]),
    ("ShrAssign", &["shr_assign"]),
    // SOUNDNESS R1181 (the whole-list check) — std traits a generic body runs on a value it is handed that the list did not
    // name, each with hand-written EFFECTFUL impls measured in the registry corpus (rustagent-v061/census: a local
    // `ToSocketAddrs` resolving through hickory charges `Net`; `AsFd`/`AsHandle` on async-fs's `File` charge `Fs`;
    // tokio's `Wake` impls `Log`; async-nats's `IntoFuture` impls `Log`/`Rand`). EXECUTED, rustagent-v061/fx/v061w.
    ("ToSocketAddrs", &["to_socket_addrs"]),
    ("AsFd", &["as_fd"]),
    ("AsRawFd", &["as_raw_fd"]),
    ("IntoRawFd", &["into_raw_fd"]),
    ("AsHandle", &["as_handle"]),
    ("AsRawHandle", &["as_raw_handle"]),
    ("IntoRawHandle", &["into_raw_handle"]),
    ("AsSocket", &["as_socket"]),
    ("AsRawSocket", &["as_raw_socket"]),
    ("IntoRawSocket", &["into_raw_socket"]),
    ("Wake", &["wake", "wake_by_ref"]),
    ("IntoFuture", &["into_future"]),
];

/// SOUNDNESS R1186 — a crate's hand-written `impl From<S> for U` (or `TryFrom`) is a std-trait impl a DEPENDENCY's
/// generic body can run on a value the consumer hands it (`fn f<T: Into<String>>(t: T) { t.into() }` given an `S`),
/// but its member is keyed under the TARGET (`U::from`), so R1165's witness check — which asks what the argument's
/// OWN type implements — never sees it. Pass A files one presence key per (source leaf, trait, target leaf):
/// `<fromimpl>{S}\u{1f}{From|TryFrom}\u{1f}{U}\u{1f}{l|f}` (`l` = the target was written as a bare, un-imported name,
/// i.e. possibly a type of this crate; `f` = a path the crate imports or roots elsewhere), and `<fromsrc>{S}` so the
/// collector can ask "does any local conversion take an `S`" in one lookup. A source written as one of the impl's own
/// generic parameters (`impl<T: Display> From<T> for E`) is filed under the source leaf `*`. Values `1`.
pub(crate) fn from_impl_key(src: &str, tr: &str, target: &str, written_bare: bool) -> String {
    format!("<fromimpl>{src}\u{1f}{tr}\u{1f}{target}\u{1f}{}", if written_bare { "l" } else { "f" })
}

pub(crate) fn from_src_key(src: &str) -> String {
    format!("<fromsrc>{src}")
}

/// SOUNDNESS R1196 — present (value `1`) when this crate has ANY hand-written `From`/`TryFrom` impl, so the collector can
/// ask in one lookup whether an UNTYPED argument handed to a dependency could be the source of one.
pub(crate) const FROM_ANY_KEY: &str = "<fromany>";

/// SOUNDNESS R1196 — the `<from>` witness leaf for an argument whose type the scan's typer cannot name: it may be the
/// source of ANY of the crate's conversions, so `scan.rs` asks every one — except where the dependency's callee was READ
/// and names NO conversion at that position (`depsig::conversion_targets` is `Some(empty)`). An unread callee is asked
/// too since R1197(a).
pub(crate) const FROM_UNTYPED_SRC: &str = "?";

pub(crate) const FROM_IMPL_PREFIX: &str = "<fromimpl>";

/// SOUNDNESS R1186 — the leaf a `WITNESS_MARKER` call carries when the witness is a local CONVERSION taking the
/// argument (`cr::<witness>::<from>S::pos::rest`) rather than a std-trait impl ON the argument. The angle bracket keeps
/// it out of R1165's own `trait_impls` lookups, which therefore read it as a type with no impls.
pub(crate) const FROM_WITNESS_PREFIX: &str = "<from>";

/// SOUNDNESS R1196 — the ERROR type of a fn's declared `Result<_, E>` return (`io::Result<_>` / `fmt::Result` name std's
/// own error), which the expression typer never records: every one of its facts is filed with `Result` unwrapped to the
/// `Ok` type, so a value whose error type is carried only by a call's return named no `From` source for R1186's witness
/// (`dep::q(mk())`, `mk() -> Result<u8, Le>`, read ABSENT chained over an executed `From<Le>` write). Keyed by fn leaf
/// (`ret_err_key`) and by (impl type leaf, method) (`impl_err_key`); the value is every concrete error type a
/// contributor declares, `RET_ERR_SEP`-joined — a UNION across same-leaf fns (`cache::merge_decls`), never withdrawn,
/// because the one reader is a disclosure and a withdrawn fact is the silence this closes. A generic error type
/// (`fn f<E>() -> Result<u8, E>`) names nothing and is not filed.
pub(crate) const RET_ERR: &str = "<reterr>";
pub(crate) const RET_ERR_SEP: char = '\u{2}';

pub(crate) fn ret_err_key(fn_leaf: &str) -> String {
    format!("{RET_ERR}{fn_leaf}")
}

pub(crate) fn impl_err_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_ERR}{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R1197(b) — a crate-local `Result` alias's error type(s), keyed by the alias's name (`RET_ERR`-prefixed, so it
/// merges as the same UNION). `RESULT_ALIAS_MARK` + name is what `lang::result_err_type` returns for a one-argument
/// `Name<T>` it cannot read, resolved through this key by `CallCollector::arg_err_types` (dropped when no alias exists).
pub(crate) fn result_alias_key(alias: &str) -> String {
    format!("{RET_ERR}<ralias>{alias}")
}
pub(crate) const RESULT_ALIAS_MARK: &str = "<ralias>";

/// SOUNDNESS R2194 — the DISPATCH LEAVES of a fn's declared `Result<_, E>` error type (`E` = `Box<dyn Error>`, `impl Error`, a
/// bounded generic), which `RET_ERR`'s outer-nominal name (`Box`) cannot carry. Filed beside `ret_err_key` / `impl_err_key` under
/// the same `RET_ERR` prefix, so it merges as the same UNION (leaves `RET_ERR_SEP`-joined); its one reader types the `Err`
/// payload a caller binds from a call of that fn (`CallCollector::err_payload_bound`).
pub(crate) fn ret_errdyn_key(fn_leaf: &str) -> String {
    format!("{RET_ERR}<dyn>{fn_leaf}")
}

pub(crate) fn impl_errdyn_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_ERR}<dyn>{type_leaf}\u{1f}{fn_leaf}")
}

pub(crate) fn is_ret_err_key(key: &str) -> bool {
    key.starts_with(RET_ERR)
}

/// SOUNDNESS R1196 — `a ∪ b` over two `RET_ERR_SEP`-joined error-type sets, sorted and deduplicated.
pub(crate) fn union_err_types(a: &str, b: &str) -> String {
    let mut v: Vec<&str> = a.split(RET_ERR_SEP).chain(b.split(RET_ERR_SEP)).filter(|s| !s.is_empty()).collect();
    v.sort_unstable();
    v.dedup();
    v.join(&RET_ERR_SEP.to_string())
}

/// SOUNDNESS R1186 — a nominal type (`struct` / `enum` / `union`) DECLARED by this crate. Value `1`. A dependency cannot
/// name such a type, so a conversion INTO it can only run where the dependency's conversion target is generic.
pub(crate) fn nominal_key(name: &str) -> String {
    format!("<nominal>{name}")
}

/// SOUNDNESS R1186 — std type leaves two of which, when DIFFERENT, cannot denote the same type (no alias in either the
/// consumer or the dependency renames one std type to another std type's leaf). Used only to withhold a conversion
/// disclosure whose dependency-side target is one of these and whose impl target is a DIFFERENT one of these.
pub(crate) const STD_CONVERSION_TARGETS: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char",
    "str", "String", "Vec", "Box", "Arc", "Rc", "Cow", "Option", "PathBuf", "Path", "OsString", "OsStr", "CString",
    "CStr", "HashMap", "HashSet", "BTreeMap", "BTreeSet", "VecDeque", "Duration", "SystemTime", "IpAddr", "Ipv4Addr",
    "Ipv6Addr", "SocketAddr",
];

pub(crate) const PRIMITIVE_LEAVES: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char",
];

/// SOUNDNESS R1139 — a `ReturnIndex` key: `type alias = prim;` is declared somewhere in the crate. Value `1`.
pub(crate) fn prim_alias_key(alias: &str, prim: &str) -> String {
    format!("<primalias>{alias}\u{1f}{prim}")
}

/// SOUNDNESS R1130 — `ReturnIndex` keys: the comparison payload (`collector::encode_cmp_payload`) of one TUPLE-typed
/// field of a struct, and the union over a type's tuple fields (a struct) or its variants' payloads (an enum).
pub(crate) fn cmp_field_key(ty_leaf: &str, field: &str) -> String {
    format!("<cmpfield>{ty_leaf}\u{1f}{field}")
}

pub(crate) fn cmp_type_key(ty_leaf: &str) -> String {
    format!("<cmptype>{ty_leaf}")
}

/// SOUNDNESS R1136 — a `ReturnIndex` key: some `impl` block of the crate defines a method named `leaf`. Value `1`.
pub(crate) fn any_method_key(leaf: &str) -> String {
    format!("<anymethod>{leaf}")
}

/// SOUNDNESS R1137/R1139 (v051 audit) — a `ReturnIndex` key filed when the crate declares a type under a primitive's
/// name; a typer answer naming a primitive is then not evidence of one. Value `1`.
pub(crate) const PRIM_SHADOW_KEY: &str = "<primshadow>";

pub(crate) const RET_SHARED: &str = "<retshared>";

pub(crate) fn ret_shared_key(fn_leaf: &str) -> String {
    format!("{RET_SHARED}{fn_leaf}")
}

pub(crate) fn ret_value_key(fn_leaf: &str) -> String {
    format!("{RET_VALUE}{fn_leaf}")
}

/// SOUNDNESS R893 — a FREE fn's declared return, keyed by its crate-anchored QUALIFIED path
/// (`crate::a::mkv`), beside the leaf-keyed entry. Two same-named factories in different modules
/// (`a::mkv -> Vec<G>`, `b::mkv -> Vec<H>`) withdraw the leaf entry, which is right for a bare call and
/// wrong for a call whose written path names one of them — vein A already anchors that path.
pub(crate) const RET_QUAL: &str = "<retqual>";
pub(crate) const RET_QUAL_ELEM: &str = "<retqualelem>";

pub(crate) fn qual_ret_key(qual: &str) -> String {
    format!("{RET_QUAL}{qual}")
}

pub(crate) fn qual_elem_ret_key(qual: &str) -> String {
    format!("{RET_QUAL_ELEM}{qual}")
}

pub(crate) fn elem_ret_key(fn_leaf: &str) -> String {
    format!("{RET_ELEM}{fn_leaf}")
}

pub(crate) fn impl_elem_ret_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_IMPL_ELEM}{type_leaf}\u{1f}{fn_leaf}")
}

/// SOUNDNESS R451 — sentinel prefix AND value for "this type declares a method with this name". The
/// VALUE is the same constant for every entry, which is what makes these conflict-free under
/// `merge_amb`'s "two values for one key ⇒ ambiguous" rule; the fact rides entirely in the KEY.
///
/// This exists because a corrected receiver type is only worth having if the engine can RESOLVE the
/// method it moves the call to. `registry.selector().deregister(fd)` in mio-0.8.11 walks to `Registry`
/// and forms `Registry::deregister` — the WRONG method, which happens to be unique and therefore
/// resolves. The declared return of `Registry::selector` is `sys::Selector`, and mio declares
/// `Selector::deregister` in THREE files (epoll, kqueue, poll), so the corrected call has three
/// claimants on its `tail2` and resolves to NOTHING — and an unresolvable typed call WAS DROPPED
/// SILENTLY (SOUNDNESS R452). The correction would have traded a fabrication for a silence. Measured
/// over 1,561 crates before this gate existed: **REMOVED 170, of which 106 were rows losing
/// `['Unknown']`**, 78 of them that one mio cascade. Hence the "declared EXACTLY ONCE" rule: a second declaration WITHDRAWS the key rather than
/// re-affirming it (`decls::scan_items` for the intra-file half, `cache::merge_decls` for the other).
pub(crate) const RET_IMPL_FN: &str = "<implfn>";

/// The `rets` key under which `impl Type { fn m(..) }` records that `Type::m` EXISTS — every impl
/// method, whatever it returns, which is why it cannot ride on `impl_ret_key` (that one is written
/// only from the nominal-return branch). One place, so writer and reader cannot spell it differently.
pub(crate) fn impl_fn_key(type_leaf: &str, fn_leaf: &str) -> String {
    format!("{RET_IMPL_FN}{type_leaf}\u{1f}{fn_leaf}")
}

/// True for a key `impl_fn_key` wrote. Read by the cache's cross-file merge, which must turn a SECOND
/// declaration of one `Type::method` into an ambiguity rather than a re-affirmation: two units sharing a
/// `tail2` do not resolve, and a key that outlived the merge would tell the R451 gate the call will land
/// somewhere it will not. mio-0.8.11 declares `Selector::deregister` in THREE files (epoll, kqueue,
/// poll) and is exactly this case.
///
/// **R452 IS NOW CLOSED, AND THIS GATE HAS NOT BEEN RELAXED — that is a SEPARATE change with its own
/// A/B.** An ambiguous-tail typed method call now discloses `Unknown` +
/// `ambiguous:same-name local methods` instead of vanishing, so the specific trade this gate was built
/// to refuse — moving a call from a wrong-but-resolvable qual to a right-but-SILENT one — is no longer
/// available to make. What relaxing it would cost is not measured here: the corrections it currently
/// declines would land as `Unknown` at the corrected site while WITHDRAWING the (wrong) concrete charge
/// at the old one, which is a REMOVED-bearing direction and must be priced on its own corpus run
/// (`an_unresolvable_typed_call_discloses_instead_of_vanishing` is the fixture that made it possible).
pub(crate) fn is_impl_fn_key(key: &str) -> bool {
    key.starts_with(RET_IMPL_FN)
}

/// True for a key `impl_ret_key` wrote. Used by the cache's `merge_amb` to keep a cross-file conflict
/// on one of these from being filed AS an ambiguity CANDIDATE under `amb_ret_key` — that would nest one
/// sentinel key inside the other and put an unreachable entry in `ambiguous_return_leaves`.
pub(crate) fn is_impl_ret_key(key: &str) -> bool {
    key.starts_with(RET_IMPL) || key.starts_with(RET_IMPL_FN)
        // VEIN B — the declared-return facts above are not fn leaves either; a conflict on one withdraws
        // it (the merge's `None`) and must never be filed as an `<amb>` candidate.
        || key.starts_with(RET_IMPL_SELF)
        || key.starts_with(RET_GENERIC)
        || key.starts_with(RET_ELEM)
        || key.starts_with(RET_IMPL_ELEM)
        // SOUNDNESS R1120 — likewise a fact about a declaration, not a fn leaf.
        || key.starts_with(RET_BORROW)
        || key.starts_with(RET_VALUE)
}

/// Sentinel prefix for a fn whose return is a DISPATCH trait object (`-> Box<dyn Trait>` / `-> impl
/// Trait` / `-> &dyn Trait`). The trait bound leaves are joined after it (`"<dyn>Task"` /
/// `"<dyn>Read+Seek"`), so `get().run()` on such a factory resolves the receiver's TRAIT bounds and
/// runs the SAME bounded-CHA the direct trait-object control cases use — resolving to every local
/// implementor, or disclosing `Unknown` (>12 / none visible). Without this a `-> Box<dyn Trait>`
/// return had NO recordable nominal type (`type_path` drops the trait object) so the factory-call
/// receiver typed to nothing and the method dropped SILENT-PURE. The angle brackets can't collide
/// with a real Rust type path. Encoded/decoded via `ret_dyn_encode` / `ret_dyn_leaves`.
pub(crate) const RET_DYN_PREFIX: &str = "<dyn>";

/// Encode a dispatch-trait-object return's bound leaves into the `RET_DYN_PREFIX` sentinel string.
pub(crate) fn ret_dyn_encode(leaves: &[String]) -> String {
    format!("{RET_DYN_PREFIX}{}", leaves.join("+"))
}

/// Decode a `RET_DYN_PREFIX` sentinel back to its trait bound leaves, or `None` if not one.
pub(crate) fn ret_dyn_leaves(s: &str) -> Option<Vec<String>> {
    s.strip_prefix(RET_DYN_PREFIX)
        .map(|rest| rest.split('+').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

/// Sentinel prefix for a fn returning a COLLECTION of trait objects (`-> Vec<Box<dyn Task>>` /
/// `-> Option<Box<dyn Task>>`): the ELEMENT's trait bound leaves ride after it. Distinct from
/// `RET_DYN_PREFIX` (which means the value ITSELF is a dyn, decoded by `resolve_recv_traits`) — this is
/// decoded by `resolve_elem_trait_leaves` so a `for d in factory() { d.run() }` dispatches the element.
pub(crate) const RET_ELEM_DYN_PREFIX: &str = "<elemdyn>";

/// Encode a collection-of-trait-objects return's ELEMENT bound leaves into the sentinel string.
pub(crate) fn ret_elem_dyn_encode(leaves: &[String]) -> String {
    format!("{RET_ELEM_DYN_PREFIX}{}", leaves.join("+"))
}

/// Decode a `RET_ELEM_DYN_PREFIX` sentinel back to its element bound leaves, or `None` if not one.
pub(crate) fn ret_elem_dyn_leaves(s: &str) -> Option<Vec<String>> {
    s.strip_prefix(RET_ELEM_DYN_PREFIX)
        .map(|rest| rest.split('+').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

/// A factory returning a TUPLE with trait-object position(s) (`fn make() -> (Box<dyn Doer>, u32)`) —
/// `let (d, _) = make()` must dispatch `d.go()`. Encodes per-position bound leaves (positions `;`-joined,
/// a position's leaves `+`-joined; a concrete position is empty) so the destructure binds each dyn
/// position into `trait_vars`. Like `<dyn>`/`<elemdyn>`, filtered out of concrete var-typing (R46 tuple).
pub(crate) const RET_TUPLE_DYN_PREFIX: &str = "<tupledyn>";

pub(crate) fn ret_tuple_dyn_encode(positions: &[Vec<String>]) -> String {
    let joined = positions.iter().map(|p| p.join("+")).collect::<Vec<_>>().join(";");
    format!("{RET_TUPLE_DYN_PREFIX}{joined}")
}

/// Decode a `RET_TUPLE_DYN_PREFIX` sentinel back to its per-position bound leaves, or `None` if not one.
pub(crate) fn ret_tuple_dyn_leaves(s: &str) -> Option<Vec<Vec<String>>> {
    s.strip_prefix(RET_TUPLE_DYN_PREFIX).map(|rest| {
        rest.split(';')
            .map(|p| p.split('+').filter(|x| !x.is_empty()).map(str::to_string).collect())
            .collect()
    })
}

/// `trait leaf -> the local types that `impl Trait for Type` it` — the syntactic CHA universe for
/// dispatch-typed receivers (the JVM engine's bounded-CHA move, done on syntax). Keyed by leaf like
/// the other name indexes; includes impls of EXTERNAL traits for local types (the JVM resolves
/// interface impls the same way regardless of where the interface is declared).
pub(crate) type TraitImplIndex = HashMap<String, Vec<String>>;

/// `struct leaf -> field name -> trait bound leaves` for dispatch-typed FIELDS (`store: Box<dyn
/// Store>`) — the DI pattern `self.store.save()`, which `FieldIndex` can't carry (no concrete type).
pub(crate) type TraitFieldIndex = HashMap<String, HashMap<String, Vec<String>>>;

/// SOUNDNESS R476 — TWO RESERVED KEY SPACES INSIDE `TraitFieldIndex`, and the R77 struct-variant
/// precedent is the reason they are keys rather than a new `MergedDecls` field: a Rust field name is an
/// identifier (or a tuple index), so nothing a struct can declare contains `\u{1f}`, and the existing
/// merge / digest / `--incremental` cache plumbing carries them for free.
///
/// They exist because the two halves of *"is this generic FIELD dispatch-typed?"* are written in
/// DIFFERENT FILES in the general case — the struct knows which of its params a field's type dispatches
/// on, and only an `impl<B: Backend> Terminal<B>` block knows that param is bounded. Pass A is per-file
/// and cached per-file, so neither half may be resolved against the other until the crate-wide merge.
/// `decls::resolve_impl_bound_fields` performs that join and REMOVES both key spaces, so no consumer of
/// `TraitFieldIndex` ever sees one.
///
/// SOUNDNESS R478 — `<gen-field>` is written into `FieldElemTraitIndex` TOO, for the ELEMENT of a
/// container field (`bs: Vec<B>`). That index is this one's parallel twin — same shape, same field
/// keys, same per-file merge — so it carries the pending key space unchanged. `<impl-bound>` is NOT
/// duplicated into it: the bounds half is written once, here, and the join reads it for both routes.
/// Two indexes recording one fact is exactly how the two element resolvers drifted in R347 (§G).
///
///   * `<impl-bound>` — `\u{1f}ib\u{1f}<generic POSITION>\u{1f}<trait leaf>`, written by every
///     `impl<..> Type<..>` block whose self-type argument at that position is one of the impl's own
///     bounded generic params. The trait leaf is in the KEY, not only the value, so two files each
///     bounding the same position UNION instead of the later one winning (`merge_decls` inserts
///     per key).
///   * `<gen-field>` — `\u{1f}gf\u{1f}<field>`, written by the struct, valued with the generic
///     POSITIONS that field's type would dispatch on were they bounded. The positions are computed by
///     `lang::trait_leaves` itself against a probe map, never by a second copy of its wrapper-peeling
///     rules (`Box<B>`, `Option<B>`, `&B`, … must answer identically or the two halves drift).
pub(crate) const TF_IMPL_BOUND: &str = "\u{1f}ib\u{1f}";
pub(crate) const TF_GEN_FIELD: &str = "\u{1f}gf\u{1f}";

pub(crate) fn tf_impl_bound_key(pos: usize, trait_leaf: &str) -> String {
    format!("{TF_IMPL_BOUND}{pos}\u{1f}{trait_leaf}")
}

/// `(position, trait leaf)` for an `<impl-bound>` key, `None` for anything else.
pub(crate) fn split_tf_impl_bound_key(key: &str) -> Option<(usize, &str)> {
    let rest = key.strip_prefix(TF_IMPL_BOUND)?;
    let (pos, tr) = rest.split_once('\u{1f}')?;
    Some((pos.parse().ok()?, tr))
}

pub(crate) fn tf_gen_field_key(field: &str) -> String {
    format!("{TF_GEN_FIELD}{field}")
}

/// The field name behind a `<gen-field>` key, `None` for anything else.
pub(crate) fn split_tf_gen_field_key(key: &str) -> Option<&str> {
    key.strip_prefix(TF_GEN_FIELD)
}

/// SOUNDNESS R598 — THE THREE KEY SHAPES OF `impl_members`, the index that says WHICH MEMBERS AN
/// `impl Trait for Ty` BLOCK ACTUALLY WRITES.
///
/// `trait_impls` records `(trait leaf -> implementing type leaf)` and nothing about the block's
/// contents, so every consumer that wants "this type's implementation of this member" has to spell it
/// `{ty}::{method}` — which is also the qual of an INHERENT `impl Ty { fn method }`. The two are
/// indistinguishable at that key, and the interface-union charged the inherent one's effects to the
/// trait member (live on hickory-proto: `BinEncodable::to_bytes` published a `Log` sourced from the
/// private inherent `RData::to_bytes`, which no dispatch through that member can reach).
///
/// ONE SET, THREE KEY SHAPES, because the question is not "does this member exist" but "do we KNOW
/// that it does not" — a narrowing over an incomplete index fails in the SILENT direction:
///   * `<tr>\u{1f}<ty>`            — an `impl <tr> for <ty>` block was SEEN by the item walk.
///   * `<tr>\u{1f}<ty>\u{1f}<m>`   — …and it declares member `m`.
///   * `<tr>\u{1f}<ty>\u{1f}*`     — …and it holds an item this engine cannot read (a macro that may
///     expand to members), so its member list is NOT evidence of absence. `*` is not a valid Rust
///     identifier, so it can never collide with a real member name.
///
/// A caller may narrow only on `seen && !opaque && !member`; every other combination is "no evidence",
/// which leaves the sound over-approximation exactly as it was.
pub(crate) fn impl_seen_key(trait_leaf: &str, ty: &str) -> String {
    format!("{trait_leaf}\u{1f}{ty}")
}

pub(crate) fn impl_member_key(trait_leaf: &str, ty: &str, method: &str) -> String {
    format!("{trait_leaf}\u{1f}{ty}\u{1f}{method}")
}

pub(crate) fn impl_opaque_key(trait_leaf: &str, ty: &str) -> String {
    format!("{trait_leaf}\u{1f}{ty}\u{1f}*")
}

/// SOUNDNESS R1171 — THE SIXTH KEY SHAPE: `\u{1f}wpath\u{1f}<tr>\u{1f}<ty>\u{1f}<written self path>` (an `impl <tr> for
/// <path>` block was seen, its self type WRITTEN as `<path>` and expanded through its scope's `use` map) and
/// `…\u{1f}<m>` (it declares member `m`; `*` = it holds an item this engine cannot read). The other shapes key a block
/// by its self type's LEAF, which is also how its units are filed, so `impl Shut for hdep::server::Connection` and
/// `impl Shut for auto::Connection` written in one module are ONE `Connection::` qual and ONE member set: whether a
/// given `Connection` inherits `Shut::dflt` or overrides it was not recoverable. This shape keeps the blocks apart.
/// Leading separator, as `derive_key`: no reader splitting `(trait, type, member)` can mistake it for an impl block.
pub(crate) fn impl_path_key(trait_leaf: &str, ty: &str, written: &str, member: Option<&str>) -> String {
    match member {
        Some(m) => format!("\u{1f}wpath\u{1f}{trait_leaf}\u{1f}{ty}\u{1f}{written}\u{1f}{m}"),
        None => format!("\u{1f}wpath\u{1f}{trait_leaf}\u{1f}{ty}\u{1f}{written}"),
    }
}

/// SOUNDNESS R1246 — THE OWNER KEY SHAPE: `\u{1f}owner\u{1f}<tr>\u{1f}<ty>\u{1f}<owner>\u{1f}<m1,m2,..>` — one `impl <tr>
/// for <ty>` block, whose units are filed under the qual `<owner>` (the IMPL SITE's module plus the same self-type key
/// the unit is minted with, `lang::impl_key_avoiding_free_fns`), declaring the listed members (`*` among them = an item
/// this engine cannot read). Every other shape keys the block by `<ty>`, the self type's LEAF, so `m1::Bytes` and
/// `m2::Bytes` both implementing `Th` were one `Bytes` there and `by_tail2` refused the two-claimant tail `Bytes::put`:
/// the dispatch over `Th` fell onto `Th`'s pure DEFAULT and the published union read `[]` (EXECUTED). With the owner the
/// dispatch and the union can name each implementor's unit exactly. One key per BLOCK (two blocks of one owner — cfg
/// arms — stay two, so "some block inherits the default" is still answerable). Leading separator, as `impl_path_key`.
/// SOUNDNESS R1253 — a sixth field: the self type as WRITTEN, expanded and anchored (`norm_type_path`), `""` if unknown.
pub(crate) fn impl_owner_key(trait_leaf: &str, ty: &str, owner: &str, members: &[String], written: &str) -> String {
    format!("\u{1f}owner\u{1f}{trait_leaf}\u{1f}{ty}\u{1f}{owner}\u{1f}{}\u{1f}{written}", members.join(","))
}

/// SOUNDNESS R1759 (round 3) — `\u{1f}ownertp\u{1f}<tr>\u{1f}<ty>\u{1f}<m1,m2,..>\u{1f}<expanded trait path>`: one `impl` block of
/// a trait for a type with its members and the trait path as written there (expanded through that scope's `use` map). Read
/// only by `CallCollector::r1759_ufcs_overridden`, which needs EVERY block of one trait for one type.
pub(crate) fn impl_owner_trait_key(trait_leaf: &str, ty: &str, members: &[String], trait_path: &str) -> String {
    format!("\u{1f}ownertp\u{1f}{trait_leaf}\u{1f}{ty}\u{1f}{}\u{1f}{trait_path}", members.join(","))
}

/// SOUNDNESS R1246 — one implementor block read back from `impl_owner_key`: its self-type key, owner qual, members.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ImplOwner {
    pub(crate) ty: String,
    pub(crate) owner: String,
    pub(crate) members: Vec<String>,
    pub(crate) written: String,
}

/// SOUNDNESS R1246 — the reserved `ImplOwner::ty` under which `impl_owners_by_trait`'s caller files the trait's OWN
/// declaration qual (`owner`), so a block that inherits a default can name that default's unit exactly. No self-type key
/// can equal it, so every reader that filters blocks by `ty` skips it.
pub(crate) const TRAIT_DECL_TY: &str = "\u{1f}decl";

/// SOUNDNESS R1748 (a) — `dispatch_named`'s spelling of a PROJECTION's bound, `\u{1}<bound trait leaf>\u{1}<assoc bound leaf>`:
/// the leaf is resolved in the module that DECLARES the bound trait, which only `scan.rs` knows crate-wide.
pub(crate) const R1748_PROJ: &str = "\u{1}";

/// SOUNDNESS R1748 (b) — `rets` key: some crate-local `impl <dep trait> for T` declares this member (`<owner>#<trait
/// qual>::<member>`) returning `Self` (or `T` itself). The impl's signature is the trait's with `Self` substituted, so the
/// trait member returns `Self`, which is what lets an `Err(Tr::m(..))`'s `Self` be read off the declared error type.
pub(crate) fn r1748_selfret_key(member_key: &str) -> String {
    format!("<r1748selfret>{member_key}")
}

/// SOUNDNESS R1748 (b) — `rets` key: every crate-local `Result` alias of this name writes its error type as a name the
/// alias's OWN module declares (`"1"`), so the alias's error type is that crate-local type and not one a glob or a
/// `use` brought in from a dependency (`"0"`; across files a disagreement is ambiguous, i.e. refused).
pub(crate) fn r1748_alias_anchor_key(alias: &str) -> String {
    format!("<r1748anchor>{alias}")
}

/// SOUNDNESS R1246 — the trait's own declaration qual, where exactly one declaration has this leaf.
pub(crate) fn trait_decl_qual<'a>(owners: &'a HashMap<String, Vec<ImplOwner>>, trait_leaf: &str) -> Option<&'a str> {
    owners.get(trait_leaf)?.iter().find(|o| o.ty == TRAIT_DECL_TY).map(|o| o.owner.as_str())
}

impl ImplOwner {
    /// The block declares `m` itself (or holds an item that may) — `{owner}::{m}` is, or may be, this block's unit.
    pub(crate) fn declares(&self, m: &str) -> bool {
        self.members.iter().any(|x| x == m || x == "*")
    }
}

/// SOUNDNESS R1246 — `trait leaf -> its implementor blocks`, from the owner keys in `impl_members`.
pub(crate) fn impl_owners_by_trait(impl_members: &std::collections::HashSet<String>) -> HashMap<String, Vec<ImplOwner>> {
    let mut m: HashMap<String, Vec<ImplOwner>> = HashMap::new();
    for k in impl_members {
        let Some(rest) = k.strip_prefix("\u{1f}owner\u{1f}") else { continue };
        let p: Vec<&str> = rest.splitn(5, '\u{1f}').collect();
        let [tr, ty, owner, mem, written] = p.as_slice() else { continue };
        let members: Vec<String> = mem.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
        m.entry(tr.to_string()).or_default().push(ImplOwner {
            ty: ty.to_string(), owner: owner.to_string(), members, written: written.to_string() });
    }
    // `impl_members` is a set: sort so the order every reader sees is a function of the crate, not of hashing.
    for v in m.values_mut() {
        v.sort_by(|a, b| (&a.ty, &a.owner, &a.members, &a.written).cmp(&(&b.ty, &b.owner, &b.members, &b.written)));
    }
    m
}

/// SOUNDNESS R1171 — a type path with its crate-relative head (`crate::`/`self::`/`super::`) dropped, the one spelling
/// `impl_path_key` stores and its reader compares (§G: writer and reader both go through this).
pub(crate) fn norm_type_path(p: &str) -> String {
    let mut segs: Vec<&str> = p.split("::").collect();
    while segs.len() > 1 && matches!(segs.first().copied(), Some("crate" | "self" | "super")) {
        segs.remove(0);
    }
    segs.join("::")
}

/// SOUNDNESS R1111 — THE FIFTH KEY SHAPE: `\u{1f}derive\u{1f}<tr>\u{1f}<ty>` — `#[derive(<tr>)]` on the local
/// type `<ty>`, for the std comparison/hash traits (`PartialEq`, `PartialOrd`, `Ord`, `Hash`). A derived
/// impl has no body in the source, and it delegates to each FIELD's impl of the same trait; this key is
/// what lets a comparison over the type reach its fields. The LEADING separator makes the first segment
/// empty, so no reader that splits a key into `(trait, type, member)` can mistake it for an impl block
/// (`""` is no trait leaf, and its "type" segment is the literal `derive`).
/// SOUNDNESS R2062 — the local type `<ty>` carries a `derive` of a trait outside std's derivable set: an impl of SOME trait for it
/// exists that no source shows. `*` is no trait leaf, so no reader of `derive_key` can mistake it for one.
pub(crate) fn foreign_derive_key(ty: &str) -> String {
    format!("\u{1f}derive\u{1f}*\u{1f}{ty}")
}

/// T2p (SOUNDNESS R2152) — an ATTRIBUTE MACRO on the local ADT `<ty>` (`#[pm::loudify] struct B;`): its expansion may add an impl
/// for the type that no source shows, as a third-party derive's does. Same shape as `foreign_derive_key`, its own tag so the
/// disclosure names the attribute, not a derive.
pub(crate) fn attr_open_key(ty: &str) -> String {
    format!("\u{1f}attr\u{1f}*\u{1f}{ty}")
}

/// T2p (SOUNDNESS R2152/R1805) — the crate holds an item a proc macro rewrites (an attribute macro on any item, or a proc-macro
/// dependency's item-position invocation), so any local type may have an impl no source shows. Inserted ONCE into the merged
/// `impl_members` by `scan.rs` after the bang invocations are judged; `<src>` names the first such item, for the reason text.
pub(crate) const CRATE_OPEN_PREFIX: &str = "\u{1f}open\u{1f}*\u{1f}";

pub(crate) fn derive_key(trait_leaf: &str, ty: &str) -> String {
    format!("\u{1f}derive\u{1f}{trait_leaf}\u{1f}{ty}")
}

/// ⟨0.40⟩ SOUNDNESS R652 — THE FOURTH KEY SHAPE: `<tr>\u{1f}<ty>\u{1f}!<expanded trait path>` — the
/// `impl <tr> for <ty>` block was seen and THIS is the path it wrote, expanded through its scope's
/// `use` map. `!` is not a valid Rust identifier, so this can no more collide with a real member name
/// than `*` can.
///
/// **THE PATH IS CARRIED RATHER THAN CLASSIFIED HERE, AND THAT IS THE SECOND DESIGN — THE FIRST ONE WAS
/// MEASURED WRONG.** Classifying at the walk (`ours` = the expanded root is not std and not a dependency
/// crate) looked right and removed 456 rows over the 1,626-crate registry corpus, of which the great
/// majority were REAL local implementors: `lang::expand` STRIPS a `crate::`/`self::`/`super::` prefix, so
/// `use crate::de::Deserializer; impl Deserializer for X` expands to `de::Deserializer`, whose root `de`
/// is a local MODULE that reads exactly like a dependency crate name. `foreign_trait_owner_qual` has the
/// same blind spot and says so — it is saved by a manifest filter downstream. The authority that CAN
/// decide is the trait's own DECLARATION qual, which is crate-wide (`trait_quals`) and therefore not
/// available to a per-file Pass A walk. So the walk records the evidence and `scan.rs` adjudicates it.
///
/// It exists because `trait_impls` is keyed by trait LEAF with no locality test whatsoever
/// (`decls.rs`'s `trait_impls.entry(leaf.ident.to_string()).or_default().push(ty)`), so a crate that
/// declares its own `trait Write` and ALSO writes `impl std::io::Write for W` gives the LOCAL trait a
/// non-empty implementor vector naming a type that does not implement it. Every colliding leaf in the
/// language is an everyday one — `Write`, `Read`, `Error`, `Display`, `Iterator`, `Default`, `From`,
/// `Service`, `Handler` — and a crate implementing `tower::Service` beside its own `Service`
/// abstraction is the ordinary instance, not a corner.
pub(crate) fn impl_local_trait_key(trait_leaf: &str, ty: &str, trait_path: &str) -> String {
    // NORMALISED HERE, WHICH IS WHY THE WRITER AND THE READER BOTH GO THROUGH THIS FUNCTION (§G).
    // `lang::expand` strips a `crate::`/`self::`/`super::` prefix off the path it was GIVEN, but a
    // path it resolves THROUGH the `use` map comes back carrying the prefix the `use` was written
    // with: `use crate::de::IntoDeserializer; impl IntoDeserializer for X` expands to
    // `crate::de::IntoDeserializer`, while the declaration side (`collect_trait_decl_quals`) records
    // the modpath form `de::IntoDeserializer`. Without this strip the two never meet and serde's own
    // `Deserializer` implementors read as somebody else's — measured on the registry corpus, not
    // reasoned. A crate-local root is dropped segment-wise exactly as `expand` drops it, so
    // `std::io::Write` is untouched.
    let mut segs: Vec<&str> = trait_path.split("::").collect();
    while matches!(segs.first().copied(), Some("crate" | "self" | "super")) {
        segs.remove(0);
    }
    let norm = if segs.is_empty() { trait_path.to_string() } else { segs.join("::") };
    format!("{trait_leaf}\u{1f}{ty}\u{1f}!{norm}")
}

/// SOUNDNESS R598 — the ONE predicate every consumer of `impl_members` asks, so a second reader cannot
/// spell the three-way test a fourth way (§G). True ⇒ `{ty}::{method}` is NOT `<trait_leaf>`'s
/// implementation for `<ty>` and must not be read as one; false ⇒ it is, or we do not know.
pub(crate) fn impl_does_not_declare(
    idx: &std::collections::HashSet<String>,
    trait_leaf: &str,
    ty: &str,
    method: &str,
) -> bool {
    idx.contains(&impl_seen_key(trait_leaf, ty))
        && !idx.contains(&impl_opaque_key(trait_leaf, ty))
        && !idx.contains(&impl_member_key(trait_leaf, ty, method))
}

/// ⟨0.40⟩ SOUNDNESS R652 — DID THIS CRATE WRITE AN `impl <trait_leaf> for <ty>` WHOSE TRAIT PATH IS
/// THE CRATE'S OWN? The ONE predicate every consumer of the `!` key asks (§G, and the reason
/// `impl_does_not_declare` sits beside it rather than each caller spelling the set test itself).
///
/// **IT IS AN ALLOWLIST, AND THAT IS THE INVERSION OF THIS FILE'S USUAL RULE — STATED BECAUSE IT IS
/// LOAD-BEARING.** `impl_does_not_declare` above is a DENYLIST because its starting point is a SOUND
/// over-approximation: `{ty}::{method}` may or may not be the implementation, and withholding a
/// concrete effect only ever costs an over-report. Here the starting point is UNSOUND in the
/// certifying direction — a non-empty `trait_impls[leaf]` is read as "this abstraction HAS an
/// implementor", which manufactures a §2 PURITY CLAIM out of a leaf collision. A claim needs positive
/// evidence, so absence of evidence must produce NO claim: `false` here means "we did not confirm a
/// local implementor", the caller publishes no row, and the consumer's ⟨0.40⟩ conjunct 3 reads wire
/// absence and charges `Unknown`. **So this narrowing fails toward DISCLOSURE, never toward silence** —
/// a real local impl this walk could not confirm (a `#[cfg(test)]` item-level impl, a glob-imported
/// trait name) costs an honest `Unknown` on a dispatch, not a false pure.
pub(crate) fn impl_confirms_local_trait(
    idx: &std::collections::HashSet<String>,
    trait_leaf: &str,
    ty: &str,
    decl_qual: &str,
) -> bool {
    // THE TEST: the path the `impl` wrote must be a SUBSEQUENCE of the declaration qual's segments,
    // ending at the leaf. Every shape it admits is one MEASURED on the 1,626-crate registry corpus,
    // not one imagined here — each line below is the spelling and the crate it was found in:
    //   · the full qual            `de::Deserializer`     `use crate::de::Deserializer`        serde
    //   · a module-RELATIVE tail   `engine::Provide`      `use self::engine::…` in `mod parser`,
    //                                                     qual `parser::engine::Provide`       anes
    //   · a RE-EXPORT path         `read::Object`         `pub use traits::*` in `read/mod.rs`,
    //                                                     qual `read::traits::Object`          object
    //   · the bare leaf            `Provide`              no `use` binding for the name at all
    //
    // AND IT ADMITS NOTHING WHOSE SEGMENTS ARE NOT THE CRATE'S OWN, which is the entire point:
    // `std::io::Write` against the qual `Write` contributes `std` and `io`, neither of which the qual
    // contains, so the colliding std impl is refused. That is R652.
    //
    // A SUBSEQUENCE RATHER THAN A SUFFIX because the re-export shape elides an INTERIOR segment
    // (`read::traits::Object` is re-exported as `read::Object`), and suffix matching refused 10 real
    // `object` traits on exactly that. Re-export EDGES are indexed (`FileDecls::reexports`) and would
    // answer it precisely; this does not consult them, because the imprecision left over is a
    // false-ACCEPT (see below) and resolving re-export chains to decide whether to WITHHOLD a row
    // would put a much larger mechanism on the safe side of the ledger.
    //
    // THE FALSE-ACCEPTS IT ADMITS, STATED RATHER THAN LEFT TO BE FOUND. `lang::expand` strips a
    // `crate::` prefix, so a genuine DEPENDENCY path can arrive looking like a crate-local one — a
    // crate actually named `read` makes `use read::Object` expand to `read::Object`, which this reads
    // as our own `read::traits::Object`. That failure publishes a row the pre-R652 engine published
    // too: a MISSED FIX, never a new silence. The direction that matters for the cardinal sin is that
    // a REAL local implementor is never refused, and every shape above is there because one was.
    let segs: Vec<&str> = decl_qual.split("::").collect();
    let Some((leaf_seg, prefix)) = segs.split_last() else { return false };
    if idx.contains(&impl_local_trait_key(trait_leaf, ty, leaf_seg)) {
        return true;
    }
    // 2^prefix.len() candidates. Bounded by hand rather than by faith: a 12-segment module path is
    // already absurd, and an unbounded enumeration over an adversarial one is a hang, not a bug.
    if prefix.len() > 12 {
        return false;
    }
    for mask in 1u32..(1u32 << prefix.len()) {
        let mut cand: Vec<&str> =
            prefix.iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, s)| *s).collect();
        cand.push(leaf_seg);
        if idx.contains(&impl_local_trait_key(trait_leaf, ty, &cand.join("::"))) {
            return true;
        }
    }
    false
}

/// A locally-declared trait: how many declarations share the leaf (ambiguity check) and which
/// method names the declaration itself carries — CHA resolves ONLY calls to a declared method of
/// an unambiguous local trait (review found the wider rule fabricating: `impl Iterator for
/// RowIter` + `fn f(it: impl Iterator)` charged pure `f` with RowIter's Db).
#[derive(Default)]
pub(crate) struct LocalTrait {
    pub(crate) count: usize,
    pub(crate) methods: std::collections::HashSet<String>,
    /// The trait's SUPERTRAIT leaves (`trait Sub: Super + Other` → `["Super", "Other"]`). A method of a
    /// supertrait is callable on a `Sub`-bound/`dyn Sub` receiver, so dispatch checks a leaf against this
    /// trait's methods AND (transitively) its supertraits' — else `t.base()` (a Super method via a `T: Sub`
    /// bound) read silent-pure. External supertraits are recorded but resolve to nothing (documented miss).
    pub(crate) supertraits: Vec<String>,
    /// SOUNDNESS R776/R570 — the trait's ASSOCIATED fns (no receiver: `fn open(p) -> Self;`), kept apart
    /// from `methods` on purpose. `methods` answers "is `x.leaf()` this trait's dispatch?", and an
    /// associated fn can never be called with a receiver, so mixing them would let `x.open()` on an
    /// unrelated value read as this trait's dispatch. This set answers the OTHER question, asked only by
    /// a PATH call whose head is the trait or a generic bounded by it (`S::open(p)` under `S: Sink`,
    /// `Sink::open(p)`, `Self::open(p)` in a default body) — the shapes that reached no dispatch decision
    /// at all and read silent (R776).
    pub(crate) assoc: std::collections::HashSet<String>,
    /// SOUNDNESS R1037 — the trait's ASSOCIATED TYPES' bounds (`type Tf: Conv;` → `"Tf" -> ["Conv"]`), so a
    /// member called on a projection (`S::Tf::conv(x)` under `S: Std`) dispatches over what `Tf` is bound
    /// by and nothing wider.
    pub(crate) assoc_types: std::collections::BTreeMap<String, Vec<String>>,
    /// SOUNDNESS R1957/R1958 (round 2) — each supertrait AS WRITTEN at the declaration, expanded through THAT module's `use`
    /// map: `(leaf, path)` (`("Sup", "fxdep::Sup")`). `supertraits` keeps leaves only, so a dependency or std supertrait that
    /// shares its leaf with a crate-local trait read as the local one; a supertrait is local only when one reading of its path names a declaration (`super_local`).
    pub(crate) super_paths: Vec<(String, String)>,
    /// SOUNDNESS R1957/R1958 (round 3) — every declaration of this leaf, by its crate-root-absolute path (`inner::Sup`).
    pub(crate) decl_quals: Vec<String>,
}

/// The trait indexes Pass A builds (impl universe, local declarations, dispatch-typed fields),
/// bundled so Pass B threads one handle instead of three more arguments.
#[derive(Clone, Copy)]
pub(crate) struct TraitIndexes<'a> {
    pub(crate) impls: &'a TraitImplIndex,
    pub(crate) decls: &'a HashMap<String, LocalTrait>,
    pub(crate) fields: &'a TraitFieldIndex,
    /// SOUNDNESS R562 — the `dyn`-ONLY twin of `fields`, keyed identically. Read by exactly one
    /// predicate, the imported-trait CHA erasure carve-out, and asked PER RECEIVER (base type leaf +
    /// field name) so a crate-wide union can never license CHA on an unrelated monomorphized receiver.
    pub(crate) dyn_fields: &'a TraitFieldIndex,
    /// ⟨0.39⟩ obligation 2's key set — `<owner>#<qualified trait>::<member>` → the local implementor
    /// quals. SOUNDNESS R551 reads it as EVIDENCE ABOUT THE FOREIGN TRAIT: a member this crate is seen
    /// IMPLEMENTING for a foreign trait is a member that trait really declares. That is the one fact
    /// about a foreign abstraction a producer-side scan can establish without the dep, and it is what
    /// keeps the extension-trait rewrite off a member the base trait genuinely has.
    pub(crate) foreign_impls: &'a HashMap<String, Vec<String>>,
    /// SOUNDNESS R577 — the crate-wide WRITTEN trait qualifications (leaf -> `dep::Q`, `""` = refused).
    /// Read at exactly one place: the LAST fallback in the foreign-dispatch branch's `written` chain,
    /// where a field / return / closure-parameter receiver has produced a bare leaf that the consuming
    /// file's `use` map cannot expand. See `lang::collect_written_trait_quals`.
    pub(crate) written_quals: &'a HashMap<String, String>,
    /// SOUNDNESS R598's member index (`lang::collect_local_impl_members`), threaded into Pass B for ONE
    /// reader: `route_trait_member_path`, which must not edge a UFCS call to `Ty::m` when `impl Tr for
    /// Ty` does not declare `m` — `Ty::m` is then an INHERENT method the call does not run (R53).
    pub(crate) impl_members: &'a std::collections::HashSet<String>,
    /// SOUNDNESS R897 — see `cache::MergedDecls::unbound_gen_fields`.
    pub(crate) unbound_gen_fields: &'a TraitFieldIndex,
    /// SOUNDNESS R1246 — trait leaf -> its implementor BLOCKS with their owner quals (`impl_owners_by_trait`). Read by
    /// the bounded-CHA dispatch to name a same-leaf implementor's unit exactly instead of by its two-claimant tail.
    pub(crate) owners: &'a HashMap<String, Vec<ImplOwner>>,
    /// SOUNDNESS R1754 — the traits a local macro expansion declares (`cache::MergedDecls::mbe_traits`, R1748 (a)): module
    /// qual -> fn members. Read by the collector's trait-member path route to recognise a call naming such a member.
    pub(crate) mbe_traits: &'a HashMap<String, std::collections::BTreeSet<String>>,
}

/// The collection/enum indexes Pass A builds (collection-field element types, single-payload enum
/// variant types), bundled so Pass B threads one handle — the way `TraitIndexes` bundles the trait ones.
#[derive(Clone, Copy)]
pub(crate) struct ElemIndexes<'a> {
    pub(crate) field_elem: &'a FieldElemIndex,
    pub(crate) field_elem_trait: &'a FieldElemTraitIndex,
    pub(crate) enum_variants: &'a EnumVariantIndex,
    pub(crate) enum_variant_traits: &'a EnumVariantTraitIndex,
    /// R90 — the leaves `drop_cross_ambiguous_enum_leaves` removed from BOTH indexes above because two
    /// unrelated enums share a variant name with different (concrete vs. dispatch) payloads. Threaded
    /// through so the binder sites that consult `enum_variants`/`enum_variant_traits` can tell "this
    /// payload is genuinely untyped" apart from "this payload's type was thrown away because it collided"
    /// — only the second case discloses `Unknown`; see collector.rs's `enum_variant_binding`.
    pub(crate) ambiguous_enum_leaves: &'a HashSet<String>,
    /// R101 — the names of `static`/`const` items whose declared type holds an INVOKABLE callback inside
    /// a container/cell (`static CB: OnceLock<Box<dyn Fn()>>`, `static H: Mutex<Option<Box<dyn Fn()>>>`).
    /// The module-level counterpart of `field_elem_trait`: a static has no binding site to type it at, so
    /// before this index `resolve_elem_trait_leaves` returned NOTHING for a static receiver and every
    /// unwrap binder over one silently dropped the call as pure (SOUNDNESS R101, kernel-witnessed).
    /// Carries only the synthetic `"Fn"` leaf, so it cannot CONTRIBUTE a concrete effect GIVEN no crate
    /// in scope defines its own `trait Fn` (R272 — stated at `lang::leaves_are_callable`). It can WITHDRAW
    /// one if its consuming arm is reached for a name that is a dispatch-typed LOCAL here — see
    /// `lang::static_holds_callable`, which states that condition and the guard-deletion measurement.
    pub(crate) callable_statics: &'a HashSet<String>,
    /// SOUNDNESS R557 — crate-wide `static`/`const` NAME → its DECLARED type path; `None` = the leaf is
    /// REFUSED (two modules disagreed, or the type is one `type_path` declines to name). The CONCRETE
    /// peer of `callable_statics`: that one answers "does this static hold a callback", this one answers
    /// "what TYPE is this static" — which is what `C1.fetch()` needed and had no source for, a static
    /// being typed by no binding site. `resolve_recv_type_for` therefore fell to the UNIT-STRUCT fallback
    /// and formed `C1::fetch`, an edge to a type no crate declares, and the CALLER went ABSENT from
    /// `functions[]`. Unlike `callable_statics` this index CAN name a concrete effect, which is why its
    /// ambiguity rule is a refusal and why `scan.rs`'s `local_types` gate still confines every edge it
    /// produces to a genuinely LOCAL type.
    pub(crate) static_types: &'a HashMap<String, Option<String>>,
    /// SOUNDNESS R161 — the LEAF names of crate-wide `type NAME = <callable>` aliases (`pub type
    /// AutoExtension = fn(Connection) -> Result<()>`, `type Cb = Box<dyn Fn()>`). A nominal alias is a
    /// `Type::Path` like any other, so `is_callable_type` answered FALSE for it in every position at
    /// once — parameter, `let` annotation, closure param — and a fn whose only call was through such a
    /// parameter vanished from `functions[]`. Carries names only; like `callable_statics` it can name no
    /// concrete effect, only turn a silent drop into `Unknown`.
    pub(crate) callable_aliases: &'a HashSet<String>,
    /// SOUNDNESS R182 — fn LEAF -> the DROP-RELEVANT candidate return types the ambiguity rule withdrew
    /// from `ReturnIndex`. Built in `scan.rs` from the `amb_ret_key` entries, intersected with
    /// `drop_relevant`, so the map is EMPTY for a crate whose collisions could never have been charged
    /// anything. That intersection is what keeps the disclosure off the flood: a leaf like `new`/`parse`
    /// is ambiguous in almost every crate, and hedging on ambiguity ALONE would charge `Unknown` at
    /// every free call of such a name. Entries only exist where the refusal really did withdraw a drop.
    pub(crate) ambiguous_return_leaves: &'a HashMap<String, Vec<String>>,
    /// SOUNDNESS R208 — the `macro_rules!` names this crate defines more than once with DIFFERENT arm
    /// tokens; see `cache::FileDecls::macro_twins`. Carries names only: it can name no concrete effect,
    /// only turn an order-dependent silence into `Unknown`.
    pub(crate) macro_twins: &'a HashSet<String>,
    /// VEIN B — `<leaf>\u{1f}<field>` for a field whose type two same-leaf sibling types declare
    /// DIFFERENTLY (`reaper::signal::ChildGuard.inner` beside `reaper::wait::ChildGuard.inner`), and
    /// `<leaf>\u{1f}*` when the twins share a file. The field indexes are keyed by leaf and keep the LAST
    /// contributor (R213's class), so there the recorded type may be the other twin's; the vein-B typing
    /// routes refuse to answer through one.
    pub(crate) ambiguous_type_leaves: &'a HashSet<String>,
    /// SOUNDNESS R297 — the R718 field-borrow index, for the assignment-drop rule's field places. `None`
    /// (tests, synthetic indexes) reads every field as owned, the over-charging direction.
    pub(crate) field_borrows: Option<&'a HashMap<String, HashMap<String, FieldBorrow>>>,
    /// SOUNDNESS R1116 — the types with their OWN `impl Drop` (`merged.drop_types`). `None` in tests.
    pub(crate) drop_types: Option<&'a HashSet<String>>,
    /// SOUNDNESS R1116 — type leaves declared at two or more quals (any fields). `None` in tests.
    pub(crate) twin_type_leaves: Option<&'a HashSet<String>>,
    /// SOUNDNESS R1624 — `merged.qual` (`cache::QualIndexes`): each struct's four field indexes under its
    /// module-qualified path. `None` in tests.
    pub(crate) fields_q: Option<&'a crate::cache::QualIndexes>,
}

/// A freshly-parsed `syn::File` made movable across one thread boundary. `syn::File` is `!Send` solely
/// because `proc_macro2::TokenStream` holds an `Rc<Vec<TokenTree>>`. We enable proc-macro2's
/// `span-locations` feature (to fill each fn's `loc` with `file:line:col`): in fallback mode a `Span` then
/// carries inline `u32` byte offsets and `start()`/`end()` resolve them against a THREAD-LOCAL source map
/// populated when the file was parsed. Those byte offsets are plain `Copy` data and the source map is
/// per-thread state we never move — so `span-locations` adds nothing `!Send`; the `Rc` refcount remains the
/// ONLY thing that makes the type unsendable, and this `unsafe impl Send` stays sound. (The corollary the
/// loc derivation depends on: a span's line/col is ONLY resolvable on the thread that parsed the file —
/// after the move to the collector the source map is gone — so loc is computed in the parse closures.)
///
/// SAFETY CONTRACT: a `SendFile` is constructed from a `syn::parse_file` result that is UNIQUELY OWNED
/// (never cloned) and is MOVED EXACTLY ONCE — from the rayon worker that parsed it to the collector — and
/// thereafter accessed only single-threaded (the sequential Pass A / Pass B). No `Rc` clone is ever shared
/// between threads, so no refcount is ever touched concurrently; a one-time move of a uniquely-owned value
/// across a thread boundary races with nothing. This is exactly the case `unsafe impl Send` is sound for.
///
/// THE OTHER HALF OF THE CONTRACT, and it is not about `Send` at all: the spans inside a moved AST name
/// files the WALKING thread's source map does not have. It is not enough that candor resolves `loc` on
/// the parse worker — **syn's own parser reads spans too**, so handing a moved token stream back to
/// `syn::parse2` reads them on the wrong thread. See `respan_call_site`, which every such re-parse must
/// go through.
pub(crate) struct SendFile(pub(crate) syn::File);

// SAFETY: see the type doc — uniquely owned, moved once, then single-threaded. Sound for a parse result
// that is never `Rc`-aliased across threads. (Would be UNSOUND if a clone of the inner `TokenStream`
// were retained on the producing thread; we never clone before the move.)
unsafe impl Send for SendFile {}

/// A parse worker's output for one file: the (Send-wrapped) parsed file plus its per-fn `file:line:col`s
/// resolved on the worker (walk order; see `fn_locs`). Bundled so loc rides alongside the moved file.
pub(crate) type ParsedFile = (SendFile, Vec<String>);

/// Re-stamp every token of a MOVED token stream with `Span::call_site()`, so it can be handed back to
/// `syn` on a thread that did not parse it.
///
/// WHY THIS IS NEEDED. proc-macro2's fallback `Span` is a pair of byte offsets into a THREAD-LOCAL
/// source map (`SendFile` explains why we enable `span-locations`). candor parses files on rayon
/// workers and walks them on the collector thread, so every span in a moved AST is an index into a map
/// that thread does not have. candor never reads such a span itself — `loc` is resolved in the parse
/// closure — but candor DOES hand macro bodies straight back to syn (`visit_macro`,
/// `lazy_static_macro_body`, `thread_local_macro_body`), and **syn's parser reads spans**:
/// `syn::lit::parsing::parse_negative_lit` JOINs the `-` punct's span with the literal's, and
/// `Span::join` looks the receiver up in the map.
///
/// Both outcomes of that lookup are wrong, and the quiet one is worse:
///   - past the end of the walking thread's map → `unreachable!("Invalid span with no related
///     FileInfo!")`, i.e. the parser aborts. `getrandom` 0.3.4 / 0.4.2 spell exactly this,
///     `debug_assert!({ match ret { 0 => true, -1 => …, _ => false } })`, and took the whole scan down.
///   - INSIDE that map's range → it silently resolves against an unrelated file. No panic, no signal.
///
/// Which one you get depends on how much the two threads happened to have parsed, which is why the
/// crash looked data-dependent and would not reproduce on the file in isolation.
///
/// `Span::call_site()` is `(0, 0)`, the dummy file proc-macro2 seeds EVERY thread's map with, so it
/// resolves everywhere and joins to itself. Nothing is lost by dropping to it: the spans of a macro's
/// INTERIOR tokens are never read by candor — only syn's own error paths use them, and every one of
/// these parses is `.ok()`-discarded on failure.
pub(crate) fn respan_call_site(ts: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    use proc_macro2::{Group, Span, TokenTree};
    ts.into_iter()
        .map(|tt| match tt {
            // A group carries its own delimiter span AND its contents' — recurse, and let `Group::new`
            // mint the fresh call-site delimiter span.
            TokenTree::Group(g) => TokenTree::Group(Group::new(g.delimiter(), respan_call_site(g.stream()))),
            TokenTree::Ident(mut t) => {
                t.set_span(Span::call_site());
                TokenTree::Ident(t)
            }
            TokenTree::Punct(mut t) => {
                t.set_span(Span::call_site());
                TokenTree::Punct(t)
            }
            TokenTree::Literal(mut t) => {
                t.set_span(Span::call_site());
                TokenTree::Literal(t)
            }
        })
        .collect()
}
