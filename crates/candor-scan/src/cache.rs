//! The `--incremental` scan cache. CORRECTNESS IS THE WHOLE JOB: an incremental scan
//! must be byte-identical to a from-scratch scan (see the invalidation model below).

use crate::*;

// ── INCREMENTAL SCAN CACHE ────────────────────────────────────────────────────────────────────────
//
// The biggest clock-time lever for the agent edit-loop (edit one file → re-query) is to STOP re-parsing
// the whole crate every scan: `syn::parse_file` is ~77% of wall-clock, and an unchanged file's parse is
// pure waste. This cache skips the parse (and the per-file Pass A / Pass B derivation) for files whose
// content hasn't changed — opt-in via `--incremental`.
//
// CORRECTNESS IS THE WHOLE JOB. An incremental scan MUST produce a report BYTE-FOR-BYTE IDENTICAL to a
// full scan-from-scratch for ANY sequence of edits. The invalidation model:
//
//   * PARSE + Pass A (`collect_decls`: a file's struct fields, enum variants, trait impls, return
//     types) depend ONLY on that file's bytes → cacheable by CONTENT HASH alone.
//   * Pass B (`CallCollector` → each fn's `Call`s) consults the WHOLE-CRATE merged decl index (a struct
//     field added in file Y changes a method-call resolution in unchanged file X). So a file's FnInfos
//     are valid to reuse only when BOTH its content_hash matches AND the merged decl index is unchanged
//     — gated on a canonical DECL_INDEX_HASH stored beside the cached FnInfos.
//
// A body-only edit leaves the decl index unchanged → every other file reuses its FnInfos (and its parse).
// A decl-changing edit bumps the decl index hash → every file re-runs Pass B (still cheap; the parse of
// unchanged files is STILL reused). Either way the assembled FnInfo set is identical to a from-scratch
// run, so the downstream classify/resolve/propagate (deliberately re-run in full every scan — it is the
// cheap, non-parse remainder) produces a byte-identical report. The classify stage is NOT cached: it
// reads no file, only the in-memory FnInfo set + the merged indexes, so re-deriving it is correct by
// construction and far simpler to keep sound than a third cache layer.
//
// VERSIONING: every cache file carries CACHE_SCHEMA (scanner version + format rev + include-tests). A
// mismatch invalidates the entry, so a candor-scan upgrade or a classifier-rules change can never serve
// stale results. A deleted file's entry is simply never consulted (we key by the CURRENT path set) and
// is pruned. A new file has no entry → it parses + derives + caches transparently.

thread_local! {
    /// Whether `--incremental` was passed (set once in `main`). Thread-local rather than a parameter
    /// so the cache opt-in reaches `scan_one` without rewiring `scan_target`/`run_with_deps`; the
    /// process is single-threaded by the time `scan_one` runs (rayon is used only inside the parse).
    pub(crate) static INCREMENTAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The cache-format identity. Bump the trailing rev whenever the cached representation OR any analysis
/// that feeds it changes; the embedded scanner version + include-tests flag make a binary upgrade or a
/// scope change invalidate every entry automatically. A mismatch on read = full re-derivation.
pub(crate) fn cache_schema(include_tests: bool) -> String {
    // rev260 (rustagent-dgs0): SOUNDNESS R2193 — `FnInfo::opaque_unconsumed` (drop-glue S0: the opaque parameters a body provably
    // releases, edged to the module-level implementors' destructors). A rev259 entry lacks it, which is the silence it closes. Mandatory.
    // rev259 (rustagent-r2194): SOUNDNESS R2194 — `FileDecls::rets` gains `model::ret_errdyn_key` / `impl_errdyn_key` (the DISPATCH leaves of a
    // fn's declared `Result<_, E>` error type), so a caller's `Err` payload binder types from a call. A cached Pass A would lack them.
    // rev258 (rustagent-floor045): SOUNDNESS R2187 — `FileDecls::body_local_drops` and `FnInfo::opaque_releases` (the body-local
    // `Drop` hedge). A rev257 entry lacks both, which is the silence they close. Mandatory.
    // rev257 (rustagent-r2183): SOUNDNESS R2183 — a `#[cfg_attr(p, <any payload>)]` between the host and a body-local impl no longer
    // declines the copy: the attribute is carried onto it. A rev256 entry lacks that copy, which is the silence this closes. Mandatory.
    // rev256 (rustagent-r2178): SOUNDNESS R2178 — a body-local impl in a block that also declares items is spliced with its block's
    // scope (`lang::scoped_impl_copy`), and a `#[cfg]` between the host and the impl is carried onto the copy, so more units and
    // implementors are minted. A rev255 entry lacks them, which is the silence they close. Mandatory.
    // rev255 (rustagent-r2168): SOUNDNESS R2168 — an `impl` written in a body is spliced beside its host item, so it mints units and
    // files implementors (`lang::splice_nested_impls`, cached units and decls); R2169 — `FnInfo::ret_drops`. A rev254 entry has
    // neither, which is the silence they close. Mandatory.
    // rev254 (rustagent-r2162): SOUNDNESS R2162 — `impl_members` gains `copyx`/`opendrop` for every ADT declared inside an item an
    // attribute macro decorates (an inline `mod`, a body), and a module FILE's `#![attr]` is read as one on its `mod`. A rev253 entry
    // lacks them, which is the silence they close. Mandatory.
    // rev253 (rustagent-t2pnarrow round 2): a T2p macro target whose first segment the scope DECLARES reads `self::..`, and a renamed
    // `extern crate` records `xalias` (Fable review §2.1). A rev252 entry curates a shadowed path, which is the silence. Mandatory.
    // rev252 (rustagent-t2pnarrow): the T2p evidence keys carry each macro's IDENTITY (`attr=<target>~<flags>`, `dpath`/`tattr`/
    // `cfgdpath`/`cfgdmod`, `copyh`/`ifmu`/`macrouse`) for the curated model (`t2p_model`), and `copy` is minted only for std's `Copy`
    // on an ADT no attribute macro rewrites (SOUNDNESS R2159). A rev251 entry would read every macro uncurated and keep the old
    // `copy` keys, which is the R2159 silence. Mandatory.
    // rev251 (rustagent-t2p): T2p — `FileDecls::impl_members` gains the proc-macro evidence keys (`mbe::t2p_open_facts`: a
    // `cfg_attr`/union/fn-body derive, an attribute macro on an ADT or any item, an item-position invocation, the modules they may
    // extend). A rev250 entry lacks them, which is the silence they close. Mandatory.
    // rev250 (rustagent-r2143, round 2): `private_uses` gains `NS_ENUM_PAYLOAD_MARK` (an enum's payload types), `macro_twins` gains
    // `MACRO_USE_DEP_PREFIX`, and `r2139_glob_sites` records `L`/`S` macro claims. A rev249 entry lacks all three: the first two
    // are the silences they close (an enum glob read as running nothing; a std/local template read through a competing binding).
    // Mandatory.
    // rev249 (rustagent-r2143): SOUNDNESS R2143 — `r2139_glob_sites` records every position a body glob may supply a name to (`V`,
    // `T`, `m`, `M` kinds beside R2139's call heads). A rev248 entry lacks them, which is the silence they close. Mandatory.
    // rev248 (rustagent-r2139h): SOUNDNESS R2139 — `FnInfo::unread_hints` gains `?<glob>\u{1}..` (a name resolved by scope under a
    // BODY-level glob, `decls::r2139_glob_sites`) and `private_uses` gains `NS_ENUM_MARK` (an enum's variants). A rev247 entry
    // lacks both: the first is the silence they close, the second would over-hedge. Mandatory.
    // rev247 (rustagent-r2135): SOUNDNESS R2135 — `FnInfo::unread_hints` gains `!<module>\u{1}<name>` (a one-segment call or a
    // macro under a BODY-level glob, `decls::glob_shadow_hints`). A rev246 entry lacks them, which is the silence they close.
    // Mandatory.
    // rev246 (rustagent-unread-leaf): SOUNDNESS R2130/R2131 — `FnInfo` gains `unread_hints` (a body's own globs and its
    // root-anchored one-segment calls) and `FileDecls` gains `unread_seams` (in-tree `include!`s, macro-declared `mod`s). A
    // rev245 entry deserializes both EMPTY, which is the silence they close. Mandatory.
    // rev245 (rustagent-floor3, round 2): R1701's await edge rides the join-only `<await>` marker, `.await` owners are crate-anchored, and a
    // keyword-raw macro name stays raw; a rev244 entry carries the leaf-bound typed `poll` calls.
    // rev244 (rustagent-floor3): lane rust-floor-hedges-3 — Pass A files a local trait's DECLARED receiver-member return (`model::local_trait_ret_key`) and a
    // type's third-party derive (`model::foreign_derive_key`); Pass B's `FnInfo` gains attribute-macro refusals (R2063), payload/variant dependency
    // provenance (R1323/R1571), the R2061/R1095 floor sites and the raw-ident macro-name reading (R1827). A rev243 entry carries none of them.
    // rev243 (rustagent-boundl2): SOUNDNESS R1989/R1968 — Pass B asks a local bound's dependency supertraits with a DEPENDENCY bound beside it, and spells a
    // bound a dependency's root glob brings (path, qself, projection and the local-subtrait method spellings) as that dependency's: a rev242 entry formed no
    // key, call or hedge there (a silence chained). Mandatory.
    // rev242 (rustagent-boundl3, 2/2): SOUNDNESS R1956/R1963 — a module's OWN std glob is recorded in `lang::R1913_OWN_KEY` as `<module>::*` and withholds the
    // std-type path marker where it brings a sealed std trait implemented for the type; the sealed match is by the trait's canonical path. A rev241 entry has no
    // glob there (an over-charge) and matches a sealed trait by LEAF (a silence for another platform's member). Mandatory.
    // rev241 (rustagent-boundl3): SOUNDNESS R1951/R1962 — Pass B's std-type path marker for a member a std trait declares is decided by SCOPE (a std trait
    // implemented for the type and in scope withholds; none carries the marker, `@<edition>|` when only a later edition's prelude would bring one); a rev240
    // entry withholds it by NAME, the silence this closes. Mandatory.
    // rev240 (rustagent-lc1): a supertrait path with a LEADING `::` in an edition-2018+ package is an extern crate, never a crate-local trait, so an entry derived under rev239 answers it as the same-named local one.
    // rev239 (rustagent-boundl1b): Pass B decides a supertrait's origin from its recorded path through the re-export table and the manifest's dependency set, so an entry derived under rev238 answers a same-leaf dependency supertrait as the local trait.
    // rev238 (rustagent-boundl1a, round 3): `FileDecls` gains `trait_decl_quals`, and `trait_super_paths` holds two readings per path; a supertrait is local only when one names a declaration exactly.
    // rev237 (rustagent-boundl1a, round 2b): a supertrait path rooted at an item its own module declares is minted `self::`-marked (local); a rev236 entry read it as a dependency.
    // rev236 (rustagent-boundl1a, round 2): `FileDecls` gains `trait_super_paths` (each supertrait's WRITTEN path, expanded where it was written), which decides a
    // supertrait's origin by root; a rev235 entry deserializes it EMPTY and reads a dependency supertrait sharing a local trait's leaf as the local one (a fabrication).
    // rev235 (rustagent-boundl1a, lane rust-bound-l1a): SOUNDNESS R1952 / R1957-R1961 — Pass B's `calls`/`dispatch`/`unresolved` gain the path spellings of a member reached
    // through a bound or projection that formed nothing (an associated fn of a local supertrait, a dependency supertrait of a local bound, `<T as Tr>::A::f()`, a
    // dependency trait named like a std one on a projection, the std-type marker for a written `Item = X` binding) and the caller hook for `<T as StdTr>::m(x)`. Mandatory.
    // rev234 (rustagent-r1940, round 3): the sealed-trait withholding counts only a MODULE-level `use` (no fn-body one) and the table drops unstable sealed traits; a rev233 entry withheld more.
    // rev233 (rustagent-r1940, round 2): `uses` gains the module's OWN std-rooted `use` paths (`lang::R1913_OWN_KEY`), which the sealed-trait withholding reads. A rev232 entry lacks it.
    // rev232 (rustagent-r1940, lane rust-r1940-r1913): SOUNDNESS R1940 / R1913 — Pass B's `calls`/`dispatch` gain the path call `T::Item::f()` under a bound written on the
    // projection (`where T::Item: Tr`, `T: Iterator<Item: Tr>`, `Item = X`) and the `<T::Item>::f()` spelling; the std-type path marker (`lazy::STD_PATH_JOIN_MARKER`) is
    // withheld where the module imports a SEALED std trait that declares the member (`std_assoc.tsv` `TS` rows). A rev231 entry holds neither. Mandatory.
    // rev231 (rustagent-floor2, round 2): `macro_hidden_fns` files a `mod NAME` from macro text only when it is INLINE (`mod NAME {`); an out-of-line `mod NAME;` is read by
    // the engine. A rev230 entry holds the narrower-evidence names.
    // rev230 (rustagent-floor2, lane rust-floor-hedges-2): SOUNDNESS R1932 / R1934 / R1935 — `private_uses` gained a `NS_FNS_MARK` marker (the free fns
    // a module body declares): a declared fn twin of a re-export is an arm of the re-export table's key; `T::A::f()` through a dependency bound forms the projection's key and call; a typed method
    // call below a module whose hidden macro text declares the next segment is hedged; a rev229 entry holds the old values.
    // rev229 (rustagent-floor, lane rust-floor-hedges): SOUNDNESS R1907 / R1915 / R1918 (b) / R1922 / R1923 / R1924 / R1926 — `FileDecls` gained
    // the `macro_rules!` names a `cfg_if!` arm writes (`macro_twins`), a `macro_rules!` body's `mod` names (`macro_hidden_fns`) and the type
    // aliases a carrier arm declares; `#[path]` modules a carrier hosts are recorded as redirected; a relative body or module `use` of a cfg
    // twin follows the module-qualified table; a rev228 entry holds the old facts.
    // rev228 (rustagent-r1919, lane rust-r1919): SOUNDNESS R1919 — a `macro_rules!` inside a `#[cfg]`-gated inline module is an R208
    // twin (`FileDecls::macro_twins`), R-ROOT expands inside cfg arms, and a produced arm covered only by an out-of-line stand-in keeps
    // its `use`/`type` bindings; `FnInfo` gained `i1_impl_id` and `i1_gated_impls` identity-keyed entries (r2): a rev227 entry holds
    // the narrower twin set, the deleted bindings and no impl identity.
    // rev227 (rustagent-l3, lane rust-macropath-l3): SOUNDNESS R1908 / R1914 — R-BARE-TC: which bare toolchain macro names an item-position
    // invocation may not bind to the toolchain, by crate kind and per MODULE (`baretc`); a glob no longer holds in a crate that has
    // std's macro prelude, and holds where it may supply a name in a `no_std` crate. A rev226 entry holds the old, file-wide reading.
    // rev226 (rustagent-l2, lane rust-macropath-l2): SOUNDNESS R1910 / R1853 — R-ROOT: a ROOT-headed macro path binds the crate
    // root's one macro of the name (`rroot`), at item position (the expansion is spliced) and at body position (the root glob is
    // no longer followed). A rev225 entry holds neither.
    // rev225 (rustagent-l1b, lane rust-l1b-r1911): SOUNDNESS R1911 — a dependency macro call into a CHAINED crate keeps its `invisible`
    // disclosure (`scan.rs`, `MACRO_BLIND_PREFIX`); `FileDecls::macro_l1b_mods` (the L1(b) counter's module facts). A rev224 entry
    // holds neither.
    // rev224 (rustagent-l1a, lane rust-macropath-l1a): SOUNDNESS R1853 — the names an unexpanded LOCAL item / impl-item / trait-item
    // invocation declares are exported (`FileDecls::macro_minted_free` / `macro_minted_members`), and a call that nothing resolved
    // and that names one is disclosed at the caller; a rev223 entry holds neither.
    // rev223 (rustagent-resC, lane residue-C): `Self::m` in a trait default reaches a supertrait's member (R1846), `Self` through
    // ambiguous globs (R1850), the std inherent table drops `sys::*` (R1859), an own/sibling member of a std type replaces the
    // std path (R1860/R1902), and the arm cover runs without a local macro (R1906); a rev222 entry holds none of these.
    // rev222 (rustagent-cfgB, cfg-twin lane B): a stood member's body reaches the trait's own member (R1863), and a fn an item-,
    // impl-item- or trait-item-position expansion makes from a definition that is not yet in textual scope, beside another file's
    // definition of the name, carries R208's `ambiguous:` (R1898); a rev221 entry holds neither.
    // rev221 (rustagent-cfgA, cfg-twin lane A): hand-written `#[cfg]` module arms are covered (R1828/R1862), out-of-line arms take
    // part through crate-wide claims (`FileDecls::i1_arms`, `i1_claims`; R1824/R1862), a module-gated impl's default leg is
    // hedged (R1897), and a bare toolchain macro name that a `use` or a local definition rebinds is hidden text (R1899); a rev220
    // entry holds none of them.
    // rev220 (rustagent-r1857): SOUNDNESS R1857 — a produced `#[cfg]` module arm is marked against what its sibling arm's
    // hidden text may define at any depth (`mbe::mark_module_twins`, `CANDOR_R1857_OFF`), and a covered module arm marks its
    // trait defaults; a rev219 entry holds the unmarked units.
    // rev219 (rustagent-r1832): `Self` in an impl written on a path binds the written path (R1832), a nested fn's callable
    // parameter is hedged (R1833), and an unclassified join refuses a same-tail sibling's row (R1835); a rev218 entry holds
    // the old answers.
    // rev218 (rustagent-i1s3, I1 stage 3): a `macro_rules!` an expansion DEFINES enters textual scope (R1784, `CANDOR_I1S3_MDEF_OFF`,
    // `CANDOR_I1S3_BMDEF_OFF`), and the impls a BODY-position invocation emits are hoisted beside their host (R1813,
    // `CANDOR_I1S3_BODY_OFF`); a rev217 entry holds neither.
    // rev217 (rustagent-i1s2b, stage 2b FLIP): the cross-file `#[cfg]` lift is ON by default (`CANDOR_I1S2_XCFG_OFF` refuses it);
    // a rev216 entry holds the refused (opt-in) reading.
    // rev216 (rustagent-i1s2b, stage 2b part B2): the untyped-receiver floor's ARM-SET rule (`scan.rs`, `CANDOR_ARMSET_OFF`)
    // hedges a call over same-named cfg arms when an arm is not provably pure; a rev215 entry may hold the old reading.
    // rev215 (rustagent-i1s2b, stage 2b part B): a ONE-segment type or path the crate ROOT re-exports by a local named `use`
    // resolves through the re-export table (`lang::qualified_alias`, `alias_expand_decls`); a rev214 entry may hold the old,
    // unresolved reading.
    // rev214 (rustagent-i1s2b, UPDATE A3): `cfg_if!` has no exception (opaque like any foreign macro); a rev213 entry may hold a
    // decl read under the exception (corpus reports are unchanged; the fixtures' are not).
    // rev213 (rustagent-i1s2b, UPDATE A2): the `cfg_if!` exception is keyed on what provably binds the name (crate-wide
    // `cfg_if` facts in `CrateMacros`); a rev212 entry may hold a decl read under the name-keyed exception.
    // rev212 (rustagent-i1s2b, UPDATE A1): the closure reads every body of a name and treats `$m!` as opaque, and `cfg_if!`'s
    // input is read as a body; a rev211 entry holds the narrower refusals.
    // rev211 (rustagent-i1s2b, I1 stage 2b): the hidden reader's fallback arms read a superset (another crate's macro is opaque;
    // unfinished expansion reads the transitive closure of macro bodies), a produced gated `type` or impl of a hand-written type
    // beside hidden text is an arm; a rev210 entry holds the narrower refusals.
    // rev210 (rustagent-r1814): SOUNDNESS R1814/R1816 — an unclassified path call into a chained crate walks its written type,
    // and a classified call's structural walk miss discloses. No cached field moves (both are in `scan_one`'s join, downstream of
    // every cached fact); bumped so no warm entry from before the rules is replayed beside them.
    // rev209 (rustagent-i1s2d, UPDATE 2d-2): textual-scope bodies bind an unqualified invocation only; a rev208 entry may hold the
    // decls of a path invocation read from the wrong body.
    // rev208 (rustagent-i1s2d, stage 2d): structural blankets export `* as Tr`, `type` aliases are exported as renames, and hidden
    // macro bodies are read from textual scope; a rev207 entry holds the decls and keys of none of them.
    // rev207 (rustagent-i1s2c, UPDATE 2c-2): `i1_cand` is set for impl members inside a cfg-gated module, hidden blanket impls
    // export `* as Tr` keys, hidden renames are exported; a rev206 entry holds none of them.
    // rev206 (rustagent-i1s2c, stage 2c): `FileDecls` gained `i1_xkeys` / `i1_renames` / `i1_gated_impls` and `FnInfo` gained
    // `i1_cand` (the crate-wide twin check); a rev205 entry deserializes them EMPTY and would skip the check for its file.
    // rev205 (rustagent-i1s2 stage 2a, UPDATE 4a-3): another crate's macro's items are also read on the cover's keys path, so a
    // twin it wraps marks the visible arm; a rev204 entry holds the decls without those marks.
    // rev204 (rustagent-i1s2 stage 2a, UPDATE 4a-2): a cfg-gated trait impl beside hidden text that may hold its trait or another
    // impl of it for the same type is marked (and a member the hidden impl overrides is stood, marked); a rev203 entry holds the
    // decls without those marks.
    // rev203 (rustagent-i1s2 stage 2a, Fable re-check 3): a cross-file expansion carrying `#[cfg]` is REFUSED again by default
    // (then an opt-in lifted it; since rev217 it is lifted by default); a rev202 entry holds the lifted expansion's units. (rev199 was taken twice, by R1807
    // on main and by stage 2 on this branch; both are stale.)
    // rev202 (rustagent-i1s2 rework 3, Fable re-check 2): the hidden-twin cover reads hidden text with `syn` through the same
    // `item_keys` as the visible arm; a rev201 entry holds the token scanner's refusals.
    // rev201 (rustagent-i1s2 rework 2, Fable re-check 1): the hidden-twin cover reads what hidden text MAY define by expanding
    // it (globs, fragment-passed names, owner-keyed methods), and the crate macro table carries every body under
    // `ALL_BODIES_KEY`. A rev200 entry holds the name-keyed cover's refusals.
    // rev200 (rustagent-i1s2 rework, Fable stage-2 review): a visible `use` twin is put back as unexpanded text and a module
    // twin's fns carry the hidden-twin refusal; candor's own marker attributes no longer read as attribute macros. A rev199
    // entry holds the decls and refusals of neither.
    // rev199 (rustagent-i1s2, I1 stage 2): modules, `use`s and `extern crate`s an expansion yields are SPLICED, a cross-file
    // expansion carrying `#[cfg]` is no longer refused, and a cfg-gated fn beside an unexpanded twin carries a refusal in its
    // cached `FnInfo` (`mbe::mark_hidden_twins`). A rev198 entry holds the stage-1 decls and none of the refusals.
    // rev199 (rustagent-r1807): SOUNDNESS R1807 — a classified call into a chained crate now joins its row. No cached field moves
    // (the change is in `scan_one`'s join, downstream of every cached fact); bumped so no warm entry from before the rule is
    // replayed beside it, as the lane brief asks.
    // rev198 (rustagent-i1, Fable re-check 3, RC3-2): `i1_foreign_macros` gained the `*glob` entry (a rev197 entry lacks it and
    // would not see a parent glob's names reach a child through `use super::*`).
    // rev197 (rustagent-i1, Fable re-check 2, RC2-1/RC2-2): `i1_foreign_macros` now carries the unparsed-text reading (argument
    // tokens, local macro bodies, import kinds); a rev196 entry would judge none of it.
    // rev196 (rustagent-i1, Fable re-check RC2): `FileDecls` gained `i1_foreign_macros` (a rev195 entry deserializes it EMPTY
    // and would retire a hedge a body's foreign bang macro must hold).
    // rev195 (rustagent-i1, I1 stage 1, SOUNDNESS R1541): a macro expansion splices trait impls and declarations and a
    // fully expanded invocation becomes a marker (cached `FileDecls` move); `FileDecls` gained `i1_tagged`/`i1_expanded`/
    // `i1_unexpanded` (a pre-rev195 entry deserializes them EMPTY and would retire nothing while minting no units).
    // rev194 (rustagent-typerproj): SOUNDNESS R1657 bound projection — a generic receiver's member follows its bound's Target,
    // conversion argument and projection (cached `calls`/`unresolved_why` move); R1794 — a supertrait member's dispatch key
    // names the declaring trait (cached `dispatch` moves); Pass A files `model::blanket_bounds_key`.
    // rev193 (rustagent-r1782, round 2): the adapter-annotation route is refused for a type that does not resolve (cached
    // `calls`/`unresolved_why` move against rev192).
    // rev192 (rustagent-r1782): SOUNDNESS R1782 — a std path-yielding iterator source types its items, and a one-parameter
    // adapter closure's written annotation is read where no concrete element resolved (cached `calls` move).
    // rev191 (rustagent-step1, resolver step 1): Pass A facts move — a root file's own glob no longer claims a `use crate::<root
    // decl>` (foreign impl keys, R653/R753), a module's own ungated trait is not keyed under a same-name import (R654), a
    // `#[cfg]` definition arm joins an external re-export arm in `mod_aliases` (R1741). Mandatory.
    // rev190 (rustagent-r1754, round 4): R1759's withholding is OFF by default (`CANDOR_R1759_ON=1` opts in); the default output
    // regains the dependency join on an overriding UFCS call. Mandatory.
    // rev189 (rustagent-r1754, round 3): R1759 withholds only when EVERY impl block of (trait, type) declares the member;
    // R1754P's scope test matches the trait's own crate/module (a same-crate glob of another module now discloses); the
    // std inherent table reads macro-written impls. Pass B calls change. Mandatory.
    // rev188 (rustagent-r1754, round 2): SOUNDNESS R1754/R1757/R1759 — Pass B's `<depdefault>` marker carries the in-scope
    // trait leaves, the std-type path marker is withheld for a member the std type has inherently (`std_assoc`), and a UFCS
    // call on an implementor that declares the member no longer pushes the written trait path. Mandatory.
    // rev187 (rustagent-r1754): SOUNDNESS R1754/R1757 — Pass B's units gain a macro-generated trait's PROVIDED bodies
    // (`mbe::mbe_trait_body_marker`), its `FnInfo::dispatch` gains the sites naming such a member (`r1754_mbe_declares`), its
    // `calls` gain the typed path to a dependency trait's inherited member (`R1754TYPEPATH`) and the std-type path marker
    // (`lazy::STD_PATH_JOIN_MARKER`). A rev186 entry has none of them and reads every such call SILENT. Mandatory.
    // rev186 (rustagent-r1748, round 2): SOUNDNESS R1748 (b) — Pass A's `rets` gains `model::r1748_selfret_key` (a crate-local
    // impl's dependency-trait member returning `Self`) and `model::r1748_alias_anchor_key` (a `Result` alias whose error type its
    // own module declares); a rev185 entry has neither, so (b) would refuse warm and fire cold. Mandatory.
    // rev185 (rustagent-r1748): SOUNDNESS R1748 — `FileDecls` gains `mbe_traits` (the traits a local macro expansion declares)
    // and Pass B's `FnInfo` gains `dispatch_named` (the trait path a dispatch site names) and drops `foreign_dispatch` keys whose
    // Self an `Err(..)` in return position fixes. A rev184 entry has neither and keys every such site the old way. Mandatory.
    // rev184 (rustagent-traitid): SOUNDNESS R1745/R1739/R1740 — Pass A's `foreign_impls` (and the glob, local-member, block-nested
    // and opaque impl indexes) no longer key an inline module's `impl <Name>` through the PARENT's binding of a name the module
    // declares itself (`lang::inner_module_impl_uses`), and Pass B's `Call` gains `av` (the trait method whose return value the
    // receiver is). A rev183 entry carries the old keys (an over-charge) and no `av` (the union) — re-derive. Mandatory.
    // rev183 (rustagent-reexport): SOUNDNESS R1697/R1702 — Pass A's `private_uses` gains one module-namespace marker edge per
    // module (its explicit names, OPAQUE when an item macro or `include!` may bind more), an external glob's target and every
    // external named `use`, which `decls::NsIndex` reads to resolve a name bound only through a glob or an external `use`. A
    // rev182 entry lacks them and replays the stage-2 reading (the name names nothing) — the stale direction is SILENCE.
    // Mandatory. (If another lane also took rev183, the join renumbers; the token only has to differ.)
    // rev182 (rustagent-r1715): SOUNDNESS R1710/R1715/R1711(c) on top of rev181. Pass A's `FileDecls` gains `extern_aliases`
    // (every renamed `extern crate X as Y;`) and the module `use` maps bind `Y -> X`, so the root's `root_reexports` gain `Y`
    // too; a rev181 entry replays `ffi::f()` as the local path naming nothing — the stale direction is SILENCE. Mandatory.
    // (rev179 was the unmerged r1710 lane's token.)
    // rev181 (rustagent-r1723): SOUNDNESS R1723/R1724 — `QualIndexes` gains `cfg_off` (the quals the default build does not
    // compile), the drop-glue owner closure unions a twin leaf's default-build arms, and Pass B's cached `calls`/`unresolved`
    // change (a field typed by its proven owner's own parameter is answered from that declaration, and a projected poll on
    // one hedges). A rev180 entry carries no `cfg_off` and the old readings, so it must not be reused.
    // rev180 (rustagent-r1717): SOUNDNESS R1717/R1719 — Pass B's cached `calls` change (a constructor name no longer types its value as the
    // root where the crate's own declaration returns another type; an `.await` of a typed method-call result or a twin-leaf future forms
    // its `poll` edge) and `untyped_methods` gains `WRAP_PREFIX` entries for uses of a binding no route typed. A rev178 entry replays the
    // dropped terminal / the undisclosed std-named call warm — the stale direction is SILENCE. Mandatory. (rev179 is the r1710 lane's.)
    // rev178 (coordinator join 58): merge of stage 2/2b (rev174/rev177), R1627 (rev175), R1692 (rev176) and covgate — the merged tree
    // carries every branch's Pass A/B data, so no branch's entry is valid for it. Mandatory.
    // rev177 (rustagent-stage2b): SOUNDNESS R1657 stage 2b — Pass A's `private_uses` gains a `*` marker edge (no `from`) for every glob
    // whose base names no local module (`use dep::*`, `pub use dep::*`), which the re-export table reads to refuse an arm that ends
    // behind it. A rev174 entry lacks the marker, so a warm scan would file an arm naming nothing (the stage-2 reading) — the stale
    // direction is the old behaviour, not silence. Mandatory.
    // rev174 (rustagent-stage2): SOUNDNESS R1657 stage 2 — Pass A's `reexports` gains the one-segment uniform-path edge
    // (`pub use tu as sys;` naming the module's own `mod tu`), and Pass B resolves every path through the crate-wide re-export
    // table (`lang::reexport_lookup`): a rev173 entry replays the re-export spelling (no edge) warm — the stale direction is
    // SILENCE. Mandatory.
    // rev175 (rustagent-r1627): SOUNDNESS R1627 — Pass B files the R1617 chain marker for a call on a name bound by
    // `let e = Dep::new().build();` (the binding keeps the chain's provenance beside the ctor-chain type guess); a rev173/rev174
    // entry replays without it — the stale direction is SILENCE (the value stays typed as the chain's root). Mandatory.
    // rev176 (rustagent-r1692): SOUNDNESS R1692 — Pass B's cached `FnInfo::untyped_methods` gains `INERT_MARK_PREFIX` entries (a
    // method site whose only typing was an `<untyped>` marker that may be inert); a rev173 entry replays the site with no entry,
    // so the R1095 judge never sees it — the stale direction is SILENCE. Mandatory. (rev174 is the stage-2 lane's, rev175 R1627's.)
    // rev173 (rustagent-r1682): SOUNDNESS R1682 — Pass A's `mod_aliases` gains every module's `#[cfg]`-duplicated `use` arm
    // set (private, `pub`, `cfg_if!` arms), and Pass B's `calls` through such a binding name every arm; a rev172 entry replays
    // the last-written-arm edge (or none) warm — the stale direction is SILENCE. Mandatory.
    // rev172 (rustagent-stage1b): SOUNDNESS R1657 stage 1b — Pass B types `self` by the impl's origin-qualified self type
    // (`crate::<mod>::<Name>`), so the cached `calls` of every `self.m()` / `self.f.m()` and the refused field picks change. A
    // rev170/rev171 entry replays the bare-leaf `self` warm (rev171 is held by the R1673 lane). Mandatory.
    // rev170 (rustagent-r1537c): SOUNDNESS R1537 (c) — Pass B's cached `FnInfo` gains `impl_kind`/`impl_trait`/`impl_flags` (which
    // kind of impl block declared the unit) and `Call` gains `cside` (the co-path member a site proves). A rev169 entry carries
    // neither, so a warm scan would leave every inherent/trait pair merged (and a renamed member's callers unproven). Mandatory.
    // rev169 (rustagent-stage1a): SOUNDNESS R1652/R1657 — a bare nominal type name a module declares is qualified at its
    // origin (`lang::anchor_origin`: Pass A `fields`/`rets`, Pass B `vars`), and an ambiguous same-leaf field pick is refused
    // and disclosed (cached `calls`, `unresolved_why`). A rev162 entry carries the bare leaves and replays the pick warm.
    // rev168 (rustagent-floors): SOUNDNESS R1665 — Pass B's cached `FnInfo::untyped_methods` gains `WRAP_PREFIX` entries (a method called on a
    // dependency wrapper field whose written argument is a crate-local type declaring it). A rev167 entry replays the silence warm. Mandatory.
    // rev167 (rustagent-floors): SOUNDNESS R1663 — Pass B's cached `FnInfo::untyped_methods` gains `HOP_GUESS_PREFIX` entries (a guessed chain
    // hop's typed tail) and the judge reads them. A rev165 entry replays the silence warm. Mandatory.
    // rev165 (rustagent-r1661): SOUNDNESS R1661 — Pass B's cached `calls` change: a `crate::`-rooted receiver base forms no
    // dependency provenance marker, so the untyped-receiver floor discloses. A rev163 entry replays the silence warm.
    // rev163 (rustagent-fxg): SOUNDNESS R1658/R1659 — Pass A's decl index files a `withdrawn_retgen_key` marker (in `scan.rs`, from
    // `rets`' withdrawn positions) and Pass B's cached `calls`/`refusals` change (a field accessor over a std handle is typed; a
    // withdrawn twin accessor discloses). A rev162 entry replays the silence warm. Mandatory.
    // rev162 (rustagent-r1648): SOUNDNESS R1648 — Pass A files `impl_retgen_tpos_key` (an accessor's returned parameter
    // counted over TYPE arguments only) and Pass B's cached `calls` change (`self.acc().m()` dispatches over the impl
    // argument's bounds, or types a concrete crate argument). A rev161 entry has no fact and replays the silence warm.
    // rev161 (rustagent-r474): SOUNDNESS R1649 — Pass A's `nonpath_receivers` referent entries gain the impl's trait leaf
    // (a fourth field) and Pass B's typed calls read it. A rev160 entry has no trait and replays the wrong-impl edge warm.
    // rev160 (rustagent-r474): SOUNDNESS R474 — Pass A records a root `#[macro_use] extern crate log` in `macro_twins`
    // (`model::MACRO_USE_LOG_PREFIX`) and Pass B's cached `calls` gain the bare `log::<leaf>` edge. A rev159 entry has no
    // record and replays the silence warm. Mandatory.
    // rev159 (rustagent-r1641): SOUNDNESS R1641/R1643 — Pass A types `self` in a reference-self impl of a local struct
    // (FnInfo vars and the impl-args key change) and Pass B's cached `calls` change (a std-handle accessor return types its
    // receiver). A rev158 entry would replay the untyped reading on a warm scan. Mandatory.
    // rev158 (rustagent-r1630): SOUNDNESS R1630/R1631 — Pass A's cached decls change: `QualIndexes` gained `field_args`,
    // and `rets` gained `deref_param_key` (a `Deref` whose `Target` is the impl's own type parameter). A rev157 entry
    // deserializes `field_args` EMPTY and has no deref-parameter fact, which replays the silence warm. Mandatory.
    // rev157 (rustagent-r1624): SOUNDNESS R1624 — Pass A's cached decls change: `FileDecls` gained `qual` (`QualIndexes`),
    // each struct's four field indexes under its module-qualified path. A rev156 entry deserializes them EMPTY,
    // which leaves a same-leaf twin's `self.f` typed by whichever twin merged last — the fabrication/silence this closes,
    // served warm. Mandatory.
    // rev156 (rustagent-r1623): SOUNDNESS R1623 — Pass B's cached `calls` change: `connect_with` / `connect_lazy` /
    // `connect_lazy_with` are constructor names (`lang::is_ctor`), so `let p = PgPool::connect_lazy(u).unwrap(); p.acquire()`
    // now forms `PgPool::acquire`, and a `parse::<DepType>()` hook edge is asked of the classifier (FromStr); a rev155 entry has no such edge and would replay the silence warm. Mandatory.
    // rev155 (rustagent-recv): SOUNDNESS R1617(4) — Pass B's cached `calls` change: a `<chain>` guessed-owner marker carries
    // the chain's provenance in `Call::prov`; R1609 types a method turbofish's generic return; R1616 adds the typed call for
    // `<dep::T as Trait>::m`. A rev154 entry has none of these, so a warm scan would replay the silences. Mandatory.
    // rev154 (rustagent-seaent): SOUNDNESS R1607 — Pass A's cached decls change again: the `DeriveEntityModel` skeleton now also
    // declares `struct ActiveModel` with `impl ActiveModelTrait` and `impl ModelTrait for Model`. Mandatory.
    // rev153 (rustagent-seaent): SOUNDNESS R1605 — Pass A's cached decls change: a known sea_orm derive now splices its declared
    // skeleton (`struct Entity;` + an empty `impl EntityTrait`), so a rev152 entry lacks the type and its impl. Mandatory.
    // rev152 (rustagent-vein): SOUNDNESS R1587 — Pass B's cached `calls` change: a factory value peeled by `unwrap`/`expect`
    // now carries `<peeled>` provenance and forms a marker; a rev151 entry has none. Mandatory.
    // rev151 (rustagent-vein): SOUNDNESS R1578 round 3 — Pass B's cached `calls` change: an `<untyped>` marker carries the value's
    // full provenance in `Call::prov`; a rev150 entry has none, so a warm scan would type nothing a cold scan types. Mandatory.
    // rev150 (rustagent-r1540): SOUNDNESS R1540 — Pass B's cached `calls` change: a std-typed receiver's method forms the
    // crate impl's `Leaf::m` call, the `<stdrecv>`/`<stdrecvmac>`/`<stdrecvjoin>` markers, and the R1095 floor no longer
    // stands aside for a std factory's `<untyped>` marker. A rev149 entry would replay the silence warm. Mandatory.
    // rev149 (rustagent-ct3): SOUNDNESS R1420(a) — Pass B's cached `FnInfo` gains `self_disp` (the calls a trait default
    // body formed for `self.m()`); a rev148 entry has none, so no default would be instantiated warm. Mandatory.
    // rev148 (rustagent-r1484): SOUNDNESS R1484 — `FileDecls` gains `mod_places` (every `mod` item's placed module paths);
    // a rev147 entry has none and would narrow nothing warm while the cold scan narrows. Mandatory.
    // rev147 (rustagent-r1494): SOUNDNESS R1494 — Pass A files a slice / array / tuple impl's `<genop>` summary under its
    // receiver key and forwards `self.as_bytes().m(w)` in a `String`/`str` impl (cached decls move); Pass B forms the typed
    // call for a str/String view or a string literal receiver and binds the written std-handle self (cached `calls` move).
    // rev146 (rustagent-aliasres): SOUNDNESS R1487 — Pass A's `mod_aliases` gains a reference alias's `REF_ALIAS_SUF` key
    // (a rev145 entry has none, so the pointee would be lost warm); R1488/R1489 — Pass B's cached `calls` change: a
    // by-value parameter and a construction through a seeded MODULE alias's `#[cfg]` arms mark every arm. Mandatory.
    // rev145 (rustagent-alias2): SOUNDNESS R1483 — Pass B's cached `calls` change: a `use m::A1;` binding follows a module's
    // alias, and a block alias naming one declared after it is bound; the merged alias map's chase moves the decl-index
    // digest by itself, but these two do not, so a rev144 entry would replay the silence warm. Mandatory.
    // rev144 (rustagent-clone): SOUNDNESS R1477 — Pass B's cached `calls` change: `x.clone()` on a hand-written `Clone` is
    // edged unless the receiver is proven a shared pointer. SOUNDNESS R1475 — Pass A's `mod_aliases` redirect marker now
    // carries every arm's module path (and `mod_targets` unions a name's `mod` items); a rev143 entry has the own name
    // only, so the arm edges would be lost warm. Mandatory.
    // rev143 (rustagent-cfgalias): SOUNDNESS R1474 — Pass B's cached `calls` change: a `#[cfg]`-duplicated type's arms are
    // each edged at an implicit trait call (`{}`, `==`, `.to_string()`, `for`) and each arm's destructor is marked at a
    // construction, a by-value parameter and a callee's return. A rev142 entry replays the one-arm silence warm. Mandatory.
    // rev142 (rustagent-exactfirst): Track A step 2 — `Call` gains `exact_ty` (the typer's crate-anchored receiver qual at a
    // coercion edge) and `FileDecls` gains `use_bound`; a rev141 entry has neither, so it would refuse warm and pick cold.
    // rev141 (rustagent-r1246): SOUNDNESS R1246/R1253 — `impl_members` gains the OWNER key shape (`model::impl_owner_key`);
    // a rev140 entry has none, so the dispatch and the union would fall back to the leaf tail warm and resolve cold.
    // rev140 (rustagent-ct2): call-target round 2 — the std bound table (`std_bounds.rs`) forms new edges at std entry points
    // (cached `calls`), every std derive now files a `derive_key` (cached `impl_members`), and a generic fn's summary is read
    // off the table (`<genop>` facts). A rev139 entry would serve every silence this closes.
    // rev139 (rustagent-ct1): SOUNDNESS R1429 — an `Option`/`Result`-of-tuple parameter records its dispatch positions
    // (cached `tuple_trait_of`/`calls`/`dispatchesOn` move).
    // rev138 (rustagent-ct1): SOUNDNESS R1426 — a crate-local path value is typed by the `let` route in every position, and
    // R400 — `use super::super::X` resolves against the module it names (cached `calls` move).
    // rev137 (rustagent-0416): Fable REVIEW9 R-b — a key whose call's value escaped is recorded as an `E` site (cached
    // `foreign_dispatch_prov` moves).
    // rev136 (rustagent-0416): Fable REVIEW4 — any callable argument (closure literal or path) in a chain makes its keys non-chain
    // sites (cached `foreign_dispatch_prov` moves).
    // rev135 (rustagent-0416): Fable REVIEW3 C1/N — a key minted after `?`/`.await`, or under a closure that dispatches on its
    // parameter, is recorded as a non-chain site (cached `foreign_dispatch_prov` moves).
    // rev134 (rustagent-0416): SOUNDNESS F3 — `FnInfo` gains `foreign_dispatch_prov` (where each foreign key was minted).
    // rev133 (rustagent-0416): SOUNDNESS R1345 — `FileDecls` gains `glob_impl_foreign` (an impl of a dependency trait named
    // only through that dependency's glob), read by the consumer's tail-keyed implementor index.
    // rev132 (rustagent-0415): SOUNDNESS R1347 — `LocalTrait::assoc_types` gains the reserved `-> Self::<Assoc>` member key,
    // an aliased local-trait bound and a projection receiver now dispatch, and a pub trait's std-supertrait member discloses
    // (cached `assoc_types`, `calls`, `dispatch`, `unresolved_why` move).
    // rev131 (rustagent-0415): SOUNDNESS R1319 (generic-field + glob halves) and R1323 — the enclosing impl's written bound
    // qualifies a generic-FIELD receiver's dispatch, a dependency-glob bound with no spellable key discloses, and a std
    // `Some`/`Ok` payload over a method return is typed as that return's `unwrap()` (cached `foreign_dispatch`,
    // `unresolved_why` and `calls` move).
    // rev130 (rustagent-d): SOUNDNESS R1321 — `rets` gains `field_trait_qual_key` (a trait-object field's written bound), and R1280's ABI arm
    // reads a direct receiver only (cached decls and `unresolved_why` move).
    // rev129 (rustagent-d): SOUNDNESS R1319 — a path call on a dependency trait's member through a generic (`T::m`, `<T as Tr>::m`,
    // `T::assoc()`) records the obligation-1 key and the crate-qualified call (cached `foreign_dispatch`, `calls`).
    // rev128 (rustagent-d): SOUNDNESS R1318 — `self` in a blanket impl over a std-I/O bound, and the UFCS spelling of a driving I/O member
    // on a dispatch-typed argument, mark `dispatch:<Trait>.<member>`; the `<genop>` summary reads the UFCS spelling
    // (cached `unresolved_why`, decls and `calls` move).
    // rev127 (rustagent-d): SOUNDNESS R1320 — `<genop>` entries read off a method NAME carry the parameter's written bounds; a `self`
    // method on a std I/O handle in a local trait's impl forms the handle call (cached decls and `calls` move).
    // rev126 (rustagent-c): SOUNDNESS R1286/R1294/R1295 — the `<genop>` summary covers `dyn`/`Box<dyn>` parameters, the
    // `BufRead`/`Seek` members and `write!`; callers supplying a std I/O handle, a wrapper parameter's handle and a
    // driven `ReadDir`/`lines()` form typed handle calls (cached decls and `calls` move).
    // rev125 (rustagent-c): SOUNDNESS R1286 — a driving std I/O-trait member on a generic/`impl`/`dyn` receiver (and the
    // `write!` writer) marks `dispatch:<Trait>.<member>` (cached `unresolved_why` moves).
    // rev124 (rustagent-b): R1287 (`use super::f` at the root anchors to `crate::f`), R1292 (`*impltrait`, blanket
    // forwarders as non-nominal implementors) move cached decls and `calls`.
    // rev123 (rustagent-b): SOUNDNESS R1279/R1281/R1280 — `rets` gains `<tparams>`/`<ftargs>`/`<projof>` facts; Pass B reads
    // `*impltargs` and a foreign-ABI flag (cached `calls`/`unresolved_why` move).
    // rev122 (rustagent-b): SOUNDNESS R1267 — a receiver typed by a bounded generic NAME dispatches (cached `calls`/`dispatch`).
    // rev121 (rustagent-b): SOUNDNESS R1265 — FnInfo gains `assoc` (an impl member / trait default; bare calls skip it).
    // rev120 (rustagent-a): SOUNDNESS R1245 — Pass A splices the `fn`s an IMPL-ITEM-position local macro expands to (new units).
    // rev119 (rustagent-v075): SOUNDNESS R1207/R1208 — `Call` gains `recv_form`; Pass A files `blanket_ref_trait_key`.
    // rev118 (rustagent-v072): SOUNDNESS R1202 — `Call` gains `dot` (a method-call EXPRESSION, where the autoref probe runs).
    // rev117 (rustagent-v070): SOUNDNESS R1200 — a METHOD-CALL `WITNESS_MARKER` call writes its position `<n>m` (cached `calls`).
    // rev116 (rustagent-v067): SOUNDNESS R1197(b) — Pass A files a crate-local `Result` alias's error type
    // (`model::result_alias_key`), and a declared `Name<T>` return files an alias marker (cached `rets`).
    // rev115 (rustagent-v066): SOUNDNESS R1196 — `FileDecls::rets` gains `ret_err_key`/`impl_err_key` (a declared `Result`
    // return's error type, a cross-file UNION), and a dependency call handed a value whose error type a call return or a
    // binding carries records a `WITNESS_MARKER` call with a `<from>` leaf (cached `rets`, `calls`).
    // rev114 (rustagent-v063): SOUNDNESS R1186 — Pass A files a hand-written `From`/`TryFrom` impl under its SOURCE type
    // (`<fromimpl>`/`<fromsrc>`) and every declared nominal type (`<nominal>`); a dependency call handed such a source
    // records a `WITNESS_MARKER` call with a `<from>` leaf (cached `rets`, `calls`).
    // rev113 (rustagent-v061): SOUNDNESS R1181 — five more `STD_WITNESS_TRAITS` (cached `WITNESS_MARKER` calls).
    // rev112 (rustagent-v061): SOUNDNESS R1182 — macro-made compound-assignment impls are spliced (cached units, `rets`).
    // rev111 (rustagent-v061): SOUNDNESS R1180 — `FnInfo::mbe_op` (a macro-made nominal operator impl's unit, `MBE_OP_ATTR`).
    // rev110 (rustagent-v058): SOUNDNESS R1171 — `FileDecls::impl_members` gains a SIXTH key shape (`model::impl_path_key`:
    // each trait impl block's written self path and members), read by the twin-default rule.
    // rev109 (rustagent-v058): SOUNDNESS R1177 — the compound-assignment operators form operator edges (cached `calls`), and
    // their impls file `impl_rhs_key` / `prim_op_key` and are spliced when macro-made (`rets`, units).
    // rev108 (rustagent-v057): SOUNDNESS R1167 — a generic fn's summary (`<genop>` facts, cached decls) also names its std-trait
    // methods, iteration, element-wise comparisons and forwarding into another local generic; R1168 — Pass A files a local
    // future's `Output` (`<futout>`) and which leaves an `async fn` returns (`<asyncret>`).
    // rev107 (rustagent-r1165): SOUNDNESS R1165 — a dependency call handed a local value with a std-trait impl records a
    // `WITNESS_MARKER` call (cached `calls`).
    // rev106 (rustagent-v055): SOUNDNESS R1164 — an operator whose right operand is a dependency's type asks that dependency
    // for the left operand's foreign `Self` (`OP_RHS_MARKER` calls, cached `calls`).
    // rev105 (rustagent-v054): SOUNDNESS R1161 — a cast left operand types the operator site; R1162 — a hand-written operator impl
    // on `&<primitive>` is keyed `&prim::m` and an unsuffixed literal left operand is typed; R1160 — a glob's
    // prelude-named type is asked for std-named methods too, except on a std-made `String` (cached `calls`, units, `rets`).
    // rev104 (rustagent-v053): SOUNDNESS R1153-R1157 — glob-candidate retyping of bare receiver types and
    // `GLOB_CAND_MARKER` calls, `MODDECL_CFGONLY_KEY`, the bin-target `<lib>::` -> `crate::` rewrite, `let` typing from
    // labelled blocks/loops, textual-scope macro expansion (`SCOPE_MACRO_PREFIX`, item position too), and macro-made
    // primitive operator impls (`FnInfo::mbe_prim_op`, `PRIM_OP_MARKER`, `prim_op_key`), `pub_trait_key` (R1151)
    // — cached `calls`, units, `rets`.
    // rev103 (rustagent-v052, audit): `FnInfo::derive_synth`; synthetic derived units record no Pass A fact; a macro
    // name redefined anywhere (`MACRO_REDEF_PREFIX`) is not expanded (cached `calls`, `macro_twins`, `rets`).
    // rev102 (rustagent-v052): SOUNDNESS R1142-R1146 — a renamed operator trait re-keys `&Type` impls; body-local
    // `type` aliases bind their target; `gen_op_key`/`impl_gen_op_key` join `FileDecls::rets`; local macros are
    // expanded at expression position; macro-made operator impls and derived comparisons are spliced (cached `calls`,
    // `rets` and the unit set). A rev101 entry republishes every silence this closes.
    // rev101 (rustagent-v051, audit round 3): the by-value `&Type` skip is removed (cached `calls`).
    // rev100 (rustagent-v051, audit round 2): a by-value operand keeps its `&Type` edge where the by-value impl is
    // macro-made; tuple-destructured nested parameters and suffixed literal operands are typed (cached `calls`).
    // rev99 (rustagent-v051, audit): nested-fn parameter typing, by-value operands, `PRIM_SHADOW_KEY`, chained
    // `&Type` operator keys — all in the cached `FnInfo`'s `calls` / `FileDecls::rets`; a rev98 entry from b3f93a8
    // republishes the fxg/fxg2/fxchain silences.
    // rev98 (rustagent-v051): SOUNDNESS R1130/R1131/R1136/R1137/R1139/R1140 — `FileDecls::rets` gains
    // `impl_ref_self_key`, `prim_alias_key`, `cmp_field_key`/`cmp_type_key`; operator `&Type` impls are keyed
    // `&Type::m`; a concrete-type `where` predicate no longer types a parameter as generic; and the cached
    // `FnInfo`'s `calls` gain the operator, comparison-payload and extension-method edges. A rev97 entry
    // republishes every silence this closes.
    // rev97 (rustagent-v050): SOUNDNESS R1128's `Rhs` refusal WITHDRAWN and the `nominal_key` fact dropped
    // (cached `FnInfo`'s `calls` and `FileDecls::rets`); a rev96 entry republishes the fx13 silences.
    // rev96 (rustagent-v050): SOUNDNESS R1128 exactness — `FileDecls::rets` gains `nominal_key`, and the
    // operator `Rhs` refusal reads it (cached `FnInfo`'s `calls`); a rev95 entry republishes the fx9 silences.
    // rev95 (rustagent-v050): SOUNDNESS R1134 — block-local const/static operator operands are typed, and an
    // untypeable right operand keeps its edge (cached `FnInfo`'s `calls`); a rev94 entry republishes the
    // 3684f51 regression.
    // rev94 (rustagent-v050): SOUNDNESS R1122/R1123/R1124/R1125/R1127/R1128/R1129 — `FileDecls::rets` gains
    // `ret_shared_key`, `ret_owned_key`/`impl_owned_key`, `param_opaque_key` and `impl_rhs_key`, and the
    // escape walk / released-result rule change the cached `FnInfo`'s `calls`; a rev93 entry republishes
    // every silence this closes.
    // rev93: the MERGE of SOUNDNESS R1111/R201/R209 (branch rustagent-v048, its own rev88 below) with
    // R1120/R200/R1121/R323/R198 (rev88–rev92 below, numbered independently on the other branch). Both
    // sides change the cached `FnInfo`'s `calls` and `FileDecls`, so an entry written by EITHER side alone
    // is stale against the union; one rev above both is the only token neither wrote.
    // rev88 (rustagent-v048): SOUNDNESS R1111 — comparison edges into the element's/key's/component's own
    // `PartialEq`/`PartialOrd`/`Ord`/`Hash`, and R201/R209 drop-glue escape changes, stored IN the cached
    // `FnInfo`'s `calls`; `FileDecls::impl_members` gained a FIFTH key shape (`model::derive_key`).
    // rev92: SOUNDNESS R198 (collect arm) — a closure feeding a short-circuiting `collect` no longer certifies
    // its escape (cached `FnInfo`'s `calls`); a rev91 entry republishes the silence.
    // rev91: SOUNDNESS R198 (fold arm) — an accumulating closure's `?` vetoes its own body route (cached
    // `FnInfo`'s `calls`); a rev90 entry republishes the silence.
    // rev90: SOUNDNESS R1121 — a wrapped by-value parameter (`Option<H>`, tuple, `Vec<H>`, ..) never consumed
    // is charged in the callee (cached `FnInfo`'s `calls`); a rev89 entry republishes the silence.
    // rev89: SOUNDNESS R200 (caller half) / R323 — `rets` gains `ret_value_key`, and the escape walk now
    // charges a tail unit call's arguments and a shadowed let-bound closure; both land in the cached
    // `FnInfo`'s `calls`, so a rev88 entry republishes the silences: the stale direction is SILENCE.
    // rev88: SOUNDNESS R1120 — `rets` gains `ret_borrow_key` (a borrowed return constructs nothing), and a
    // std lock/borrow guard's pointee is now BORROWED in `type_path_b`, which feeds `field_borrows`. A rev87
    // entry lacks both; the stale direction is OVER-REPORT, bumped because `--incremental` promises identity.
    // rev87: SOUNDNESS R297/R195/R300/R829/R1116/R1118 — the drop-glue rules now add `<Type>::<construct>`
    // and `cr::<drop>::Type` markers for an overwritten place, a nested `fn`'s construction, a
    // conditional escape, a partially moved parameter and a dependency-typed release. All stored IN the
    // cached `FnInfo`'s `calls`, so a rev86 entry republishes the silences: the stale direction is SILENCE.
    // rev86: SOUNDNESS R1095 — FnInfo gained `has_self` / `untyped_methods` (the untyped-receiver floor). Mandatory.
    // rev85: SOUNDNESS R1080 residual — block pre-pass / turbofish / slice-union element typing (cached `calls`). Mandatory.
    // rev84: SOUNDNESS R1080 — a pushed value fixes an inferred Vec element (cached `calls`). Mandatory.
    // rev83: SOUNDNESS R1068 — per-block typing of a body struct name declared twice (cached `calls`). Mandatory.
    // rev82: SOUNDNESS R1069 — literal / primitive-row element typing (cached `calls` change). Mandatory.
    // rev81: SOUNDNESS R1070 — a range index is a re-slice, not an element (cached `calls` change). Mandatory.
    // rev80: SOUNDNESS R1056 (residual) — `nonpath_receivers` gains the generic `[_]`/`[_;_]` keys and the
    // colliding impls' tails, and Pass B forms the deref / re-slice calls; R529c (residual) — a body's own
    // contested structs are typed in Pass B (cached `calls` change). Mandatory.
    // rev79: SOUNDNESS R1056 — Pass B types a slice/array/tuple receiver into the crate's own impl for it
    // (cached `calls` change). Mandatory.
    // rev78: SOUNDNESS R1034 (residual) — `FileDecls` gained `nonpath_receivers`; R529c — `block_fields` /
    // `block_field_elem`; R1004 — local macros' inherent impls are spliced. A rev77 entry deserializes the
    // new fields EMPTY and replays the silences warm. Mandatory.
    // rev77: `std::ops::Bound` payloads are typed (field_elem/elem_of record its argument). Mandatory.
    // rev76: an associated fn through its trait no longer names its implementor from its first argument;
    // R1036's guard peel narrowed to std. Pass B `calls` change. Mandatory.
    // rev75: SOUNDNESS R1037 — `FileDecls` gained `trait_assoc_types`; R1036 — Pass B types a deref wrapper's
    // pointee and peels lock guards. Mandatory.
    // rev74: SOUNDNESS R1034 — Pass A keys a non-path impl self type (`&str` → `str`) in `trait_impls` and
    // the units; SOUNDNESS R1038 — Pass B adds a dependency-trait member edge. Mandatory.
    // rev73: SOUNDNESS R1025 (receiver half) — Pass B's `returns` gains an alias's (TYPE, method) facts under
    // its target's leaf, so cached `calls` change. Mandatory.
    // rev72: SOUNDNESS R1004 (cross-file) — Pass A expands an invocation of a macro defined in ANOTHER file;
    // a rev71 entry lacks those units. Mandatory. (The table's digest also joins every file's key.)
    // rev71: SOUNDNESS R1025 — Pass A records GENERIC type aliases for path resolution (`aliases`, `uses`); a
    // rev70 entry lacks them and replays the silence warm. Mandatory. (rev70's R1023 half landed in a
    // later commit than its bump; rev71 also invalidates any rev70 entry written between the two.)
    // rev70: SOUNDNESS R1024 — Pass B seeds `self` in an impl for a std container/`Option`/`Result` with
    // its element (calls change); SOUNDNESS R1023 — element entries may be LAYERED (`Mutex<Option<G>>`).
    // A rev69 entry replays both silences warm. Mandatory.
    // rev69: SOUNDNESS R962/R963/R982 — Pass B's cached `calls` change (a held Result's payload, a struct-
    // pattern binding, a provably-string `let`, a renamed inactive local `use`); a rev68 entry replays the
    // silences warm. Mandatory.
    // rev68: SOUNDNESS R1004 — a file's item-position invocations of its own `macro_rules!` are expanded and
    // the functions they declare spliced in before Pass A; a rev67 entry lacks those units. Mandatory.
    // rev67: `field_elem`/`elem_of`/`static_types`/the element returns now record a std wrapper's
    // CONTAINER argument's element, MARKED (SOUNDNESS R893, `Mutex<Vec<G>>`). A rev66 entry has none — the
    // silence this change closes, served warm.
    // rev66: SOUNDNESS R986 — Pass A records path-redirected modules in `mod_aliases`; a rev65 entry
    // lacks them and replays the silence warm. Mandatory.
    // rev65: SOUNDNESS R960/R982/R985-R989 — Pass A splices `pin_project!` structs and `link!` foreign
    // declarations, records path-redirected module aliases and inactive-`use` fallbacks; Pass B types
    // transparent wrappers and pin projections. A rev64 entry replays the silences warm. Mandatory.
    // rev64: SOUNDNESS R984 — Pass B pushes a trait-path call's edge to the local impl for its argument's
    // type; a rev63 entry replays the dropped edge warm. Mandatory.
    // rev63: SOUNDNESS R979/R980 — Pass A files `impl_retgen_key`/`field_args_key` and a same-module alias's
    // target into `fields`; Pass B types a generic accessor's return and a pinned receiver — a rev62 entry
    // replays both silences warm. Mandatory.
    // rev62: SOUNDNESS R977 — a file or item compiled out of the default build is now walked inside a
    // `lang::CfgOffScope`, so its nested feature-gated `use`s and statements are KEPT; a rev61 entry replays
    // them dropped, and the stale direction is SILENCE. Mandatory.
    // rev61: ⟨0.40⟩ SOUNDNESS R817/R949 — a `bind` whose argument 0 is a provably string-typed runtime value
    // now sets the cached `Call`'s `path_lits_partial` (the Net bind "resolves a name" fact); a rev60 entry
    // replays it unset, and the bind certifies — the stale direction is SILENCE. Mandatory. R946 (the
    // refutable binders type a constructed payload) and R950 (`to_socket_addrs` on an untyped name
    // receiver), stacked on this change, also change Pass B's cached `calls` and ride this token.
    // rev60: SOUNDNESS R894 — Pass B emits a synthetic unit (`FnInfo::extern_decl`) for each `pub`
    // foreign-function declaration; a rev59 entry replays the file without it, and the report without the
    // row its consumers now join on. Mandatory.
    // rev59: SOUNDNESS R898 — Pass A now re-seeds an INLINE module's own path and declarations, so `fields`,
    // `rets` and the rest RECORD the anchored type for a `use self::…`/`use super::…` there instead of the raw
    // relative string; a rev58 entry replays the unanchored string and the silence it caused. Mandatory.
    // R810, R879 and R899 change what Pass B's walk RECORDS in the cached `FnInfo` (`calls`, `str_arg`) too.
    // rev58: the merge of VEIN A (rev56 on its branch) and VEIN E (rev56/rev57 on its branch) — both
    // lanes bumped from rev55 independently, so neither branch's token names the merged content. Mandatory.
    // rev56: VEIN A (R830, R181, R369, R193(a), R862, R863, R633's residual). Pass A's `expand` now keeps
    // a written `crate::` head and anchors a relative path whose head the module declares, and a
    // `self::`/`super::` `use` value is stored crate-rooted — so `fields`, `rets`, `mod_aliases`,
    // `foreign_impls` and the rest hold DIFFERENT strings; a struct's generic parameter now shadows a
    // same-named import in its field types; and Pass B's `calls` changed (anchored paths, glob origins,
    // the unfollowed-alias reading, the cfg-arm parameter union), with the dependency list folded into
    // the Pass B reuse key. A rev55 entry replays, warm, exactly the silences this closes. Mandatory.
    // rev57: VEIN E (SOUNDNESS R732, R754). `extern_fns` now also records an item-level `link!`, and a
    // bare call to a foreign import a BODY declares is recorded under `EXTERN_SENTINEL` — both change
    // what the cached decls and `calls` RECORD, and a rev56 entry replays the silent wrapper. Mandatory.
    // rev56: VEIN E (SOUNDNESS R145). `FileDecls` gained `opaque_include_modules`, `local_globs` and
    // `include_targets`, and a parse now SPLICES a readable `include!` target, which changes what
    // `fninfos` and every decl field RECORD for an including file. A rev55 entry deserializes the new
    // fields EMPTY and replays, warm, the silence this closes. Mandatory.
    // rev55: VEIN B (R193(b), R197, R733, R568, R542, R341, R861, R877, R878). Pass A's `rets` gained FOUR
    // key spaces (`impl_self_ret_key`, `ret_generic_key`, `elem_ret_key`, `impl_elem_ret_key`) and
    // `static_types` an element key per static; `elem_type_b` now records the std wrappers' argument,
    // which changes what `field_elem` RECORDS; and Pass B's `calls` changed (the strict `let` typer, the
    // wrapper accessors, the turbofish, the handle-argument edges). A rev54 entry deserializes every one
    // of those as absent and replays, warm, exactly the silences this closes. Mandatory.
    // rev54: ⟨0.40⟩ (SOUNDNESS R843). `FnInfo` gained `ret_proto` and `FileDecls` gained `ts`, the
    // per-file declared-type surface. A rev53 entry deserializes both as EMPTY, which on a warm run would
    // publish no `returnsProtocol` and a `types` manifest built from nothing — and a manifest that is
    // short is the one silent direction the rung has (a `supers` list read as complete). Mandatory.
    // rev48: a change in WHICH FUNCTIONS `fninfos` CONTAINS (SOUNDNESS R167). `scan_items` and `fn_locs`
    // now skip a fn carrying a `#[test]`-family attribute in the default scan, so a rev47 entry — written
    // by a binary that emitted a `FnInfo` for every bare `#[test] fn` at module scope — replays those
    // harness rows warm, with their `['Env','Fs','Log']` intact. The stale direction here is the
    // OVER-report, not R631's silence, so this bump is not about a cardinal sin; it is mandatory anyway
    // because `--incremental` promises a BYTE-IDENTICAL report and a warm rev47 read would differ from a
    // cold one on exactly the rows this change removes. Same argument as rev46.
    // rev47: an ANALYSIS change that feeds `fninfos`, not a new field (SOUNDNESS R722). `is_type_ident`
    // now admits an ALL-CAPS type name, so a body that constructs `IO`/`UTF8`/`HSTRING` gains a
    // `<Type>::<construct>` marker and a `let x = MARKER` binding gains its receiver typing — both of
    // which are stored IN the cached `FnInfo` (`CallCollector::calls`, and the `Type::method` call the
    // typing produces). A rev46 entry was written by a binary that emitted NEITHER and deserializes
    // without complaint, so a warm rev46 read republishes exactly the silence this row closes — R631's
    // direction, not R718's, which is why the bump is mandatory and not merely a byte-identity chore.
    // rev46: `FileDecls` gained `field_borrows` (SOUNDNESS R718). A rev45 entry deserializes it EMPTY
    // — `#[serde(default)]` — and an absent key reads as OWNED, so a warm scan over a stale cache
    // republishes the pre-fix FABRICATED drop-glue edge rather than losing a charge. That is the
    // over-report direction, not R631's silence, but the entry still has to be invalidated: the
    // `--incremental` contract is a BYTE-IDENTICAL report, and a warm rev45 read would differ from a
    // cold one on exactly the rows this row fixes.
    // rev45: an ANALYSIS change that feeds `fninfos`, not a field (SOUNDNESS R709). The escape model's
    // UNCONDITIONAL routes — a `mem::forget`/`ManuallyDrop::new` operand, an inline closure body, a
    // field/index/deref store — are now judged against the `?`s that precede them instead of being
    // re-united whole after R173's positional filter, so a body whose route lies AFTER an early exit
    // gains a `<Type>::<construct>` marker and with it a `<Type>::drop` call edge. That marker is a
    // `Call` in `CallCollector::calls`, which is stored IN the cached `FnInfo` — a rev44 entry was
    // written by a binary that emitted none of them and deserializes without complaint, so a warm scan
    // republishes R680's purity claim (`deny Fs <qual>::` exit 0 over a body that really drops one `H`
    // on its Err path). THE STALE DIRECTION IS SILENCE, the cardinal one, which is [[R631]]'s rule and
    // why this bump is part of the fix rather than housekeeping.
    // rev44: an ANALYSIS change that feeds `fninfos`, not a field (SOUNDNESS R693). Two widenings in
    // `visit_expr_path`: a trait-member fn-reference now mints its `{owner}#{qual}::{method}` key when
    // this crate's own `foreign_impls` witnesses the member (not only when the SIGNATURE bounds the
    // trait leaf), and the trait path is read as EVERY segment but the last rather than `segs[-2]`, so
    // `for_each(dep::Sink::emit)` forms the same key `for_each(Sink::emit)` already did. Both land in
    // `CallCollector::foreign_dispatch_sites`, which is stored IN the cached `FnInfo` — a rev43 entry was
    // written by a binary that minted neither, so the consumer hedge that reads `foreign_dispatch` cannot
    // fire and the warm scan republishes R690's silent purity claim. The stale direction is SILENCE, i.e.
    // the cardinal one, which is why this bump is part of the fix and not housekeeping.
    // rev43: `FileDecls::impl_members` gained its FOURTH key shape (SOUNDNESS R652 —
    // `<tr>\u{1f}<ty>\u{1f}!`, "the `impl <tr> for <ty>` block wrote a CRATE-LOCAL trait path"). The
    // FIELD is unchanged, its CONTENT is wider — the rev31/rev37 shape. A rev42 entry was written by a
    // binary that recorded no `!` keys at all, so every implementor in it reads as UNCONFIRMED and the
    // interface-union publishes NOTHING for a trait whose implementors are real. The stale direction is
    // therefore OVER-DISCLOSURE (a chained consumer charges `Unknown` on a dispatch that is answered),
    // not silence — but a warm scan that publishes a different document from a cold one on the same tree
    // is its own defect, exactly as rev41 says, and the rev is what stops it.
    // rev42: an ANALYSIS change that feeds `fninfos`, not a field (SOUNDNESS R569, whose fix landed in
    // `cf8782d` WITHOUT this bump — filed as R652). An unannotated `let` bound to a REFERENCE now types
    // its binding from `resolve_recv_type` (collector.rs, the `Expr::Reference` arm), so `let child =
    // &mut self.0; child.kill()` records a `Type::method` call it previously dropped. That write lands in
    // `CallCollector::vars`, which decides Pass B's `calls` list, and `calls` is stored IN the cached
    // `FnInfo` — so a rev41 entry was written by a binary that resolved none of those receivers, and it
    // deserializes without complaint. THE STALE DIRECTION IS SILENCE, NOT FABRICATION: a warm re-scan
    // replays exactly the pre-fix answer — cc's `KillOnDrop::drop` spawning no process, sqlx-core's
    // `Read::poll` reading no socket, postgres' `Client::is_valid` invisible to `deny Db` — i.e. a fix
    // that is correct but NOT REACHED, byte-identical from the outside to a fix that does not work.
    // Same shape as rev24/rev19 (an analysis change, not a field) and rev10, and neither `content_hash`
    // nor `decl_index_hash` can save it: the fix changes no file's bytes and no file's DECLS, only how an
    // unchanged body's receivers resolve, so a stale entry agrees with itself on both digests.
    // rev41: `FileDecls` gained `impl_members` (SOUNDNESS R598 — WHICH members an `impl Trait for Ty`
    // block declares, the fact `trait_impls` throws away). A rev40 entry has none, so it deserializes
    // EMPTY = "no evidence about this file's impl blocks", and the interface-union goes back to charging
    // an inherent `impl Ty { fn m }`'s effects to `Trait::m`. Unlike every rev below it the stale
    // direction here is a FABRICATION rather than a silence — but a warm scan that publishes a different
    // document from a cold one on the same tree is its own defect, and the rev is what stops it.
    // rev40: `FileDecls` gained `written_trait_quals` (SOUNDNESS R577 — the crate-qualified spelling a
    // FIELD / RETURN / CLOSURE-PARAM declaration wrote, which the leaf-keyed indexes throw away). A rev39
    // entry has none, so it deserializes EMPTY — i.e. "this file qualifies no trait", which is exactly
    // the silent-purity the field exists to close, served from a warm cache and invisible.
    // rev39: `FileDecls` gained `dyn_trait_fields` (SOUNDNESS R562 — whether a dispatch-typed FIELD was
    // spelled `dyn`, which is what the imported-trait CHA erasure carve-out must ask). A rev38 entry has
    // no such field, so `#[serde(default)]` reads an EMPTY map: "no field in this file is erased", for a
    // file whose `Box<dyn dep::Handler>` field is — and `self.inner.roll()` then reads `inferred: []`
    // exactly as it did pre-fix. Same trap as rev38/rev35/rev34/rev25.
    // rev38: `FileDecls` gained `static_types` (SOUNDNESS R557 — the declared type of every module-level
    // `static`/`const`, so one used as a METHOD RECEIVER resolves). A rev37 entry has no such field, so
    // `#[serde(default)]` reads an EMPTY map: "this file declares no typed static", for a file that does
    // — and `C1.fetch()` then falls back to the unit-struct fallback and vanishes from `functions[]`
    // exactly as it did pre-fix. Same trap as rev35/rev34/rev33/rev25: a fix served from a stale cache is
    // indistinguishable, from the outside, from a fix that does not work.
    // rev37: `extern_fns` now also carries the `extern "C" { fn … }` names declared INSIDE A BLOCK
    // (SOUNDNESS R529b). The FIELD is unchanged, its CONTENT is wider — which is precisely the rev31
    // shape ("a change to what an EXISTING field RECORDS"), and a rev36 entry replays the narrower set,
    // i.e. the silent-pure FFI call the row closes.
    // rev36: `FileDecls` gained `nested_impl_members` + `nested_impl_foreign` (SOUNDNESS R529 — the trait
    // impls written inside a BLOCK, which no other Pass A walk reaches). A rev35 entry has neither, so
    // `#[serde(default)]` reads both EMPTY — and an empty hedge set is byte-for-byte the pre-fix report:
    // the dispatch resolves to whatever visible implementor there is and certifies purity. Same trap as
    // rev35/rev34/rev33/rev25, and the reason this rev exists rather than riding the version alone.
    // rev32: the SAME class as rev31, three indexes wider (SOUNDNESS R478/R479/R482). `field_elem_trait`
    // now carries the `\u{1f}gf\u{1f}…` pending key space too (the ELEMENT half of the impl-bound join);
    // `trait_fields` gains a general `Fields::Unnamed` arm, so a tuple position records dispatch leaves a
    // rev31 binary never wrote; and `field_elem` no longer records an entry that is the struct's own
    // generic PARAMETER name. All four are per-file Pass A outputs and all four are what a warm entry
    // replays, so a rev31 entry re-serves precisely the silences these rows close. Reproduced, not
    // argued — see the rev31 note for the shape of that reproduction.
    // rev31: a change to what an EXISTING field RECORDS (SOUNDNESS R476) — `trait_fields` now carries
    // two RESERVED key spaces (`\u{1f}ib\u{1f}…`, `\u{1f}gf\u{1f}…`) whose crate-wide join supplies the
    // dispatch leaves for a generic FIELD bounded on an `impl` block, and the join REMOVES the
    // shadowing `fields` entry for exactly those fields. Both are per-file Pass A outputs, so a rev30
    // entry was written by a binary that recorded neither: a warm re-scan reads "this struct has no
    // dispatch-typed field" for one that has a bounded generic, and replays precisely the silent
    // under-report the row closes. Unlike rev30 this one has an EXECUTED reproduction rather than an
    // argument: on a 4-file fixture (struct in `ty.rs`, `impl<B: Backend>` in `imp.rs`), a PRE binary's
    // `--incremental` run writes the cache, and a binary carrying THIS FIX BUT NOT THIS BUMP then reads
    // it warm and reports 3 rows — `XTerm::dims`, `BoxTerm::dims`, `Pair::second_dims` and
    // `Pair::first_shout` ABSENT, exactly the pre-fix answer — while its own cold scan reports 7. With
    // the bump the entry is discarded and the warm run reproduces the cold one byte for byte.
    // rev30: the ADMITTED FILE SET changed (SOUNDNESS R459 — a `#[cfg(test)]` file module is excluded
    // whatever its filename). This is upstream of everything the cache stores: `decl_index_hash` is
    // computed FROM the decls of the admitted set, so a warm rev29 cache plus a rev30 walk is two
    // binaries disagreeing about which files exist. I could not construct a concrete stale READ — an
    // excluded file's entry is simply never looked up, and a newly admitted one has no entry — so this
    // bump is not backed by a reproduction, and it is taken anyway: this file's own rule is that a
    // change in what FEEDS the cached representation needs a bump exactly as much as a field addition,
    // and "I could not build the bad case" is the sentence this register keeps finding on the wrong
    // side of a silent under-report.
    // rev29: `elem_type` gained the MAP arm (SOUNDNESS R454 — a map's concrete VALUE is its element).
    // It runs in Pass A and its answer is STORED, in `FileDecls::field_elem`, so a rev28 entry holds a
    // `field_elem` with no map rows — the silent purity claim this rev exists to remove, served warm.
    // `decl_index_hash` cannot save it (computed FROM the cached decls, so a stale entry agrees with
    // itself) and neither does the embedded package version, which did not move for this change.
    // MEASURED rather than reasoned: pre-fix binary writes the cache, post-fix binary reads it, and
    // `Reg::map_index` over a `HashMap<String, G>` stays ABSENT — while the same tree scanned COLD
    // charges `['Exec']`. The FIFTH rev for this identical reason; see rev28/rev27/rev26/rev25.
    // rev28: `FileDecls` gained `macro_hidden_types` + `macro_hidden_fns` (SOUNDNESS R452 — the types
    // declared inside a module whose items an unexpanded macro hid, and the `fn` names that text
    // mentions). A rev27 entry has none and deserializes EMPTY, which
    // is exactly the silent purity claim the field closes, replayed from a warm cache; and
    // `decl_index_hash` cannot save it, because that digest is computed FROM the cached decls, so a
    // stale entry agrees with itself. The fourth rev for that identical reason — see rev27/rev26/rev25.
    // rev27: `FileDecls::rets` gained the IMPL-QUALIFIED return keys (SOUNDNESS R451, `impl_ret_key`).
    // A rev26 entry holds a `rets` map recorded by a binary that never wrote one, and `decl_index_hash`
    // cannot save it: that digest is computed FROM the cached decls, so a stale entry agrees with itself
    // and the merged index simply comes out without the keys. The reader then finds nothing for every
    // `base::leaf`, the chain walk stays as it was, and the fabrication this rev exists to remove is
    // replayed from a warm cache — a fix that is correct but NOT REACHED, byte-identical from the
    // outside to a fix that does not work. The third rev for that exact reason; see rev26 and rev25.
    // rev26: `Call` gained `entropy_arg` — an argument names the OS entropy source (SOUNDNESS R334). A
    // rev25 entry has no such field and deserializes to `false`, i.e. "no argument hands over the OS
    // RNG", which is precisely the silent purity claim this rev exists to remove, replayed from a warm
    // cache. This is the SECOND field added to `Call` in one session and the second rev for the same
    // reason; the reason is worth stating once more because it is the cheap half of a lesson whose
    // expensive half was learned three separate times this week: a fix that is correct but not REACHED
    // is byte-identical, from the outside, to a fix that does not work.
    // rev35: `FileDecls` gained `trait_quals` and `FnInfo` gained `foreign_dispatch` (SOUNDNESS R503 +
    // R504 — the WIRE spelling of a dispatched abstraction, and the middle-package dispatch site). A
    // rev34 entry has neither, so `#[serde(default)]` reads both EMPTY: every local interface-union
    // entry falls back to the leaf key §4 ⟨0.39⟩ forbids, and a package dispatching over its OWN
    // dependency's trait publishes no `dispatchesOn` at all — which is byte-for-byte the pre-fix report
    // in both cases. Same trap as rev34/rev33/rev25: a fix served from a stale cache is
    // indistinguishable, from the outside, from a fix that does not work.
    // rev34: `FileDecls` gained `foreign_impls` (SPEC §4 ⟨0.39⟩ obligation 2 — the abstractions a file
    // implements that it does NOT own). A rev33 entry has no such field, so `#[serde(default)]` reads an
    // EMPTY map and the crate publishes NO foreign interface-union entry — which is byte-for-byte the
    // pre-rung report, i.e. the warm cache serves exactly the silent purity claim ⟨0.39⟩ exists to close
    // and does so INVISIBLY (a missing entry and a crate with no foreign impl are the same bytes). Same
    // trap as rev25/rev33: a fix that is correct but served from a stale cache is indistinguishable, from
    // the outside, from a fix that does not work.
    // rev33: FnInfo gained `unresolved_why` (SOUNDNESS R485 — the SPEC §4 reason behind the `unresolved`
    // bool, recorded per write site). A rev32 entry has no such field, so `#[serde(default)]` reads an
    // EMPTY vec, and `scan.rs`'s fail-closed fallback then republishes the pre-fix `callback:unresolved
    // call` for a dispatch or ambiguity hole — i.e. the warm cache serves exactly the wrong reason class
    // this rev exists to correct, and it does so INVISIBLY: the effect set is `['Unknown']` on both sides,
    // so nothing but the reason string distinguishes a stale entry from a fixed one. Same shape as rev10,
    // and the same trap as rev25 — a fix that is correct but served from a stale cache is byte-identical,
    // from the outside, to a fix that does not work.
    // rev25: `Call` gained `argc`, the arity written at the call site (SOUNDNESS R330). A rev24 entry
    // has no such field and deserializes to 0 — the "NOT RECORDED" sentinel — so every cached call in
    // the password-hash family would keep the fabricated `Rand` this rev exists to remove, served from a
    // warm cache and looking exactly like a fix that does not work. The direction is the safe one, which
    // is why it needs the bump rather than being caught: a stale entry here degrades SILENTLY into the
    // old answer, and the previous evening produced three separate cases of correct code on a path the
    // failing case never takes. Discard rev24 wholesale rather than trust the default.
    // rev24: an ANALYSIS change that feeds `fninfos`, not a field (SOUNDNESS R271). The expression
    // WRAPPED around a callable is now peeled by one shared authority, so `v.retain(match 0 { _ =>
    // local_eff })` and `let g = unsafe { fptr }; g(..)` reach the callee instead of dropping it, and a
    // fan-out `let g = if c { a } else { b }` records BOTH targets. A rev23 entry was written by a
    // binary that did none of that, and it deserializes without complaint — so a warm re-scan replays,
    // invisibly, the silent under-report this closes: `getrandom` `fill_inner` calling a `transmute`d
    // syscall pointer, `trybuild` `run::Test::check` spawning `cargo` and writing files, both read as
    // performing nothing. Same shape as rev19 and rev20 — a change in the ANALYSIS that produces the
    // cached `FnInfo`s needs a bump exactly as much as a change in the cached FIELDS.
    // rev23: a change to what an EXISTING field RECORDS (R238) — `trait_fields` now also carries the
    // synthetic `"Fn"` leaf for a struct/tuple field whose declared type is an INVOKABLE callback but
    // carries no trait in its syntax (`cb: fn(&i32) -> bool`, a callable type ALIAS, `Option<fn(..)>`).
    // A rev22 entry was written by a binary that recorded NONE of those, so serde reads it without
    // complaint and yields "this type has no callable field" for a type that does — and the consequence
    // is exactly the silent under-report the entry closes, served warm and invisible: `v.retain(h.cb)`
    // hands a caller-supplied body to an invoking adapter and the enclosing fn is ABSENT from
    // `functions[]`. Same shape as rev20, rev16 and rev13 — a field ADDITION is not the only thing that
    // needs a bump, a change in what an existing field records does too.
    // rev22: FileDecls gained `macro_twins` (R208 — the `macro_rules!` names one file defines twice with
    // different templates). A rev21 entry has none, so it deserializes EMPTY: "this file twins no macro",
    // for a file that does — and the consequence is the order-dependent silence the field exists to
    // disclose, served warm and invisible. Same shape as rev17.
    // rev21: `rets` gained the `<amb>` CANDIDATE entries (R182/R196 — which types the ambiguity rule
    // withdrew from a colliding fn leaf, so the drop route can disclose instead of certifying the
    // caller pure). A rev20 entry has none, so a warm re-scan would find the withdrawal but not the
    // candidates and emit NO disclosure — i.e. exactly the silence the entries exist to close, served
    // warm and invisible. Same shape as rev17.
    // rev20: a change to what an EXISTING field RECORDS (R188) — `rets` no longer files a unit
    // return under the fn's own LEAF but under `<unit><leaf>`, so a rev19 entry deserializes into a
    // map whose typed leaf was withdrawn by its unit twin, and the warm cache replays `let c =
    // net::connect(a); c.send(b)` with no receiver type at all. Same shape as rev16: a field
    // addition is not the only thing that needs a bump.
    // rev19: an ANALYSIS change that feeds `fninfos`, not a field (R187) — a `?` inside a loop now
    // vetoes what that loop body builds, so a rev18 entry replays, warm, a body that reads as pure
    // while its guard demonstrably drops. serde would read that entry without complaint; the token is
    // the only thing that stops it. Same shape as rev16.
    // rev53: `FileDecls` gained `trait_assoc` (R776 — a trait's ASSOCIATED fns) and `nonnominal_impls`
    // (R828 — a non-nominal implementor's unit), `nested_impl_members`/`nested_impl_foreign` now also
    // record macro-generated and derived implementors (R828), `trait_impls`/`impl_members` key a renamed
    // trait import under the trait's real leaf (R828), and Pass B's `calls` records new dispatch edges
    // for trait-member PATH calls and default-body `self.m()` (R570, R576(a), R629, R743). A rev52 entry
    // deserializes the new fields EMPTY and replays the old `calls`, so a warm cache would serve exactly
    // the silences those rows close. Same shape as rev52.
    // rev52: SOUNDNESS R856/R857 changed what Pass B's `calls` RECORDS — a method on a dependency VALUE
    // (`dep::SHARED.ping()`, `n.parent.visit()` with `n: &dep::Node`, `let s = &dep::SHARED; s.ping()`)
    // now emits a `<untyped>` marker, and a qualified unit-struct literal (`m::Unit.go()`) now types.
    // `calls` is stored IN the cached `FnInfo`, so a rev51 entry replays the marker-less list warm and
    // the caller reads ABSENT again — the exact silence the change closes. The bump is mandatory.
    // rev51: SOUNDNESS R718's OWNED-WITH-A-BORROW half changed what `field_borrows` RECORDS — one bool
    // from the whole declared type became a `FieldBorrow` per index, read off each index's own walk. A
    // rev50 entry holds the bool, which does not deserialize as the new shape; and even if it did, it
    // carries the whole-type answer that read `HashMap<&str, Guard>` / `TempFile<&Path>` as BORROWED,
    // so a warm read would replay the withdrawn drop — the SILENCE direction. The bump is mandatory.
    // rev50: SOUNDNESS R751 changed what an EXISTING field RECORDS. Pass A resolves TYPE paths through
    // `expand`, which now turns a `self::`/`super::`-rooted path into a crate-root-ABSOLUTE one instead of
    // collapsing it — so `fields`, `rets`, `field_elem` and the rest hold DIFFERENT strings for every
    // relative path in the file. A rev49 entry was written by a binary that collapsed them, so a warm
    // cache serves the pre-fix answer: the module context absent, the path matching no definition, and
    // the caller ABSENT from `functions[]` over a call that really performs the effect. Same shape as
    // rev16 — a change in what a field records needs a bump exactly as a field addition does.
    // rev49: FileDecls gained `root_decls` (R186 — the crate ROOT's own declared item names). A rev48
    // entry has none, so it deserializes EMPTY: "the crate root declares nothing" — and an empty set is
    // exactly what makes `expand`'s glob branch attribute `crate::stream::Stream` to a prelude again. A
    // warm cache would therefore serve the pre-fix SILENCE (caller absent from `functions[]`, `deny Fs`
    // exit 0 over a real read) for every unchanged file, which is the same shape as rev17, rev15, rev14,
    // rev12 and rev9.
    // rev18: `Reexport` gained `cfg_gated` (R176 — whether a `pub use` is one arm of a `#[cfg]` split).
    // A pre-rev18 entry has no such field, so `#[serde(default)]` reads FALSE — "this re-export is
    // unconditional" — which is precisely the input that makes explicit-beats-glob silence the other
    // platform's arm. Same shape as every bump below.
    //
    // AND THE STRING SAID `rev16` WHILE THE LADDER BELOW DOCUMENTED `rev17`. The R161 bump was written
    // in the comment and never applied to the format string, so a rev16 entry and a "rev17" entry share
    // one key. `CARGO_PKG_VERSION` is also in the key, so entries only ever collided BETWEEN TWO BUILDS
    // OF THE SAME VERSION — which is exactly what an A/B of a fix against its own pre-image is. Fixed by
    // moving straight to rev18 rather than reusing rev17, so no key is ever served two meanings.
    // rev17: FileDecls gained `callable_aliases` (R161 — the `type NAME = <callable>` alias leaves). A
    // rev16 entry has none, so it deserializes EMPTY: "this file declares no callable type alias", for a
    // file that does — and the consequence is exactly the silent under-report the field closes, served
    // warm and invisible. Same shape as rev15, rev14, rev13, rev12 and rev9.
    // rev16: R123 changed what an EXISTING field RECORDS — `uses` and `root_reexports` no longer collect
    // a `#[cfg(test)]`-gated `use`. A rev15 entry was written by a binary that DID collect them, so a warm
    // cache serves the mock-resolved answer for the very file the fix is about: `run` ABSENT over a call
    // that really spawns a process. Same shape as rev13 — a field addition is not the only thing that
    // needs a bump, a change in what a field records does too.
    // rev15: FileDecls gained `macro_modules` (R128 — the module quals whose item list carries an
    // unexpanded item-position macro invocation). A rev14 entry has none, so it deserializes EMPTY:
    // "every module in this file was read in full", for files where a `cfg_rt!`/`include!`/`foo!()`
    // hid a `pub fn` or a `pub(crate) use`. That is exactly the silent under-report the field closes,
    // served warm and invisible — the same shape as rev14, rev13, rev12 and rev9.
    // rev14: FileDecls gained `callable_statics` (R101 — the `static`/`const` items holding an invokable
    // callback). A rev13 entry has none, so it deserializes EMPTY: "this file declares no externally
    // installable callback slot", for a file that does — and the consequence is precisely the silent
    // under-report the field closes, served warm and invisible. Same shape as rev12 and rev9, and the
    // reason a `#[serde(default)]` field addition is never cache-neutral in this scanner.
    // rev13: `mod_aliases` gained a NEW KIND OF ENTRY — a submodule's external GLOB re-export, keyed
    // `<module>::*glob` (R99 shape 1). The FIELD is unchanged, so serde reads a rev12 entry without
    // complaint and simply yields a map with no glob in it: "this module re-exports nothing by glob",
    // for a module that does. That is the same warm-cache-served silent under-report rev12 was bumped
    // for, and a field addition is not the only thing that causes it — a change in what an EXISTING
    // field records does too. (The Pass A re-expansion added in the same change needs no bump: the
    // cached `FileDecls` are the PRE-expansion ones by construction, and the expansion is redone from
    // the merged index on every run.)
    // rev12: FileDecls gained `mod_aliases` (R99 — the module-qualified external alias map). A rev11
    // entry has none, so it deserializes EMPTY: "this file gives no std/dependency item a second
    // spelling", which is exactly the silent under-report the field closes, served warm and invisible.
    // rev10: FnInfo gained `dispatch` (⟨peek-scope-attribution⟩ — the peek out-of-scope scope-matching
    // fix). A rev9 entry deserializes it as an empty Vec, i.e. "this fn dispatches on no local trait" —
    // which for a warm-cached fn that genuinely does dispatch is exactly the silent under-report this
    // field exists to close: a peeked finding reachable ONLY through that fn's dispatch would stay
    // invisible to scope-matching on an incremental re-scan even though a from-scratch scan catches it.
    // rev9: FileDecls gained `reexports` (the SUBMODULE-level `pub use` edges). A rev8 entry has none, so
    // it deserializes as an EMPTY vec — i.e. "this file re-exports nothing", which is precisely the
    // silent under-report the field exists to close, served from a warm cache and invisible.
    // rev8: FileCache gained `aborted` (the contained-parser-abort disclosure). A rev7 entry has no
    // such field, so it deserializes as None — i.e. "this file was analysed and has no functions",
    // which for an entry written by the aborting run is exactly the false all-clear rev8 exists to
    // stop. Discard those wholesale rather than trust the default.
    // rev7: FnInfo gained `ret_bound_type` (⟨typeSurface.returns⟩). A rev6 entry deserializes it as
    // None, which would silently publish an EMPTY type surface off a warm cache.
    format!("scan-{}/rev260/tests={}", env!("CARGO_PKG_VERSION"), include_tests)
}

/// A stable 64-bit FNV-1a content hash, hex — no extra dependency, deterministic across runs and hosts
/// (unlike `DefaultHasher`, which is randomized). Used for both file content and the canonical merged
/// decl-index digest, so the cache key never depends on process-random state.
pub(crate) fn fnv1a(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// One source file's Pass A contribution, in ISOLATION (collected against fresh per-file maps), so it
/// can be cached by content hash and re-merged into the crate-wide index without re-parsing. Every map
/// here is exactly what `collect_decls` would have written for this one file's items. The merge
/// (`merge_decls`) replays the original accumulation semantics in WALK ORDER, so the assembled crate
/// index is byte-identical to the sequential pass — this equivalence is the cache's correctness linchpin.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct FileDecls {
    pub(crate) fields: FieldIndex,
    /// SOUNDNESS R1624 — this file's structs' field indexes keyed by MODULE-QUALIFIED path. See `QualIndexes`.
    #[serde(default)]
    pub(crate) qual: QualIndexes,
    /// SOUNDNESS R718 — `fields`' OWNERSHIP twin, keyed IDENTICALLY (struct leaf -> field name, or the
    /// tuple POSITION's string form) and carrying, per declaration, whether the field's written type
    /// BORROWS (`&T`, `&mut T`, `Option<&mut T>`, `*const T`, `&[T]`). `type_path` peels references on
    /// the way into `fields`, so `g: &'a mut G` arrives there as the bare owned leaf `G` and the R49
    /// transitive drop-owner closure fabricated `G::drop` at every construction of the borrowing
    /// struct. The fact cannot be recovered downstream — only the declaration has the `&` — so it is
    /// recorded HERE, beside the entry it qualifies, and read by nothing else.
    ///
    /// A NEGATIVE index would have been cheaper and is wrong: a leaf collision (R213) where one twin
    /// OWNS the field and the other BORROWS it must keep the charge, and a union of "borrowed" keys
    /// would drop it. Both polarities are recorded so `merge_decls` can let OWNED win.
    #[serde(default)]
    pub(crate) field_borrows: HashMap<String, HashMap<String, crate::model::FieldBorrow>>,
    pub(crate) field_elem: FieldElemIndex,
    /// SOUNDNESS R529c — `fields`/`field_elem` for the structs this file declares INSIDE A BLOCK
    /// (`lang::collect_block_local_structs`). NOT merged into `fields` per file: `fields` is keyed by type
    /// LEAF crate-wide, so a body-local `H` would retype every module-level `H` receiver. Scan joins them
    /// after the whole crate is merged, and only for a leaf nothing else declares (`join_block_local_fields`).
    #[serde(default)]
    pub(crate) block_fields: FieldIndex,
    #[serde(default)]
    pub(crate) block_field_elem: FieldElemIndex,
    /// `Type -> { field -> element dispatch leaves }` for a COLLECTION-OF-TRAIT-OBJECTS field (R37 field form).
    #[serde(default)]
    pub(crate) field_elem_trait: FieldElemTraitIndex,
    /// `leaf -> Some(ty)` or `None` (this file alone already saw conflicting return types for the leaf).
    pub(crate) rets: HashMap<String, Option<String>>,
    pub(crate) enum_tmp: HashMap<String, Option<String>>,
    /// `variant leaf -> Some(dispatch trait leaves)` or `None` (ambiguous) for a single-field DISPATCH-typed
    /// tuple-variant payload (R77) — the `enum_tmp` counterpart for a `dyn`/`impl`/bounded-generic payload,
    /// which `type_path` can't name so `enum_tmp` never records it at all.
    #[serde(default)]
    pub(crate) enum_variant_traits: HashMap<String, Option<Vec<String>>>,
    pub(crate) trait_impls: TraitImplIndex,
    /// `trait leaf -> (decl count in this file, declared method names)` — `LocalTrait` flattened for serde.
    pub(crate) trait_decls: HashMap<String, (usize, Vec<String>, Vec<String>)>,
    /// R776 — `LocalTrait::assoc`, flattened beside `trait_decls` (trait leaf -> associated fn names).
    /// A separate map rather than a fourth tuple slot so the existing triple keeps its shape.
    #[serde(default)]
    pub(crate) trait_assoc: HashMap<String, Vec<String>>,
    /// SOUNDNESS R1957/R1958 (round 2) — `LocalTrait::super_paths`, flattened (trait leaf -> (supertrait leaf, written path)).
    #[serde(default)]
    pub(crate) trait_super_paths: HashMap<String, Vec<(String, String)>>,
    /// SOUNDNESS R1957/R1958 (round 3) — `LocalTrait::decl_quals`, flattened.
    #[serde(default)]
    pub(crate) trait_decl_quals: HashMap<String, Vec<String>>,
    /// SOUNDNESS R1037 — `LocalTrait::assoc_types`, flattened: trait leaf -> assoc type -> bound leaves.
    #[serde(default)]
    pub(crate) trait_assoc_types: HashMap<String, std::collections::BTreeMap<String, Vec<String>>>,
    pub(crate) trait_fields: TraitFieldIndex,
    /// SOUNDNESS R562 — the `dyn`-ONLY twin of `trait_fields`, keyed identically (struct leaf ->
    /// field name -> trait leaves). `trait_fields` collapses `dyn T`, `impl T` and `T: Bound`; the
    /// imported-trait CHA erasure carve-out is the one consumer that must tell them apart, and it must
    /// ask PER RECEIVER — a crate-wide union would let one struct's `dyn Serializer` field license CHA
    /// on every unrelated `T: Serializer` receiver in the crate (R4's measured flood).
    #[serde(default)]
    pub(crate) dyn_trait_fields: TraitFieldIndex,
    /// names aliased to a non-nominal type (`type Inner = [u8; N]`) — resolution skips local `Inner::assoc`.
    pub(crate) prim_aliases: Vec<String>,
    /// fn names declared in an `extern` block — a call to one is an FFI boundary → DISCLOSE Unknown.
    pub(crate) extern_fns: Vec<String>,
    /// local type leaves with a local `impl Drop` — a fn binding such a value inherits the drop body.
    pub(crate) drop_types: Vec<String>,
    /// local type leaf -> Deref Target leaf (`impl Deref for T { type Target = U }`) — `t.method()`
    /// auto-derefs to `U::method` when T declares no `method`.
    #[serde(default)]
    pub(crate) deref_target: HashMap<String, String>,
    /// LAZY/deferred static NAMES in this file (`Lazy`/`LazyLock`/`LazyCell`, `lazy_static!`,
    /// `thread_local!`) — a fn naming one of these FORCES its deferred init unit (`<lazy>::NAME`).
    #[serde(default)]
    pub(crate) lazy_statics: Vec<String>,
    /// R101 — `static`/`const` NAMES in this file whose declared type holds an INVOKABLE callback inside a
    /// container/cell (`static CB: OnceLock<Box<dyn Fn()>>`). Unwrapping one binds a name whose `f()` calls
    /// a body this scan cannot see, so the binder must hedge `Unknown` instead of dropping it silently.
    #[serde(default)]
    pub(crate) callable_statics: Vec<String>,
    /// SOUNDNESS R557 — `static`/`const` NAME → its DECLARED type path, for this file. `None` is a
    /// REFUSED name: either two declarations of the leaf disagreed, or the type is one `type_path`
    /// declines to name (a trait object, a generic cell). See `decls::collect_static_types`.
    #[serde(default)]
    pub(crate) static_types: HashMap<String, Option<String>>,
    /// R161 — type-alias NAMES in this file whose RHS is an INVOKABLE callback (`type AutoExtension =
    /// fn(Connection) -> Result<()>`, `type Cb = Box<dyn Fn()>`). A parameter/annotation of such a name
    /// is a callback boundary, and nothing resolved the alias, so it read silently pure.
    #[serde(default)]
    pub(crate) callable_aliases: Vec<String>,
    /// CONST/STATIC string NAMES → their LITERAL value in this file (`const API_BASE: &str = "…"`) — a
    /// call building its host from one (`post(format!("{}/x", API_BASE))`) resolves the host here (SPEC §1
    /// static-host propagation). Literal-valued only.
    #[serde(default)]
    pub(crate) const_strings: HashMap<String, String>,
    /// LOCAL `macro_rules!` NAME → the arm TOKENS (as a string). A bare `NAME!(..)` invocation inline-expands
    /// the template so an effectful macro body isn't silent-pure (R48). String-valued (re-parsed at use).
    #[serde(default)]
    pub(crate) local_macros: HashMap<String, String>,
    /// SOUNDNESS R208 — the `macro_rules!` NAMES this file defines MORE THAN ONCE with DIFFERENT arm
    /// tokens. `local_macros` is keyed by BARE NAME and merges last-writer-wins, so which module's
    /// template R48 expands depends on FILE ORDER: measured, `r5` and `r5b` (the same two files, swapped)
    /// disagree on whether the caller is charged. The order-dependence is NOT fixed here — an index that
    /// records duplicates and refuses is a separate mechanism, and refusing would WITHDRAW the charge the
    /// winning template supplies, which this family does not do without its own A/B. What changes is that
    /// an invocation of a twinned name now DISCLOSES instead of certifying whichever template won the race.
    #[serde(default)]
    pub(crate) macro_twins: Vec<String>,
    /// BLANKET-impl method leaf -> the blanket self-param name (`ext` -> `T` for `impl<T> Ext for T`); "" if
    /// ambiguous. Lets an unresolved `x.ext()` edge to the blanket body `T::ext` (R45).
    #[serde(default)]
    pub(crate) blanket_methods: HashMap<String, String>,
    /// The crate-ROOT re-exports, populated ONLY for the root file (`lib.rs`/`main.rs`, module path "").
    /// `name -> resolved path` plus the `GLOB_KEY` sentinel for a `pub use x::prelude::*`. Seeded into every
    /// file's `use` map under `crate::<name>` so a submodule's `use crate::net` / `crate::net::foo` resolves
    /// through the crate-root re-export it can't otherwise see (files are scanned with per-file `use` maps).
    /// See `collect_root_reexports`. Empty for a non-root file.
    #[serde(default)]
    pub(crate) root_reexports: HashMap<String, String>,
    /// SOUNDNESS R186 — the item names the crate ROOT declares ITSELF, populated ONLY for the root file
    /// (module path ""). Seeded into every file's `use` map under `crate::` + `ROOT_DECL_KEY` so
    /// `expand` can refuse to attribute a `crate::<name>::…` path to a re-export glob when `<name>` is a
    /// declaration of this crate — see the R186 comment at that branch. A cache entry written before this
    /// field deserializes EMPTY, i.e. "the root declares nothing", which restores the pre-fix silence for
    /// every warm file: the under-report direction, and the reason for the rev bump in `cache_schema`.
    #[serde(default)]
    pub(crate) root_decls: Vec<String>,
    /// This file's SUBMODULE-level `pub use` RE-EXPORT edges (see `Reexport` / `collect_reexports`) —
    /// every module in the file, not just its top level. The crate-wide union feeds the alias index a
    /// qualified call falls back to when its 2-segment tail names no definition.
    #[serde(default)]
    pub(crate) reexports: Vec<Reexport>,
    /// SOUNDNESS R1657 stage 2 (R1689) — this file's PRIVATE local named `use` bindings (`decls::collect_private_uses`),
    /// read only by the re-export table. A rev173 entry has none (rev174).
    #[serde(default)]
    pub(crate) private_uses: Vec<Reexport>,
    /// SOUNDNESS R1710 — every renamed `extern crate X as Y;` in this file (`lang::collect_extern_aliases`), as
    /// `(<module>::<Y>, X)`. A rev178 entry has none (rev179).
    #[serde(default)]
    pub(crate) extern_aliases: Vec<(String, String)>,
    /// R99 — MODULE-QUALIFIED name → EXTERNAL/aliased path, for the three shapes that give a std or
    /// dependency item a second crate-local spelling: a SUBMODULE `pub use` of an external item, a
    /// NOMINAL `type` alias, and a callable-typed `const`/`static` bound to a fn item. Keyed by the path a
    /// caller elsewhere writes (`facade::Command`; bare `Cmd` at the crate root) and seeded into every
    /// file's `use` map by `seed_mod_aliases`, so `expand` — the one resolution authority — answers for
    /// them. See `collect_reexports`. A rev11 entry has none and deserializes EMPTY, which is exactly the
    /// silent under-report this field closes — hence the rev bump in `cache_schema`.
    #[serde(default)]
    pub(crate) mod_aliases: HashMap<String, String>,
    /// EXACT-FIRST (Track A step 2) — `{module}::{name}` for every name a `use` item binds in a module of this
    /// file, any visibility and any `#[cfg]`, `*` for a glob (`decls::collect_use_bound`). A module that binds a
    /// name by `use` AND declares one of that name (under exclusive `#[cfg]`s) makes the declared unit's qual
    /// a claim about ONE configuration; the exact pick refuses there. Deserializes EMPTY from an older entry,
    /// which would pick where it must refuse — hence rev142.
    #[serde(default)]
    pub(crate) use_bound: Vec<String>,
    /// SOUNDNESS R1484 — `(placed module path, declaring item's own path)` for every `mod` item in the file
    /// (`decls::collect_mod_places`). Deserializes EMPTY from an older entry, which proves no placement and so
    /// narrows nothing (the pre-R1484 union, an over-charge) — rev148 re-derives it anyway.
    #[serde(default)]
    pub(crate) mod_places: Vec<(String, String)>,
    /// R128 — MODULE QUALS in this file whose item list carries an unexpanded item-position MACRO
    /// INVOCATION (`foo!();`, `cfg_rt! { .. }`, `include!("gen.rs")`). Those items are skipped by
    /// `collect_decls`, so the module's decl/re-export entries are INCOMPLETE and a call naming a name
    /// in one must HEDGE rather than read the absence as purity. See `collect_macro_modules`. A cache
    /// entry written before this field deserializes EMPTY — which is precisely the silent under-report
    /// the field closes, hence the rev bump in `cache_schema`.
    #[serde(default)]
    pub(crate) macro_modules: Vec<String>,
    /// SOUNDNESS R145 — MODULE QUALS in this file holding an `include!` this scan could NOT read (an
    /// `env!("OUT_DIR")` path, a missing or unparseable target). A readable target is SPLICED at parse
    /// time and is not here. See `lang::splice_includes`.
    #[serde(default)]
    pub(crate) opaque_include_modules: Vec<String>,
    /// SOUNDNESS R145 — this file's crate-local GLOB imports, `"<importer>\u{1}<imported module>"`. See
    /// `lang::collect_local_globs`; closes `opaque_include_modules` under re-export by glob.
    #[serde(default)]
    pub(crate) local_globs: Vec<String>,
    /// SOUNDNESS R2130 / R2131 — the seams through which a file this scan may fail to read reaches a module's namespace
    /// (`decls::collect_unread_seams`): `I\u{1}<module>\u{1}<path>` for an `include!` of a file the walk reads as its own (the
    /// including module's namespace is that file's items), `M\u{1}<module>` for an out-of-line `mod NAME;` written only
    /// inside an unexpanded item macro (`cfg_if! { mod zz; }`). A pre-rev246 entry deserializes it EMPTY: rev246.
    #[serde(default)]
    pub(crate) unread_seams: Vec<String>,
    /// SOUNDNESS R145 — every file an `include!` in this file named, as consulted by its last parse. Part
    /// of the cache key (`lang::include_closure_hash`), never of the decl index.
    #[serde(default)]
    pub(crate) include_targets: Vec<String>,
    /// SOUNDNESS R452 — the TYPE names this file declares inside one of `macro_modules`. A typed method
    /// call on such a type resolves to nothing through no fault of the program, so it HEDGES rather than
    /// reading the absence of an `impl` as purity. See `collect_macro_hidden_types` for why this is keyed
    /// on the TYPE where R128 is keyed on the call's module path. A cache entry written before this field
    /// deserializes EMPTY — precisely the silent purity claim the field closes, hence the rev bump.
    #[serde(default)]
    pub(crate) macro_hidden_types: Vec<String>,
    /// SOUNDNESS R452 — the `fn` NAMES this file's unexpanded macro text mentions, from an invocation's
    /// arguments or a `macro_rules!` body. The second half of the hedge's evidence: without it the
    /// module fact alone hedges four times as many callers, nearly all of them std combinators on a
    /// mis-typed receiver. See `collect_macro_hidden_decls`. Absent from a pre-rev28 entry.
    #[serde(default)]
    pub(crate) macro_hidden_fns: Vec<String>,
    /// SOUNDNESS R1853 — the FREE names this file's unexpanded LOCAL-readable item text declares, `"<module qual>\u{1}<name>"`
    /// (`mbe::minted_facts`). The caller-side hedge's evidence for a bare / `use`-imported / glob-imported call.
    #[serde(default)]
    pub(crate) macro_minted_free: Vec<String>,
    /// SOUNDNESS R1853 — the MEMBER names an inherent impl's (or a trait's) unexpanded local impl-item / trait-item text
    /// declares, `"<Owner>\u{1}<name>"`.
    #[serde(default)]
    pub(crate) macro_minted_members: Vec<String>,
    /// rust-l1b-r1911 — the L1(b) COUNTER's module facts, `"<module qual>\u{1}opaque|local"`: the module holds item-position unexpanded
    /// text this reader cannot read in full (`opaque`) / can (`local`). Read only by the `CANDOR_L1B_INSTR` stderr lines; in no digest.
    #[serde(default)]
    pub(crate) macro_l1b_mods: Vec<String>,
    /// ⟨0.39⟩ SPEC §4 obligation 2 — `"<owning crate>#<trait qual>::<method>" -> the LOCAL impl method
    /// quals implementing it`, for abstractions this file implements that it does NOT own. See
    /// `lang::collect_foreign_trait_impls`. A cache entry written before this field deserializes EMPTY,
    /// which republishes precisely the silence the rung closes — hence the rev bump in `cache_schema`.
    #[serde(default)]
    pub(crate) foreign_impls: HashMap<String, Vec<String>>,
    /// SOUNDNESS R503 — `trait leaf -> the MODULE-QUALIFIED path(s) this file declares it at`
    /// (`Backend -> {backend::Backend}`). See `lang::collect_trait_decl_quals`. Absent from a pre-rev35
    /// entry, which is why that rev exists: an empty map makes every local interface-union entry and
    /// every `dispatchesOn` value fall back to the LEAF spelling — the one §4 ⟨0.39⟩ names as the
    /// second spelling it forbids — served invisibly from a warm cache.
    #[serde(default)]
    pub(crate) trait_quals: HashMap<String, Vec<String>>,
    /// SOUNDNESS R1748 (a) — `module::Trait -> fn members` for every trait a local `macro_rules!` expansion in this file
    /// declares (`lang::collect_mbe_traits`). Absent from a rev184 entry, hence rev185.
    #[serde(default)]
    pub(crate) mbe_traits: HashMap<String, Vec<String>>,
    /// SOUNDNESS R577 — every CRATE-QUALIFIED trait bound this file WRITES (`&dyn dep::Q`,
    /// `Box<dyn dep::Q>`, `impl dep::Q`), leaf -> path, `""` = two spellings seen, refuse. The
    /// declaration-site half of the qualification that `trait_fields`/`rets`/the closure binder throw
    /// away; see `lang::collect_written_trait_quals`.
    #[serde(default)]
    pub(crate) written_trait_quals: HashMap<String, String>,
    /// I1 stage 1 — `macro_rules!`-BODY hedge evidence (R828 trait impls, R452 fn names), tagged with the macro
    /// (`{macro}␟{L|F|FN}␟{key}`); placed into `nested_impl_*` / `macro_hidden_fns` at the merge unless retired.
    #[serde(default)]
    pub(crate) i1_tagged: Vec<String>,
    /// I1 stage 1 — this file can add an `impl` the scan cannot see (`mbe::has_hidden_impl_surface`).
    #[serde(default)]
    pub(crate) i1_hidden_impls: bool,
    /// I1 stage 1 (Fable re-check RC2) — the bang macros this file invokes at any position that may be foreign
    /// (`mbe::foreign_bang_macros`); the merge judges them against the crate's local `macro_rules!` names.
    #[serde(default)]
    pub(crate) i1_foreign_macros: Vec<String>,
    /// I1 stage 1 — macros this file holds a FULLY expanded invocation of (the `mbe` marker).
    #[serde(default)]
    pub(crate) i1_expanded: Vec<String>,
    /// I1 stage 2c — `mbe::twin_facts`: the hidden keys this file's modules export, its `use … as` renames, its gated
    /// trait impl blocks. Unioned at the merge and consulted at pass B (the crate-wide twin check).
    #[serde(default)]
    pub(crate) i1_xkeys: Vec<String>,
    #[serde(default)]
    pub(crate) i1_renames: Vec<String>,
    #[serde(default)]
    pub(crate) i1_gated_impls: Vec<String>,
    /// cfg-twin lane A — `mbe::arm_records`: this file's `#[cfg]` module groups (inline arms with their readings, out-of-line
    /// targets) and its own reading as an out-of-line arm. Joined crate-wide by `mbe::arm_claims` (`scan.rs`).
    #[serde(default)]
    pub(crate) i1_arms: Vec<String>,
    /// cfg-twin lane A — the digest of the `mbe::ArmClaims` this file's splice consumed (`""`: none). A file whose digest
    /// differs from the one the crate now asks of it is re-spliced (`scan.rs`), so a stale claim is never replayed.
    #[serde(default)]
    pub(crate) i1_claims: String,
    /// I1 stage 1 — last segments of every macro path this file still holds as an unexpanded invocation.
    #[serde(default)]
    pub(crate) i1_unexpanded: Vec<String>,
    /// SOUNDNESS R529 — the `"{trait leaf}::{method}"` pairs this file implements INSIDE A BLOCK, which
    /// no other Pass A index can see. See `lang::collect_block_nested_trait_impls`. A pre-rev36 entry
    /// deserializes EMPTY, which re-serves exactly the silent purity claim the row closes — hence the
    /// rev bump.
    #[serde(default)]
    pub(crate) nested_impl_members: Vec<String>,
    /// SOUNDNESS R2187 — `lang::collect_body_local_drops`: the block-local types with a block-local `impl Drop` whose value
    /// can leave the declaring body, `"{leaf}\t{traits}"`. A rev257 entry deserializes it EMPTY, which is the silence.
    #[serde(default)]
    pub(crate) body_local_drops: Vec<String>,
    /// SOUNDNESS R529 — the same fact for an abstraction this file does NOT own, in
    /// `collect_foreign_trait_impls`'s own `"{owner}#{trait qual}::{method}"` key spelling.
    #[serde(default)]
    pub(crate) nested_impl_foreign: Vec<String>,
    /// SOUNDNESS R828 — a LOCAL trait implemented for a NON-NOMINAL self type (`impl T5 for (u8, u8)`):
    /// `"{trait leaf}::{method}\u{1f}{unit qual}"`. `collect_decls` files no CHA edge for it (no type
    /// name), but `scan_items` DOES mint the method as a unit — under the module path alone — so the
    /// implementor can be reached, which a hedge would only disclose. See `lang::collect_opaque_trait_impls`.
    #[serde(default)]
    pub(crate) nonnominal_impls: Vec<String>,
    /// SOUNDNESS R1034 (residual) — `"{referent}::{method}\u{1f}{unit qual}"` for a non-path impl whose
    /// methods are filed under the module path. See `lang::collect_nonpath_receivers`.
    #[serde(default)]
    pub(crate) nonpath_receivers: Vec<String>,
    /// SOUNDNESS R1345 — `"{glob root}#{trait leaf}::{method}\u{1f}{Ty}::{method}"` for an impl of a dependency's trait whose
    /// name arrives only through that dependency's glob. See `lang::collect_glob_foreign_impls`. Consumer-side only.
    #[serde(default)]
    pub(crate) glob_impl_foreign: Vec<String>,
    /// SOUNDNESS R598 — the EVIDENCE about which members this file's `impl Trait for Ty` blocks declare
    /// (`lang::collect_local_impl_members`; three key shapes, `model::impl_seen_key`). A pre-rev41 entry
    /// deserializes EMPTY, which reads as "no evidence" and restores the pre-fix over-approximation for
    /// every file served warm: a fabricated effect, not a silence — the safe direction, and a rev bump
    /// all the same, because a warm scan that disagrees with a cold one is its own defect.
    #[serde(default)]
    pub(crate) impl_members: Vec<String>,
    /// ⟨0.40⟩ this file's contribution to `typeSurface.holds`/`types`/`adds` (and the `use` paths the
    /// consumer's in-scope check reads) — see `typesurf::FileSurface`. Cached so a warm run publishes what
    /// a cold one does.
    #[serde(default)]
    pub(crate) ts: crate::typesurf::FileSurface,
}

/// Collect ONE file's Pass A decls in isolation (the per-file input to `merge_decls`). `modpath` is the
/// file's module path — the ROOT file (`""`) additionally contributes its crate-root re-exports, a
/// crate-wide fact seeded into every file's `use` map (see `root_reexports`).
pub(crate) fn file_decls(items: &[syn::Item], file_attrs: &[syn::Attribute], include_tests: bool, rel: &Path) -> FileDecls {
    let modpath = module_path(rel);
    let modpath = modpath.as_str();
    // `#[path = "…"]` on a `mod` resolves against the DIRECTORY of the file that declares it.
    let dir = rel.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut uses = HashMap::new();
    // SOUNDNESS R751 — Pass A resolves TYPE paths through `expand` too, so it needs the same fact.
    crate::lang::seed_modpath(modpath, &mut uses);
    // VEIN A — and what a relative path's head can name in this module, so Pass A's TYPE paths are
    // anchored by the same rule Pass B's call paths are (`lang::module_declares`).
    crate::lang::seed_moddecls(items, include_tests, &mut uses);
    let mut fields = HashMap::new();
    let mut field_borrows = HashMap::new();
    let mut field_elem = HashMap::new();
    let mut field_elem_trait = HashMap::new();
    let mut rets = HashMap::new();
    let mut enum_tmp = HashMap::new();
    let mut enum_variant_traits = HashMap::new();
    let mut trait_impls = HashMap::new();
    let mut trait_decls: HashMap<String, LocalTrait> = HashMap::new();
    let mut trait_fields = HashMap::new();
    let mut dyn_trait_fields = HashMap::new();
    let mut prim_aliases = std::collections::HashSet::new();
    let mut extern_fns = std::collections::HashSet::new();
    let mut drop_types = std::collections::HashSet::new();
    let mut deref_target = HashMap::new();
    let mut lazy_statics = std::collections::HashSet::new();
    let mut const_strings = HashMap::new();
    let mut local_macros = HashMap::new();
    let mut macro_twins: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut blanket_methods = HashMap::new();
    let mut callable_statics = std::collections::HashSet::new();
    let mut callable_aliases = std::collections::HashSet::new();
    // R177 — this file's `type NAME = <callable>` aliases BEFORE the walk that consumes them. See
    // `seed_callable_aliases` for why it is a separate pass and why its boundary is one file.
    crate::decls::seed_callable_aliases(items, include_tests, &mut callable_aliases);
    // SOUNDNESS R1495 — this file's trait-object aliases, for the length of its decl walks (cleared on every exit).
    struct ClearDyn;
    impl Drop for ClearDyn {
        fn drop(&mut self) {
            crate::lang::set_file_dyn_aliases(Default::default());
        }
    }
    crate::lang::set_file_dyn_aliases(crate::decls::seed_dyn_aliases(items, include_tests));
    let _clear_dyn = ClearDyn;
    // SOUNDNESS R1624 — record each struct's own entries under its qualified path, for this walk only.
    crate::decls::QUAL_FIELDS.with(|c| *c.borrow_mut() = Some(QualIndexes::default()));
    collect_decls(items, include_tests, &mut uses, &mut fields, &mut field_elem, &mut field_elem_trait, &mut rets,
                  &mut enum_tmp, &mut enum_variant_traits, &mut trait_impls, &mut trait_decls, &mut trait_fields, &mut dyn_trait_fields, &mut prim_aliases,
                  &mut extern_fns, &mut drop_types, &mut deref_target, &mut lazy_statics, &mut const_strings, &mut local_macros, &mut macro_twins, &mut blanket_methods, &mut callable_statics, &mut callable_aliases, &mut field_borrows);
    let qual = crate::decls::QUAL_FIELDS.with(|c| c.borrow_mut().take()).unwrap_or_default();
    // SOUNDNESS R529c — the block-local structs' fields, typed by the SAME struct arm against the file's
    // top-level `use` map, into their own maps; every other output of this second walk is discarded.
    let mut block_fields: FieldIndex = HashMap::new();
    let mut block_field_elem: FieldElemIndex = HashMap::new();
    {
        let locals = crate::lang::collect_block_local_structs(items, include_tests);
        if !locals.is_empty() {
            (block_fields, block_field_elem) =
                crate::decls::block_local_field_index(&locals, include_tests, &uses, &callable_aliases);
            if candor_report::env::trace("CANDOR_R529_INSTR") {
                for k in block_fields.keys() {
                    eprintln!("R529CFIELDS\t{modpath}\t{k}"); // §E1 REACH PROBE
                }
            }
        }
    }
    // ONE walk produces both re-export channels — the intra-crate edges (`reexports`) and the
    // external/alias map (`mod_aliases`, R99), which is collected at the very branch that used to DROP
    // an external `pub use`. `uses` is this file's top-level `use` map, as `collect_decls` left it, so a
    // `type Cmd = Command;` written after `use std::process::Command;` expands to the std path.
    let mut reexports = Vec::new();
    let mut mod_aliases = HashMap::new();
    collect_reexports(items, modpath, &dir, include_tests, &uses, &mut reexports, &mut mod_aliases);
    let mut private_uses = Vec::new();
    crate::decls::collect_private_uses(items, modpath, &dir, include_tests, &mut private_uses); // SOUNDNESS R1657 s2 (R1689)
    let mut extern_aliases = Vec::new();
    if !crate::lang::r1710_off() {
        crate::lang::collect_extern_aliases(items, modpath, include_tests, &mut extern_aliases); // SOUNDNESS R1710
    }
    crate::decls::collect_cfg_arm_aliases(items, modpath, &dir, include_tests, &mut mod_aliases); // SOUNDNESS R1682
    let mut use_bound = Vec::new();
    crate::decls::collect_use_bound(items, modpath, &dir, include_tests, &mut use_bound);
    let mut mod_places = Vec::new();
    crate::decls::collect_mod_places(items, modpath, &dir, include_tests, &mut mod_places);
    // R128 + R452 — ONE walk, two facts: which of this file's modules had items hidden behind an
    // unexpanded macro, and which TYPES those modules declare. Computed here rather than in the struct
    // literal so the second cannot be derived from a different module set than the first.
    let mut macro_mods = std::collections::HashSet::new();
    crate::lang::collect_macro_modules(items, modpath, include_tests, &mut macro_mods);
    // SOUNDNESS R145 — which of those are an `include!` the parse could not read, and the crate-local
    // globs that carry such a module's names elsewhere.
    let mut opaque_inc = std::collections::BTreeSet::new();
    crate::lang::collect_opaque_include_modules(items, modpath, include_tests, &mut opaque_inc);
    let mut local_globs = std::collections::BTreeSet::new();
    crate::lang::collect_local_globs(items, modpath, include_tests, &mut local_globs);
    let mut macro_hidden_ty = std::collections::HashSet::new();
    let mut macro_hidden_fn = std::collections::HashSet::new();
    let mut i1_tagged: std::collections::BTreeSet<String> = std::collections::BTreeSet::new(); // I1 stage 1
    crate::lang::collect_macro_hidden_decls(
        items, modpath, include_tests, &macro_mods, &mut macro_hidden_ty, &mut macro_hidden_fn, &mut i1_tagged);
    // SOUNDNESS R1630 — a generic `Deref` wrapper declared where candor could not read all its items (tokio's `PollEvented`,
    // whose `poll_write` / `poll_read_ready` live in `cfg_io_driver! { impl<E: Source> PollEvented<E> { .. } }`) may declare
    // the very method a call names, so auto-derefing to its target would skip the wrapper's own member: Rust picks
    // `PollEvented::poll_write`, the collector would have formed `mio::..::Sender::poll_write`. Its deref-parameter fact is
    // withdrawn to `RET_GENERIC_NONE` (a second file's value then conflicts, which also withdraws), leaving R452 (b) to disclose.
    for t in &macro_hidden_ty {
        let k = crate::model::deref_param_key(t);
        if rets.contains_key(&k) {
            rets.insert(k, Some(crate::model::RET_GENERIC_NONE.to_string()));
        }
    }
    // ⟨0.39⟩ obligation 2 — the FOREIGN abstractions this file implements, keyed under the OWNING crate.
    // Walked here (not inside `collect_decls`) for the same reason the re-export walk is: it needs the
    // file's assembled `use` map, which is what `collect_decls` has just finished producing.
    let mut foreign_impls = HashMap::new();
    crate::lang::collect_foreign_trait_impls(items, include_tests, &uses, &mut foreign_impls);
    if !candor_report::env::switch("CANDOR_R1748B_OFF") {
        crate::lang::collect_r1748_selfret(items, include_tests, &uses, &mut rets); // R1748 (b)
    }
    // SOUNDNESS R557 — the declared TYPE of every module-level `static`/`const`. Walked here, beside the
    // two walks above and for their reason: it resolves the annotation through `type_path`, which needs
    // the file's ASSEMBLED `use` map (`static C: Client` where `use dep::Client;` is written below it).
    // `collect_decls` visits the const/static arm mid-walk, before that map is complete.
    let mut static_types = HashMap::new();
    crate::decls::collect_static_types(items, include_tests, &uses, &mut static_types);
    // R503 — the MODULE-QUALIFIED path of every trait this file DECLARES. Walked here beside the
    // foreign-impl walk because it answers the same question from the other side: that one records what
    // an `impl` calls somebody else's abstraction, this one records what the OWNER calls its own. It
    // needs `modpath`, which `collect_decls` does not carry, so it is a separate walk.
    let mut trait_quals: HashMap<String, std::collections::BTreeSet<String>> = HashMap::new();
    crate::lang::collect_trait_decl_quals(items, modpath, include_tests, &mut trait_quals);
    let mut mbe_traits: HashMap<String, std::collections::BTreeSet<String>> = HashMap::new();
    crate::lang::collect_mbe_traits(items, modpath, include_tests, &mut mbe_traits); // R1748 (a)
    // SOUNDNESS R577 — and the other side of the SAME naming question: not the traits this file
    // DECLARES, but the crate-qualified spellings it WRITES for somebody else's. A separate walk for the
    // reason the three above are: it needs no `use` map at all (only an explicit multi-segment path is
    // recorded), and `collect_decls` has no site that could carry the fact to a crate-wide index.
    let mut written_trait_quals: HashMap<String, String> = HashMap::new();
    crate::lang::collect_written_trait_quals(items, include_tests, &mut written_trait_quals);
    // R529 — the trait impls written inside a BLOCK. Walked beside the two above because it answers the
    // question they cannot: both of those recurse through `Item::Mod` and nothing else, so an
    // `impl Trait for Type` in a fn body reaches neither, while Pass B walks into that body and charges
    // its effects to the enclosing fn. Needs the file's assembled `use` map, like the foreign walk.
    let mut nested_local: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut nested_foreign: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // R529b — the same walk also answers "which `extern "C"` names are declared inside a block". They
    // go straight into `extern_fns`, the crate-wide leaf set the item-level `Item::ForeignMod` arm
    // already feeds: there is ONE question here ("is this leaf an FFI declaration in this crate") and it
    // must have one answer, not a second index a future reader could consult instead of this one.
    let mut nested_externs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    crate::lang::collect_block_nested_trait_impls(
        items, include_tests, &uses, &mut nested_local, &mut nested_foreign, &mut nested_externs);
    // SOUNDNESS R828 — and the item-level implementors the CHA index cannot name (a non-nominal self
    // type, a `macro_rules!`-generated impl, a `#[derive]`), into the SAME two sets: one question
    // ("does this crate implement that member somewhere the index cannot see?"), one answer.
    let mut nonnominal: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    crate::lang::collect_opaque_trait_impls(
        items, include_tests, modpath, &uses, &mut nested_local, &mut nested_foreign, &mut nonnominal, &mut i1_tagged);
    // I1 stage 1 — the retirement input: which macros this file expanded in full, and which it still invokes unexpanded.
    let (i1_expanded, i1_unexpanded) = crate::mbe::expansion_facts(items);
    let (i1_xkeys, i1_renames, i1_gated_impls) = crate::mbe::twin_facts(items, modpath); // I1 stage 2c
    let (minted_free, minted_members, l1b_mods) = crate::mbe::minted_facts(items, modpath, include_tests); // R1853
    let i1_arms = crate::mbe::arm_records(items, modpath, &dir, include_tests); // cfg-twin lane A
    let i1_hidden_impls = crate::mbe::has_hidden_impl_surface(items); // I1 (the R1804 exposure)
    let mut i1_foreign_macros = crate::mbe::foreign_bang_macros(items); // I1 (RC2: a bang macro in a body)
    let mut outline = Vec::new();
    crate::decls::collect_outline_mods(items, modpath, &dir, include_tests, &mut outline); // I1 (re-check 2: a missing module file)
    i1_foreign_macros.extend(outline.into_iter().map(|m| format!("%{m}")));
    let mut nonpath_receivers: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    crate::lang::collect_nonpath_receivers(items, include_tests, modpath, &uses, &mut nonpath_receivers); // R1034
    let mut glob_impl_foreign: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    crate::lang::collect_glob_foreign_impls(items, include_tests, &uses, &mut glob_impl_foreign); // R1345
    extern_fns.extend(nested_externs);
    // R598 — which members each `impl Trait for Ty` block actually declares. Walked beside the two
    // above for the same reason and over the same `items`: `collect_decls` records the CHA edge and
    // discards the block's contents, so `{ty}::{method}` cannot be told apart from an inherent
    // `impl Ty { fn method }`.
    let mut impl_members: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    crate::lang::collect_local_impl_members(items, include_tests, modpath, &uses, &mut impl_members);
    impl_members.extend(crate::mbe::t2p_open_facts(items, file_attrs, modpath, &uses, include_tests)); // T2p — see `mbe::t2p_open_facts`
    FileDecls {
        fields,
        qual,
        field_borrows,
        block_fields,
        block_field_elem,
        field_elem,
        field_elem_trait,
        rets,
        enum_tmp,
        enum_variant_traits,
        trait_impls,
        trait_assoc: trait_decls
            .iter()
            .filter(|(_, v)| !v.assoc.is_empty())
            .map(|(k, v)| {
                let mut a: Vec<String> = v.assoc.iter().cloned().collect();
                a.sort(); // content-hashed: a HashSet's order must not reach the entry
                (k.clone(), a)
            })
            .collect(),
        trait_decl_quals: trait_decls
            .iter()
            .filter(|(_, v)| !v.decl_quals.is_empty())
            .map(|(k, v)| (k.clone(), v.decl_quals.clone()))
            .collect(),
        trait_super_paths: trait_decls
            .iter()
            .filter(|(_, v)| !v.super_paths.is_empty())
            .map(|(k, v)| (k.clone(), v.super_paths.clone()))
            .collect(),
        trait_assoc_types: trait_decls
            .iter()
            .filter(|(_, v)| !v.assoc_types.is_empty())
            .map(|(k, v)| (k.clone(), v.assoc_types.clone()))
            .collect(),
        trait_decls: trait_decls
            .into_iter()
            .map(|(k, v)| (k, (v.count, v.methods.into_iter().collect(), v.supertraits)))
            .collect(),
        trait_fields,
        dyn_trait_fields,
        prim_aliases: prim_aliases.into_iter().collect(),
        extern_fns: extern_fns.into_iter().collect(),
        drop_types: drop_types.into_iter().collect(),
        deref_target,
        lazy_statics: lazy_statics.into_iter().collect(),
        callable_statics: callable_statics.into_iter().collect(),
        static_types,
        callable_aliases: callable_aliases.into_iter().collect(),
        const_strings,
        local_macros,
        // R208 — drop the `cfg\u{1f}NAME` bookkeeping entries `collect_decls` used to remember which
        // names it had seen `#[cfg]`-gated; only the twinned NAMES cross this boundary.
        macro_twins: macro_twins.into_iter().filter(|s| !s.contains('\u{1f}')).collect(),
        blanket_methods,
        // Crate-root re-exports are a ROOT-file fact only; a submodule's `use crate::X` seeds against them.
        root_reexports: if modpath.is_empty() { collect_root_reexports(items, include_tests) } else { HashMap::new() },
        // R186 — the root's OWN declarations, a root-file fact for the same reason and from the same
        // `items`. A `BTreeSet` on the wire as a sorted `Vec`, so the content hash is deterministic.
        root_decls: if modpath.is_empty() {
            crate::lang::collect_root_decls(items, include_tests).into_iter().collect()
        } else {
            Vec::new()
        },
        // …and the SUBMODULE-level re-exports, which every file can contribute (the crate root included:
        // a `pub use self::platform::*` at the root is BOTH a root re-export and a module-alias edge, and
        // the two answer different questions — see `Reexport`).
        reexports,
        private_uses,
        extern_aliases,
        mod_aliases,
        use_bound,
        mod_places,
        // R128 — which of this file's modules had items hidden behind an unexpanded macro invocation.
        // Keyed on the module QUAL (the file's own `modpath` for its top level), which is the same key
        // space a call's resolved `crate::…` path reduces to at the resolver.
        opaque_include_modules: opaque_inc.into_iter().collect(),
        local_globs: local_globs.into_iter().collect(),
        unread_seams: {
            let mut v = Vec::new();
            crate::decls::collect_unread_seams(items, modpath, &dir, include_tests, &mut v);
            v.sort();
            v.dedup();
            v
        },
        include_targets: Vec::new(),
        macro_modules: {
            let mut v: Vec<String> = macro_mods.iter().cloned().collect();
            v.sort(); // deterministic on the wire — the cache entry is content-hashed
            v
        },
        // R452 — the types declared INSIDE those modules. Derived from the SAME `items` and the SAME
        // module set, computed once above, so the two facts cannot drift apart: a module that stops
        // being macro-hidden withdraws its types in the same pass.
        macro_hidden_types: {
            let mut v: Vec<String> = macro_hidden_ty.iter().cloned().collect();
            v.sort();
            v
        },
        macro_hidden_fns: {
            let mut v: Vec<String> = macro_hidden_fn.iter().cloned().collect();
            v.sort();
            v
        },
        foreign_impls: {
            // Deterministic on the wire — the cache entry is content-hashed.
            let mut m = foreign_impls;
            for v in m.values_mut() {
                v.sort();
                v.dedup();
            }
            m
        },
        // R503 — a `BTreeSet` in, a sorted `Vec` out: same determinism requirement, same reason.
        trait_quals: trait_quals.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(),
        mbe_traits: mbe_traits.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(),
        written_trait_quals,
        // R529 — `BTreeSet` in, sorted `Vec` out; the cache entry is content-hashed.
        i1_tagged: i1_tagged.into_iter().collect(),
        i1_hidden_impls,
        i1_foreign_macros,
        i1_expanded,
        i1_unexpanded,
        i1_xkeys,
        i1_renames,
        i1_gated_impls,
        macro_minted_free: minted_free,
        macro_minted_members: minted_members,
        macro_l1b_mods: l1b_mods,
        i1_arms,
        i1_claims: String::new(),
        nested_impl_members: nested_local.into_iter().collect(),
        body_local_drops: crate::lang::collect_body_local_drops(items, include_tests).into_iter().collect(),
        nested_impl_foreign: nested_foreign.into_iter().collect(),
        nonnominal_impls: nonnominal.into_iter().collect(),
        nonpath_receivers: nonpath_receivers.into_iter().collect(),
        glob_impl_foreign: glob_impl_foreign.into_iter().collect(),
        // R598 — same determinism requirement, same reason.
        impl_members: impl_members.into_iter().collect(),
        ts: crate::typesurf::collect_file(items, modpath, include_tests),
    }
}

/// The assembled crate-wide decl index (Pass A output), ready for Pass B — exactly the seven structures
/// `scan_one` built inline before, now produced from per-file `FileDecls` so unchanged files contribute
/// from cache. `rets`/`enum_tmp` keep the `Option` ambiguity marker until the caller filters them.
#[derive(Default)]
pub(crate) struct MergedDecls {
    pub(crate) fields: FieldIndex,
    /// SOUNDNESS R1624 — see `QualIndexes`; merged by `QualIndexes::merge` (a disagreement tombstones the field).
    pub(crate) qual: QualIndexes,
    /// SOUNDNESS R718 — see `FileDecls::field_borrows`. Merged so OWNED WINS.
    pub(crate) field_borrows: HashMap<String, HashMap<String, crate::model::FieldBorrow>>,
    pub(crate) field_elem: FieldElemIndex,
    pub(crate) field_elem_trait: FieldElemTraitIndex,
    pub(crate) rets: HashMap<String, Option<String>>,
    pub(crate) enum_tmp: HashMap<String, Option<String>>,
    pub(crate) enum_variant_traits: HashMap<String, Option<Vec<String>>>,
    pub(crate) trait_impls: TraitImplIndex,
    pub(crate) trait_decls: HashMap<String, LocalTrait>,
    pub(crate) trait_fields: TraitFieldIndex,
    /// SOUNDNESS R562 — see `FileDecls::dyn_trait_fields`.
    pub(crate) dyn_trait_fields: TraitFieldIndex,
    /// SOUNDNESS R897 — the generic-typed fields the impl-bound join found NO impl-level bound for
    /// (struct leaf -> field -> `<position>\u{1f}<param>`), kept so a METHOD's own `where` clause can
    /// bound them inside that method (`decls::resolve_impl_bound_fields`).
    pub(crate) unbound_gen_fields: TraitFieldIndex,
    pub(crate) prim_aliases: std::collections::HashSet<String>,
    pub(crate) extern_fns: std::collections::HashSet<String>,
    pub(crate) drop_types: std::collections::HashSet<String>,
    pub(crate) deref_target: HashMap<String, String>,
    pub(crate) lazy_statics: std::collections::HashSet<String>,
    pub(crate) callable_statics: std::collections::HashSet<String>,
    /// SOUNDNESS R557 — crate-wide `static`/`const` NAME → declared type path, `None` = REFUSED. The
    /// refusal is STICKY across the merge for the same reason it is within a file: a leaf two modules
    /// spell differently must resolve to neither, because a wrong receiver type is a positive claim
    /// about somebody else's body (the R4 fabrication, reached through a module boundary).
    pub(crate) static_types: HashMap<String, Option<String>>,
    pub(crate) callable_aliases: std::collections::HashSet<String>,
    pub(crate) const_strings: HashMap<String, String>,
    pub(crate) local_macros: HashMap<String, String>,
    /// SOUNDNESS R208 — see `FileDecls::macro_twins`. Crate-wide: a name twinned WITHIN one file, plus
    /// one two files spell differently (the `r5`/`r5b` shape, and the commoner one: `#[cfg]` arms in
    /// separate platform modules).
    pub(crate) macro_twins: std::collections::HashSet<String>,
    pub(crate) blanket_methods: HashMap<String, String>,
    /// The crate-ROOT re-exports (`name -> path`, plus the `GLOB_KEY` sentinel), contributed by the root
    /// file. Seeded — under `crate::<name>` keys — into every file's `use` map at Pass B so a `use crate::X`
    /// / `crate::X::foo` in ANY file resolves through the crate-root re-export (`root_reexports`).
    pub(crate) root_reexports: HashMap<String, String>,
    /// SOUNDNESS R186 — the crate ROOT's own declared item names (see `FileDecls::root_decls`). UNIONED
    /// across contributors rather than inserted, because a crate with BOTH `lib.rs` and `main.rs` has two
    /// files at module path "" and each declares its own items — `root_reexports`' plain insert lets one
    /// of the two win, which for THIS field would silently un-protect the other's modules.
    pub(crate) root_decls: std::collections::BTreeSet<String>,
    /// Every file's SUBMODULE-level `pub use` re-export edges, concatenated in file walk order. Turned
    /// into the tail2-keyed alias index by `reexport_aliases`.
    pub(crate) reexports: Vec<Reexport>,
    /// SOUNDNESS R1657 stage 2 (R1689) — every file's private local named `use` bindings, for the re-export table only.
    pub(crate) private_uses: Vec<Reexport>,
    /// SOUNDNESS R1710 — every file's renamed `extern crate` bindings (`FileDecls::extern_aliases`): qualified binding ->
    /// target crate, `ALIAS_ALT_SEP`-joined when `#[cfg]` arms bind one name to two crates.
    pub(crate) extern_aliases: std::collections::BTreeMap<String, String>,
    /// Every file's MODULE-QUALIFIED external aliases, unioned (R99 — see `FileDecls::mod_aliases`). A key
    /// carries its module path, so two files collide only where they declare the SAME name in the SAME
    /// module, which no crate that compiles does.
    pub(crate) mod_aliases: HashMap<String, String>,
    /// EXACT-FIRST — every file's `use`-bound `{module}::{name}` (see `FileDecls::use_bound`), unioned.
    pub(crate) use_bound: std::collections::HashSet<String>,
    /// SOUNDNESS R1484 — placed module path -> every `mod` item (by its own declared path) that places a body there,
    /// unioned over the crate's files (see `FileDecls::mod_places`).
    pub(crate) mod_places: HashMap<String, std::collections::BTreeSet<String>>,
    /// R128 — every file's MACRO-HIDDEN module quals, unioned. A module in this set had item-position
    /// macro invocations its decl walk could not read, so "this module declares no such name" is a
    /// statement candor is NOT entitled to make about it. See `collect_macro_modules`.
    pub(crate) macro_modules: std::collections::HashSet<String>,
    /// SOUNDNESS R145 — every file's `opaque_include_modules`, unioned.
    pub(crate) opaque_include_modules: std::collections::HashSet<String>,
    /// SOUNDNESS R145 — every file's `local_globs`, unioned.
    pub(crate) local_globs: std::collections::HashSet<String>,
    /// SOUNDNESS R2130 / R2131 — every file's `unread_seams`, unioned.
    pub(crate) unread_seams: std::collections::BTreeSet<String>,
    /// R452 — every file's MACRO-HIDDEN TYPE names, unioned. See `FileDecls::macro_hidden_types`.
    pub(crate) macro_hidden_types: std::collections::HashSet<String>,
    /// R452 — every file's MACRO-MENTIONED `fn` names, unioned. See `FileDecls::macro_hidden_fns`.
    pub(crate) macro_hidden_fns: std::collections::HashSet<String>,
    /// R1853 — every file's `macro_minted_free` / `macro_minted_members`, unioned.
    pub(crate) macro_minted_free: std::collections::HashSet<String>,
    pub(crate) macro_minted_members: std::collections::HashSet<String>,
    /// rust-l1b-r1911 — every file's `macro_l1b_mods`, unioned (counter only).
    pub(crate) macro_l1b_mods: std::collections::HashSet<String>,
    /// ⟨0.39⟩ every file's FOREIGN-abstraction impls, unioned. See `FileDecls::foreign_impls`. Two files
    /// implementing the same foreign member for DIFFERENT types both contribute — the union over them is
    /// what the entry publishes, which is §4's bounded-CHA over-approximation, not a choice between them.
    pub(crate) foreign_impls: HashMap<String, Vec<String>>,
    /// R503 — every file's TRAIT DECLARATION QUALS, unioned. See `FileDecls::trait_quals`. A leaf with
    /// TWO quals is ambiguous and every consumer refuses it, exactly as `LocalTrait::count > 1` already
    /// refuses the same leaf one field over.
    pub(crate) trait_quals: HashMap<String, std::collections::BTreeSet<String>>,
    /// SOUNDNESS R1748 (a) — every file's macro-declared traits, unioned. See `FileDecls::mbe_traits`.
    pub(crate) mbe_traits: HashMap<String, std::collections::BTreeSet<String>>,
    /// SOUNDNESS R577 — every file's WRITTEN trait quals, merged under the same tombstone rule a single
    /// signature's are (`lang::merge_trait_qual`). See `FileDecls::written_trait_quals`.
    pub(crate) written_trait_quals: HashMap<String, String>,
    /// R529 — every file's BLOCK-NESTED trait-impl members, unioned. See
    /// `FileDecls::nested_impl_members`. Read as a HEDGE (a dispatch on one of these members cannot be
    /// certified from the visible implementors alone), never as an implementor set — the body-local
    /// method has no unit to edge to.
    /// I1 stage 1 — see `FileDecls::i1_tagged` / `i1_expanded` / `i1_unexpanded`, unioned; consumed by `retire_expanded`.
    pub(crate) i1_tagged: std::collections::BTreeSet<String>,
    pub(crate) i1_expanded: std::collections::BTreeSet<String>,
    pub(crate) i1_unexpanded: std::collections::BTreeSet<String>,
    pub(crate) i1_hidden_impls: bool,
    pub(crate) i1_foreign_macros: std::collections::BTreeSet<String>,
    /// I1 stage 2c — `FileDecls::i1_xkeys` / `i1_renames` / `i1_gated_impls`, unioned.
    pub(crate) i1_xkeys: std::collections::BTreeSet<String>,
    pub(crate) i1_renames: std::collections::BTreeSet<String>,
    pub(crate) i1_gated_impls: std::collections::BTreeSet<String>,
    pub(crate) nested_impl_members: std::collections::HashSet<String>,
    /// R2187 — every file's `FileDecls::body_local_drops`: type leaf -> the traits it implements in its declaring body.
    pub(crate) body_local_drops: HashMap<String, std::collections::BTreeSet<String>>,
    /// R529 — the same, keyed under the OWNING crate for an abstraction this crate does not own.
    pub(crate) nested_impl_foreign: std::collections::HashSet<String>,
    /// R828 — every file's `FileDecls::nonnominal_impls`, unioned.
    pub(crate) nonnominal_impls: std::collections::HashSet<String>,
    /// R1034 — every file's `FileDecls::nonpath_receivers`, unioned.
    pub(crate) nonpath_receivers: std::collections::HashSet<String>,
    /// R1345 — every file's `FileDecls::glob_impl_foreign`, unioned.
    pub(crate) glob_impl_foreign: std::collections::HashSet<String>,
    /// SOUNDNESS R598 — every file's IMPL-MEMBER EVIDENCE, unioned. See `FileDecls::impl_members` and
    /// `model::impl_seen_key`. Union is the right merge in both directions: two files can write two
    /// `impl Tr for Ty` blocks for two different `Ty`s under one leaf, and a file that cannot read its
    /// own block contributes the `*` key that stops every other file's evidence from narrowing it.
    pub(crate) impl_members: std::collections::HashSet<String>,
}

/// SOUNDNESS R1711 (c) — rewrite the OWNER of every obligation-2 implementor key (`foreign_impls`, R1345's
/// `glob_impl_foreign` tail records and R529's block-local `nested_impl_foreign`) that names a crate-ROOT renamed extern `Y` (`extern crate X as Y;` in the root file,
/// `merged.extern_aliases` keys without `::`) to `X`, the crate Pass B's extern prelude resolves `Y` to. Pass A forms these
/// keys from each file's own `use` map, which the root's extern prelude does not reach (it is seeded at Pass B), so only a
/// file other than the root could spell `Y#…`; the root file's own `use` map binds `Y -> X` already. A key formed from a
/// file that shadows `Y` with its own declaration or import does not name `Y` as its owner (`expand` rewrote the head),
/// so it is untouched. A `#[cfg]` pair binding `Y` to two crates is left as written (one arm would be a guess). Returns
/// the number of keys rewritten. `CANDOR_R1711C_OFF=1` disables it (as does `CANDOR_R1710_OFF=1`, the whole extern-alias
/// reading).
/// SOUNDNESS R1541 / I1 stage 1 — ONE FACT, "this invocation was expanded", read by the `macro_rules!`-BODY hedges. R828's
/// macro-made trait impls and R452's macro-declared fn names were read off a definition's TOKENS because the splice dropped
/// what the expansion declared. A definition every invocation of which was FULLY expanded (some file holds its marker, and
/// no file holds it unexpanded at any position) now stands as units, so its evidence is RETIRED; any other definition keeps
/// it, exactly as before. Must run before `rekey_root_extern_owners`, which canonicalises the foreign keys this places.
/// Returns how many tagged records were retired (a reach counter).
pub(crate) fn retire_expanded(m: &mut MergedDecls, file_mods: &std::collections::HashSet<String>) -> usize {
    let sep = crate::lang::I1_TAG_SEP;
    let mut retired = 0;
    // Fable's merge re-checks RC2 and RC2-1/RC2-2: text this scan never parses (a foreign macro's expansion, any unexpanded
    // invocation's arguments, the body of a local macro invoked where it is not expanded, an unspliced `include!`) can carry
    // an `impl`. Executed: `pub fn setup() { other::make_go!(Hid); }`, a local `wrap!` reaching a dependency macro from a fn
    // body, a `#[macro_use]` crate's `vec!`, and `println!("{}", { impl Go for Hid {..} 1 })` each wrote through `d(&Hid)`.
    let (mut foreign, via_body) = crate::mbe::judge_unparsed(&m.i1_foreign_macros, &m.local_macros, &m.i1_unexpanded);
    if foreign.is_none() {
        // An out-of-line `mod NAME;` with no file the scan read: its text was never parsed.
        foreign = m.i1_foreign_macros.iter().find(|e| e.strip_prefix('%').is_some_and(|p| !file_mods.contains(p))).cloned();
    }
    if candor_report::env::trace("CANDOR_I1_INSTR") {
        match &foreign {
            Some(f) => eprintln!("I1HOLDBY\tunparsed\t{f}"), // §E1: the first reason the crate holds
            None if m.i1_hidden_impls => eprintln!("I1HOLDBY\tsurface\t-"),
            None => {}
        }
        for n in &via_body {
            eprintln!("I1VIABODY\t{n}"); // §E1: a local macro unexpanded only through another local macro's body
        }
    }
    // A local macro invoked only inside another local macro's body that is itself unexpanded is not fully expanded either.
    m.i1_unexpanded.extend(via_body);
    for t in std::mem::take(&mut m.i1_tagged) {
        let mut it = t.splitn(3, sep);
        let (Some(mac), Some(kind), Some(key)) = (it.next(), it.next(), it.next()) else { continue };
        // R1804 exposure guard: where the crate can add impls the scan cannot see, a trait-impl hedge (`L`/`F`) may be the
        // only disclosure over a dispatch whose missing implementor is a proc macro's — keep it. `CANDOR_I1_HIDDEN_OFF=1`.
        let hold = (kind == "L" || kind == "F")
            && (m.i1_hidden_impls || foreign.is_some())
            && !candor_report::env::switch("CANDOR_I1_HIDDEN_OFF");
        if hold && candor_report::env::trace("CANDOR_I1_INSTR") {
            eprintln!("I1RETIREHELD\t{mac}\t{kind}\t{key}"); // §E1 REACH COUNTER
        }
        if !hold && m.i1_expanded.contains(mac) && !m.i1_unexpanded.contains(mac) {
            retired += 1;
            if candor_report::env::trace("CANDOR_I1_INSTR") {
                eprintln!("I1RETIRE\t{mac}\t{kind}\t{key}"); // §E1 REACH COUNTER
            }
            continue;
        }
        match kind {
            "L" => {
                m.nested_impl_members.insert(key.to_string());
            }
            "F" => {
                m.nested_impl_foreign.insert(key.to_string());
            }
            _ => {
                m.macro_hidden_fns.insert(key.to_string());
            }
        }
    }
    // I1 stage 3 (Fable D1's blind spot) — the name-keyed hedge evidence as it stands after retirement, for an A/B of the
    // EVIDENCE itself: a name that leaves it while its member still has no unit is the D1 shape, whether or not a caller exists.
    if candor_report::env::trace("CANDOR_I1S3_EVIDENCE") {
        let mut v: Vec<String> = m
            .macro_hidden_fns
            .iter()
            .map(|n| format!("FN\t{n}"))
            .chain(m.macro_hidden_types.iter().map(|n| format!("TY\t{n}")))
            .chain(m.nested_impl_members.iter().map(|n| format!("L\t{n}")))
            .chain(m.nested_impl_foreign.iter().map(|n| format!("F\t{n}")))
            .collect();
        v.sort();
        for e in v {
            eprintln!("I1S3EVID\t{e}");
        }
    }
    retired
}

pub(crate) fn rekey_root_extern_owners(m: &mut MergedDecls) -> usize {
    if crate::lang::r1710_off() || candor_report::env::switch("CANDOR_R1711C_OFF") {
        return 0;
    }
    let root: HashMap<String, String> = m
        .extern_aliases
        .iter()
        .filter(|(y, x)| {
            !y.contains("::") && !x.contains(crate::decls::ALIAS_ALT_SEP) && *y != *x && crate::lang::is_dependency_crate_root(x)
        })
        .map(|(y, x)| (y.clone(), x.clone()))
        .collect();
    if root.is_empty() {
        return 0;
    }
    let canon = |k: &str| -> Option<String> {
        let (owner, rest) = k.split_once('#')?;
        root.get(owner).map(|x| format!("{x}#{rest}"))
    };
    let mut n = 0;
    let old = std::mem::take(&mut m.foreign_impls);
    // Deterministic: a rewritten key may land on one a file already spelled `X#…`; their implementor lists are unioned
    // in sorted key order, then de-duplicated in first-seen order, so the result does not depend on HashMap iteration.
    let mut keys: Vec<String> = old.keys().cloned().collect();
    keys.sort();
    for k in keys {
        let v = &old[&k];
        let nk = match canon(&k) {
            Some(c) => {
                n += 1;
                if crate::lang::reach_debug() {
                    eprintln!("R1711CREKEY\t{k}\t{c}"); // §E1 REACH COUNTER
                }
                c
            }
            None => k.clone(),
        };
        let e = m.foreign_impls.entry(nk).or_default();
        for q in v {
            if !e.contains(q) {
                e.push(q.clone());
            }
        }
    }
    for set in [&mut m.glob_impl_foreign, &mut m.nested_impl_foreign] {
        for g in std::mem::take(set) {
            match canon(&g) {
                Some(c) => {
                    n += 1;
                    set.insert(c);
                }
                None => {
                    set.insert(g);
                }
            }
        }
    }
    // SOUNDNESS R1748 (b) — the `Self`-returning witness is keyed by the same member key, so it moves with it.
    let sr: Vec<(String, String)> = m
        .rets
        .keys()
        .filter_map(|k| {
            let mk = k.strip_prefix(&crate::model::r1748_selfret_key(""))?;
            canon(mk).map(|c| (k.clone(), crate::model::r1748_selfret_key(&c)))
        })
        .collect();
    for (k, nk) in sr {
        if let Some(v) = m.rets.remove(&k) {
            m.rets.entry(nk).or_insert(v);
        }
    }
    n
}

/// SOUNDNESS R1489 — a MIXED `#[cfg]` twin: one arm declares `type T = R;` (or `pub use x::R as T;`), the other a
/// STRUCT/ENUM/UNION `T` at the same qualified name. The alias map recorded only the alias arm, so `T` (and every alias
/// naming it) expanded to `R` alone and the nominal arm's methods and destructor were never reached — even with no alias
/// hop at all (`fn f(x: &mm::T) { x.go() }`; EXECUTED `rustagent-aliasres/fx2` `*_mxs_*`, the struct arm active and
/// writing a file, `deny Fs` and `deny Unknown` both 0). The union rule of R105/R1474 applies: the nominal arm is added
/// to the alias's value as its own crate-rooted path, which `chase_alias_chains` keeps as a terminal arm (it names the
/// type, not the alias). One build cannot declare both at one name (E0428/E0255), so where both appear they are arms of
/// a split the scan cannot decide. `nominal` is every `struct`/`enum`/`union` qual the crate declares (typesurf).
pub(crate) fn add_nominal_twin_arms(aliases: &mut HashMap<String, String>, nominal: &std::collections::HashSet<String>) -> usize {
    if nominal.is_empty() {
        return 0;
    }
    let mut hits: Vec<String> = aliases.keys().filter(|k| nominal.contains(*k)).cloned().collect();
    hits.sort();
    for k in &hits {
        if candor_report::env::trace("CANDOR_R1489_INSTR") {
            eprintln!("R1489TWIN\t{k}\t{}", aliases.get(k).map_or("-", |s| s.as_str()).replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
        }
        crate::decls::record_alias(aliases, k.clone(), format!("crate::{k}"));
    }
    hits.len()
}

/// SOUNDNESS R1483 — follow every crate-local ALIAS CHAIN in the merged module-alias map to its end, in place.
///
/// THE DEFECT. Pass A records `type A1 = A0;` as `A1 -> A0` — `expand` against the declaring file's own `use` map,
/// which does not hold `A0` (the alias map is a crate-wide fact that only exists after the merge). `expand` then
/// answers a written `A1` with ONE hop, `A0`, a name with no `impl` anywhere, so a value typed through a two-hop
/// alias was untyped for EVERY consumer: `r.write_it()`, `r.clone()`, `format!("{}", r)`, `r == r`, `-r`,
/// `for x in r`, a trait method, and the param/return destructor — executed, each writes a file, and `deny Fs`
/// and `deny Unknown` both exited 0 (fixtures `rustagent-alias2/fx`, 471 silent cells at 279c046 and on the
/// published 0.41.3). A one-hop alias worked only because its single hop already lands on the type.
///
/// THE RULE. A value arm names another entry of this map when it is that entry's key in the arm's own module:
/// `crate::q` names `q`; anything else is relative to the module the KEY was declared in (`qualify`). The whole
/// chain is substituted, arm by arm, so a `#[cfg]`-duplicated alias anywhere in it stays the UNION of its arms
/// (R105/R1474) — `A1 = A0`, `A0 = R | Q` gives `A1 = Q | R`, sorted exactly as `record_alias` sorts. An arm
/// that names no entry is kept as written: this only ever replaces an intermediate alias name — which names no
/// type, so nothing could resolve through it — by what that name means.
///
/// The R978 pointee key (`A{DEREF_ALIAS_SUF}`) is chased the same way (`type A1 = Box<A0>; type A0 = R;`), and an
/// alias with none of its own INHERITS the pointee of the single alias it names (`type A1 = A0; type A0 =
/// Arc<R>;`), so a receiver typed `A1` peels to `R` exactly as one typed `A0` does.
///
/// THE BOUND, AND WHAT HAPPENS AT IT. There is no hop limit on an acyclic chain — each key is resolved once and
/// memoised, so the work is linear in the map. A CYCLE (`type A = B; type B = A;`) is detected by the on-stack
/// set and every arm that enters it is KEPT AS WRITTEN, i.e. the 279c046 answer. Such a crate does not compile
/// (rustc E0391), so no executed effect sits behind it; the fixtures `z_cyc_*` pin that the scan terminates. A
/// recursion depth of `CHASE_DEPTH` is the only other stop and is treated exactly like a cycle.
///
/// SOUNDNESS R1489 — `nominal` is the crate's NOMINAL twins (`add_nominal_twin_arms`): an arm of such a key that names the
/// key itself is the type, a terminal arm, not the cycle `type A = A;` would be. Empty = the R1483 behaviour exactly.
pub(crate) fn chase_alias_chains_n(aliases: &mut HashMap<String, String>, nominal: &std::collections::HashSet<String>) -> usize {
    use crate::lang::r1487_off;
    use crate::decls::{qualify, ALIAS_ALT_SEP, ITEM_SENTINEL, MOD_GLOB_KEY, REDIRECT_MOD_MARK};
    use crate::lang::{DEREF_ALIAS_SUF, REF_ALIAS_PEELED, REF_ALIAS_SUF};
    const CHASE_DEPTH: usize = 512;
    fn chaseable(k: &str) -> bool {
        !k.starts_with(REDIRECT_MOD_MARK) && !k.ends_with(MOD_GLOB_KEY) && !k.contains(ITEM_SENTINEL)
    }
    fn module_of(k: &str) -> &str {
        k.rsplit_once("::").map_or("", |(m, _)| m)
    }
    /// The entry an arm written in `module` names, if it names one.
    fn names_entry(aliases: &HashMap<String, String>, module: &str, arm: &str) -> Option<String> {
        if arm.is_empty()
            || arm.contains('<')
            || arm.contains(ITEM_SENTINEL)
            || arm.contains(DEREF_ALIAS_SUF)
            || arm.contains(REF_ALIAS_SUF)
            || arm.starts_with(REF_ALIAS_PEELED)
        {
            return None;
        }
        let k = match arm.strip_prefix("crate::") {
            Some(q) => q.to_string(),
            None => qualify(module, arm),
        };
        (chaseable(&k) && aliases.contains_key(&k)).then_some(k)
    }
    /// The fully chased arms of `key`, or `None` when the chase entered a cycle / hit the depth stop.
    fn resolve(
        aliases: &HashMap<String, String>,
        nominal: &std::collections::HashSet<String>,
        key: &str,
        memo: &mut HashMap<String, Option<Vec<String>>>,
        stack: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if let Some(m) = memo.get(key) {
            return m.clone();
        }
        if stack.iter().any(|s| s == key) || stack.len() >= CHASE_DEPTH {
            return None;
        }
        let value = aliases.get(key)?;
        let is_ref = key.ends_with(REF_ALIAS_SUF);
        let base = key.strip_suffix(DEREF_ALIAS_SUF).or_else(|| key.strip_suffix(REF_ALIAS_SUF)).unwrap_or(key);
        let module = module_of(base).to_string();
        stack.push(key.to_string());
        let mut out: Vec<String> = Vec::new();
        let mut cyclic = false;
        for arm_w in value.split(ALIAS_ALT_SEP).filter(|a| !a.is_empty()) {
            // SOUNDNESS R1487 — a reference alias's arm carries its clone-peel mark; the PATH behind it is chased.
            let arm = arm_w.trim_start_matches(REF_ALIAS_PEELED);
            let mark = &arm_w[..arm_w.len() - arm.len()];
            if is_ref && !r1487_off() {
                // `type A1 = &'static A0; type A0 = &'static R;` — the pointee of a reference to a reference alias is
                // ITS pointee, and `.clone()` then clones a reference (peeled).
                let k = match arm.strip_prefix("crate::") { Some(q) => q.to_string(), None => qualify(&module, arm) };
                let rk = format!("{k}{REF_ALIAS_SUF}");
                if rk != key && chaseable(&k) && aliases.contains_key(&rk) && !aliases.contains_key(&k) {
                    match resolve(aliases, nominal, &rk, memo, stack) {
                        Some(arms) => out.extend(arms.into_iter().map(|a| format!("{REF_ALIAS_PEELED}{}", a.trim_start_matches(REF_ALIAS_PEELED)))),
                        None => {
                            cyclic = true;
                            out.push(arm_w.to_string());
                        }
                    }
                    continue;
                }
            }
            match names_entry(aliases, &module, arm).filter(|k| k != key) {
                Some(k2) => match resolve(aliases, nominal, &k2, memo, stack) {
                    Some(arms) => out.extend(arms.into_iter().map(|a| format!("{mark}{a}"))),
                    None => {
                        cyclic = true;
                        out.push(arm_w.to_string());
                    }
                },
                // R1489 — the nominal twin's own arm (`crate::K` in K's value) is the type: terminal.
                None if nominal.contains(key) && names_entry(aliases, &module, arm).as_deref() == Some(key) => {
                    out.push(arm_w.to_string());
                }
                None if names_entry(aliases, &module, arm).is_some() => {
                    cyclic = true; // `type A = A;`
                    out.push(arm_w.to_string());
                }
                None => out.push(arm_w.to_string()),
            }
        }
        stack.pop();
        out.sort_unstable();
        out.dedup();
        let r = if cyclic { None } else { Some(out) };
        memo.insert(key.to_string(), r.clone());
        r
    }
    let keys: Vec<String> = {
        let mut k: Vec<String> = aliases.keys().filter(|k| chaseable(k)).cloned().collect();
        k.sort();
        k
    };
    let mut memo: HashMap<String, Option<Vec<String>>> = HashMap::new();
    let mut moved = 0usize;
    let mut new_vals: Vec<(String, String)> = Vec::new();
    for k in &keys {
        let mut stack = Vec::new();
        if let Some(arms) = resolve(aliases, nominal, k, &mut memo, &mut stack) {
            let v = arms.join(&ALIAS_ALT_SEP.to_string());
            if aliases.get(k) != Some(&v) {
                new_vals.push((k.clone(), v));
            }
        }
    }
    // The R978 pointee an alias inherits from the single alias it names (followed to the end of the chain).
    let mut inherit: Vec<(String, String)> = Vec::new();
    for k in keys.iter().filter(|k| !k.ends_with(DEREF_ALIAS_SUF) && !k.ends_with(REF_ALIAS_SUF)) {
        let own = format!("{k}{DEREF_ALIAS_SUF}");
        if aliases.contains_key(&own) {
            continue;
        }
        let mut cur = k.clone();
        let mut seen: Vec<String> = Vec::new();
        let found = loop {
            if seen.contains(&cur) || seen.len() >= CHASE_DEPTH {
                break None;
            }
            seen.push(cur.clone());
            let Some(v) = aliases.get(&cur) else { break None };
            if v.contains(ALIAS_ALT_SEP) {
                break None; // a decl type has no call site to adjudicate arms at — `deref_alias_target`'s own refusal
            }
            let Some(next) = names_entry(aliases, module_of(&cur), v) else { break None };
            let pk = format!("{next}{DEREF_ALIAS_SUF}");
            if aliases.contains_key(&pk) {
                break Some(pk);
            }
            cur = next;
        };
        if let Some(pk) = found {
            let mut stack = Vec::new();
            if let Some(arms) = resolve(aliases, nominal, &pk, &mut memo, &mut stack) {
                inherit.push((own, arms.join(&ALIAS_ALT_SEP.to_string())));
            }
        }
    }
    // SOUNDNESS R1487 — the same inheritance for a REFERENCE alias's pointee (`type A1 = A0; type A0 = &'static R;`). A
    // reference alias has no path entry of its own, so the step that names it is asked by key, not by `names_entry`.
    let mut inherit_ref: Vec<(String, String)> = Vec::new();
    if !r1487_off() {
        for k in keys.iter().filter(|k| !k.ends_with(DEREF_ALIAS_SUF) && !k.ends_with(REF_ALIAS_SUF)) {
            let own = format!("{k}{REF_ALIAS_SUF}");
            if aliases.contains_key(&own) {
                continue;
            }
            let mut cur = k.clone();
            let mut seen: Vec<String> = Vec::new();
            let found = loop {
                if seen.contains(&cur) || seen.len() >= CHASE_DEPTH {
                    break None;
                }
                seen.push(cur.clone());
                let Some(v) = aliases.get(&cur) else { break None };
                if v.contains(ALIAS_ALT_SEP) || v.is_empty() || v.contains('<') || v.contains(ITEM_SENTINEL) {
                    break None; // a decl type has no call site to adjudicate arms at, as above
                }
                let next = match v.strip_prefix("crate::") { Some(q) => q.to_string(), None => qualify(module_of(&cur), v) };
                if !chaseable(&next) {
                    break None;
                }
                let rk = format!("{next}{REF_ALIAS_SUF}");
                if aliases.contains_key(&rk) {
                    break Some(rk);
                }
                if !aliases.contains_key(&next) {
                    break None;
                }
                cur = next;
            };
            if let Some(rk) = found {
                let mut stack = Vec::new();
                if let Some(arms) = resolve(aliases, nominal, &rk, &mut memo, &mut stack) {
                    inherit_ref.push((own, arms.join(&ALIAS_ALT_SEP.to_string())));
                }
            }
        }
    }
    for (k, v) in new_vals.into_iter().chain(inherit).chain(inherit_ref) {
        if candor_report::env::trace("CANDOR_R1483_INSTR") {
            eprintln!("R1483CHASE\t{}\t{}\t{}", k.replace(DEREF_ALIAS_SUF, "~deref"), aliases.get(&k).map_or("-", |s| s.as_str()).replace(ALIAS_ALT_SEP, "|"), v.replace(ALIAS_ALT_SEP, "|")); // §E1 REACH
        }
        aliases.insert(k, v);
        moved += 1;
    }
    moved
}

/// R99 (SHAPE 2) — re-expand ONE file's recorded TYPE PATHS against the crate-wide module-alias map.
///
/// THE DEFECT THIS CLOSES. Pass A runs per file, in isolation, so `type_path`/`record_return` expand a
/// written type against THAT FILE'S OWN `use` map and nothing else. `mod_aliases` is a crate-wide fact —
/// it does not exist until every file has been walked — so a type spelled through a module alias was
/// recorded UNRESOLVED and stayed that way for the whole run:
///
///     src/facade.rs   pub use std::process::Command;
///     src/main.rs     struct Holder { c: facade::Command }
///                     impl Holder { fn run_aliased(&mut self) { let _ = self.c.status(); } }
///
/// `fields["Holder"]["c"]` held the literal string `facade::Command`, `self.c` typed to a name with no
/// impl anywhere, and `run_aliased` was ABSENT from `functions[]` — while the paired control
/// (`c: std::process::Command`) reported `Exec`, and so did the same alias written as a LOCAL
/// (`let c: facade::Command`), because a local's type is decoded in Pass B where the seed is present.
/// Measured, EXECUTED, by the syscall oracle driver `pf_alias_field`.
///
/// WHY HERE AND NOT AT THE DECODE SITE. The obvious cheaper repair — re-expand the recorded string where
/// `CallCollector` reads it — resolves a path written in the DECLARING file against the CALLING file's
/// `use` map, so a bare local type `Widget` in `a.rs` would be rewritten by an unrelated
/// `use somecrate::Widget;` in `b.rs`. The declaring file's module path is the only context in which the
/// recorded path means anything, and this is the last place that still knows it.
///
/// It is the SAME authority, not a second one: `seed_mod_aliases` + `expand`, seeded with the DECLARING
/// file's `modpath`, exactly as Pass B seeds it for the file it is walking. Only the four index families
/// whose values are type PATHS are rewritten — `fields`, `field_elem`, `rets`, `enum_tmp`. The trait
/// indexes, `deref_target` and `prim_aliases` hold bare LEAVES rather than paths, so an alias map keyed
/// by qualified name cannot say anything about them.
///
/// Returns `None` when nothing moved, which is the case for every file in a crate with no module alias —
/// the caller then keeps the original and does not re-merge at all.
pub(crate) fn alias_expand_decls(
    fd: &FileDecls,
    modpath: &str,
    aliases: &HashMap<String, String>,
    deps: &std::collections::HashSet<String>,
) -> Option<FileDecls> {
    let mut uses: HashMap<String, String> = HashMap::new();
    crate::lang::seed_mod_aliases(aliases, modpath, &mut uses);
    // SOUNDNESS R1657 stage 2 — the re-export table answers through `expand` without being seeded here.
    if uses.is_empty() && crate::lang::reexport_names_cell().read().map_or(true, |t| t.is_empty()) {
        return None;
    }
    // VEIN A — the declaring file's module path too, so a `crate::`-anchored path this re-expansion
    // rewrites keeps its `crate::` head exactly as Pass A wrote it, instead of being stripped back to
    // the relative spelling (which then compares unequal to its anchored twin in `merge_decls`).
    crate::lang::seed_modpath(modpath, &mut uses);
    // A rewritten path, or None when `expand` leaves it alone. An ALIAS-ONLY `uses` map is deliberate:
    // a general `use` map here would re-apply an unrelated file's imports to this file's paths.
    //
    // THE SECOND ATTEMPT IS NOT BELT-AND-BRACES. Pass A already ran `expand` on the written type, and
    // `expand` STRIPS a `crate::`/`self::`/`super::` prefix — so a field written `crate::facade::Widget`
    // in a SIBLING module is recorded as `facade::Widget`, and the alias for it is seeded under
    // `crate::facade::Widget` (a sibling's relative spelling is not, and must not be, bound). Without the
    // retry the whole sibling-module spelling stays unresolved, which the over-charge control's second arm
    // caught: it asserts the qualified spelling still RESOLVES, precisely so the control cannot pass by
    // the mechanism being inert (brief §E3).
    //
    // THE BOUND, STATED RATHER THAN CLAIMED AWAY: the retry asserts the recorded path is crate-local, and
    // after Pass A's strip nothing distinguishes `crate::facade::Widget` from a bare `facade::Widget`
    // naming an EXTERN CRATE `facade`. Hijacking one would need a crate that has a root module `facade`
    // declaring `Widget`, an extern crate `facade` also exporting `Widget`, and a submodule writing the
    // bare spelling — and `qualified_alias`'s rooted lookup answers only for keys this crate declared, so
    // the wrong answer would be this crate's own `facade::Widget`. Nothing in the 256-crate corpus reaches
    // it, and it is an ATTRIBUTION between two same-named items rather than an invented effect.
    //
    // A MULTI-ARM RESULT IS REFUSED, AND THE A/B IS WHY. R105 keeps every `#[cfg]` arm of a duplicated
    // alias in one `\u{1}`-joined value and adjudicates at the CALL SITE, where the leaf is in hand. A
    // decl INDEX has no such site: a joined string lands in `fields` and every consumer — `tail2`,
    // `local_types`, the receiver-type chain — reads it as one path. Measured on the 256-crate corpus:
    // async-lock's `state: AtomicUsize` (through `mod sync { #[cfg(not(loom))] pub use core::sync::atomic;
    // #[cfg(loom)] pub use loom::sync::atomic; }`) and bytes' `Bytes::data_mut` went
    // `inferred: ["Unknown"], unresolved: true` -> `inferred: [], invisible: ["loom"]` on 5 rows — the
    // effect is genuinely absent either way (`with_mut` is a pure local trait method on the arm that
    // actually compiles), but `deny Unknown` flips 1 -> 0, which is a DISCLOSURE LOSS whatever the
    // underlying truth is. Refusing leaves those rows exactly as they were.
    // SOUNDNESS R1488 — …AND THAT REFUSAL IS NOW LIFTED FOR A PLAIN (UN-LAYERED) ENTRY. The paragraph above was written
    // 2026-09-02, when a joined value in a decl index was read as ONE path by every consumer. R372 (2026-09-15) then made
    // the decl index carry exactly that spelling — Pass A types a field/return through `uses_ty`, whose collided names hold
    // the `ALIAS_ALT_SEP`-joined arm set — and R1474 made the field/return/destructor consumers adjudicate it per arm. So a
    // `#[cfg]`-duplicated `use … as A1` reached every position, while the SAME duplication spelled `#[cfg(unix)] type A1 =
    // R; #[cfg(not(unix))] type A1 = Q;` (which only this re-expansion can see — Pass A's own map holds no `type` alias)
    // was refused here, left the field/return typed by the bare name `A1`, and every consumer of it was dropped with no
    // edge and no disclosure (EXECUTED: `rustagent-aliasres/fx2`, field/return/letret silent, the `use … as` twin charged
    // in the same cells). Two routes answering one question differently is the defect the family closes by unifying (R347).
    // A LAYERED entry (`Vec<A1>`) keeps the refusal: `rewrap` puts the layer codes after the WHOLE string, which is not a
    // shape any element consumer splits. Kill switch `CANDOR_R1488_OFF` (attribution).
    let r1488 = !candor_report::env::switch("CANDOR_R1488_OFF");
    // SOUNDNESS R1487 — a field/return typed through a `type A = &'a T;` alias: the POINTEE (arms joined) and whether
    // `.clone()` on it is peeled. Asked BEFORE the path entry, which for a chain names only the next alias.
    // (arms joined, every arm a reference, clone-peeled); a mixed reference/nominal `#[cfg]` twin is the union of both
    // (`lang::ref_alias_union`) and keeps Pass A's OWNED facts — the nominal arm owns its value.
    let ref_of = |p: &str| -> Option<(String, bool, bool)> {
        let one = |q: &str| crate::lang::ref_alias_union(q, &crate::lang::expand(q, &uses), &uses);
        one(p).or_else(|| (p.contains("::") && !p.starts_with("crate::")).then(|| one(&format!("crate::{p}"))).flatten())
    };
    let re_plain = |p: &str, multi: bool| {
        if let Some((pt, _, _)) = ref_of(p).filter(|(pt, _, _)| multi || !pt.contains(crate::decls::ALIAS_ALT_SEP)) {
            return Some(pt);
        }
        // SOUNDNESS R978 — a field/return typed through a `type A = Arc<T>;` alias re-expands to the
        // POINTEE, as `type_path` peels the written `Arc<T>`. Asked first: the plain alias entry would
        // otherwise rewrite it to the bare wrapper, which has no impl in the crate.
        if let Some(e) = crate::lang::deref_alias_target(p, &uses) {
            if crate::lang::is_deref_wrapper_leaf(&crate::lang::expand(p, &uses)) {
                return Some(e);
            }
        }
        let try_one = |q: &str| {
            let e = crate::lang::expand(q, &uses);
            (e != q && (multi || !e.contains(crate::decls::ALIAS_ALT_SEP))).then_some(e)
        };
        if let Some(e) = try_one(p) {
            return Some(e);
        }
        // SOUNDNESS R1657 stage 2 — the `crate::` retry is a guess that a stripped path was crate-rooted, and the
        // re-export table now answers for PRIVATE bindings too: notify's `kqueue.rs` (module `kqueue`, dependency `kqueue`)
        // types a field `kqueue::Watcher` — the DEPENDENCY's — and `use super::Watcher;` in that module made the retry
        // rewrite it to the crate's own `Watcher` trait, dropping `invisible:[kqueue]` from every caller. A head that names
        // a manifest dependency is not retried.
        let dep_head = !crate::lang::r1657s2_off() && deps.contains(p.split("::").next().unwrap_or(""));
        if p.contains("::") && !dep_head {
            if let Some(e) = try_one(&format!("crate::{p}")).filter(|e| e != p) {
                return Some(e);
            }
        }
        // A ONE-segment recorded type (`ident: Ident` under `use super::*`, or `crate::Ident` with its head stripped) that
        // the crate ROOT binds by a local named re-export (`pub use crate::ident::Ident;`): the re-export TABLE's root key,
        // already chased (`-> proc_macro2::Ident`). A type this module declares itself is recorded anchored
        // (`crate::<modpath>::Name`) and never reaches here; a bare name that is not the root's can only be a std
        // prelude name or a GENERIC PARAMETER (`buf: B` under `B: BufRead`, which Pass A records bare like any name). So the
        // answer must be a TYPE: every arm that is crate-local must name a type-namespace declaration of its module
        // (`NsIndex::types`) — bstr's root `pub use crate::ext_slice::B` is a FN, and taking it for `buf: B` deleted the
        // `dispatch:BufRead.read_until` hedge of `ByteLines::next` (first A/B of this change) — and an arm into a dependency
        // or std is taken only for a name longer than one character, the generic-parameter convention, because a
        // dependency's namespaces are not visible here. The prelude's type names are refused outright. The TABLE alone
        // answers — not `expand`'s root GLOB route, which would rewrite every bare name of every module. EXECUTED: a field
        // typed this way named no type, its method call formed nothing, and the row read absent (`rustagent-i1s2b/fx/fxre`,
        // `fxs3`; syn `UseName::to_tokens` once the cross-file cfg lift typed its field).
        if !p.contains("::") && !crate::lang::root_reexport1_off() && !crate::lang::is_prelude_type_name(p) {
            let hit = crate::lang::reexport_names_cell().read().ok().and_then(|t| t.get(p).cloned());
            let is_type = |v: &str| {
                let ns = crate::lang::ns_cell().read();
                v.split(crate::decls::ALIAS_ALT_SEP).filter(|a| !a.is_empty()).all(|a| match a.strip_prefix("crate::") {
                    Some(q) => {
                        let (m, n) = q.rsplit_once("::").unwrap_or(("", q));
                        ns.as_ref().ok().and_then(|g| g.as_ref().map(|ns| ns.types.get(m).is_some_and(|t| t.contains(n)))).unwrap_or(false)
                    }
                    None => p.chars().count() > 1,
                })
            };
            if let Some(v) = hit.map(|v| v.strip_prefix(crate::decls::REEXPORT_VALUE_ONLY).map_or(v.clone(), str::to_string)).filter(|v| is_type(v)) {
                if multi || !v.contains(crate::decls::ALIAS_ALT_SEP) {
                    if candor_report::env::trace("CANDOR_R1657S2_INSTR") {
                        eprintln!("ROOTREEXP1DECL\t{modpath}\t{p}\t{}", v.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
                    }
                    return Some(v);
                }
            }
        }
        None
    };
    // SOUNDNESS R1652/R1657 — a value qualified AT ITS ORIGIN in this very file (`crate::<modpath>::<Name>`, one segment
    // past the module: `lang::anchor_origin`) names this module's own declaration, which no alias can redirect (E0255).
    // Re-expanding it through a ROOT alias of the module's head (core2's `#[cfg(std)] pub use std::io as io;` beside its
    // own `mod io`) sent `crate::io::buffered::BufWriter` to `std::io::buffered::BufWriter`: the field's edge vanished
    // (EXECUTED, fixture `rootio`: `deny Fs lw_flush` 1 -> 0 on the first cut).
    let own_prefix = if modpath.is_empty() { "crate::".to_string() } else { format!("crate::{modpath}::") };
    // …but a name an ALIAS is declared under at exactly that path (`pub type Array = Vec<Json>;`, written `self::Array`)
    // is an alias, not a nominal declaration, and its own re-expansion stands (rustc-serialize's `Json::Array(self::Array)`
    // payload lost its `Vec` typing on the second cut, and `Json::encode` its edges).
    let own_origin = |p: &str| {
        !candor_report::env::switch("CANDOR_R1657_OFF")
            && p.strip_prefix(&own_prefix).is_some_and(|rest| !rest.is_empty() && !rest.contains("::") && !rest.contains(crate::decls::ALIAS_ALT_SEP))
            && !uses.contains_key(p)
            && !p.strip_prefix("crate::").is_some_and(|q| uses.contains_key(q))
    };
    let re = |p: &str| -> Option<String> {
        if own_origin(crate::lang::strip_wrapped(p)) {
            return None;
        }
        // R893 / R1023 — a LAYERED element keeps its layers through the re-expansion of its leaf.
        if crate::lang::is_wrapped(p) {
            return re_plain(crate::lang::strip_wrapped(p), false).map(|e| crate::lang::rewrap(p, &e));
        }
        let e = re_plain(p, r1488);
        if r1488 && candor_report::env::trace("CANDOR_R1488_INSTR") {
            if let Some(e) = e.as_deref().filter(|e| e.contains(crate::decls::ALIAS_ALT_SEP)) {
                eprintln!("R1488DECL\t{p}\t{}", e.replace(crate::decls::ALIAS_ALT_SEP, "|")); // §E1 REACH
            }
        }
        e
    };
    let moves_nested = |src: &HashMap<String, HashMap<String, String>>| {
        src.values().any(|m| m.values().any(|v| re(v).is_some()))
    };
    let moves_amb = |src: &HashMap<String, Option<String>>| {
        src.values().any(|v| v.as_deref().is_some_and(|t| re(t).is_some()))
    };
    if !moves_nested(&fd.fields)
        && !moves_nested(&fd.field_elem)
        && !moves_nested(&fd.qual.fields)
        && !moves_nested(&fd.qual.field_elem)
        && !moves_amb(&fd.rets)
        && !moves_amb(&fd.enum_tmp)
    {
        return None;
    }
    let mut out = fd.clone();
    // SOUNDNESS R1487 — the ownership facts Pass A read off the WRITTEN type (`A`, which it could not resolve) are
    // re-read for a reference alias: the field holds a BORROW (its drop glue drops no pointee, R718), `.clone()` on it
    // clones the reference's target unless the alias is peeled (R1477), and a return hands out a borrow (R1120).
    // Collected from the ORIGINAL entries, before the rewrite below replaces them with the pointee.
    let mut field_refs: Vec<(String, String, bool, bool)> = Vec::new(); // (struct, field, elem?, peeled)
    for (elem, src) in [(false, &fd.fields), (true, &fd.field_elem)] {
        for (st, m) in src {
            for (f, v) in m {
                if let Some((_, true, peeled)) = ref_of(crate::lang::strip_wrapped(v)) {
                    field_refs.push((st.clone(), f.clone(), elem, peeled));
                }
            }
        }
    }
    let ret_refs: Vec<String> = fd
        .rets
        .iter()
        .filter(|(k, v)| {
            v.as_deref().is_some_and(|t| ref_of(t).is_some_and(|(_, all_ref, _)| all_ref))
                && fd.rets.contains_key(&crate::model::ret_borrow_key(k))
        })
        .map(|(k, _)| k.clone())
        .collect();
    for m in out.fields.values_mut().chain(out.field_elem.values_mut()).chain(out.qual.fields.values_mut()).chain(out.qual.field_elem.values_mut()) {
        for v in m.values_mut() {
            if let Some(e) = re(v) {
                *v = e;
            }
        }
    }
    for v in out.rets.values_mut().chain(out.enum_tmp.values_mut()) {
        if let Some(t) = v.as_deref().and_then(re) {
            *v = Some(t);
        }
    }
    for (st, f, elem, peeled) in field_refs {
        let fb = out.field_borrows.entry(st).or_default().entry(f).or_default();
        if elem {
            fb.elem = Some(true);
        } else {
            fb.leaf = Some(true);
            fb.shared = Some(peeled);
        }
    }
    for k in ret_refs {
        out.rets.insert(crate::model::ret_borrow_key(&k), Some(crate::model::RET_BORROWED.to_string()));
    }
    Some(out)
}

/// SOUNDNESS R1624 — the value a qualified field entry holds when two declarations of ONE path disagree on it.
pub(crate) const QUAL_TOMB: &str = "\u{0}tomb";

/// SOUNDNESS R1624 — `fields` / `field_elem` / `trait_fields` / `field_elem_trait` keyed by each struct's MODULE-QUALIFIED
/// path (`pg::Executor`; the crate root's bare `Executor`) instead of its leaf, as that one declaration wrote them
/// (`decls::QUAL_FIELDS`). The leaf-keyed indexes keep the LAST same-leaf declaration merged, so a same-leaf twin's
/// `self.f` read its sibling's field type; these are read where the owner's path is PROVEN (`CallCollector::owner_qual`).
/// Every struct the walk saw has a `fields` entry here, possibly empty, so `fields.contains_key(q)` says "declared". Two
/// declarations of ONE path (`#[cfg]` arms of one struct) that disagree on a field record `QUAL_TOMB` for it.
/// Not rewritten by scan.rs's post-merge passes (R476's impl-bound join, R1495's alias moves), so a reader checks the
/// leaf-keyed entry still says the same KIND of thing before trusting one.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct QualIndexes {
    pub(crate) fields: FieldIndex,
    pub(crate) field_elem: FieldElemIndex,
    pub(crate) trait_fields: TraitFieldIndex,
    pub(crate) field_elem_trait: FieldElemTraitIndex,
    /// The struct's own TYPE PARAMETERS, by qual. A field typed by one (`delegate: X`) is filed in `fields` as the
    /// parameter's NAME, which names no type: its dispatch is the bound route's (R476), so it is not a CONCRETE field
    /// for `CallCollector::qual_trait_field_in` (measured: serde_path_to_error's `de::CaptureKey::deserialize_any` lost its
    /// `Deserializer` dispatch hedge when `delegate: X` was read as concrete).
    #[serde(default)]
    pub(crate) params: HashMap<String, Vec<String>>,
    /// SOUNDNESS R1630/R1631 — each named field's written type ARGUMENTS (`decls::field_type_args`'s encoding, the value
    /// the leaf-keyed `model::field_args_key` fact holds), by qual. The leaf-keyed fact is WITHDRAWN when same-leaf twins
    /// disagree, so a proven owner reads its own here (`CallCollector::owner_field_args`). Same tomb rule.
    #[serde(default)]
    pub(crate) field_args: HashMap<String, HashMap<String, String>>,
    /// SOUNDNESS R1723 — the quals declared where the DEFAULT build does not compile them (a file, inline `mod` or the struct
    /// itself under a `#[cfg(feature = ..)]` the manifest declares and its default set does not enable — `lang::CfgOffScope`,
    /// `lang::is_cfg_inactive`). A same-leaf twin set's drop glue unions the arms the manifest cannot settle and drops these
    /// (SPEC §4 ⟨0.38⟩, the R140/R977 default-build clause); a platform arm (`unix`) is never here.
    #[serde(default)]
    pub(crate) cfg_off: std::collections::BTreeSet<String>,
}

impl QualIndexes {
    /// Whether `v` (a `fields` / `field_elem` value, layers allowed) is one of `qual`'s own type parameters.
    pub(crate) fn names_param(&self, qual: &str, v: &str) -> bool {
        let bare = crate::lang::strip_wrapped(v);
        self.params.get(qual).is_some_and(|ps| ps.iter().any(|p| p == bare))
    }

    /// File one declaration's entries under `qual`.
    pub(crate) fn file(
        &mut self,
        qual: &str,
        f: Option<&HashMap<String, String>>,
        e: Option<&HashMap<String, String>>,
        t: Option<&HashMap<String, Vec<String>>>,
        et: Option<&HashMap<String, Vec<String>>>,
    ) {
        let tomb_s = QUAL_TOMB.to_string();
        let tomb_v = vec![QUAL_TOMB.to_string()];
        merge_qual_entry(&mut self.fields, qual, f.unwrap_or(&HashMap::new()), &tomb_s, true);
        merge_qual_entry(&mut self.field_elem, qual, e.unwrap_or(&HashMap::new()), &tomb_s, false);
        merge_qual_entry(&mut self.trait_fields, qual, t.unwrap_or(&HashMap::new()), &tomb_v, false);
        merge_qual_entry(&mut self.field_elem_trait, qual, et.unwrap_or(&HashMap::new()), &tomb_v, false);
    }

    /// SOUNDNESS R1630/R1631 — file one field's written arguments under `qual` (same tomb rule).
    pub(crate) fn file_args(&mut self, qual: &str, field: &str, args: &str) {
        let m: HashMap<String, String> = std::iter::once((field.to_string(), args.to_string())).collect();
        merge_qual_entry(&mut self.field_args, qual, &m, &QUAL_TOMB.to_string(), false);
    }

    /// Fold another file's `QualIndexes` in (same rule).
    pub(crate) fn merge(&mut self, o: &QualIndexes) {
        let tomb_s = QUAL_TOMB.to_string();
        let tomb_v = vec![QUAL_TOMB.to_string()];
        for (q, m) in &o.field_args {
            merge_qual_entry(&mut self.field_args, q, m, &tomb_s, false);
        }
        for (q, m) in &o.fields {
            merge_qual_entry(&mut self.fields, q, m, &tomb_s, true);
        }
        for (q, m) in &o.field_elem {
            merge_qual_entry(&mut self.field_elem, q, m, &tomb_s, false);
        }
        for (q, m) in &o.trait_fields {
            merge_qual_entry(&mut self.trait_fields, q, m, &tomb_v, false);
        }
        for (q, m) in &o.field_elem_trait {
            merge_qual_entry(&mut self.field_elem_trait, q, m, &tomb_v, false);
        }
        self.cfg_off.extend(o.cfg_off.iter().cloned()); // R1723
        for (q, ps) in &o.params {
            let e = self.params.entry(q.clone()).or_default();
            for p in ps {
                if !e.contains(p) {
                    e.push(p.clone());
                }
            }
        }
    }
}

/// SOUNDNESS R1624 — fold one declaration's map into a qualified index. A field two declarations of the same qualified path
/// type differently (`#[cfg]` arms of one struct) is tombstoned, never picked; agreement keeps it. Order-independent. With
/// `always`, the path gets an entry even when the map is empty (the "declared" fact `QualIndexes` documents).
fn merge_qual_entry<V: Clone + PartialEq>(ix: &mut HashMap<String, HashMap<String, V>>, qual: &str, m: &HashMap<String, V>, tomb: &V, always: bool) {
    if m.is_empty() && !always {
        return;
    }
    let e = ix.entry(qual.to_string()).or_default();
    for (k, v) in m {
        match e.get(k) {
            Some(prev) if prev != v => {
                e.insert(k.clone(), tomb.clone());
            }
            Some(_) => {}
            None => {
                e.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Merge one file's `FileDecls` into the crate accumulator, replaying EXACTLY the accumulation semantics
/// `collect_decls` used when it wrote a shared map directly — so calling this over the per-file decls in
/// WALK ORDER yields a result byte-identical to the old sequential `collect_decls` loop:
///   * `fields`/`field_elem`/`trait_fields`: nested `insert` (last writer in walk order wins) — same as
///     the original `entry().or_default().insert(..)`.
///   * `rets`/`enum_tmp`: the `record_return` ambiguity rule — a leaf seen with two DIFFERENT types (or
///     already `None` in any contributor) collapses to `None`. Order-independent in result.
///   * `trait_impls`: append in walk order (the Vec's order is preserved exactly as the original push).
///   * `trait_decls`: sum counts, union method names (commutative).
pub(crate) fn merge_decls(acc: &mut MergedDecls, fd: &FileDecls) {
    acc.qual.merge(&fd.qual); // R1624
    for (s, fmap) in &fd.fields {
        let e = acc.fields.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.insert(k.clone(), v.clone());
        }
    }
    // SOUNDNESS R718 — OWNED WINS, which is the opposite merge from `fields` one loop up and
    // deliberately so. `fields` keeps the LAST contributor's type because a wrong receiver type is a
    // wrong classification either way; this index decides whether a DROP is charged, and the two
    // errors are not symmetric. Under the R213 leaf collision (`a::Inner { v: Vec<Closer> }` beside
    // `b::Inner { n: u32 }`) letting the borrowing declaration win would WITHDRAW the owning twin's
    // charge — a silent under-report — while letting the owning one win keeps the pre-existing,
    // disclosed over-charge. `&=` is that rule: one owning declaration anywhere clears the key.
    for (s, fmap) in &fd.field_borrows {
        let e = acc.field_borrows.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.entry(k.clone()).or_default().merge(*v);
        }
    }
    for (s, fmap) in &fd.field_elem {
        let e = acc.field_elem.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.insert(k.clone(), v.clone());
        }
    }
    for (s, fmap) in &fd.field_elem_trait {
        let e = acc.field_elem_trait.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.insert(k.clone(), v.clone());
        }
    }
    // `record_amb` — SOUNDNESS R182. The CROSS-FILE half of `record_return`'s conflict recording: two
    // files each declaring one `mk` see no collision of their own, and the withdrawal happens HERE. The
    // candidate has to be filed at both places or a two-file collision (the commonest shape there is)
    // would leave the drop route unable to tell a withdrawal from an absence. Only `rets` records —
    // `enum_tmp` has its own R90 disclosure and no drop route.
    let merge_amb = |dst: &mut HashMap<String, Option<String>>,
                     src: &HashMap<String, Option<String>>,
                     record_amb: bool| {
        for (leaf, val) in src {
            // SOUNDNESS R1196 — a declared error-type fact is a UNION across files (`model::RET_ERR`): its one reader is a
            // disclosure, and withdrawing it on a same-leaf twin is the silence it exists to close.
            if crate::model::is_ret_err_key(leaf) {
                let v = match (dst.get(leaf), val) {
                    (Some(Some(prev)), Some(tp)) => Some(crate::model::union_err_types(prev, tp)),
                    (Some(Some(prev)), None) => Some(prev.clone()),
                    (_, v) => v.clone(),
                };
                dst.insert(leaf.clone(), v);
                continue;
            }
            // SOUNDNESS R451 — an impl-METHOD-EXISTS key is a claim that `Type::method` names ONE unit,
            // which is the condition `by_tail2` resolution actually imposes. A second contributor is
            // therefore a WITHDRAWAL, never a re-affirmation: mio-0.8.11 declares `Selector::deregister`
            // in epoll.rs, kqueue.rs AND poll.rs, so the call resolves to nothing and is dropped
            // silently — the very outcome the gate reading this key exists to avoid.
            if crate::model::is_impl_fn_key(leaf) {
                let dup = dst.contains_key(leaf);
                dst.insert(leaf.clone(), if dup { None } else { val.clone() });
                continue;
            }
            // A sentinel entry (`<unit>x`, `<amb>x\x1fT`) is a fact about a key space no candidate
            // recording applies to; it merges like any other value but must never itself be recorded as
            // a candidate, or the key would nest.
            // SOUNDNESS R451 — `is_impl_ret_key` joins the `<amb>` refusal for the same reason: an
            // impl-qualified entry is a fact about a key space no candidate recording applies to, and
            // filing a conflict on one under `amb_ret_key` would NEST one sentinel inside the other and
            // leave `ambiguous_return_leaves` an entry no fn leaf can ever match.
            let plain = record_amb
                && crate::model::split_amb_ret_key(leaf).is_none()
                && !crate::model::is_impl_ret_key(leaf);
            match val {
                None => {
                    // The contributor is already ambiguous, so its OWN candidates ride in as ordinary
                    // `<amb>` entries — but whatever `dst` had recorded under this leaf is about to be
                    // withdrawn here and would otherwise vanish unrecorded.
                    if plain {
                        if let Some(Some(prev)) = dst.get(leaf) {
                            let prev = prev.clone();
                            crate::decls::note_amb_ret(dst, leaf, &prev);
                        }
                    }
                    dst.insert(leaf.clone(), None); // contributor already ambiguous → ambiguous
                }
                Some(tp) => match dst.get(leaf) {
                    None => {
                        dst.insert(leaf.clone(), Some(tp.clone()));
                    }
                    // VEIN A — a CRATE-ANCHORED spelling and another local spelling of one LEAF are not a conflict for `rets`.
                    // Anchoring split what relative spellings used to share: rustix's two backends'
                    // `ret_owned_fd` return `crate::backend::fd::OwnedFd` and
                    // `crate::backend::libc::fd::OwnedFd`, which are the same re-exported `OwnedFd`
                    // (cfg arms of one polyfill); withdrawing the leaf cost R165's construct marker and the
                    // `OwnedFd::drop` edge in four rustix versions. Every reader of `rets` keys on the
                    // type's LEAF (`local_type_leaf`, `local_types`), so agreeing on it is agreeing.
                    // SOUNDNESS R1652/R1657 — the same agreement, spelled as the BARE leaf (`decls::rets_leaf_join`): keeping
                    // `prev` (the rule below) handed a reader that proves an owner from an anchored path the FIRST file's twin.
                    Some(Some(prev))
                        if crate::model::split_amb_ret_key(leaf).is_none()
                            && !candor_report::env::switch("CANDOR_R1657_OFF")
                            && crate::decls::rets_leaf_join(prev, tp).is_some() =>
                    {
                        let j = crate::decls::rets_leaf_join(prev, tp);
                        dst.insert(leaf.clone(), j);
                    }
                    Some(Some(prev))
                        if prev != tp
                            && record_amb
                            && (prev.starts_with("crate::") || tp.starts_with("crate::"))
                            // both MODULE-QUALIFIED local paths — a bare leaf beside an anchored one
                            // (`CompactString` / `crate::CompactString`) conflicted before anchoring
                            // existed and still does, so this restores only what anchoring split
                            && prev.trim_start_matches("crate::").contains("::")
                            && tp.trim_start_matches("crate::").contains("::")
                            && !matches!(prev.split("::").next(), Some("std" | "core" | "alloc"))
                            && !matches!(tp.split("::").next(), Some("std" | "core" | "alloc"))
                            && !prev.contains(crate::decls::ALIAS_ALT_SEP)
                            && !tp.contains(crate::decls::ALIAS_ALT_SEP)
                            && prev.rsplit("::").next() == tp.rsplit("::").next() => {}
                    Some(Some(prev)) if prev != tp => {
                        if plain {
                            let prev = prev.clone();
                            crate::decls::note_amb_ret(dst, leaf, &prev);
                            crate::decls::note_amb_ret(dst, leaf, tp);
                        }
                        dst.insert(leaf.clone(), None); // conflicting types — drop
                    }
                    Some(Some(_)) => {} // same type — keep
                    Some(None) => {
                        // Already ambiguous — still record, or a THIRD contributing file's candidate
                        // would be invisible to the disclosure.
                        if plain {
                            crate::decls::note_amb_ret(dst, leaf, tp);
                        }
                    }
                },
            }
        }
    };
    merge_amb(&mut acc.rets, &fd.rets, true);
    merge_amb(&mut acc.enum_tmp, &fd.enum_tmp, false);
    // R77: the Vec-valued twin of `merge_amb` — same ambiguity rule (a leaf seen with two DIFFERENT leaf
    // sets, or already `None` in any contributor, collapses to `None`), for `enum_variant_traits`.
    let merge_amb_vec = |dst: &mut HashMap<String, Option<Vec<String>>>, src: &HashMap<String, Option<Vec<String>>>| {
        for (leaf, val) in src {
            match val {
                None => {
                    dst.insert(leaf.clone(), None);
                }
                Some(leaves) => match dst.get(leaf) {
                    None => {
                        dst.insert(leaf.clone(), Some(leaves.clone()));
                    }
                    Some(Some(prev)) if prev != leaves => {
                        dst.insert(leaf.clone(), None); // conflicting leaf sets — drop
                    }
                    Some(Some(_)) => {} // same leaves — keep
                    Some(None) => {}    // already ambiguous — stays
                },
            }
        }
    };
    merge_amb_vec(&mut acc.enum_variant_traits, &fd.enum_variant_traits);
    for (tr, tys) in &fd.trait_impls {
        acc.trait_impls.entry(tr.clone()).or_default().extend(tys.iter().cloned());
    }
    for (tr, at) in &fd.trait_assoc_types {
        let e = acc.trait_decls.entry(tr.clone()).or_default();
        for (a, ls) in at {
            let slot = e.assoc_types.entry(a.clone()).or_default();
            for l in ls {
                if !slot.contains(l) {
                    slot.push(l.clone());
                }
            }
        }
    }
    for (tr, assoc) in &fd.trait_assoc {
        acc.trait_decls.entry(tr.clone()).or_default().assoc.extend(assoc.iter().cloned()); // set union (R776)
    }
    for (tr, dq) in &fd.trait_decl_quals {
        let e = acc.trait_decls.entry(tr.clone()).or_default();
        for q in dq {
            if !e.decl_quals.contains(q) {
                e.decl_quals.push(q.clone());
            }
        }
    }
    for (tr, sp) in &fd.trait_super_paths {
        let e = acc.trait_decls.entry(tr.clone()).or_default();
        for p in sp {
            if !e.super_paths.contains(p) {
                e.super_paths.push(p.clone());
            }
        }
    }
    for (tr, (count, methods, supers)) in &fd.trait_decls {
        let e = acc.trait_decls.entry(tr.clone()).or_default();
        e.count += count;
        for m in methods {
            e.methods.insert(m.clone());
        }
        for s in supers {
            if !e.supertraits.contains(s) {
                e.supertraits.push(s.clone());
            }
        }
    }
    for (s, fmap) in &fd.trait_fields {
        let e = acc.trait_fields.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.insert(k.clone(), v.clone());
        }
    }
    for (s, fmap) in &fd.dyn_trait_fields {
        let e = acc.dyn_trait_fields.entry(s.clone()).or_default();
        for (k, v) in fmap {
            e.insert(k.clone(), v.clone());
        }
    }
    for a in &fd.prim_aliases {
        acc.prim_aliases.insert(a.clone()); // set union — order-independent
    }
    for n in &fd.extern_fns {
        acc.extern_fns.insert(n.clone()); // set union — order-independent
    }
    for n in &fd.macro_modules {
        acc.macro_modules.insert(n.clone()); // set union — order-independent (R128)
    }
    for n in &fd.opaque_include_modules {
        acc.opaque_include_modules.insert(n.clone()); // set union — order-independent (R145)
    }
    for n in &fd.local_globs {
        acc.local_globs.insert(n.clone()); // set union — order-independent (R145)
    }
    acc.unread_seams.extend(fd.unread_seams.iter().cloned()); // set union — order-independent (R2130)
    for n in &fd.macro_hidden_types {
        acc.macro_hidden_types.insert(n.clone()); // set union — order-independent (R452)
    }
    for n in &fd.macro_hidden_fns {
        acc.macro_hidden_fns.insert(n.clone()); // set union — order-independent (R452)
    }
    for n in &fd.macro_minted_free {
        acc.macro_minted_free.insert(n.clone()); // set union — order-independent (R1853)
    }
    for n in &fd.macro_minted_members {
        acc.macro_minted_members.insert(n.clone()); // set union — order-independent (R1853)
    }
    for n in &fd.macro_l1b_mods {
        acc.macro_l1b_mods.insert(n.clone()); // set union — the counter's facts, in no digest
    }
    for n in &fd.nonnominal_impls {
        acc.nonnominal_impls.insert(n.clone()); // set union — order-independent (R828)
    }
    for n in &fd.nonpath_receivers {
        acc.nonpath_receivers.insert(n.clone()); // set union — order-independent (R1034)
    }
    for n in &fd.glob_impl_foreign {
        acc.glob_impl_foreign.insert(n.clone()); // set union — order-independent (R1345)
    }
    for n in &fd.nested_impl_members {
        acc.nested_impl_members.insert(n.clone()); // set union — order-independent (R529)
    }
    for n in &fd.body_local_drops {
        let (l, t) = n.split_once('\t').unwrap_or((n.as_str(), ""));
        acc.body_local_drops.entry(l.to_string()).or_default().extend(t.split(',').filter(|x| !x.is_empty()).map(String::from)); // R2187
    }
    acc.i1_tagged.extend(fd.i1_tagged.iter().cloned()); // set union — order-independent (I1)
    acc.i1_expanded.extend(fd.i1_expanded.iter().cloned());
    acc.i1_unexpanded.extend(fd.i1_unexpanded.iter().cloned());
    acc.i1_hidden_impls |= fd.i1_hidden_impls;
    acc.i1_foreign_macros.extend(fd.i1_foreign_macros.iter().cloned());
    acc.i1_xkeys.extend(fd.i1_xkeys.iter().cloned()); // I1 stage 2c
    acc.i1_renames.extend(fd.i1_renames.iter().cloned());
    acc.i1_gated_impls.extend(fd.i1_gated_impls.iter().cloned());
    for n in &fd.nested_impl_foreign {
        acc.nested_impl_foreign.insert(n.clone()); // set union — order-independent (R529)
    }
    for n in &fd.impl_members {
        acc.impl_members.insert(n.clone()); // set union — order-independent (R598)
    }
    for (k, v) in &fd.foreign_impls {
        // ⟨0.39⟩ UNION, never last-writer-wins: two files may implement the same foreign member for
        // different types and the entry publishes the union over both (§4 bounded CHA). Picking one would
        // withdraw the other's effect from every consumer — the direction this rung exists to close.
        let e = acc.foreign_impls.entry(k.clone()).or_default();
        for q in v {
            if !e.contains(q) {
                e.push(q.clone());
            }
        }
    }
    for (k, v) in &fd.trait_quals {
        // R503 — set union, so a leaf declared in two modules carries BOTH quals and is refused rather
        // than resolved to whichever file was merged last.
        let e = acc.trait_quals.entry(k.clone()).or_default();
        for q in v {
            e.insert(q.clone());
        }
    }
    for (k, v) in &fd.mbe_traits {
        acc.mbe_traits.entry(k.clone()).or_default().extend(v.iter().cloned()); // R1748 (a)
    }
    for (k, v) in &fd.written_trait_quals {
        // SOUNDNESS R577 — ONE rule for the merge and for a single signature's own collisions: two files
        // spelling one leaf with two crates tombstones it, exactly as two parameters of one fn do. A
        // tombstone in EITHER input is sticky, because it already means "this crate binds the leaf two
        // ways" and a second file agreeing with one of them does not settle it.
        crate::lang::merge_trait_qual(&mut acc.written_trait_quals, k.clone(), v.clone());
    }
    for n in &fd.drop_types {
        acc.drop_types.insert(n.clone()); // set union — order-independent
    }
    for (k, v) in &fd.deref_target {
        acc.deref_target.insert(k.clone(), v.clone()); // last-writer-wins (one Deref impl per type)
    }
    for n in &fd.lazy_statics {
        acc.lazy_statics.insert(n.clone()); // set union — order-independent
    }
    for n in &fd.callable_statics {
        acc.callable_statics.insert(n.clone()); // set union — order-independent
    }
    // SOUNDNESS R557 — the cross-FILE half of `collect_static_types`' within-file rule, and the same
    // rule: agreement keeps the type, disagreement refuses the NAME, and a refusal is sticky. Written as
    // a match rather than `insert` so the merge is ORDER-INDEPENDENT — whichever file lands first, two
    // differing declarations end at `None`.
    for (k, v) in &fd.static_types {
        match acc.static_types.get(k) {
            None => {
                acc.static_types.insert(k.clone(), v.clone());
            }
            Some(prev) if prev == v => {}
            // SOUNDNESS R1652/R1657 — the same leaf join as the within-file rule (`decls::rets_leaf_join`).
            Some(Some(prev))
                if !candor_report::env::switch("CANDOR_R1657_OFF")
                    && v.as_deref().is_some_and(|t| crate::decls::rets_leaf_join(prev, t).is_some()) =>
            {
                let j = v.as_deref().and_then(|t| crate::decls::rets_leaf_join(prev, t));
                acc.static_types.insert(k.clone(), j);
            }
            Some(_) => {
                acc.static_types.insert(k.clone(), None);
            }
        }
    }
    for n in &fd.callable_aliases {
        acc.callable_aliases.insert(n.clone()); // set union — order-independent
    }
    for (k, v) in &fd.const_strings {
        acc.const_strings.insert(k.clone(), v.clone()); // leaf → literal; last-writer-wins on a rare collision
    }
    for (k, v) in &fd.local_macros {
        // SOUNDNESS R208 — the collision is no longer "rare" by assertion: 324 of 1,504 corpus crates
        // define a `macro_rules!` name more than once (`#[cfg]` twins — anyhow, aho-corasick,
        // async-compression …). Last-writer-wins STAYS, so nothing this file already charges is
        // withdrawn; the name is recorded so an invocation of it can disclose.
        if acc.local_macros.get(k).is_some_and(|prev| prev != v) {
            acc.macro_twins.insert(k.clone());
        }
        // SOUNDNESS R1855 (cfg-twin lane B) — a SOURCE definition in one file and an EMITTED one of the same name in another
        // (`#[macro_use] mod defs;` whose `defs.rs` makes `kx!` through a definer, beside a `macro_rules! kx` of the parent): the
        // two are keyed apart (`EMITTED_MACRO_PREFIX`), so the same-name check above never met them, and the collector read the
        // source arm alone, silent over the emitted one's write (`kx2_pre_e`). `decls` already files the SAME-file pair under
        // `EMITTED_SHADOW_PREFIX`; this is the cross-file half, in either merge order (the check runs as each side arrives). It
        // adds R208's `ambiguous:` disclosure only: the source arm still expands, nothing is withdrawn.
        {
            let (bare, other) = match k.strip_prefix(crate::model::EMITTED_MACRO_PREFIX) {
                Some(b) => (b.to_string(), b.to_string()),
                None => (k.clone(), format!("{}{k}", crate::model::EMITTED_MACRO_PREFIX)),
            };
            if acc.local_macros.get(&other).is_some_and(|prev| prev != v) && !candor_report::env::switch("CANDOR_I1S3_SHADOW_OFF") {
                acc.macro_twins.insert(format!("{}{bare}", crate::model::EMITTED_SHADOW_PREFIX));
            }
        }
        acc.local_macros.insert(k.clone(), v.clone()); // macro NAME → arm tokens; last-writer-wins on a rare collision
    }
    acc.macro_twins.extend(fd.macro_twins.iter().cloned());
    for (k, v) in &fd.blanket_methods {
        // blanket method leaf → self-param; a cross-file collision on DIFFERENT params is ambiguous ("").
        match acc.blanket_methods.get(k) {
            Some(prev) if prev != v || v.is_empty() => { acc.blanket_methods.insert(k.clone(), String::new()); }
            Some(_) => {}
            None => { acc.blanket_methods.insert(k.clone(), v.clone()); }
        }
    }
    for (k, v) in &fd.root_reexports {
        // Only the ROOT file populates this, so there is at most one contributor — a plain insert.
        acc.root_reexports.insert(k.clone(), v.clone());
    }
    // R186 — UNION, not insert: `lib.rs` and `main.rs` are both at module path "" and both contribute.
    acc.root_decls.extend(fd.root_decls.iter().cloned());
    // Re-export EDGES are facts about distinct modules — they never collide, so they concatenate. The
    // caller walks files in a fixed order and `reexport_aliases` folds them into sorted maps, so the
    // resulting index does not depend on this order.
    acc.reexports.extend(fd.reexports.iter().cloned());
    acc.private_uses.extend(fd.private_uses.iter().cloned());
    for (q, x) in &fd.extern_aliases {
        // SOUNDNESS R1710 — a `#[cfg]` pair binding one name to two crates keeps both arms.
        match acc.extern_aliases.get_mut(q) {
            Some(prev) if !prev.split(crate::decls::ALIAS_ALT_SEP).any(|a| a == x) => {
                prev.push(crate::decls::ALIAS_ALT_SEP);
                prev.push_str(x);
            }
            Some(_) => {}
            None => {
                acc.extern_aliases.insert(q.clone(), x.clone());
            }
        }
    }
    acc.use_bound.extend(fd.use_bound.iter().cloned());
    for (placed, by) in &fd.mod_places {
        acc.mod_places.entry(placed.clone()).or_default().insert(by.clone());
    }
    for (k, v) in &fd.mod_aliases {
        // R105 — this used to be a plain insert, carrying the assertion that "a cross-file collision means
        // two declarations of one name in one module — not a program that compiles". MEASURED FALSE, by
        // the same construct the intra-file half of R105 is about: `#[cfg(unix)] #[path = "unix.rs"] mod
        // imp;` beside `#[cfg(windows)] #[path = "windows.rs"] mod imp;` puts TWO files at ONE modpath,
        // this scanner walks both branches by design, and a `pub type Handle = …` in each collides here.
        // The winner was then whichever file the walk reached last. One rule for both halves: record every
        // arm, let the call site adjudicate. `record_alias` sorts, so the merged value does not depend on
        // walk order — which the decl-index digest below requires.
        record_alias(&mut acc.mod_aliases, k.clone(), v.clone());
    }
}

/// A CANONICAL, order-stable digest of the merged decl index — the gate that decides whether a cached
/// file's FnInfos (Pass B output) are still valid. Every map is rendered with SORTED keys (and sorted
/// inner keys / value lists) so the digest depends only on the index's CONTENT, never on `HashMap`
/// iteration order or which files happened to contribute. If this digest is unchanged, every fn's
/// `Call`s resolve identically, so a cached FnInfo set is sound to reuse; if it moves, all files re-run
/// Pass B. `trait_impls`'s Vec order is load-bearing (CHA), so it is hashed in order, NOT sorted.
///
/// EVERY FIELD OF `MergedDecls` MUST BE HASHED HERE, and that is pinned by
/// `every_merged_decl_field_moves_the_decl_index_digest` rather than by this sentence. `deref_target`
/// was missing and it did NOT show up as a wrong answer, because the auto-deref chase reads
/// `merged.deref_target` LIVE in `scan_one` rather than baking it into an FnInfo — so the omission was
/// harmless by an accident of WHERE the lookup happens, not by anything preventing it. Every other
/// receiver-typing rung of the last month landed in `CallCollector`; moving this one there too would
/// have turned a stale `impl Deref for W { type Target = … }` into a replayed purity claim with no
/// change to this file to hint at it. A digest that summarises the index must summarise all of it.
pub(crate) fn decl_index_digest(m: &MergedDecls) -> String {
    let mut s = String::new();
    let nested = |s: &mut String, tag: &str, map: &HashMap<String, HashMap<String, String>>| {
        s.push_str(tag);
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        for k in keys {
            s.push('|');
            s.push_str(k);
            let inner = &map[k];
            let mut ik: Vec<&String> = inner.keys().collect();
            ik.sort();
            for f in ik {
                s.push(';');
                s.push_str(f);
                s.push('=');
                s.push_str(&inner[f]);
            }
        }
        s.push('\n');
    };
    nested(&mut s, "fields", &m.fields);
    // R1624 — the qualified indexes (the Vec-valued two rendered joined, which is unambiguous for leaf lists).
    nested(&mut s, "qual_fields", &m.qual.fields);
    nested(&mut s, "qual_field_elem", &m.qual.field_elem);
    nested(&mut s, "qual_field_args", &m.qual.field_args); // R1630/R1631
    s.push_str("qual_cfg_off"); // R1723 — a BTreeSet, so the order is fixed
    for q in &m.qual.cfg_off {
        s.push(';');
        s.push_str(q);
    }
    s.push('\n');
    for (tag, ix) in [("qual_trait_fields", &m.qual.trait_fields), ("qual_field_elem_trait", &m.qual.field_elem_trait)] {
        nested(&mut s, tag, &ix.iter().map(|(k, v)| (k.clone(), v.iter().map(|(f, l)| (f.clone(), l.join(","))).collect())).collect());
    }
    // SOUNDNESS R718 — `field_borrows` is `fields`' ownership twin and steers whether a construction is
    // charged drop glue, so it belongs in the digest for the same reason `fields` does: a Pass-B FnInfo
    // is only reusable if the index it was derived from has not moved. Rendered through the same
    // `nested` shape with the bool stringified, so the key ORDER cannot differ between the two.
    nested(&mut s, "field_borrows",
           &m.field_borrows.iter()
               .map(|(k, v)| (k.clone(),
                              v.iter().map(|(f, b)| (f.clone(), format!("{b:?}"))).collect()))
               .collect());
    nested(&mut s, "field_elem", &m.field_elem);
    // field_elem_trait — nested map whose leaf is a Vec<String> (the element dispatch leaves).
    s.push_str("field_elem_trait");
    let mut fetk: Vec<&String> = m.field_elem_trait.keys().collect();
    fetk.sort();
    for k in fetk {
        s.push('|');
        s.push_str(k);
        let inner = &m.field_elem_trait[k];
        let mut ik: Vec<&String> = inner.keys().collect();
        ik.sort();
        for f in ik {
            s.push(';');
            s.push_str(f);
            s.push('=');
            s.push_str(&inner[f].join(","));
        }
    }
    s.push('\n');
    let amb = |s: &mut String, tag: &str, map: &HashMap<String, Option<String>>| {
        s.push_str(tag);
        let mut keys: Vec<&String> = map.keys().collect();
        keys.sort();
        for k in keys {
            s.push('|');
            s.push_str(k);
            s.push('=');
            s.push_str(map[k].as_deref().unwrap_or("\u{0}AMBIG"));
        }
        s.push('\n');
    };
    amb(&mut s, "rets", &m.rets);
    amb(&mut s, "enum", &m.enum_tmp);
    // enum_variant_traits — the Vec-valued twin of `enum_tmp` (R77): a DISPATCH-typed single-field
    // tuple-variant payload's trait leaves, joined so the digest moves if the leaf SET changes.
    s.push_str("enum_variant_traits");
    let mut evtk: Vec<&String> = m.enum_variant_traits.keys().collect();
    evtk.sort();
    for k in evtk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        match &m.enum_variant_traits[k] {
            Some(leaves) => s.push_str(&leaves.join(",")),
            None => s.push_str("\u{0}AMBIG"),
        }
    }
    s.push('\n');
    // trait_impls — Vec order is significant (CHA), hash in stored order, keys sorted.
    s.push_str("trait_impls");
    let mut tik: Vec<&String> = m.trait_impls.keys().collect();
    tik.sort();
    for k in tik {
        s.push('|');
        s.push_str(k);
        for ty in &m.trait_impls[k] {
            s.push(';');
            s.push_str(ty);
        }
    }
    s.push('\n');
    // trait_decls — count + sorted method names.
    s.push_str("trait_decls");
    let mut tdk: Vec<&String> = m.trait_decls.keys().collect();
    tdk.sort();
    for k in tdk {
        let lt = &m.trait_decls[k];
        s.push('|');
        s.push_str(k);
        s.push(':');
        s.push_str(&lt.count.to_string());
        let mut ms: Vec<&String> = lt.methods.iter().collect();
        ms.sort();
        for mname in ms {
            s.push(';');
            s.push_str(mname);
        }
        let mut asc: Vec<&String> = lt.assoc.iter().collect();
        asc.sort();
        for aname in asc {
            s.push('&'); // R776 — associated fns; a distinct sigil so `fn a` and `fn a(&self)` differ
            s.push_str(aname);
        }
        for (aname, ls) in &lt.assoc_types {
            let mut ls: Vec<&String> = ls.iter().collect();
            ls.sort();
            s.push('%'); // R1037 — associated types' bounds
            s.push_str(aname);
            for l in ls {
                s.push(':');
                s.push_str(l);
            }
        }
        let mut sup: Vec<&String> = lt.supertraits.iter().collect();
        sup.sort();
        for sname in sup {
            s.push('^');
            s.push_str(sname);
        }
        let mut sp: Vec<&(String, String)> = lt.super_paths.iter().collect();
        sp.sort();
        for (l, p) in sp {
            s.push('`');
            s.push_str(l);
            s.push('=');
            s.push_str(p);
        }
        let mut dq: Vec<&String> = lt.decl_quals.iter().collect();
        dq.sort();
        for q in dq {
            s.push('@');
            s.push_str(q);
        }
    }
    s.push('\n');
    nested_tf(&mut s, &m.trait_fields);
    // SOUNDNESS R562 — the dyn-only twin changes which receivers CHA, so it must invalidate too.
    s.push_str("dyn_trait_fields");
    nested_tf(&mut s, &m.dyn_trait_fields);
    s.push_str("unbound_gen_fields");
    nested_tf(&mut s, &m.unbound_gen_fields);
    // prim_aliases — sorted set of non-nominal alias names (resolution skips local `Alias::assoc`).
    s.push_str("prim_aliases");
    let mut pak: Vec<&String> = m.prim_aliases.iter().collect();
    pak.sort();
    for a in pak {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // extern_fns — sorted set of FFI-declared fn names (a call to one DISCLOSES Unknown).
    s.push_str("extern_fns");
    let mut efk: Vec<&String> = m.extern_fns.iter().collect();
    efk.sort();
    for a in efk {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // macro_modules — R128, sorted set of module quals whose items were hidden behind an unexpanded
    // macro invocation. It is read at the CALL RESOLVER (a crate-local call into one hedges Unknown
    // instead of vanishing), so a file gaining or losing an item-position macro must re-run Pass B for
    // every OTHER file too — exactly the property this digest exists to enforce.
    s.push_str("macro_modules");
    let mut mmk: Vec<&String> = m.macro_modules.iter().collect();
    mmk.sort();
    for a in mmk {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // opaque_include_modules + local_globs — SOUNDNESS R145. Read only at the call resolver in `scan.rs`,
    // which runs every scan, so no cached FnInfo depends on them today; folded in anyway because a
    // resolver-time fact that moves without moving the digest is the shape this function exists to stop
    // the day one of them is read in Pass B.
    // unread_seams — SOUNDNESS R2130/R2131, read at the call resolver and the dispatch hedge, like the two below.
    s.push_str("unread_seams");
    for a in &m.unread_seams {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    for (name, set) in [("opaque_include_modules", &m.opaque_include_modules), ("local_globs", &m.local_globs)] {
        s.push_str(name);
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        for a in v {
            s.push('|');
            s.push_str(a);
        }
        s.push('\n');
    }
    // macro_hidden_types — R452, sorted set of type names declared in one of those modules. Read at the
    // CALL RESOLVER for the same reason `macro_modules` is, and with the same cross-file consequence: a
    // file that gains or loses an item-position macro changes which TYPES hedge, everywhere.
    s.push_str("macro_hidden_types");
    let mut mhk: Vec<&String> = m.macro_hidden_types.iter().collect();
    mhk.sort();
    for a in mhk {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // macro_hidden_fns — R452, the other half of that hedge's evidence.
    s.push_str("macro_hidden_fns");
    let mut mhf: Vec<&String> = m.macro_hidden_fns.iter().collect();
    mhf.sort();
    for a in mhf {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // macro_minted_free / macro_minted_members — R1853, the caller-side hedge's evidence: read at the call resolver, so a file that
    // gains or loses an unexpanded local item invocation changes which callers hedge, in EVERY file.
    for (name, set) in [
        ("macro_minted_free", &m.macro_minted_free),
        ("macro_minted_members", &m.macro_minted_members),
        ("macro_l1b_mods", &m.macro_l1b_mods), // rust-l1b-r1911: the counter's facts (no verdict reads them; folded so the guard stays total)
    ] {
        s.push_str(name);
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        for a in v {
            s.push('|');
            s.push_str(a);
        }
        s.push('\n');
    }
    // nested_impl_members / nested_impl_foreign — R529. Both decide whether a dispatch is certified or
    // hedged, so a file that gains or loses a body-local impl changes the verdict for its whole crate
    // AND for every chained consumer of the owning one.
    // impl_members — R598. Decides whether `{ty}::{method}` is read as this trait's implementation at
    // all, so a file that gains or loses an impl member changes what the interface-union publishes for
    // the whole crate and for every chained consumer of it.
    // I1 stage 1 — the retirement input (`retire_expanded`): which `macro_rules!`-body hedges stand depends on these.
    s.push_str(if m.i1_hidden_impls { "i1_hidden_impls|1\n" } else { "i1_hidden_impls|0\n" });
    for (label, set) in [
        ("i1_tagged", &m.i1_tagged),
        ("i1_expanded", &m.i1_expanded),
        ("i1_unexpanded", &m.i1_unexpanded),
        ("i1_foreign_macros", &m.i1_foreign_macros),
        ("i1_xkeys", &m.i1_xkeys),
        ("i1_renames", &m.i1_renames),
        ("i1_gated_impls", &m.i1_gated_impls),
    ] {
        s.push_str(label);
        for a in set {
            s.push('|');
            s.push_str(a);
        }
        s.push('\n');
    }
    for (label, set) in [
        ("nested_impl_members", &m.nested_impl_members),
        ("nested_impl_foreign", &m.nested_impl_foreign),
        ("nonnominal_impls", &m.nonnominal_impls),
        ("nonpath_receivers", &m.nonpath_receivers),
        ("glob_impl_foreign", &m.glob_impl_foreign),
        ("impl_members", &m.impl_members),
    ] {
        s.push_str(label);
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        for a in v {
            s.push('|');
            s.push_str(a);
        }
        s.push('\n');
    }
    // body_local_drops — R2187. Decides whether a release of an opaque value is hedged, crate-wide.
    s.push_str("body_local_drops");
    let mut bld: Vec<(&String, &std::collections::BTreeSet<String>)> = m.body_local_drops.iter().collect();
    bld.sort();
    for (l, t) in bld {
        s.push('|');
        s.push_str(l);
        for x in t {
            s.push(',');
            s.push_str(x);
        }
    }
    s.push('\n');
    // foreign_impls — ⟨0.39⟩, the abstractions this crate implements but does not own. Read at BOTH ends
    // of the rung (the published foreign union entry, and the consumer-side edge to its own implementors),
    // so a file that gains or loses such an impl changes what every consumer of the owning crate sees.
    s.push_str("foreign_impls");
    let mut fik: Vec<&String> = m.foreign_impls.keys().collect();
    fik.sort();
    for k in fik {
        s.push('|');
        s.push_str(k);
        let mut v: Vec<&String> = m.foreign_impls[k].iter().collect();
        v.sort();
        for q in v {
            s.push(',');
            s.push_str(q);
        }
    }
    s.push('\n');
    // trait_quals — R503. Decides the WIRE spelling of every local interface-union entry key and of
    // `dispatchesOn`, so a file that moves a trait between modules changes what consumers can join.
    s.push_str("written_trait_quals");
    let mut wtq: Vec<&String> = m.written_trait_quals.keys().collect();
    wtq.sort();
    for k in wtq {
        s.push('|');
        s.push_str(k);
        s.push(',');
        s.push_str(&m.written_trait_quals[k]);
    }
    s.push('\n');
    s.push_str("trait_quals");
    let mut tqk: Vec<&String> = m.trait_quals.keys().collect();
    tqk.sort();
    for k in tqk {
        s.push('|');
        s.push_str(k);
        for q in &m.trait_quals[k] {
            s.push(',');
            s.push_str(q);
        }
    }
    s.push('\n');
    // mbe_traits — R1748 (a). Decides the wire spelling of a `dispatchesOn` key a macro-declared trait's member forms.
    s.push_str("mbe_traits");
    let mut mtk: Vec<&String> = m.mbe_traits.keys().collect();
    mtk.sort();
    for k in mtk {
        s.push('|');
        s.push_str(k);
        for q in &m.mbe_traits[k] {
            s.push(',');
            s.push_str(q);
        }
    }
    s.push('\n');
    // drop_types — sorted set of local types with a local `impl Drop` (binding one adds the drop edge).
    s.push_str("drop_types");
    let mut dtk: Vec<&String> = m.drop_types.iter().collect();
    dtk.sort();
    for a in dtk {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // deref_target — sorted TYPE=Target pairs. A custom `impl Deref for W { type Target = U }` makes
    // `w.leaf()` dispatch to `U::leaf`, so a change here re-resolves every auto-deref call site.
    s.push_str("deref_target");
    let mut dttk: Vec<&String> = m.deref_target.keys().collect();
    dttk.sort();
    for k in dttk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.deref_target[k]);
    }
    s.push('\n');
    // lazy_statics — sorted set of LAZY/deferred static names (naming one adds a forcing edge to its
    // synthetic init unit). A change here re-resolves forcing sites, so it must invalidate cached FnInfos.
    s.push_str("lazy_statics");
    let mut lsk: Vec<&String> = m.lazy_statics.iter().collect();
    lsk.sort();
    for a in lsk {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // callable_statics — sorted set of static/const names holding a callable. A change here changes which
    // unwrap binders hedge `Unknown`, so it must invalidate cached FnInfos exactly like `lazy_statics`.
    s.push_str("callable_statics");
    let mut cak: Vec<&String> = m.callable_statics.iter().collect();
    cak.sort();
    for a in cak {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // SOUNDNESS R557 — static_types: sorted NAME=type (or NAME=<refused>) pairs. A change here changes
    // which RECEIVERS resolve, so it must invalidate cached FnInfos exactly like `callable_statics`. The
    // refusal is written explicitly rather than omitted: "this leaf is ambiguous" and "this file declares
    // no such static" are different inputs and must not hash the same.
    s.push_str("static_types");
    let mut stk: Vec<&String> = m.static_types.keys().collect();
    stk.sort();
    for k in stk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(m.static_types[k].as_deref().unwrap_or("<refused>"));
    }
    s.push('\n');
    // callable_aliases — sorted set of `type NAME = <callable>` alias names (R161). A change here changes
    // which PARAMETERS/annotations are callback boundaries, so it must invalidate cached FnInfos exactly
    // like `callable_statics`.
    s.push_str("callable_aliases");
    let mut cak2: Vec<&String> = m.callable_aliases.iter().collect();
    cak2.sort();
    for a in cak2 {
        s.push('|');
        s.push_str(a);
    }
    s.push('\n');
    // const_strings — sorted NAME=literal pairs (a call resolving its host from one changes its captured
    // literal → its Net/Llm refinement), so a change here must invalidate cached FnInfos.
    s.push_str("const_strings");
    let mut csk: Vec<&String> = m.const_strings.keys().collect();
    csk.sort();
    for k in csk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.const_strings[k]);
    }
    s.push('\n');
    // local_macros — sorted NAME=arm-tokens pairs. A bare `NAME!(..)` inline-expands the template, so a
    // change to a macro body changes the effects of its invokers → must invalidate their cached FnInfos.
    s.push_str("macro_twins");
    let mut mtw: Vec<&String> = m.macro_twins.iter().collect();
    mtw.sort();
    for k in mtw {
        s.push('\u{1f}');
        s.push_str(k);
    }
    s.push_str("local_macros");
    let mut lmk: Vec<&String> = m.local_macros.keys().collect();
    lmk.sort();
    for k in lmk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.local_macros[k]);
    }
    s.push('\n');
    // blanket_methods — a change to which method leaves resolve to a blanket body changes callers' effects.
    s.push_str("blanket_methods");
    let mut bmk: Vec<&String> = m.blanket_methods.keys().collect();
    bmk.sort();
    for k in bmk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.blanket_methods[k]);
    }
    s.push('\n');
    // root_reexports — sorted NAME=path pairs. Seeded into every file's `use` map, so a change re-resolves
    // `use crate::X` / `crate::X::foo` in OTHER files → must invalidate their cached FnInfos.
    s.push_str("root_reexports");
    let mut rrk: Vec<&String> = m.root_reexports.keys().collect();
    rrk.sort();
    for k in rrk {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.root_reexports[k]);
    }
    s.push('\n');
    // R186 — root_decls, sorted. Seeded into every file's `use` map and it DECIDES whether a
    // `crate::<name>::…` path is glob-attributed, so adding or removing a root `mod`/type re-resolves
    // types in OTHER files: same invalidation argument as `root_reexports` one block up.
    s.push_str("root_decls");
    for k in &m.root_decls {
        s.push('|');
        s.push_str(k);
    }
    s.push('\n');
    // reexports — the SUBMODULE-level `pub use` edges, SORTED (they are facts about distinct modules; the
    // walk order they arrive in carries no meaning). They steer which definition a qualified call in
    // ANOTHER file resolves to, which is the same reason `root_reexports` is here.
    //
    // Folded in even though they are consumed AFTER Pass B (`reexport_aliases` runs over the assembled
    // `fns`, a stage re-derived on every scan) — because "this field cannot reach a cached FnInfo" is
    // exactly the reasoning that left `deref_target` out of this digest for months. Over-invalidating
    // costs a re-derivation nobody notices; under-invalidating publishes a stale purity claim.
    // SOUNDNESS R1710 — the renamed extern bindings: the root's are every file's extern prelude, and every one is a terminal
    // arm of the re-export table, so they re-resolve `ffi::f()` / `use crate::ffi;` in OTHER files.
    s.push_str("extern_aliases");
    for (k, v) in &m.extern_aliases {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(v);
    }
    s.push('\n');
    s.push_str("reexports");
    let mut rx: Vec<String> = m
        .reexports
        .iter()
        .chain(m.private_uses.iter()) // R1657 s2: the private bindings steer the same resolution
        .map(|r| format!("{}<-{}::{} as {}{}", r.module, r.from.join(","), r.name, r.alias,
                         if r.cfg_gated { " #[cfg]" } else { "" }))
        .collect();
    rx.sort();
    for r in rx {
        s.push('|');
        s.push_str(&r);
    }
    s.push('\n');
    // mod_aliases — sorted QUALIFIED-NAME=path pairs (R99). Seeded into EVERY file's `use` map, so a
    // change here re-resolves `facade::Command::new` / `Cmd::new` in OTHER files: same invalidation
    // obligation as `root_reexports`, for the same reason.
    s.push_str("mod_aliases");
    let mut mak: Vec<&String> = m.mod_aliases.keys().collect();
    mak.sort();
    for k in mak {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&m.mod_aliases[k]);
    }
    s.push('\n');
    // EXACT-FIRST — `use_bound` is read live by `scan_one` (the exact pick's refusal), not baked into an FnInfo; folded
    // in anyway, for the reason `deref_target` is (the day a Pass-B route reads it, a stale entry would replay).
    s.push_str("use_bound");
    let mut ub: Vec<&String> = m.use_bound.iter().collect();
    ub.sort();
    for k in ub {
        s.push('|');
        s.push_str(k);
    }
    s.push('\n');
    // SOUNDNESS R1484 — `mod_places` is read live by `scan_one` (the cross-arm narrowing), not baked into an FnInfo; folded
    // in for the same reason `use_bound` is.
    s.push_str("mod_places");
    let mut mp: Vec<(&String, &std::collections::BTreeSet<String>)> = m.mod_places.iter().collect();
    mp.sort();
    for (k, v) in mp {
        s.push('|');
        s.push_str(k);
        s.push('=');
        s.push_str(&v.iter().cloned().collect::<Vec<_>>().join(","));
    }
    s.push('\n');
    // active cfg-features — items behind an inactive feature are skipped in Pass B, so a change to the
    // crate's enabled features must invalidate the cached FnInfos (this digest gates that cache).
    s.push_str("features");
    for f in active_features_sorted() {
        s.push('|');
        s.push_str(&f);
    }
    s.push('\n');
    fnv1a(s.as_bytes())
}

/// `trait_fields` digest (`HashMap<String, HashMap<String, Vec<String>>>`) — sorted struct keys, sorted
/// field keys, bound-leaf lists in stored order (the bound order is what `resolve_recv_traits` returns).
pub(crate) fn nested_tf(s: &mut String, map: &TraitFieldIndex) {
    s.push_str("trait_fields");
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for k in keys {
        s.push('|');
        s.push_str(k);
        let inner = &map[k];
        let mut ik: Vec<&String> = inner.keys().collect();
        ik.sort();
        for f in ik {
            s.push(';');
            s.push_str(f);
            s.push('=');
            s.push_str(&inner[f].join(","));
        }
    }
    s.push('\n');
}

/// The cache entry for ONE source file: its content hash, its isolated Pass A decls, and (gated on the
/// decl-index digest captured when they were computed) its Pass B FnInfos. `fninfos` is reusable only
/// when BOTH `content_hash` matches the file on disk AND `decl_index_hash` matches the current merged
/// index; `decls` is reusable on `content_hash` alone.
///
/// `aborted` is the DISCLOSURE riding with the entry, and it exists because an empty `fninfos` is
/// ambiguous: a file with no functions and a file whose Pass B walk ABORTED both cache as `[]`, and the
/// second one is a hole. Without this field the warm run replayed the empty vector, said nothing, and a
/// configured gate went green over a file whose effects were never derived — a cached, reproducible
/// false all-clear (the cold run exits 2 on the same bytes). Replaying it is sound on exactly the
/// assumption the FnInfo reuse already makes: same content + same decl index ⇒ same walk, so same
/// outcome. `Some(reason)` reproduces the ⟨0.21⟩ `unanalyzed` entry verbatim.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileCache {
    pub(crate) content_hash: String,
    pub(crate) decls: FileDecls,
    pub(crate) decl_index_hash: String,
    pub(crate) fninfos: Vec<FnInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) aborted: Option<String>,
}

/// The whole on-disk cache: one file (`<crate>/.candor/cache/scan-cache.json`) holding the schema id and
/// every source file's entry keyed by crate-relative path. A SINGLE consolidated file means one read +
/// one atomic write per scan instead of one syscall per source file (the per-file-file design spent ~19ms
/// just opening + parsing tokio's 337 entries). A schema mismatch discards the whole cache.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ScanCache {
    pub(crate) schema: String,
    pub(crate) files: HashMap<String, FileCache>,
}
