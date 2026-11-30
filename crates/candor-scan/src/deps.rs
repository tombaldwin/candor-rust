//! Everything Cargo/dependency-shaped: Cargo.toml reading (line-based on purpose),
//! dependency-report chaining (`--deps`), and the registry-source locator.

use crate::*;

/// candor-SCAN ONLY: builder-ENTRY points whose effect the typed classifier deliberately defers to a
/// terminal VERB. `duct::cmd!(...).run()` is the canonical case — `cmd!`/`cmd` only BUILD an Expression;
/// the spawn is at `.run()`/`.read()`/`.start()`. The DEEP engine types the receiver and catches the verb,
/// so candor-classify keeps the entry pure for PRECISION (lib.rs duct rule + its `cmd → None` test). But
/// the SYNTACTIC scanner can't type a builder chain — least of all through the `cmd!` MACRO whose result
/// is opaque — so the verb's effect is dropped and the program reads silent-pure (a real under-report
/// found by the real-world dynamic oracle; the same macro-blindness family as the log/tracing macros).
/// Classify the ENTRY as the crate's whole effect: a safe OVER-approximation (candor's never-under-report
/// bias), scoped to candor-scan so the deep engine stays precise. Both engines still agree on the
/// function's effect when the builder is actually run (the overwhelmingly common case).
pub(crate) fn scan_builder_entry_effect(_cr: &str, path: &str) -> Option<&'static str> {
    // A DATA TABLE the real-world oracle DRIVES: builder-chain ENTRY paths whose effect candor-classify
    // keys on a TERMINAL VERB the syntactic scanner can't reach (it can't type the chain). Add a row when
    // the oracle proves a verb-keyed crate under-reports here. Entries are exact ENTRY paths — NOT the
    // terminal verbs (those stay candor-classify's job for the typed deep engine, which stays precise).
    const ENTRIES: &[(&str, &str)] = &[
        // duct — `cmd!`/`sh!`/`cmd`/`sh` build; `.run()/.read()/.start()` execute (found 2026-06-17).
        ("duct::cmd", "Exec"),
        ("duct::sh", "Exec"),
        // ureq — `get/post/...` build a Request; `.call()` performs the Net (found 2026-06-17, net_ureq).
        ("ureq::get", "Net"),
        ("ureq::post", "Net"),
        ("ureq::put", "Net"),
        ("ureq::delete", "Net"),
        ("ureq::head", "Net"),
        ("ureq::patch", "Net"),
        // SOUNDNESS R1528 — ureq 3.x's remaining free verbs; the three were silent siblings (executed).
        ("ureq::options", "Net"),
        ("ureq::trace", "Net"),
        ("ureq::connect", "Net"),
        ("ureq::request", "Net"),
        // sqlx — `query*()` build; `.execute()/.fetch_*()` round-trip (found 2026-06-17, recall corpus).
        ("sqlx::query", "Db"),
        ("sqlx::query_as", "Db"),
        ("sqlx::query_scalar", "Db"),
        ("sqlx::query_with", "Db"),
        ("sqlx::query_as_with", "Db"),
        // diesel — `sql_query()` builds raw SQL; `.execute()/.load()` round-trips (found 2026-06-17).
        ("diesel::sql_query", "Db"),
    ];
    ENTRIES.iter().find(|(p, _)| *p == path).map(|(_, eff)| *eff)
}

/// A loaded sibling-report function: the effects + literal surfaces a consumer's call inherits.
///
/// EVERY FIELD IS A SET, AND THAT IS LOAD-BEARING RATHER THAN TIDY. `apply_dep_fn` folds all eight
/// into `BTreeSet`s, so the join's result is invariant under the ORDER and the MULTIPLICITY of every
/// one of them — the serialisation carries no information the consumer can use.
///
/// It is now what makes `union_with` below TOTAL: two entries colliding under one index key are
/// unioned field-by-field rather than one being chosen or the key withdrawn (see the merge site and
/// candor-spec/ENTRY-COLLISION-DECISION.md). Being sets is what makes that union associative,
/// commutative and idempotent, so the index is invariant under the ORDER the reports are loaded in —
/// which is precisely the property java's `deny Fs` flip lacked: there, renaming a dep report file
/// changed the effect the consumer saw.
///
/// Historically this doc argued the same point about `PartialEq`: withdrawal exempted an identical
/// restatement, that exemption was decided by `PartialEq`, and derived on a `Vec` it would have been
/// order-sensitive — so two entries stating one claim in different orders read as a DISAGREEMENT and
/// the key was withdrawn, a purity claim under ⟨0.21⟩. That hazard is now structural rather than
/// guarded: nothing is withdrawn, so no serialisation accident can manufacture one.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct DepFn {
    pub(crate) effects: BTreeSet<&'static str>,
    pub(crate) hosts: BTreeSet<String>,
    pub(crate) cmds: BTreeSet<String>,
    pub(crate) paths: BTreeSet<String>,
    pub(crate) tables: BTreeSet<String>,
    /// Blind crates the dep fn (transitively) reaches — its report's `invisible`. Carried across the join
    /// so a consumer inherits the disclosure (sweep [8]): else a dep that floored an unmodeled crate read
    /// as plain pure at the chain boundary, dropping the per-fn honesty caveat.
    pub(crate) invisible: BTreeSet<String>,
    /// Effects whose surface the dep fn left masking-incomplete — carried so a benign literal in the
    /// consumer can't mask the dep's invisible forbidden endpoint across the join (sweep [30]).
    pub(crate) incomplete: BTreeSet<&'static str>,
    /// The dep fn's own `unknownWhy` — carried so its `Unknown` does not arrive at the consumer with the
    /// REASON CLASS stripped off. Verbatim, not re-derived: the strings are already the canonical §4 ⟨0.7⟩
    /// vocabulary (a conforming producer wrote them) and `dispatch:<owner>.<member>` carries a NORMATIVE
    /// detail that a consumer needs to resolve overrides — re-deriving would destroy exactly that.
    pub(crate) unknown_why: BTreeSet<String>,
    /// ⟨0.39⟩ SPEC §4 obligation 1 — the abstraction members this dep fn DISPATCHES on, spelled in the
    /// dep's OWN namespace (`Backend::size`). The consumer prefixes the dep's package to form the
    /// interface-union key and unions every entry carrying it (obligation 3), which is how an effectful
    /// implementor supplied from a THIRD package reaches a consumer that never spells the dispatch.
    ///
    /// NOT an effect and never charged as one: an unresolved member adds nothing, so a miss falls back to
    /// whatever the dep's own row already said (its `Unknown`, or its honest purity) rather than to a new
    /// hedge — §4 ⟨0.39⟩ adds a CONTRIBUTOR to the union, not a resolution rule.
    pub(crate) dispatches_on: BTreeSet<String>,
    /// SOUNDNESS R1324 (SPEC §4 ⟨0.40⟩ union clause) — the subset of `dispatches_on` an `interfaceUnion` entry carried.
    /// A union has no body of its own, so a member it names that NOTHING answers at the consumer (no chained entry,
    /// no own implementor) is a dispatch whose implementor is invisible — the case the producer's R1324 hedge used to
    /// disclose. Kept apart so a ROW's miss keeps PART 92's `c3_pure_only` reading (a miss adds nothing).
    pub(crate) union_dispatches_on: BTreeSet<String>,
}

impl DepFn {
    /// Fold another entry for the SAME index key into this one — the family-wide entry-collision rule
    /// (candor-spec/ENTRY-COLLISION-DECISION.md), replacing withdrawal.
    ///
    /// EVERY FIELD, NOT JUST `effects`. That is the measured half of the decision: withdrawal discarded
    /// the whole entry, and the κ ledger (`invisible`) and the call edges (`calls`, applied by the
    /// caller) disagree far more often than the effects do — 30/37/273 and 57/120/326 against
    /// `inferred`'s 2/8/113 on candor-rust/pgman/ebman. A union that covered only `effects` would keep
    /// closing the purity claim while still dropping the disclosure that says what was not analyzed.
    ///
    /// EXHAUSTIVE BY DESTRUCTURING, so a field added later cannot silently opt out of the union and
    /// re-open the vein — the compiler names it here. This is the same reason the fields are sets: the
    /// invariant belongs in a place a later edit has to walk past, not in a comment.
    pub(crate) fn union_with(&mut self, other: &DepFn) {
        let DepFn { effects, hosts, cmds, paths, tables, invisible, incomplete, unknown_why,
                    dispatches_on, union_dispatches_on } = other;
        self.effects.extend(effects.iter().copied());
        self.hosts.extend(hosts.iter().cloned());
        self.cmds.extend(cmds.iter().cloned());
        self.paths.extend(paths.iter().cloned());
        self.tables.extend(tables.iter().cloned());
        self.invisible.extend(invisible.iter().cloned());
        self.incomplete.extend(incomplete.iter().copied());
        self.unknown_why.extend(unknown_why.iter().cloned());
        self.dispatches_on.extend(dispatches_on.iter().cloned());
        self.union_dispatches_on.extend(union_dispatches_on.iter().cloned());
    }
}

/// The mutable per-function surface maps a chained dep entry is folded into. Exists only so
/// `apply_dep_fn` can be the ONE apply site without a ten-argument signature — every field is the
/// caller's own map, borrowed for the length of one fold.
pub(crate) struct DepSink<'a> {
    pub(crate) direct: &'a mut HashMap<String, BTreeSet<&'static str>>,
    pub(crate) hosts: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) cmds: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) paths: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) tables: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) incomplete: &'a mut HashMap<String, BTreeSet<&'static str>>,
    pub(crate) unknown_why: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) blind_direct: &'a mut HashMap<String, BTreeSet<String>>,
    pub(crate) dep_invisible: &'a mut BTreeSet<String>,
    /// Callers whose `Unknown` arrived through this join with no reason the dependency recorded — the
    /// ONE case where a fn carries `Unknown` in `direct` and legitimately has no `unknownWhy`. The
    /// report writer's §4 invariant reads this to tell that case apart from a genuine marker gap; see
    /// `apply_dep_fn` and the `debug_assert` in `scan_one`.
    pub(crate) unknown_via_dep: &'a mut BTreeSet<String>,
}

/// THE ONE PLACE a chained dep entry's surfaces are charged to a calling function.
///
/// It exists because there were THREE, and they had drifted. candor-java shipped this vein's sibling
/// with `crossDepJoin` reproducing `inheritDepFn` line for line; the copies drifted until the ⟨0.19⟩
/// reason class reached the hand-off sites and NOT the ordinary call path, so a shipped,
/// conformance-pinned gate was silently inert (`6ab26e4`, fixed by deleting the copy). rust's three
/// copies had drifted the same way, in the disclosure direction: the cross-crate DROP-GLUE join
/// carried only `effects` + `paths`, and the dep-LAZY join carried no `invisible` and no `incomplete`.
///
/// Every surface belongs to the caller for the same reason the effects do. A dep's `Drop::drop` body
/// and a dep's lazy initializer both RUN in the calling function's scope — so the hosts they contact,
/// the tables they touch, the masking-incompleteness they leave (sweep [30]) and the blind crates they
/// reach (sweep [8]) are all as much the caller's as the effect is. A join that carries the effect and
/// drops the `incomplete` beside it lets a benign literal in the CONSUMER certify a surface the
/// dependency already declared uncertifiable.
pub(crate) fn apply_dep_fn(de: &DepFn, caller: &str, s: DepSink<'_>) {
    let ext = |m: &mut HashMap<String, BTreeSet<String>>, v: &BTreeSet<String>| {
        if !v.is_empty() {
            m.entry(caller.to_string()).or_default().extend(v.iter().cloned());
        }
    };
    for e in &de.effects {
        s.direct.entry(caller.to_string()).or_default().insert(e);
    }
    // AN `Unknown` MUST ARRIVE WITH THE MARKER THAT SAYS SO. SPEC §4 requires `unknownWhy` on any fn that
    // introduces `Unknown` DIRECTLY, and this join writes straight into `direct` — so the caller IS the
    // source, with no callee entry in this report to inherit a reason from. Without this the ⟨0.19⟩ class
    // was simply lost at the boundary: the gate's "an Unknown with no recorded reason is `unresolved`"
    // fallback then answered with the catch-all, so `deny E Unknown[dispatch]` / `[indirect]` — the
    // class-targeted policies the Unknown-ratchet is adopted with — read GREEN over a dependency whose own
    // report named the class. candor-ts `4dad22d` is the same drift one repo over.
    //
    // …BUT A REASON THE DEPENDENCY DID NOT GIVE IS NOT INVENTED HERE. The reasonless case used to be
    // filled with `callback:chained dependency declared Unknown without a reason`, on the argument that
    // `callback:` is the §4 vocabulary's residual bucket and that failing closed beats an empty field.
    // Both halves are wrong. `callback:` is not a residual bucket — §4 defines it as an unresolved
    // higher-order / owner-less INVOCATION, a claim about code, and nothing here observed one. And the
    // field is not a hole when empty: §6.2 states that "a function whose `Unknown` carries no recorded
    // reason is treated as `unresolved`" — the catch-all that stays inside `Unknown[*]` and
    // `Unknown[dynamic]` and that this engine's own under-gating lint tells a policy author to keep. So
    // the tag added no disclosure; it REPLACED the right class with a wrong one, and
    // `deny E Unknown[unresolved]` read GREEN on rust while firing on java, ts and swift over
    // byte-identical input. All three leave this to the §6.2 fallback (swift attaches a `dep:`
    // provenance pointer and documents that it projects to `unresolved` — same class, and its comment
    // gives the reason that decides this one: a class the chained arm carries and the single-tree
    // control does not is a divergence whichever way round it points).
    if de.effects.contains(&"Unknown") {
        if de.unknown_why.is_empty() {
            s.unknown_via_dep.insert(caller.to_string());
        } else {
            s.unknown_why.entry(caller.to_string()).or_default().extend(de.unknown_why.iter().cloned());
        }
    }
    ext(s.hosts, &de.hosts);
    ext(s.cmds, &de.cmds);
    ext(s.paths, &de.paths);
    ext(s.tables, &de.tables);
    // sweep [8]: inherit the dep fn's blind-crate disclosure so a consumer's pure verdict stays
    // qualified across the chain boundary (else the dep's floored reach reads as plain pure here).
    // `blind_direct` is per-fn; `dep_invisible` keeps the crate alive through the `global_blind`
    // filter, which only knows crates this scan saw a call into directly.
    ext(s.blind_direct, &de.invisible);
    s.dep_invisible.extend(de.invisible.iter().cloned());
    // sweep [30]: inherit masking-incompleteness so a benign literal here can't certify the dep's
    // invisible runtime endpoint.
    if !de.incomplete.is_empty() {
        s.incomplete.entry(caller.to_string()).or_default().extend(de.incomplete.iter().copied());
    }
}

/// The CANDOR_DEPS index: `crate#leaf`, `crate#tail2` and `crate#<full qual>` keys — two entries under
/// one key are UNIONED, never dropped (ENTRY-COLLISION-DECISION.md; see the insertion loop in
/// `load_dep_reports`: withdrawal made the caller read pure) — plus
/// the covered crate set. A report whose producing version differs from this binary's is
/// DOWNGRADED to `Unknown` rather than silently trusted (spec §2.1).
/// STEP 0b — `DepIndex::by_key` behind a wrapper whose `get` tells the per-call-site sidecar which dependency entry a route
/// looked up (`sidecar::dep_hit`, a no-op unless `CANDOR_SIDECAR` is on). Every other use reaches the map through `Deref`.
#[derive(Default)]
pub(crate) struct DepMap(pub(crate) HashMap<String, DepFn>);

impl std::ops::Deref for DepMap {
    type Target = HashMap<String, DepFn>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for DepMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl DepMap {
    pub(crate) fn get<Q>(&self, k: &Q) -> Option<&DepFn>
    where
        String: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq + ?Sized + std::fmt::Display,
    {
        let r = self.0.get(k);
        if let Some(e) = r {
            if crate::sidecar::on() {
                crate::sidecar::dep_hit(k.to_string(), !e.effects.is_empty());
            }
        }
        r
    }
}

#[derive(Default)]
pub(crate) struct DepIndex {
    pub(crate) by_key: DepMap,
    pub(crate) crates: std::collections::HashSet<String>,
    /// Crates whose loaded report(s) include at least one the §2.1 staleness gate REFUSED TO TRUST.
    ///
    /// `crates` answers "is there a report to join against" — a stale report still has entries, and
    /// downgrading them to `Unknown` is only possible if the join still fires, so the join gate must
    /// keep using `crates`. It must NOT also answer "is this crate COVERED for the κ ledger", because
    /// coverage is a claim that the report's SILENCE is informative: §2 chaining rule 3 makes an absent
    /// entry a purity claim, and the ledger exemption is what stops the blind-spot disclosure from
    /// saying otherwise. Granting that to a report we just refused to believe means every function the
    /// stale report does not mention reads as a confident purity claim, with no `invisible`, on the
    /// authority of the distrusted report — the candor-ts `651c9f9` shape.
    ///
    /// Conservative on conflict: if ANY report covering a crate is stale the crate is untrusted, since
    /// a fresh report for part of a crate cannot vouch for the part the stale one covered.
    pub(crate) untrusted: std::collections::HashSet<String>,
    /// ⟨0.21⟩ Crates whose loaded report DECLARES ITSELF INCOMPLETE — a non-empty `unanalyzed`, i.e. the
    /// producing scan named source it could not analyze. The same door as `untrusted`, one step earlier:
    /// staleness asks whether to believe what a report SAYS, completeness asks whether its SILENCE means
    /// anything. §2 chaining rule 3 turns silence into a purity claim, and a report that never read some of
    /// its own source is not entitled to that — chaining it was strictly WORSE than not chaining it, since
    /// the dependency's own gate refuses to certify itself over unanalyzed code (`--gate-json` exits 2 for
    /// precisely this) and the consumer was certifying one on its behalf.
    ///
    /// **THE TREATMENT DIFFERS FROM STALENESS, and the difference is the whole point.** A stale report's
    /// entries are assertions from a build this engine will not repeat, so they are DOWNGRADED to
    /// `Unknown`. An incomplete report's entries were derived from source it DID read and are TRUE, so
    /// they are kept exactly as they are — effects, literal surfaces, reason classes and all — and only
    /// COVERAGE is withheld. Strictly additive: an answered key still answers, an unanswered one falls
    /// back to the κ ledger's `invisible` hedge, and no effect is ever removed.
    ///
    /// Distinct from [`DepFn::incomplete`], which is the ⟨sweep 30⟩ MASKING-incompleteness of a single
    /// entry's literal surface. This one is a property of the whole REPORT.
    ///
    /// Ported from candor-ts `21277eb` (java `d1d3045`, swift `74cd8f1`); rust was the last engine
    /// gating coverage on staleness alone.
    ///
    /// CONSERVATIVE ON CONFLICT, and NOT subtracted the way swift's `incompletePkgs` is — for the same
    /// rust-specific reason `63bbe87` refused to align the fresh-vs-stale rule. See the fixture
    /// `a_crate_chained_both_complete_and_incomplete_keeps_its_blind_spot_disclosure`.
    pub(crate) incomplete_pkgs: std::collections::HashSet<String>,
    /// ⟨0.24⟩ Crates whose loaded report says it JUDGED NOTHING — ⟨0.21⟩ `analyzed.count` is 0 (see
    /// [`candor_report::claims_to_have_judged_nothing`] for the predicate and its shape table). **THE THIRD
    /// ANSWER TO "MAY THIS REPORT'S SILENCE SPEAK?"**, after staleness (§2.1, [`DepIndex::untrusted`]) and
    /// incompleteness (⟨0.21⟩, [`DepIndex::incomplete_pkgs`]). Coverage is the single mechanism that turns
    /// a report's silence into a purity claim, so all three live on the same door.
    ///
    /// A count-0 report bought a consumer MORE confidence than not chaining the package at all: the caller
    /// dropped out of `functions` — a ⟨0.21⟩ positive purity claim — with no `invisible`, no
    /// `coverage.uncovered`, no verdict caveat and no `--gate-json` coverage block, while the SAME scan
    /// with nothing chained disclosed all four. The empty report carries no effects, so this arm cannot
    /// itself trip a gate; what it deleted is the DISCLOSURE, which is why the fix restores that channel
    /// and does not manufacture a verdict.
    ///
    /// Treatment follows [`DepIndex::incomplete_pkgs`], not [`DepIndex::untrusted`]: the crate stays
    /// CHAINED (its keys are still asked, so a contradictory count-0-with-entries report still answers)
    /// and only coverage is withheld. Entries are never touched, so this is strictly additive — it can
    /// only add a hedge, never remove an effect.
    ///
    /// CONSERVATIVE ON CONFLICT, like its two neighbours here and UNLIKE candor-swift, which subtracts
    /// (`unjudgedPkgs.subtract(coveredPkgs)`) so a crate chained once as judged and once as judged-nothing
    /// keeps the earned claim. Both readings are defensible — swift's is that a count-0 report makes no
    /// claim in either direction and so should be a no-op beside a real one; this engine's is the one its
    /// other two refusal sets already take, that a partial report cannot vouch for the part another report
    /// covered, and the cost of being wrong is one extra hedge rather than one missing one. Pinned by
    /// `a_crate_chained_both_judged_and_unjudged_keeps_its_blind_spot_disclosure`; flipping it is a
    /// one-line subtraction at the end of the load, exactly as `incomplete_pkgs` documents.
    pub(crate) judged_nothing_pkgs: std::collections::HashSet<String>,
    /// ⟨typeSurface.returns⟩ `{crate}#{fn qual}` -> `{crate}#{type qual}`, merged across every loaded
    /// report. Lets a consumer type a receiver bound from a dependency FACTORY, which is otherwise
    /// impossible: a pure factory is absent from the report entirely, so there is no entry on which a
    /// return type could have been carried. Same never-guess rule as `by_key` — two reports publishing
    /// DIFFERENT types for one fn id drop the key rather than pick, because a wrong receiver type
    /// FABRICATES where a missing one merely misses.
    pub(crate) returns: HashMap<String, String>,
    /// ⟨0.40⟩ the chained `holds` / `returnsProtocol` / `types` / `adds`, merged (see `typesurf.rs`).
    pub(crate) surface: crate::typesurf::SurfaceIdx,
    /// ⟨0.40⟩ The NON-`interfaceUnion` rows of every key that ALSO carries a union row. A walk from an EXACT
    /// receiver (a known `value`) joins only a body the ancestor itself carries: a trait's union row is
    /// every implementor's override, and charging those to a struct that inherits the DEFAULT is a
    /// sibling's effect on a body that never runs. A key absent here has no union row, so `by_key` is
    /// already its own rows.
    pub(crate) by_key_own: HashMap<String, DepFn>,
    /// ⟨0.40⟩ every key carrying an `interfaceUnion` row (so `typesurf::row` can tell "no own row" from
    /// "no union row").
    pub(crate) union_keys: std::collections::HashSet<String>,
    /// ⟨0.40⟩ `<member leaf>` -> `(package, owner qual)` of every entry publishing it — the in-scope-trait
    /// question (`typesurf::in_scope_publishes`) asks this.
    pub(crate) members: HashMap<String, Vec<(String, String)>>,
    /// SOUNDNESS R1743 — the facade packages whose lock-pinned source re-keyed an entry under its owner
    /// (`scan::r1743_facade_owner_keys`), for the report's `dependencySources`.
    pub(crate) r1743_read: std::collections::BTreeSet<String>,
}

impl DepIndex {
    /// SOUNDNESS R2121 — a CHAINED package whose ⟨0.40⟩ manifest the load DISTRUSTED (a stale, incomplete or malformed copy),
    /// less a report that judged nothing (⟨0.24⟩ reads it as if unchained). Its keys are kind-only, so a walk or a sibling
    /// test over it cannot read the producer's silence as a purity claim; what the consumer would hedge over a trusted
    /// kind-only node it must hedge here too. NOT coverage: coverage is still withheld exactly as before (the κ ledger's
    /// `covered`); this only says which ADDITIONAL hedges that withholding must not replace. The one predicate the walk end
    /// (`typesurf::join_through_exact`) and the sibling-tail walk (`scan::r2121_tail_unconfirmed`) share.
    pub(crate) fn manifest_withheld(&self, pkg: &str) -> bool {
        self.surface.distrusted.contains(pkg) && self.crates.contains(pkg) && !self.judged_nothing_pkgs.contains(pkg)
    }

    /// SOUNDNESS R2125(b) — a package one of whose chained reports JUDGED NOTHING (⟨0.24⟩), for the questions that ask
    /// whether its members are READABLE: a trait of it in scope (`typesurf::in_scope_traits`'s unread arm) and a receiver of
    /// it. ⟨0.24⟩ reads such a report "exactly as if unchained". NOT coverage — the κ ledger's `covered` predicate stays the
    /// one consumer that turns a report's silence into a purity claim (`coverage_has_exactly_one_anchor_and_exactly_one_
    /// consumer`); this only decides which disclosures still apply.
    pub(crate) fn judged_nothing(&self, pkg: &str) -> bool {
        self.judged_nothing_pkgs.contains(pkg)
    }
}

/// ⟨0.21⟩ Does this dep report DECLARE ITSELF INCOMPLETE — does its `unanalyzed` manifest name source the
/// producing scan could not analyze? See [`DepIndex::incomplete_pkgs`] for why it costs coverage.
///
/// **ABSENT means COMPLETE, PRESENT-BUT-MALFORMED means INCOMPLETE.** `candor_report` omits the key
/// entirely when the manifest is empty (`skip_serializing_if = "Vec::is_empty"`), so absence is this
/// engine's own way of saying "I read everything" — reading it as incompleteness would hedge every report
/// ever written, including every one in this repo's own fixtures. Anything else — a non-empty array, a
/// `null`, a string, an object — is a completeness claim that cannot be read, and a claim that cannot be
/// read is not a claim: it fails CLOSED. So the only two shapes that buy coverage are an absent key and an
/// explicitly empty array: a denylist of proven-safe shapes, never an allowlist of rejected ones.
///
/// (candor-java `d1d3045` reads malformed the same way. candor-ts `scan.mjs:625` and candor-swift
/// `Deps.swift` both fail OPEN on a non-array — `Array.isArray(d.unanalyzed) && …` and `as? [Any] ?? []`
/// — which is a row for those repos, not a divergence any conformance PART can see, since no conforming
/// producer emits the shape.)
pub(crate) fn declares_itself_incomplete(v: &serde_json::Value) -> bool {
    match v.get("unanalyzed") {
        None => false,
        Some(u) => !u.as_array().is_some_and(|a| a.is_empty()),
    }
}

/// The `deps` / `CANDOR_DEPS` separator set. ONE CONSTANT BECAUSE TWO SPELLINGS WERE A SILENT GREEN:
/// the §3.3.1 sink-over-input guard carried its own list omitting `\n`/`\r`, so a newline-separated
/// spec was one unresolvable token to the guard and two real paths here — and a `--gate-json` naming
/// one of those reports destroyed it, the run exiting 0 with `ok: true` over the operator's input.
pub(crate) const DEP_SEPARATORS: [char; 6] = [' ', '\t', '\n', '\r', ':', ','];

/// Every report file a `deps` TOKEN names — the one enumeration, used by the loader below AND by the
/// §3.3.1 sink-over-input guard in `scan.rs`.
///
/// SOUNDNESS R1722 — EVERY directory walk this engine makes goes through here. `walkdir` yields a directory's entries in the
/// filesystem's own `read_dir` order, which is NOT a property of the tree: APFS, ext4, overlayfs and tmpfs list the same files
/// in different orders (tmpfs, in reverse creation order). Anything downstream that keeps the last of several same-named
/// entries then answers differently on different machines — and a last-wins pick over an effectful and a pure twin is a
/// silence on one of them. Sorting by file name makes the walk (and so the `paths` vector, the merged decl index and the
/// report order) a function of the tree alone. `CANDOR_R1722_OFF` restores the filesystem's order, for an A/B.
pub(crate) fn ordered_walk<P: AsRef<Path>>(p: P) -> walkdir::WalkDir {
    let w = walkdir::WalkDir::new(p);
    if candor_report::env::switch("CANDOR_R1722_OFF") { w } else { w.sort_by_file_name() }
}

/// SOUNDNESS R1765 — the directories Cargo configuration names as the build directory for a tree rooted at `root`,
/// canonicalized, for [`candor_report::walk::is_build_output_dir`]: `CARGO_TARGET_DIR` and `CARGO_BUILD_TARGET_DIR`
/// (relative to the working directory, as Cargo reads them), and every `build.target-dir` in a `.cargo/config.toml` or
/// `.cargo/config` at `root` or above it (relative to the directory holding `.cargo`, as Cargo resolves it). A UNION, not
/// Cargo's precedence: each names a directory Cargo writes build output into, and only a directory that EXISTS is
/// returned, so a stale setting prunes nothing. A tree Cargo has built into carries `CACHEDIR.TAG` anyway; this covers
/// the configured directory that holds no tag.
pub(crate) fn configured_target_dirs(root: &Path) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    let mut push = |p: std::path::PathBuf| {
        if let Ok(c) = std::fs::canonicalize(&p) {
            if c.is_dir() && !out.contains(&c) {
                out.push(c);
            }
        }
    };
    for var in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"] {
        if let Some(v) = candor_report::env::operator_os(var).filter(|v| !v.is_empty()) {
            push(std::path::PathBuf::from(v));
        }
    }
    let start = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut cur = Some(start.as_path());
    while let Some(d) = cur {
        for f in ["config.toml", "config"] {
            let Ok(text) = std::fs::read_to_string(d.join(".cargo").join(f)) else { continue };
            let Ok(doc) = text.parse::<toml::Table>() else { continue };
            if let Some(t) = doc.get("build").and_then(|b| b.get("target-dir")).and_then(toml::Value::as_str) {
                push(d.join(t));
            }
        }
        cur = d.parent();
    }
    out
}

/// SOUNDNESS R1765 — the directory-pruning rule every source walk of a crate tree shares: Cargo build output
/// ([`candor_report::walk::is_build_output_dir`]) and hidden tooling directories (`.git`, `.github`, `.cargo`, …). NOT
/// "any directory named `target`": that also matched source modules (cc's `src/target/`), silently.
pub(crate) fn pruned_tooling_dir(e: &walkdir::DirEntry, configured: &[std::path::PathBuf]) -> bool {
    if e.depth() == 0 || !e.file_type().is_dir() {
        return false;
    }
    let name = e.file_name().to_str().unwrap_or("");
    (name.starts_with('.') && name != "." && name != "..")
        || candor_report::walk::is_build_output_dir(e.path(), e.depth(), configured)
}

/// SHARED BECAUSE WRITING IT TWICE WAS WRONG TWICE. The guard first registered only the directory
/// token, so a sink inside a dep directory destroyed the operator's report at exit 0. The repair then
/// hand-wrote a FLAT `read_dir` beside this RECURSIVE walk — and `--deps` writes one subdirectory per
/// `name@version`, so the nested layout is the ordinary one here and the repair missed it entirely.
/// A guard that enumerates differently from the loader is a guard over a different set of files.
pub(crate) fn dep_report_files(tok: &str) -> Vec<std::path::PathBuf> {
    let p = std::path::Path::new(tok);
    let mut out = Vec::new();
    if p.is_dir() {
        for e in ordered_walk(p).into_iter().filter_map(Result::ok) {
            let f = e.path();
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if f.is_file() && name.ends_with(".json") && !name.contains("callgraph") {
                out.push(f.to_path_buf());
            }
        }
    } else if p.is_file() {
        out.push(p.to_path_buf());
    }
    out
}

pub(crate) fn load_dep_reports(spec: Option<&str>) -> DepIndex {
    let mut idx = DepIndex::default();
    let Some(spec) = spec else { return idx };
    // Canonical-path dedup: the same report loaded twice used to self-collide on every key and be
    // dropped as 'ambiguous', silently killing the chain (review: --deps + CANDOR_DEPS=.candor/deps
    // — the natural combination — did exactly that). The entry union has since made that particular
    // accident harmless (unioning an entry with itself is the identity), so this is now a COST guard
    // rather than a correctness one: parsing and folding every report twice is pure waste. Kept for
    // that reason, and because a reader should not have to re-derive which of the two it is.
    // Directories walk RECURSIVELY: --deps writes one subdirectory per name@version.
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut seen_files: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let mut push_file = |f: std::path::PathBuf, files: &mut Vec<std::path::PathBuf>| {
        let canon = std::fs::canonicalize(&f).unwrap_or(f);
        if seen_files.insert(canon.clone()) {
            files.push(canon);
        }
    };
    // SPLIT ON WHITESPACE, COLON *AND* COMMA — SPEC §3.4 says `deps`/`CANDOR_DEPS` is "whitespace-separated
    // report paths", and this engine split on `:` alone. A two-path spec therefore arrived as ONE token,
    // matched no file, and rust chained NOTHING while printing "CANDOR_DEPS entry not found, skipped" and
    // the ordinary uncovered-package hedge — indistinguishable, in the report, from having been handed no
    // reports at all.
    //
    // FOUND THROUGH A WAIVER THAT NAMED THE WRONG CAUSE. Conformance PART 26's `stale_beside` arm passes
    // `"<trusted> <stale>"`, and rust's waiver for it read "the key is withdrawn, the effect is gone and
    // the package is re-declared uncovered" — a precise diagnosis of a mechanism that was not running. The
    // arm had been measuring rust-with-nothing-chained since it was written. Measured, same fixture:
    //
    //     space-separated   go -> []                    nothing chained (this bug)
    //     colon-separated   go -> ['Exec','Unknown']     the entry union, working
    //
    // NOT the cardinal sin — the package is disclosed `invisible` and stderr names the skip, so the
    // failure is loud. It is a conformance defect, and it was hiding behind a waiver that read as a
    // soundness finding, which is worse than either on its own.
    //
    // candor-java has documented `space/colon/comma` since its loader was written; matching it here makes
    // the family convention one rule rather than three. Colon and comma are supersets of the spec, not
    // substitutes for it: an existing colon-separated spec keeps working, which is what every rust
    // fixture and this engine's own `--deps` output use.
    for tok in spec.split(DEP_SEPARATORS).filter(|t| !t.is_empty()) {
        let p = Path::new(tok);
        let found = dep_report_files(tok);
        if !found.is_empty() {
            for f in found { push_file(f, &mut files); }
        } else if p.is_dir() || p.is_file() {
            // A readable but EMPTY dep directory is not an unresolvable token.
        } else {
            // ⟨0.27⟩ SPEC §2: A CONFIGURED DEP THAT CANNOT BE READ IS UNEVALUABLE, NOT REDUCED COVERAGE.
            // Skipping it continued the run, and the caller of that dep then serialised `inferred: []` —
            // a ⟨0.21⟩ purity claim, published in the REPORT, about a function whose dependency the
            // operator configured precisely so it would not be one. The coverage note travels on stderr;
            // the claim travels in the artifact a chained consumer and `gate --report` actually read.
            //
            // java and swift already refused here; this engine and ts continued. One config, two
            // meanings, on a condition CI meets routinely — a dep not yet scanned, a path that moved.
            eprintln!("candor-scan: CANDOR_DEPS names {tok} but it is not a readable file or directory —");
            eprintln!("        failing (exit 2, unevaluable). A configured dep that is not there is not");
            eprintln!("        reduced coverage: its callers would serialise `inferred: []`, which is a");
            eprintln!("        purity claim about code this scan never saw. Scan that dependency, or");
            eprintln!("        remove it from the `deps` config / CANDOR_DEPS.");
            // THROUGH THE SINK-AWARE EXIT, not `process::exit`. A raw exit leaves `--gate-json -` with
            // ZERO bytes on stdout and a file sink holding the armed PLACEHOLDER rather than this
            // reason — the machine channel getting nothing on the very cause the operator configured.
            // Measured against java on the same input: 280 bytes there, 0 here.
            crate::gate::exit2_refused(format!("configured dependency {tok} is not a readable file or directory"));
        }
    }
    let my_version = format!("scan-{}", env!("CARGO_PKG_VERSION"));
    // NOTE: there is no `ambiguous` set any more. The ENTRY index unions colliding keys and withdraws
    // nothing, so nothing needs remembering as poisoned. `ret_ambiguous` below is the RETURN-TYPE index,
    // which is a different question and still withdraws: guessing a receiver type fabricates a call
    // target, whereas the fallback is half 1's disclosure rather than silence.
    let mut ret_ambiguous: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut union_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    // ⟨0.42⟩ package -> the switches its chained report carries (SPEC §3.4 (d)).
    let mut switched_pkgs: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> = std::collections::BTreeMap::new();
    for f in &files {
        // ⟨0.27⟩ THE SAME RULE AS THE TOKEN ARM ABOVE, and it was missing here. SPEC §2 binds the
        // configured case with one sentence — a dep path that "does not exist OR CANNOT BE READ MUST
        // exit 2, naming it" — and the 0.27 work implemented only the first half. A path that resolved
        // to a file which then failed to open, or held malformed JSON, was SKIPPED at exit 0, so the
        // caller of that dep serialised `inferred: []`: the ⟨0.21⟩ purity claim the token arm exists to
        // prevent, reached by a different door.
        //
        // Found by the 0.27 go/no-go panel, which read this engine's own changelog claim ("a configured
        // dep that cannot be read now refuses") and tested it rather than believing it. java and swift
        // refused on both halves already; this made the family 2-v-2 on a MUST.
        let Ok(text) = std::fs::read_to_string(f) else {
            eprintln!("candor-scan: CANDOR_DEPS report {} could not be read —", f.display());
            eprintln!("        failing (exit 2, unevaluable). A configured dep this scan cannot read is");
            eprintln!("        not reduced coverage: its callers would serialise `inferred: []`, a purity");
            eprintln!("        claim about code this scan never saw.");
            crate::gate::exit2_refused(format!("configured dependency report {} could not be read", f.display()));
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            eprintln!("candor-scan: CANDOR_DEPS report {} is not valid JSON —", f.display());
            eprintln!("        failing (exit 2, unevaluable). Same reason as an unreadable one: a report");
            eprintln!("        that cannot be parsed makes no claim, and continuing would publish one.");
            crate::gate::exit2_refused(format!("configured dependency report {} is not valid JSON", f.display()));
        };
        // v0.2+ envelope or the v0.1 bare array; the producing version comes from the envelope.
        let version = v.pointer("/candor/version").and_then(|x| x.as_str()).unwrap_or("");
        let stale = version != my_version;
        // ⟨0.21⟩ …and a report that names source it could not analyze grants no coverage either (see
        // `DepIndex::incomplete_pkgs`). STALENESS OUTRANKS IT — a report this engine already refuses to
        // believe cannot be trusted about its own completeness either, and it has lost its coverage
        // anyway, so its `unanalyzed` buys it nothing beyond the downgrade it already has and the two
        // stderr disclosures stay disjoint instead of both naming the same crate. That precedence lives
        // in ONE place, `cover`'s branch order, and is pinned by
        // `a_stale_report_is_not_also_counted_incomplete`. It was ALSO written here as `!stale && …` —
        // and the mutation round showed that conjunct failing nothing, because the `else if` already
        // decides it. A guard that cannot be detected needs a test; a guard that costs nothing needs
        // deleting (standing bar item 8c), and this one was the second.
        let incomplete = declares_itself_incomplete(&v);
        // ⟨0.42⟩ SPEC §3.4 (d), SOUNDNESS R1634: a chained report that carries `switches` was produced by an ALTERED engine. ADVISORY ONLY — the
        // consumer's own run is not switched and cannot judge a dependency's environment, so the exit is untouched; the package and the
        // names go to stderr once per package (below) and to the verdict's `switchedDependencies`. Read LENIENTLY: only ever adds a line.
        if let Some(sw) = v.get("switches").and_then(|x| x.as_array()) {
            let names: Vec<String> = sw.iter().filter_map(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string).collect();
            if !names.is_empty() {
                let pkg = v.get("package").and_then(|x| x.as_str()).filter(|p| !p.is_empty()).map(str::to_string)
                    .unwrap_or_else(|| f.display().to_string());
                switched_pkgs.entry(pkg).or_default().extend(names);
            }
        }
        let Some(fns) = v.get("functions").and_then(|x| x.as_array()).or_else(|| v.as_array()) else { continue };
        // ⟨0.24⟩ …and neither does a report that JUDGED NOTHING (`analyzed.count: 0`) — the third answer
        // to "may this report's silence speak?", ranked BELOW the other two for the same reason
        // incompleteness ranks below staleness: the three stderr disclosures stay disjoint and the
        // precedence lives in one place, `cover`'s branch order. Keyed on the INTEGER and never on
        // `fns.is_empty()` — the two are the same shape on the wire and only the count separates a facade
        // from a legitimately all-pure crate; `fns` enters ONLY as SPEC §2's manifest-less third row.
        // SOUNDNESS R894 — …AND A REPORT WHOSE EVERY UNIT IS A FOREIGN DECLARATION judged nothing about
        // the rest of its names either. Before R894 such a crate (an FFI `-sys` crate: `extern` blocks plus
        // `pub use libc::{close, read}`) published no unit, `analyzed.count` was 0, and every call into it
        // disclosed `invisible`. Publishing its declarations made it COVERED, and coverage made its
        // RE-EXPORTS read pure: measured on the chained corpus, inotify-0.11.5's `Inotify::close` (calls
        // `inotify_sys::close`, i.e. `libc::close`) lost its `invisible: [inotify_sys]` and left the
        // report — 11 rows, the disclosure a fix must not delete. The declarations still JOIN (`crates` is
        // untouched); only the crate's silence keeps meaning nothing.
        //
        // READ FROM THE PRODUCER'S `declaration` KEY, NEVER FROM THE ROW'S SHAPE. The first cut inferred
        // it (every row exactly `Unknown` + `native:extern fn`, no callees) and a crate of foreign-call
        // WRAPPERS is shape-identical: measured, 7 of its 13 matches over 1,648 dependencies were wrapper
        // crates COVERED before (objc2-core-graphics 1,008 units, objc2-system-configuration 308, cloudabi
        // 49, …), and their consumers gained `invisible`. Only the producer knows a unit has no body.
        let decls_only = !fns.is_empty()
            && v.pointer("/analyzed/count").and_then(|c| c.as_u64()) == Some(fns.len() as u64)
            && fns.iter().all(|e| e.get("declaration").and_then(|x| x.as_bool()) == Some(true));
        let judged_nothing = candor_report::claims_to_have_judged_nothing(&v, !fns.is_empty()) || decls_only;
        // ⟨0.40⟩ the declared-type surface. A stale or judged-nothing copy is no more trusted than its
        // entries: it contributes only a MISS for its package. An incomplete one never read some of its own
        // source, so no `supers` it publishes can be complete.
        {
            let file_pkg = f
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".scan.json"))
                .and_then(|n| n.rsplit('.').next());
            let pkg = v.get("package").and_then(|x| x.as_str()).or(file_pkg);
            idx.surface.load(&v, pkg, !stale && !judged_nothing, incomplete);
        }
        // ⟨typeSurface.returns⟩ Merge this report's published return types. GATED ON `!stale` for the
        // same reason the effects are: a report from a different producer version is not trusted, and a
        // type surface read off one would silently key the consumer through a claim we just refused to
        // believe. (The trap costs three false measurements a day when forgotten — dep reports must be
        // regenerated with the binary under test.)
        if !stale {
            if let Some(ts) = v.pointer("/typeSurface/returns").and_then(|x| x.as_object()) {
                for (k, val) in ts {
                    let Some(t) = val.as_str() else { continue };
                    if ret_ambiguous.contains(k) {
                        continue;
                    }
                    match idx.returns.get(k) {
                        // Two reports claim DIFFERENT types for one fn id — drop it. Never guess a
                        // receiver type: a wrong one fabricates, a missing one falls back to half 1.
                        Some(prev) if prev != t => {
                            idx.returns.remove(k);
                            ret_ambiguous.insert(k.clone());
                        }
                        Some(_) => {}
                        None => {
                            idx.returns.insert(k.clone(), t.to_string());
                        }
                    }
                }
            }
        }
        // THE SECOND CONJUNCT OF SPEC §6.2 ⟨0.24⟩'s CONTRIBUTION RULE: an entry's `Unknown` is
        // UNACCOUNTED only when NEITHER its own tags NOR its published `calls` chain explain it.
        //
        // `unknownWhy` is DIRECT-ONLY by design (§4: a reason names a site in the function's OWN body),
        // so a dep entry whose `Unknown` is purely INHERITED correctly carries no reason — and it is
        // indistinguishable, field for field, from one nothing accounted for. Charging both to the
        // catch-all is the NAIVE form §6.2 names and the changelog calibrates: "contributing `unresolved`
        // to one whose `Unknown` is correctly classified at the callee is the mirror fabrication. A fix
        // that trades one for the other is not a fix."
        //
        // MEASURED HERE BEFORE THIS PASS EXISTED, on TRUSTED reports, with exactly the control §6.2
        // prescribes — a fresh dependency whose `Unknown` is explained once via its own tag and once via
        // a `calls` edge. rust passed the tag arm and failed the edge arm: scanning candor-scan over its
        // own 173-report dep tree, 8 caller functions were charged `unresolved`, and all 8 trace to three
        // `syn` entries (`parse::F::parse2`, `mac::Macro::parse_body_with`,
        // `attr::Attribute::parse_nested_meta`) whose `Unknown` syn's OWN `calls` chain explains 2–5 hops
        // down, at `error::Error::new`, as `ambiguous:same-name local defs` — class `dispatch`, not
        // `unresolved`. A fabricated class, not a missing one.
        //
        // The resolution is a least fixpoint over the report's own graph, and it is a DENYLIST: it carves
        // out the entries a reason demonstrably reaches and leaves everything else on the conservative
        // catch-all. An allowlist here — "explain only the shapes I thought of" — would silently return
        // every shape it forgot to the fabrication.
        //
        // GATED ON `!stale` for the same reason the type surface is: §2.1 refuses to believe a distrusted
        // report's effects, so it must not believe its `calls` either. A stale entry keeps the reasonless
        // treatment, which is the whole point of the downgrade.
        let mut chain_why: std::collections::HashMap<String, BTreeSet<String>> = Default::default();
        if !stale {
            let mut own: std::collections::HashMap<&str, BTreeSet<String>> = Default::default();
            let mut edges: std::collections::HashMap<&str, Vec<&str>> = Default::default();
            for e in fns {
                let Some(q) = e.get("fn").and_then(|x| x.as_str()) else { continue };
                let why: BTreeSet<String> = e
                    .get("unknownWhy")
                    .and_then(|x| x.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect();
                if !why.is_empty() {
                    own.insert(q, why);
                }
                let cs: Vec<&str> = e
                    .get("calls")
                    .and_then(|x| x.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str())
                    .collect();
                if !cs.is_empty() {
                    edges.insert(q, cs);
                }
            }
            // Only worth a fixpoint if the report records BOTH reasons and edges to carry them along.
            if !own.is_empty() && !edges.is_empty() {
                let mut acc: std::collections::HashMap<&str, BTreeSet<String>> = own.clone();
                // Bounded like every other propagation here: the set only grows, over a finite node set,
                // so the loop terminates; the cap is belt-and-braces against a pathological report.
                for _ in 0..64 {
                    let mut moved = false;
                    for (q, cs) in &edges {
                        let mut merged = acc.get(q).cloned().unwrap_or_default();
                        let before = merged.len();
                        for c in cs {
                            if let Some(w) = acc.get(c) {
                                merged.extend(w.iter().cloned());
                            }
                        }
                        if merged.len() != before {
                            acc.insert(q, merged);
                            moved = true;
                        }
                    }
                    if !moved {
                        break;
                    }
                }
                // Keep every entry this pass ADDS a reason to. SOUNDNESS (vein C) — THIS USED TO KEEP ONLY
                // THE BLANK ONES ("one whose own tag already answers is untouched"), which made the chain's
                // classes CONDITIONAL on the entry having no reason of its own: the day a producer fix gave
                // `event_listener#Event::notify` its own `dispatch:IntoNotification.into_notification`,
                // eleven chained consumers (async-lock, isahc, lapin, sqlx, async-process) LOST the
                // `ambiguous:` reasons the same `calls` chain still carries — `Unknown` kept, class
                // `dispatch` kept, but the `ambiguous` KIND withdrawn although nothing was resolved. §6.2:
                // a reason is contributed, never retracted, so ADDING a direct reason must not REMOVE a
                // transitive one. The own tags are still part of `acc`, so the union below is a superset
                // of them; an entry whose chain adds nothing is not recorded.
                for (q, w) in acc {
                    if own.get(q).is_none_or(|o| w.len() > o.len()) {
                        chain_why.insert(q.to_string(), w);
                    }
                }
            }
        }
        // The crate(s) a report COVERS, for the §7.14 ledger exemption (§2 chaining rule 3): the
        // AUTHORITATIVE claim is the envelope's `package` (or the JVM-shape `packages`) field — an
        // EMPTY report ({functions: []}) is an all-pure purity claim for that package, covered and
        // never a κ blind spot. Keyed on the envelope so the exemption doesn't depend on the file
        // NAME or on any join firing (found live: an empty chained report named outside the
        // `….<crate>.scan.json` shape still drew a "classifier doesn't cover" line here while candor-java and
        // candor-ts correctly stayed quiet). A hyphenated package name also registers in Rust ident
        // form (`dep-c` → `dep_c`), the form call paths carry.
        //
        // A STALE report registers the crate here TOO — the join must still fire so its entries can be
        // charged `Unknown` — but every name it registers is ALSO recorded `untrusted`, so the ledger
        // exemption below does not treat the distrusted report's silence as a purity claim.
        //
        // ⟨0.21⟩ …AND SO DOES A REPORT THAT DECLARES ITSELF INCOMPLETE, into `incomplete_pkgs`. THE ONE
        // registration closure is what makes that a fix rather than a no-op wearing a fix's clothes:
        // candor-java found coverage anchored TWICE (a file-level envelope registration and an entry-hash
        // fallback) and gating one of them failed NOTHING. rust has FOUR registration sites — the
        // envelope `package`, the JVM-shape `packages[]`, the filename fallback and each entry's `hash`
        // prefix — and all four go through here, so there is exactly one place to gate. Counted, not
        // assumed: `cover(` is the only writer of `crates`/`untrusted`/`incomplete_pkgs`/
        // `judged_nothing_pkgs` in this file, and `coverage_has_exactly_one_anchor_and_exactly_one_consumer`
        // fails if a fifth site ever appears.
        //
        // ⟨0.24⟩ …AND SO DOES A REPORT THAT JUDGED NOTHING, into `judged_nothing_pkgs`. It rides the SAME
        // closure for exactly the reason the trap names: a count-0 report reaches the entry loop with no
        // entries, so the `hash`-prefix anchor never fires for it and gating only that one would have been
        // a no-op wearing a fix's clothes — the envelope `package` and the FILENAME fallback are the two
        // anchors that actually carry this shape. Gating the closure gates all four at once.
        let cover = |name: String, idx: &mut DepIndex| {
            if stale {
                idx.untrusted.insert(name.clone());
            } else if incomplete {
                idx.incomplete_pkgs.insert(name.clone());
            } else if judged_nothing {
                idx.judged_nothing_pkgs.insert(name.clone());
            }
            idx.crates.insert(name);
        };
        for pkg in v
            .get("package")
            .and_then(|x| x.as_str())
            .into_iter()
            .chain(v.get("packages").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str()))
            .map(str::to_string)
            .collect::<Vec<_>>()
        {
            cover(pkg.replace('-', "_"), &mut idx);
            cover(pkg, &mut idx);
        }
        // Filename fallback (`report.<crate>.scan.json`) for pre-`package` reports, and the default
        // crate attribution for entries carrying no `hash` prefix.
        let file_crate = f
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".scan.json"))
            .and_then(|n| n.rsplit('.').next())
            .map(str::to_string);
        // Register the crate at FILE level too: an all-pure crate's report has zero entries, and that
        // emptiness is its honest claim — the crate is covered, not invisible.
        if let Some(c) = &file_crate {
            cover(c.clone(), &mut idx);
        }
        for e in fns {
            let Some(qual) = e.get("fn").and_then(|x| x.as_str()) else { continue };
            let krate = e
                .get("hash")
                .and_then(|x| x.as_str())
                .and_then(|h| h.split_once('#'))
                .map(|(c, _)| c.to_string())
                .or_else(|| file_crate.clone());
            let Some(krate) = krate else { continue };
            // ⟨0.39⟩ AN INTERFACE-UNION ENTRY IS NOT COVERAGE, AND UNDER THIS RUNG IT MAY NAME A CRATE THIS
            // REPORT DOES NOT COVER AT ALL. Obligation 2 makes a package publish a synthetic entry keyed
            // under the package that OWNS the abstraction — `effimpl`'s report carries `iface#Backend::size`
            // — and `cover()` is the single mechanism that turns a report's SILENCE into a purity claim
            // (§2 chaining rule 3). Reading a foreign union entry as coverage of `iface` would tell a
            // consumer chained onto `effimpl` alone that `iface` was analyzed, deleting the `invisible`
            // disclosure for every call into it: the exact shape R475 is about, manufactured by its own fix.
            // The report's OWN package is already covered by the envelope `package` field and the filename
            // fallback above, both of which run before this loop, so nothing legitimate is withheld here.
            if e.get("interfaceUnion").and_then(|x| x.as_bool()).unwrap_or(false) {
                // The key must still ANSWER — obligation 3's union is the whole point — so only the
                // coverage claim is withheld, exactly as `incomplete_pkgs` withholds it.
            } else {
                cover(krate.clone(), &mut idx);
            }
            let mut de = DepFn::default();
            if stale {
                de.effects.insert("Unknown"); // §2.1: a different producer version is not trusted
                // NO REASON, DELIBERATELY — §6.2 classes it `unresolved`, which is what java, ts and
                // swift all land on and what the spec prescribes for an Unknown with no recorded reason.
                // This carried `callback:chained report from a different producer version`, which classes
                // `indirect`: a claim that some higher-order invocation could not be resolved, when what
                // actually happened is that a report failed a version check. The distrust is a property
                // of the REPORT, so there is no call site to name and no single-tree control to agree
                // with — three engines and §6.2 are the evidence. The prose lives on stderr instead
                // (see the disclosure below), the channel ts and swift already use for this and the one
                // rust had nothing on.
                //
                // ⟨0.40⟩ SUPERSEDED (SOUNDNESS R1243): the entry now gets `dep-stale:<pkg>` below the branch, so
                // the paragraph that follows is history — its blocker (PART 10 scoring `dep*` as a divergence)
                // is gone, `run.sh` lists both kinds in `REGISTERED`.
                // ⟨0.24⟩ SPEC §4 NOW REGISTERS `dep:<hash>` AND `dep-stale:<pkg>` AS PERMANENT KINDS —
                // not migration ones — and §6.2 holds swift's per-ENTRY form up as the correct shape.
                // The blocker on following swift here is no longer the spec, it is the SHIPPED
                // conformance harness: PART 10's `CANON` is still the four kinds with `ambiguous` in a
                // tolerated set, and `dep-stale` is in neither, so emitting it scores a hard DIVERGE
                // today. Reasonless staleness is still classed correctly on this engine — `apply_dep_fn`
                // routes it through `unknown_via_dep`, which CONTRIBUTES `unresolved` at the source
                // (scan.rs) rather than waiting for the join's absence arm. What the missing token costs
                // is only the REPORT's ability to say "Unknown, and nothing explained it" beside a
                // reason it does have; see the residual note at that contribution site.
            } else {
                for s in e.get("inferred").and_then(|x| x.as_array()).into_iter().flatten() {
                    if let Some(s) = s.as_str() {
                        // unknown vocabulary (a future spec's effect) is honestly Unknown
                        de.effects.insert(candor_classify::cap_from_name(s).unwrap_or("Unknown"));
                    }
                }
                let strs = |k: &str| -> BTreeSet<String> {
                    e.get(k)
                        .and_then(|x| x.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                };
                // ⟨0.39⟩ obligation 1. Read even when `inferred` is empty: a PURE dispatching row is the
                // whole point of the field — the toggle's silent side is precisely the row that says
                // nothing else.
                de.dispatches_on = strs("dispatchesOn");
                if e.get("interfaceUnion").and_then(|x| x.as_bool()).unwrap_or(false) {
                    de.union_dispatches_on = de.dispatches_on.clone(); // R1324
                }
                de.hosts = strs("hosts");
                de.cmds = strs("cmds");
                de.paths = strs("paths");
                de.tables = strs("tables");
                de.invisible = strs("invisible"); // sweep [8]: carry the blind-crate disclosure across the join
                // The reason class travels with the `Unknown` it explains. Verbatim — see `DepFn`.
                de.unknown_why = strs("unknownWhy");
                // …and when the entry's own tags say nothing, the reason its published `calls` chain
                // reaches (the fixpoint above). Still verbatim: these are the dependency's own canonical
                // §4 strings, moved along an edge the dependency itself published, never re-derived.
                // UNION, not fill-a-blank (vein C — see the `chain_why` note above): the entry's own tags
                // are kept byte for byte and the chain's reasons are ADDED beside them, so a producer
                // gaining a direct reason can no longer withdraw a transitive one from its consumers.
                if let Some(w) = chain_why.get(qual) {
                    de.unknown_why.extend(w.iter().cloned());
                }
                // sweep [30]: carry masking-incompleteness (mapped to the static effect alphabet).
                for s in e.get("incomplete").and_then(|x| x.as_array()).into_iter().flatten() {
                    if let Some(eff) = s.as_str().and_then(candor_classify::cap_from_name) {
                        de.incomplete.insert(eff);
                    }
                }
                // SOUNDNESS R2121 — AN `interfaceUnion` ROW FROM A REPORT THAT DECLARES ITSELF INCOMPLETE IS NOT A
                // CLOSED UNION. Every other entry of such a report is kept as it is because it was derived from
                // source the producer DID read (see `DepIndex::incomplete_pkgs`). A union row is different: it
                // claims "these are ALL the implementors", and an implementor can sit in exactly the file the
                // producer could not read. Joined as is, the HIT short-circuits the consumer's own dispatch hedge
                // (R608's conjunct 3: a key on the wire answers), so `s.put()` over `&dyn dep::Sink` read `[]` +
                // `invisible` where the complete producer charged the implementor's `Env` — executed, and
                // `deny Env Unknown` 1 -> 0. The union is still joined (what it names is true); it ADDS the
                // dispatch hedge §4 names for an owner that resolves and a body that does not.
                let is_union_row = e.get("interfaceUnion").and_then(|x| x.as_bool()).unwrap_or(false);
                if incomplete && is_union_row {
                    de.effects.insert("Unknown");
                    de.unknown_why.insert(match qual.rsplit_once("::") {
                        Some((owner, meth)) => format!("dispatch:{owner}.{meth}"),
                        None => format!("ambiguous:union over unanalyzed source `{qual}`"),
                    });
                }
            }
            // ⟨0.40⟩ SOUNDNESS R1243 — A REASONLESS `Unknown` GETS ITS REGISTERED PROVENANCE REASON HERE, PER ENTRY,
            // where §6.2 says to implement it ("at the source, not at the join"): `dep:<hash>` when the entry and
            // the reasons its published `calls` reach (`chain_why`, above) classify nothing, `dep-stale:<pkg>` for a
            // report §2.1 refused to trust. Both are REGISTERED §4 kinds and project to `unresolved` (§6.2), the
            // class this engine already CONTRIBUTED for this case — but only to its in-memory gate map
            // (`unknown_via_dep` in `scan_one`), never to the report. So a caller holding a reason of its own
            // (`caller(s: &dyn dep::Sink, cb: &dyn Fn()) { cb(); s.put(); }`) wrote `unknownWhy: [callback:…]`
            // while its scan-route gate classed `{indirect, unresolved}`, and `candor-query gate --report` over
            // that same report answered `deny Unknown[unresolved] caller` with 0 where the scan route answered
            // 1 — §3.1's byte-equality, broken by the writer. With the reason in the entry the join carries it
            // like any other (`apply_dep_fn`), the report says what the gate used, and a SECOND-hop consumer
            // of this report inherits the class too. Same rule and same condition as candor-swift (`Deps.swift`,
            // only when the dependency classified nothing) and candor-java (`synthesizeReasonlessDepReasons`).
            // The earlier blocker named at the stale branch above — conformance PART 10 scoring `dep*` as a
            // divergence — no longer holds: `run.sh` lists both in `REGISTERED`, accepted silently.
            if de.effects.contains("Unknown") && de.unknown_why.is_empty() {
                de.unknown_why.insert(if stale {
                    format!("dep-stale:{krate}")
                } else {
                    format!("dep:{}", e.get("hash").and_then(|x| x.as_str()).map(str::to_string)
                        .unwrap_or_else(|| format!("{krate}#{qual}")))
                });
            }
            // THREE key shapes per entry: leaf, qualified tail2, and the FULL qual. The full qual is
            // the precise one — `deplib#sync::Client::fetch` — and it exists so a join that already
            // KNOWS its target exactly can ask for exactly that instead of settling for tail2, where
            // `sync::Client` and `mock::Client` are the same key. Nothing published a qualified type id
            // before because the index could not answer one (DEP-RECEIVER-TYPING-DESIGN.md
            // "BLOCKING PREREQUISITE"); that is what this key is for.
            //
            // ADDITIVE, and the DEDUP is what makes it so: for a 1- or 2-segment qual the full qual IS
            // the leaf/tail2 string, so pushing it again would collide with itself and the never-guess
            // rule below would REMOVE the key that already worked — a silent under-report manufactured
            // by an "additive" change. A ≥3-segment full qual can never collide with another entry's
            // leaf (1 segment) or tail2 (2 segments), so no existing key is put at risk either.
            let mut keys: Vec<String> = Vec::with_capacity(3);
            let push_key = |k: String, keys: &mut Vec<String>| {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            };
            push_key(format!("{krate}#{}", qual.rsplit("::").next().unwrap_or(qual)), &mut keys);
            if let Some(t2) = tail2(qual) {
                push_key(format!("{krate}#{t2}"), &mut keys);
            }
            push_key(format!("{krate}#{qual}"), &mut keys);
            // SOUNDNESS R1537 (c) — SPEC §2 ⟨0.42⟩ CO-PATH UNITS: a member `m::S::act(Tr)` is ALSO keyed by its BARE path's three
            // shapes, the only names a consumer can spell (`x.act()`, `S::act(&x)`), and two members under one bare key are
            // unioned by the loop below — a bare-path call joins the union of the members, never one picked by order and
            // never a miss read as purity. `CANDOR_R1537C_OFF=1` disables it with the producer half.
            let bare = crate::model::copath_bare(qual).filter(|_| !candor_report::env::switch("CANDOR_R1537C_OFF"));
            if let Some(b) = bare {
                push_key(format!("{krate}#{}", b.rsplit("::").next().unwrap_or(b)), &mut keys);
                if let Some(t2) = tail2(b) {
                    push_key(format!("{krate}#{t2}"), &mut keys);
                }
                push_key(format!("{krate}#{b}"), &mut keys);
            }
            let qual = bare.unwrap_or(qual);
            // SOUNDNESS R1164 — a macro-made primitive operator unit (`m::u64::<mbe>::bitand`, R1157) is also keyed by its
            // module-free `<prim>::<mbe>::<method>`, which a consumer's `OP_RHS_MARKER` asks: its tail2 (`<mbe>::bitand`) names
            // every primitive at once, and its full qual carries a module the consumer cannot know. The `<mbe>` segment
            // appears in no other unit's qual, so this key collides with nothing but its own primitive's units.
            if let Some(i) = qual.find(&format!("::{}::", crate::model::MBE_PRIM_SEG)) {
                let prim = qual[..i].rsplit("::").next().unwrap_or("");
                if !prim.is_empty() {
                    push_key(format!("{krate}#{prim}{}", &qual[i..]), &mut keys);
                }
            }
            let is_union = e.get("interfaceUnion").and_then(|x| x.as_bool()).unwrap_or(false);
            if let Some((owner, leaf)) = qual.rsplit_once("::") {
                let v = idx.members.entry(leaf.to_string()).or_default();
                if !v.iter().any(|(p, o)| *p == krate && o == owner) {
                    v.push((krate.clone(), owner.to_string()));
                }
            }
            for k in &keys {
                if is_union {
                    union_keys.insert(k.clone());
                } else {
                    idx.by_key_own.entry(k.clone()).or_default().union_with(&de);
                }
            }
            for k in keys {
                // TWO ENTRIES UNDER ONE KEY ARE UNIONED — never withdrawn, never picked between.
                // Decided family-wide in candor-spec/ENTRY-COLLISION-DECISION.md after measuring all four
                // engines against three real `.candor/deps` trees, and this is the arm that was unsound.
                //
                // WHAT THIS REPLACES: withdrawal. Two entries disagreeing under one key used to REMOVE the
                // key, so the calling function vanished from `functions` entirely — which under ⟨0.21⟩ is
                // a positive claim of purity, the cardinal sin. Named live instance on one of the
                // most-depended-upon crates there is:
                //
                //     hyper#client::conn::http1::Builder::handshake  ['Log'] @0.14.32  vs  [] @1.9.0
                //
                // Both hyper versions are legitimately in the tree (cargo permits semver-major
                // duplicates), rust withdrew the key, and the consumer read it as ABSENT = pure.
                //
                // WHY UNION IS NOT A HEDGE HERE. The objection to unioning is that two entries under one
                // key may be two DIFFERENT functions that merely collide, so the union charges one's
                // effects to the other — a fabrication, and that is exactly why this withdrew. Measured,
                // that objection describes NOTHING in the corpus: every one of the 123 disagreements
                // across candor-rust/pgman/ebman is one function at two VERSIONS of one crate
                // (thiserror-impl 1.x/2.x, rustix 0.38/1.1, http 0.2/1.4, hyper 0.14/1.9). For a version
                // pair the union is not an over-approximation, it is the CORRECT answer: both bodies are
                // in the build, the package-scoped key cannot express which one a caller resolves to, so
                // the runtime may execute either and their union is simply what the key means. Total cost
                // of the union across all three corpora: SEVEN effect-items, to close 123 purity claims.
                //
                // WITHDRAWING COST MORE THAN THE EFFECTS, which is what made this a whole-entry fix rather
                // than an effects one. The key carries the κ ledger and the call edges too, and both
                // disagree far more often than `inferred` does (`invisible` 30/37/273, `calls` 57/120/326
                // against `inferred`'s 2/8/113). Withdrawal discarded all of it at once — including the
                // coverage disclosure whose entire job is to say what was NOT analyzed. `direct` and
                // `unknownWhy` union at zero measured cost in every corpus: one side is always a subset of
                // the other, so the union is just "the one that said something".
                //
                // THE IDENTICAL-RESTATEMENT EXEMPTION IS NOW SUBSUMED rather than special-cased. It used to
                // be a separate `prev == &de` branch guarding against a dep directory holding two copies of
                // one report; unioning a set with itself is already the identity, so the case needs no arm.
                // That is also why the `PartialEq`-on-`BTreeSet` reasoning in `DepFn`'s doc comment is no
                // longer load-bearing for soundness — a producer serialising a vector in a different order
                // can no longer manufacture a "disagreement" that withdraws a key.
                idx.by_key.entry(k).or_default().union_with(&de);
            }
        }
    }
    idx.by_key_own.retain(|k, _| union_keys.contains(k));
    idx.union_keys = union_keys;
    idx.surface.finish();
    // THE STALENESS DISCLOSURE, on the channel that can carry prose. The §2.1 downgrade puts `Unknown`
    // on every entry of an untrusted report and withholds its coverage, but until now rust said so
    // NOWHERE a reader could see: no report field names the report, and the reason field is the wrong
    // place (a raw reason is gate vocabulary — see the `stale` arm above). candor-ts and candor-swift
    // both print exactly this line; rust was the only engine silent about it.
    if !idx.untrusted.is_empty() {
        let mut names: Vec<&str> = idx.untrusted.iter().map(String::as_str).collect();
        names.sort_unstable();
        eprintln!(
            "candor-scan: {} chained dependency report(s) were produced by a DIFFERENT engine build — \
             downgraded to Unknown and granted no coverage (§2.1): {}",
            names.len(),
            names.join(", ")
        );
    }
    // ⟨0.21⟩ The completeness disclosure, on the same channel and for the same reason: the withheld
    // coverage is visible in the report as an `invisible` hedge and a κ-ledger row, but nothing there
    // says WHY a crate with a chained report is being hedged. `cargo test` and the four-way conformance
    // suite read the report and the exit code, not this (standing-bar item 7g).
    if !idx.incomplete_pkgs.is_empty() {
        let mut names: Vec<&str> = idx.incomplete_pkgs.iter().map(String::as_str).collect();
        names.sort_unstable();
        eprintln!(
            "candor-scan: {} chained dependency report(s) declare source they could not analyze (⟨0.21⟩ \
             `unanalyzed`) — their entries are KEPT unchanged, but they grant NO coverage, so a key they \
             do not answer discloses instead of reading pure: {}",
            names.len(),
            names.join(", ")
        );
    }
    // ⟨0.24⟩ The judged-nothing disclosure, third on the same channel. The REMEDY is named because a
    // count-0 report is almost always a build artifact rather than a real answer — a facade crate of
    // `pub use`es, a platform stub, an aggregation target — and the reader's next question is "so what do
    // I do about it", which the other two lines answer implicitly (rebuild / fix the parse error) and
    // this one does not.
    if !idx.judged_nothing_pkgs.is_empty() {
        let mut names: Vec<&str> = idx.judged_nothing_pkgs.iter().map(String::as_str).collect();
        names.sort_unstable();
        eprintln!(
            "candor-scan: {} chained dependency report(s) judged NOTHING (⟨0.24⟩ `analyzed.count` is 0, \
             absent-with-no-functions, unreadable, or only foreign declarations) — they grant NO coverage, so a call into them \
             discloses exactly as if the report had not been chained at all. Usually a facade or \
             re-export-only crate: scan what it re-exports: {}",
            names.len(),
            names.join(", ")
        );
    }
    // ⟨0.42⟩ SPEC §3.4 (d), SOUNDNESS R1634: the switched-dependency advisory, once per package, on the channel a corrupt chained report
    // already uses. ADVISORY ONLY: nothing here changes an exit code (the consumer's run is not switched).
    for (pkg, names) in &switched_pkgs {
        let names: Vec<String> = names.iter().cloned().collect();
        eprintln!(
            "candor-scan: chained dependency '{pkg}' was produced under a set result-moving switch ({}) — its report is a claim about an \
             altered producer: an absent row there is NOT evidence of purity (SPEC §3.4 (d)). The gate's exit is unchanged; re-scan that \
             dependency with the variable unset.",
            names.join(", ")
        );
        candor_report::env::record_switched_dependency(pkg, &names);
    }
    idx
}

// ── shared Cargo.toml parsing — ONE TIER, not two — ─────────────────────────────────────────────────
//
// REAL TOML PARSING, via the `toml` crate, for EVERYTHING: the dependency-identity surface
// (`manifest_dependency_tables`, `cargo_toml_deps`, `non_registry_manifest_names`) AND, as of
// ⟨2026-08-29, finding 3⟩, workspace/package identity too (`read_manifest_table`, `has_workspace_table`,
// `workspace_members`, `read_crate_name` below).
//
// THIS WAS TWO TIERS UNTIL THAT FINDING, and the split's own justification is what fell: this comment
// used to argue the line-based tier was safe because "a missed spelling here is LOUD, not silent — a
// workspace member that doesn't resolve is warned explicitly, and an unread package name just falls back
// to the filename." MEASURED FALSE, live, on the SAME class of spelling the dependency tier had already
// been widened for twice:
//
//   (1) `has_workspace_table`/`workspace_members` matched only the literal header string `"[workspace]"`.
//       A root declared instead as `workspace.members = […]` — real, `cargo metadata`-resolved TOML,
//       the identical dotted-key production that forced `cargo_toml_deps` onto a real parser the week
//       before — made `has_workspace_table` return `false`. `scan_target` then fell through to a single,
//       package-less crate scan: `analyzed.count: 0`, zero stderr, and `--policy "deny Net"` printed
//       "policy ✓" at exit 0 over a tree whose member genuinely reached Net through an impostor. Not
//       loud. Not a fallback. A silent, gate-passing false all-clear over the WHOLE workspace.
//   (2) `read_crate_name` matched only `[package]` + `name = "…"` as two separate lines. A root
//       package declared instead as `package.name = "…"` (also real, valid TOML) made it return `None`,
//       and `scan_target`'s `if read_crate_name(dir).is_some() { dirs.push(dir) }` silently dropped the
//       ROOT PACKAGE from the workspace fan-out — not a filename fallback, an entire package's sources
//       never entered `all` at all. Reproduced live: a root `pub fn root_net()` performing a real
//       `TcpStream::connect` disappeared from the report completely — absent from `functions`, absent
//       from `excluded`, no stderr — and `--policy "deny Net"` again exited 0.
//
// Both are the SAME lesson this tier's dependency half already learned: a line scanner enumerating
// header spellings is a spelling ALLOWLIST wearing a parser's clothes
// ([[candor-denylist-over-allowlist]] one level up from the `CALIBRATED_*` lists it usually names), and
// "the failure mode is loud" is a claim about the SPELLINGS SOMEONE THOUGHT OF, not about TOML. There is
// now exactly one tier, and exactly one parse per manifest per reader (`read_manifest_table`).
//
// `toml_string_array`/`toml_scalar` — the line-based array/scalar primitives this rewrite replaced —
// are DELETED rather than kept dead: their only production callers were `workspace_members` and
// `read_crate_name`, both moved to the `toml` crate above, and a primitive whose sole remaining
// reference is its own pinned unit test is cruft wearing a test's clothes (deps.rs's own precedent,
// `load_dep_reports`: "a guard that costs nothing needs deleting"). `toml_section` SURVIVES: `lang.rs`'s
// `parse_features` still calls it for `[features]` — a closure over LOCAL feature names, not an
// identity/membership surface, so a missed spelling there is a feature-flag miss, not a silent purity
// claim, and rewriting it is out of this fix's scope (it was not measured to reproduce anything).

/// A `[section]` header line → its inner name, surrounding spaces tolerated (`[ workspace ]` →
/// "workspace"); None for any non-header line. SURVIVES the line-based → real-TOML migration below
/// (see the tier note above) because its one remaining caller, `lang.rs`'s `parse_features`, is a
/// feature-flag closure, not an identity/membership surface.
pub(crate) fn toml_section(line: &str) -> Option<&str> {
    let l = line.trim();
    Some(l.strip_prefix('[')?.strip_suffix(']')?.trim())
}

/// This scan's own Cargo.toml, parsed once as a real TOML document — `None` when absent, unreadable or
/// unparseable. THE ONE PLACE `has_workspace_table`, `workspace_members` and `read_crate_name` read a
/// manifest, so the three questions they answer ("is this a workspace", "who are its members", "what is
/// this package called") can never drift into disagreeing about what dotted-key/header-table spelling
/// counts as which structure — the exact drift ⟨finding 3⟩ found between this trio and the dependency
/// tier's already-real parser.
fn read_manifest_table(root: &Path) -> Option<toml::Table> {
    std::fs::read_to_string(root.join("Cargo.toml")).ok()?.parse::<toml::Table>().ok()
}

/// Dependency names declared by EVERY Cargo.toml under the scan root (a workspace's members each
/// declare their own — review: reading only the root manifest left member-declared deps invisible
/// to the κ ledger on the most common project layout), normalized to crate-root form (`-` -> `_`).
/// dev-/build-dependencies are the harness's and the build script's universe, not the crate's
/// runtime one — excluded, like tests/ and build.rs.
pub(crate) fn cargo_deps(dir: &str) -> (std::collections::HashSet<String>, HashMap<String, String>) {
    let mut out = std::collections::HashSet::new();
    let mut renames = HashMap::new();
    // Honour the SAME nested-package rule as the source walk (filter_entry above): a subdir with its
    // own Cargo.toml is a different package whose deps are ITS universe, not this crate's — scan_target
    // scans it separately. Without this, a nested fixture/path-dep's deps polluted the parent's κ
    // ledger (the source walk skips the nested sources, so the two had drifted out of agreement).
    let configured = configured_target_dirs(Path::new(dir));
    for entry in ordered_walk(dir)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 || !e.file_type().is_dir() {
                return true;
            }
            if pruned_tooling_dir(e, &configured) {
                return false;
            }
            !e.path().join("Cargo.toml").is_file()
        })
        .filter_map(Result::ok)
    {
        let p = entry.path();
        if p.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(p) {
            cargo_toml_deps(&text, &mut out, &mut renames);
        }
    }
    (out, renames)
}

/// Package names in `dir`'s Cargo.lock CONFIRMED not registry-sourced — a `path`/`git` dependency, or a
/// workspace-local package (no `source` line at all). The identity check behind the
/// `CALIBRATED_CRATES`/`PATH_CALIBRATED_CRATES`/`CALIBRATED_PREFIXES` ledger exemption in scan.rs: that
/// exemption means "the REAL, published crate at this name — the one `classify`'s rules were written
/// against — was reviewed and an unmatched call is a reviewed-pure verdict, not a gap". A `path`/`git`
/// dependency, or a workspace member, merely SHARES the name; it is a different artifact candor never
/// looked at, and granting it the exemption silently swallows whatever it actually does (BACKLOG "rust-
/// deep's crate-name-keyed `invisible` mechanism, everywhere else", the COLLISION direction — a crate
/// name used as an identity when it is not one). Live-reproduced: a path dependency literally named
/// `log` calling an unmodelled effectful fn read `"functions": []` — zero disclosure — purely because
/// `log` is a `CALIBRATED_CRATES` entry; the identical shape under an uncalibrated name disclosed
/// `invisible` correctly (see `ledger_exemption_requires_registry_source` below).
///
/// Returns EMPTY when there is no Cargo.lock to read (most fixtures/tests, and any scan of a workspace
/// member whose lockfile lives at a workspace root this `dir` doesn't reach) or when a name isn't listed
/// in it at all — a DENYLIST narrowing, not an allowlist: the exemption behaves exactly as before unless
/// this returns POSITIVE evidence of non-registry sourcing, so an unreadable/absent lockfile costs
/// nothing (never a new false positive) and only a confirmed impostor loses the exemption.
/// REGISTRY package name -> resolved version, from `Cargo.lock`. SOUNDNESS R311: the sibling above
/// walks these very `[[package]]` blocks and reads only the name, discarding the `version` line one
/// row down — and that discarded field is the whole difference between "this crate was reviewed" and
/// "a crate with the reviewed NAME is present". `CALIBRATED_CRATES` grants a purity exemption keyed on
/// the name alone, so a major upstream release silently extends a reviewed-purity claim onto types
/// nobody has read (measured: sea-orm 1.1.20 -> 2.0.2 added `DatabaseExecutor`, `RestrictedConnection`
/// and `RbacContext`, none of which any rule can name).
///
/// REGISTRY ONLY, deliberately. A path/git dependency is already an impostor for exemption purposes
/// (`non_registry_lock_names`), and its `version` is whatever its own manifest says — not evidence
/// about which published source is present. Names are normalised `-` -> `_` exactly as above, because
/// that is the form `CALIBRATED_CRATES` is keyed in.
pub(crate) fn registry_lock_versions(dir: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(lock) = std::fs::read_to_string(format!("{dir}/Cargo.lock")) else { return out };
    let (mut name, mut version, mut registry) = (String::new(), String::new(), false);
    let flush = |name: &mut String,
                 version: &mut String,
                 registry: &mut bool,
                 out: &mut std::collections::HashMap<String, String>| {
        if !name.is_empty() && !version.is_empty() && *registry {
            // R327 — MAX, not last. Two versions of one crate in a lock is ordinary; last-wins equalled
            // max only because cargo happens to serialise ascending, which nothing asserts. Executed: a
            // descending lock silently picked the LOWER version and kept the exemption.
            let k = std::mem::take(name).replace('-', "_");
            let v = std::mem::take(version);
            let keep = match out.get(&k) {
                Some(prev) => candor_classify::calibration_exceeded_raw(&v, prev),
                None => true,
            };
            if keep {
                out.insert(k, v);
            }
        }
        name.clear();
        version.clear();
        *registry = false;
    };
    for line in lock.lines() {
        let l = line.trim();
        // SOUNDNESS R327 — flush on ANY table header, not only `[[package]]`. Cargo really writes a
        // trailing `[[patch.unused]]` table carrying its own `name`/`version`/`source`, and flushing
        // only on `[[package]]` let those lines OVERWRITE the last package's pending state — dropping
        // that crate and replacing it with a phantom. Demonstrated: the last package loses its ceiling,
        // and in the sibling parser a git-sourced `log` loses its IMPOSTOR flag and regains the
        // CALIBRATED_CRATES purity exemption, reopening the sin ⟨caca530⟩ closed.
        if l.starts_with("[[") || l.starts_with("[") {
            flush(&mut name, &mut version, &mut registry, &mut out);
        } else if let Some(v) = l.strip_prefix("name = ") {
            name = v.trim_matches('"').to_string();
        } else if let Some(v) = l.strip_prefix("version = ") {
            version = v.trim_matches('"').to_string();
        } else if l.starts_with("source = ") && l.contains("registry+") {
            registry = true;
        }
    }
    flush(&mut name, &mut version, &mut registry, &mut out);
    out
}

pub(crate) fn non_registry_lock_names(dir: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let Ok(lock) = std::fs::read_to_string(format!("{dir}/Cargo.lock")) else { return out };
    let (mut name, mut registry) = (String::new(), false);
    let flush = |name: &mut String, registry: &mut bool, out: &mut std::collections::HashSet<String>| {
        if !name.is_empty() && !*registry {
            out.insert(std::mem::take(name).replace('-', "_"));
        }
        name.clear();
        *registry = false;
    };
    for line in lock.lines() {
        let l = line.trim();
        // SOUNDNESS R327 — see `registry_lock_versions`. Flushing only on `[[package]]` let a trailing
        // `[[patch.unused]]` clobber the last package, and here that loses an IMPOSTOR flag: a
        // git-sourced crate wearing a calibrated name silently regains the purity exemption.
        if l.starts_with("[[") || l.starts_with("[") {
            flush(&mut name, &mut registry, &mut out);
        } else if let Some(v) = l.strip_prefix("name = ") {
            name = v.trim_matches('"').to_string();
        } else if l.starts_with("source = ") && l.contains("registry+") {
            registry = true;
        }
    }
    flush(&mut name, &mut registry, &mut out);
    out
}

/// Walk UP from `dir` (`dir` itself included) to the nearest ancestor whose Cargo.toml declares a
/// `[workspace]` table, VERIFY `dir` IS ACTUALLY A RESOLVED MEMBER OF IT (or is the root itself), and
/// only then return it as the root a member's `{ workspace = true }` dependency inherits its real source
/// from. The upward walk is bounded by the filesystem's own depth (`Path::parent` strictly shortens the
/// path every step, so this terminates without a manual counter).
///
/// ⟨2026-08-29 ADVERSARIAL REVIEW, finding 1⟩ MEASURED THIS FALSE: this function used to return the
/// nearest `[workspace]`-declaring ancestor UNCHECKED, on the argument below (verbatim, and wrong) that
/// doing so "cannot manufacture a false exemption" because "`cargo` itself would refuse to build such a
/// layout". Reproduced live on a real `rust-lang/cargo` clone: a `vendor/fake-lib/` directory that is
/// NOT a declared workspace member (confirmed — `cargo metadata` run there errors "current package
/// believes it's in a workspace when it's not") declares `log = { workspace = true }` and performs a real
/// Net call through it. The outer clone's genuine root ALSO declares an unrelated, honest
/// `log = "0.4"` in `[workspace.dependencies]` — pure ancestry, not membership, put that entry within
/// reach of the walk, `non_registry_manifest_deps` resolved against it, found a bare version, and granted
/// the `CALIBRATED_CRATES` exemption to an impostor that has nothing to do with the outer workspace:
/// `"functions": []`, exit 0, over a real Net call.
///
/// THE OLD ARGUMENT'S ERROR: it reasoned about whether `cargo build` would accept the layout, but
/// candor-scan's own stated purpose is reading source WITHOUT building it (see `non_registry_manifest_names`'s
/// doc) — unbuildable, adversarial or merely-not-actually-connected source is exactly the population a
/// static scanner is asked to read. Whether `dir` is really wired into the ancestor's workspace is a
/// factual question this module can already answer (`workspace_members`), and answering it is not scope
/// creep the way the old doc claimed: skipping it is what let a directory's mere FILESYSTEM POSITION
/// stand in for its WORKSPACE MEMBERSHIP.
///
/// FAILS TOWARD DISCLOSURE, never toward trust, exactly like the redirect-resolution arm this feeds: an
/// ancestor found but not verified is treated identically to no ancestor found at all (`None`), so
/// `non_registry_manifest_deps`'s existing "no root found" arm already does the right thing with it —
/// no new failure mode, just a stricter gate on this function's own answer.
pub(crate) fn find_workspace_root(dir: &Path) -> Option<std::path::PathBuf> {
    let mut cur = Some(dir.to_path_buf());
    while let Some(d) = cur {
        if has_workspace_table(&d) {
            return verified_workspace_root(dir, &d);
        }
        cur = d.parent().map(Path::to_path_buf);
    }
    None
}

/// `root` declares `[workspace]`; confirm `dir` (the directory whose OWN manifest declared
/// `workspace = true`) is entitled to inherit from it — either `dir` IS `root` (a non-virtual manifest
/// resolving its own dependency against its own `[workspace.dependencies]` table, no membership question
/// to ask) or `dir` is one of `root`'s own RESOLVED members (real glob expansion + `exclude`, the same
/// computation `scan_target` uses to fan out — not re-derived, called). `None` on any ambiguity
/// (unreadable/uncanonicalizable path) — fail toward disclosure, the same posture as the caller.
fn verified_workspace_root(dir: &Path, root: &Path) -> Option<std::path::PathBuf> {
    let canon_dir = std::fs::canonicalize(dir).ok()?;
    let canon_root = std::fs::canonicalize(root).ok()?;
    if canon_root == canon_dir {
        return Some(root.to_path_buf());
    }
    workspace_members(root)
        .iter()
        .any(|m| std::fs::canonicalize(m).map(|c| c == canon_dir).unwrap_or(false))
        .then(|| root.to_path_buf())
}

/// All of `doc`'s Cargo RUNTIME dependency tables: the root `[dependencies]`, `[workspace.dependencies]`,
/// and every `[target.<cfg>.dependencies]`. `dev-dependencies`/`build-dependencies` (the harness's and
/// the build script's universe, not the crate's runtime one) are excluded BY CONSTRUCTION — they are
/// different KEYS ("dev-dependencies" is not "dependencies"), so unlike the old line scanner there is no
/// prefix/substring confusion to guard against here at all.
pub(crate) fn manifest_dependency_tables(doc: &toml::Table) -> Vec<&toml::Table> {
    let mut out = Vec::new();
    if let Some(t) = doc.get("dependencies").and_then(toml::Value::as_table) {
        out.push(t);
    }
    if let Some(t) = doc
        .get("workspace")
        .and_then(toml::Value::as_table)
        .and_then(|w| w.get("dependencies"))
        .and_then(toml::Value::as_table)
    {
        out.push(t);
    }
    if let Some(target) = doc.get("target").and_then(toml::Value::as_table) {
        for entry in target.values() {
            if let Some(t) = entry
                .as_table()
                .and_then(|e| e.get("dependencies"))
                .and_then(toml::Value::as_table)
            {
                out.push(t);
            }
        }
    }
    out
}

/// One manifest's dependency names + `package = "real"` renames — EVERY spelling of "this key names a
/// dependency", because a real parser answers that question once per key instead of once per SURFACE
/// SYNTAX. `[dependencies]` (bare version or inline table), `[dependencies.name]` header-table sections,
/// and a dotted key (`name.path = "…"`) all parse to the IDENTICAL structure (`name` mapped to a `Value`,
/// a `Table` for anything but a bare version) — there is exactly one code path here, not the
/// three-then-missed-a-fourth branch list the line-based predecessor grew.
///
/// The rename lookup: a `package = "real"` entry inside the dependency's table (`{ package = "real",
/// version = "0.1" }` or the header-table equivalent) — the manifest KEY is what the code imports while
/// the registry/report knows the REAL package. Without this, `--deps` scanned the real crate and the
/// join/ledger missed it under the manifest key (found live on ebman: `tui_common` stayed "invisible"
/// with its report sitting right there).
pub(crate) fn cargo_toml_deps(
    text: &str,
    out: &mut std::collections::HashSet<String>,
    renames: &mut HashMap<String, String>,
) {
    let Ok(doc) = text.parse::<toml::Table>() else { return };
    for table in manifest_dependency_tables(&doc) {
        for (key, value) in table.iter() {
            let base = key.replace('-', "_");
            if let Some(t) = value.as_table() {
                if let Some(pkg) = t.get("package").and_then(|v| v.as_str()) {
                    let real = pkg.replace('-', "_");
                    if real != base {
                        renames.insert(base.clone(), real);
                    }
                }
            }
            out.insert(base);
        }
    }
}

/// Package names this scan's OWN Cargo.toml manifest(s) declare with a `path`/`git` source, OR inherit
/// one through `{ workspace = true }` from the enclosing workspace root's `[workspace.dependencies]` —
/// positive non-registry evidence available with NO Cargo.lock at all. `non_registry_lock_names`'s
/// identity check reads Cargo.lock, which a library tree routinely does not commit; Cargo.toml is never
/// absent (there is no scan without it), and a dependency squatting a `CALIBRATED_CRATES` name almost
/// always declares itself `path`/`git` somewhere reachable from here, because that IS the mechanism for
/// attaching a local/forked artifact to a name cargo would otherwise resolve from the registry.
///
/// Same DENYLIST contract as the lock-based check: returns the REAL crate name (post `package = "…"`
/// rename, `-` → `_`) and returns members only on POSITIVE evidence (or an UNRESOLVABLE `workspace = true`
/// redirect — see `non_registry_manifest_deps`'s fail-toward-disclosure arm), so a bare `name = "1.2"`
/// version dependency — the overwhelming common case — gives none and an honest project's ordinary
/// dependency never appears here.
///
/// Walks every `Cargo.toml` under `dir`, the same nested-package boundary as `cargo_deps`.
///
/// RESIDUAL, narrower than the pre-⟨caca530⟩ one and STATED rather than silent: a dependency that
/// resolves away from the registry through a mechanism invisible to manifest text ANYWHERE this scan can
/// reach — a `[patch]` table entry, or `.cargo/config.toml` source-replacement — cannot be seen from
/// here. Both are real gaps; closing the first needs the same `path=`/`git=` evidence check extended to
/// `[patch.*]` tables (not done here — flagged, not silently absorbed), and the second reads outside the
/// scanned tree entirely.
pub(crate) fn non_registry_manifest_names(dir: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    // The enclosing workspace root's OWN parsed manifest — consulted only when some dependency under
    // `dir` declares `workspace = true`. `None` means "could not find, read or parse a root at all",
    // which the fail-toward-disclosure arm below turns into an impostor verdict rather than a silent
    // pass: unlike a bare version (which cannot exist without a real registry entry backing it),
    // `workspace = true` carries ZERO source evidence of its own — it is a pure redirect — so an
    // unresolvable redirect cannot be trusted to be the reviewed registry crate.
    let root_doc: Option<toml::Table> = find_workspace_root(Path::new(dir))
        .and_then(|root| std::fs::read_to_string(root.join("Cargo.toml")).ok())
        .and_then(|t| t.parse::<toml::Table>().ok());
    let configured = configured_target_dirs(Path::new(dir));
    for entry in ordered_walk(dir)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 || !e.file_type().is_dir() {
                return true;
            }
            if pruned_tooling_dir(e, &configured) {
                return false;
            }
            !e.path().join("Cargo.toml").is_file()
        })
        .filter_map(Result::ok)
    {
        let p = entry.path();
        if p.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(p) {
            non_registry_manifest_deps(&text, root_doc.as_ref(), &mut out);
        }
    }
    out
}

/// One manifest's `non_registry_manifest_names` body, over a REAL parsed document. `root_doc` is the
/// enclosing workspace root's own already-parsed manifest (see `non_registry_manifest_names`), consulted
/// only for a dependency declaring `workspace = true`.
fn non_registry_manifest_deps(
    text: &str,
    root_doc: Option<&toml::Table>,
    out: &mut std::collections::HashSet<String>,
) {
    let Ok(doc) = text.parse::<toml::Table>() else { return };
    for table in manifest_dependency_tables(&doc) {
        for (key, value) in table.iter() {
            // A bare version string (`log = "0.4"`) is never non-registry evidence — the overwhelming
            // common, honest case, and the sharpest over-charge guard: it gives NEITHER branch below
            // anything to act on, so it is skipped before either runs.
            let Some(t) = value.as_table() else { continue };
            let identity = || -> String {
                t.get("package")
                    .and_then(|v| v.as_str())
                    .map(|s| s.replace('-', "_"))
                    .unwrap_or_else(|| key.replace('-', "_"))
            };
            if t.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
                // `{ workspace = true }` carries no source evidence of its own — resolve it against the
                // workspace ROOT's `[workspace.dependencies]` entry under the SAME key (Cargo requires an
                // exact match; a member cannot rename the key it inherits under). FAIL TOWARD DISCLOSURE
                // when that lookup cannot be completed for any reason (no root found at all, the root
                // unreadable/unparseable, or the root simply not declaring this key) — every one of those
                // is "cannot verify this is the reviewed registry crate", not "verified registry", and
                // trusting an unresolved redirect is exactly how the reproduced defect passed silently.
                let resolved: Option<&toml::Value> = root_doc.and_then(|d| {
                    d.get("workspace")
                        .and_then(|w| w.get("dependencies"))
                        .and_then(toml::Value::as_table)
                        .and_then(|rt| rt.get(key.as_str()))
                });
                let non_registry = match resolved {
                    Some(root_val) => root_val
                        .as_table()
                        .is_some_and(|rt| rt.contains_key("path") || rt.contains_key("git")),
                    None => true, // unresolvable redirect — fail toward disclosure, never toward trust
                };
                if non_registry {
                    out.insert(identity());
                }
                continue;
            }
            if t.contains_key("path") || t.contains_key("git") {
                out.insert(identity());
            }
        }
    }
}

/// The cargo registry source roots (`~/.cargo/registry/src/<index-hash>/`), where unbuilt
/// dependency sources live. CARGO_HOME is honoured.
pub(crate) fn dirs_cargo_registry_src() -> Vec<std::path::PathBuf> {
    let home = candor_report::env::operator("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| Path::new(&candor_report::env::operator("HOME").unwrap_or_default()).join(".cargo"));
    let mut roots: Vec<std::path::PathBuf> = std::fs::read_dir(home.join("registry").join("src"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    // SOUNDNESS R1722 — the same name@version under two registry index dirs resolves to the FIRST root; that is a function
    // of the tree only if the roots are in a fixed order, not the filesystem's.
    if !candor_report::env::switch("CANDOR_R1722_OFF") {
        roots.sort();
    }
    roots
}

/// This scan's own package NAME, from `[package].name` — real TOML (⟨finding 3⟩: a header-table
/// `[package]` + a `name = "…"` line and a dotted `package.name = "…"` key are the SAME structure to a
/// parser, and the line-based predecessor only matched the first spelling. That was not a loud fallback:
/// reproduced live, a workspace root naming itself via `package.name = "…"` made this return `None`,
/// `scan_target`'s `if read_crate_name(dir).is_some() { dirs.push(dir) }` silently skipped the root
/// package, and its real `TcpStream::connect` never entered `all` — absent from `functions`, absent from
/// `excluded`, zero stderr, `--policy "deny Net"` exit 0).
pub(crate) fn read_crate_name(root: &Path) -> Option<String> {
    let name = read_manifest_table(root)?.get("package")?.as_table()?.get("name")?.as_str()?.to_string();
    Some(name.replace('-', "_"))
}

/// SOUNDNESS R1154 — the name this package's LIBRARY target is reached by from its own bins, examples and
/// tests (`[lib] name`, else the package name with `-` -> `_`), but only when that library's root is the
/// default `src/lib.rs`: this scanner places `src/lib.rs` (and `src/main.rs`) at the crate-root module, so
/// `<lib>::f` and `crate::f` then name one definition. A custom `[lib] path` keys the library's items under
/// another module, and `None` keeps today's answer there.
pub(crate) fn self_lib_name(root: &Path) -> Option<String> {
    let doc = read_manifest_table(root)?;
    let lib = doc.get("lib").and_then(|l| l.as_table());
    if lib.and_then(|l| l.get("path")).and_then(|p| p.as_str()).is_some_and(|p| {
        p.trim_start_matches("./") != "src/lib.rs"
    }) {
        return None;
    }
    if !root.join("src/lib.rs").is_file() {
        return None;
    }
    let name = lib
        .and_then(|l| l.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_string)
        .or_else(|| doc.get("package")?.as_table()?.get("name")?.as_str().map(str::to_string))?;
    Some(name.replace('-', "_"))
}

/// True if the manifest declares a `[workspace]` table at all (distinct from "has members"): a
/// workspace root with zero RESOLVED members must warn, not silently fall through to a single-crate
/// scan whose nested-package filter then prunes every member into an empty report.
///
/// REAL TOML (⟨finding 3⟩): a header `[workspace]` and a dotted `workspace.members = […]` are the SAME
/// structure — a top-level `workspace` key mapping to a table — to any real parser. The line-based
/// predecessor matched only the literal string `"[workspace]"`, so a manifest declaring its workspace via
/// dotted keys made THE WHOLE WORKSPACE INVISIBLE: `scan_target` fell through to a single, package-less
/// crate scan, `analyzed.count` read 0, zero stderr, and `--policy "deny Net"` printed "policy ✓" at exit
/// 0 over a tree whose member genuinely reached Net through an impostor. Reproduced live before this fix.
pub(crate) fn has_workspace_table(root: &Path) -> bool {
    read_manifest_table(root).is_some_and(|doc| doc.contains_key("workspace"))
}

/// Member directories of the root manifest's `[workspace]`, joined to `root`, honouring `exclude`,
/// expanding globs, and DEDUPLICATED (a member listed explicitly AND matched by a glob otherwise
/// scans/prints twice). Empty when there is no `members` key.
///
/// ⟨2026-08-29, adversarial review⟩ THE GLOB EXPANSION USED TO BE HAND-ROLLED — a bare `*` meant
/// "root's immediate children", `prefix/*` meant "that dir's children", and anything else containing
/// `*` was warned and dropped. MEASURED FALSE against an ORDINARY, non-exotic layout:
/// `members = ["crates/*/*"]` (a two-level glob — a real shape `cargo metadata` resolves to every
/// crate two directories down) matched NEITHER special case, so it fell to the bare `.strip_suffix
/// ("/*")` branch, which stripped only the LAST `/*` and looked for a literal directory named
/// `crates/*` — found none, and returned ZERO members with no glob-specific disclosure at all. The
/// caller (`scan_target`) then read "no members resolved" and fell back to a single-crate scan of the
/// root, so `deny Net` printed "policy ✓" at exit 0 over three real, unscanned crates.
///
/// FIXED by expanding every `members`/`exclude` entry through the real `glob` crate — the SAME crate
/// cargo's own workspace resolver expands these fields through (`glob::glob(root.join(pattern))`, one
/// call per entry, no special-casing of `*` vs `prefix/*` vs a pattern with a `*` in the middle). This
/// is the dependency-tier lesson ONE LEVEL UP: `2e0521a` moved manifest IDENTITY parsing onto the real
/// `toml` crate because a hand-rolled scanner "missed a spelling twice in a week"; the identical
/// argument applies to a hand-rolled PATTERN matcher for a field whose syntax is `glob`'s to define, not
/// this engine's to re-derive a third time. `expand_member_glob` below is the one place a `members`/
/// `exclude` string turns into paths.
///
/// REAL TOML for the `members`/`exclude` ARRAYS too, for the same reason as `has_workspace_table` right
/// above — `workspace.members = […]` must resolve identically to `[workspace]\nmembers = […]`.
pub(crate) fn workspace_members(root: &Path) -> Vec<String> {
    let Some(doc) = read_manifest_table(root) else { return Vec::new() };
    let Some(ws) = doc.get("workspace").and_then(toml::Value::as_table) else { return Vec::new() };
    let str_array = |key: &str| -> Vec<String> {
        ws.get(key)
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    };
    let members = str_array("members");
    if members.is_empty() {
        return Vec::new();
    }
    let exclude = str_array("exclude");
    let mut rels: Vec<String> = Vec::new();
    for m in &members {
        rels.extend(expand_member_glob(root, m));
    }
    rels.retain(|m| !exclude.iter().any(|e| m == e || m.starts_with(&format!("{e}/"))));
    rels.sort();
    rels.dedup();
    rels.into_iter().map(|m| root.join(m).to_string_lossy().into_owned()).collect()
}

/// Expand ONE `members`/`exclude` string against `root` through the real `glob` crate, filtered to
/// matches that actually carry a `Cargo.toml` (a bare `*` or a directory-shaped glob can match plain,
/// non-crate directories — `.git`-adjacent tooling dirs, fixture folders — and those are silently
/// excluded here exactly as the pre-existing single-level matcher already did; this is a DENYLIST
/// narrowing an over-broad glob match, not a new failure mode).
///
/// A pattern containing no glob metacharacter that `glob::glob` matches nothing for (or a pattern that
/// IS a real glob but matches nothing at all — a typo, an exclude-only fragment) falls back to treating
/// `m` as a literal path and re-running the SAME Cargo.toml check: this mirrors cargo's own
/// `members_paths`, which explicitly keeps the un-globbed literal in its expansion when the glob finds
/// no matches, and it collapses "was this a plain path" and "did this glob match anything" into the one
/// check below instead of two branches that could drift.
///
/// An invalid glob pattern (an unmatched `[`) is a real authoring error, not silence: warned, contributes
/// nothing, same posture as every other unresolved-member case in this function's caller.
fn expand_member_glob(root: &Path, m: &str) -> Vec<String> {
    // Canonicalize ROOT before building the pattern, purely so `strip_prefix` below can recover the
    // relative form reliably. `glob::glob` normalizes away a `./` prefix in what it RETURNS — with
    // `root` == `.` (the ordinary shape for `candor-scan .`, the default target) a match comes back as
    // the bare `crates/a/x`, which does not literally start with the path `.`'s single `CurDir`
    // component, so `Path::strip_prefix(".")` fails even though both name the same directory —
    // `strip_prefix` compares COMPONENTS, not meaning. Canonicalizing only for THIS computation: every
    // returned string is still relative, and the caller re-joins it to the ORIGINAL, uncanonicalized
    // `root` (same posture as `verified_workspace_root`'s canonicalize-to-compare, not
    // canonicalize-to-store).
    let root_abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let pattern = root_abs.join(m).to_string_lossy().into_owned();
    let mut matched: Vec<String> = match glob::glob(&pattern) {
        Ok(paths) => paths
            .filter_map(Result::ok)
            .filter(|p| p.join("Cargo.toml").is_file())
            .filter_map(|p| p.strip_prefix(&root_abs).ok().map(|r| r.to_string_lossy().into_owned()))
            .collect(),
        Err(e) => {
            eprintln!(
                "candor-scan: workspace member `{m}` is not a valid glob pattern ({e}) — not \
                 expanded; scan it directly or fix the `members` entry"
            );
            Vec::new()
        }
    };
    if matched.is_empty() && root.join(m).join("Cargo.toml").is_file() {
        matched.push(m.to_string());
    }
    matched.sort();
    matched
}

#[cfg(test)]
mod r1722_ordered_walk_tests {
    /// SOUNDNESS R1722 — `ordered_walk` yields names in sorted order, on a directory whose raw `read_dir` order is NOT that.
    ///
    /// The earlier whole-scan determinism test built a fixture twice in forward and reverse CREATION order. That is blind on
    /// any filesystem whose listing ignores creation order (APFS and ext4 list in name-hash order) and on one that lists in
    /// creation order but happens to match the name order. This test needs neither: 24 names are created in a scrambled
    /// order, so the raw listing equals the sorted one only by a 1-in-24! accident on a hash-ordered filesystem and never on
    /// tmpfs (reverse creation order, and the scramble is not the reverse of sorted). It also asserts the raw listing really
    /// differs, so a filesystem that sorts by itself reports an honest "cannot fail here" rather than a vacuous pass.
    #[test]
    fn r1722_ordered_walk_is_sorted_where_read_dir_is_not() {
        let d = std::env::temp_dir().join(format!("candor-r1722-ow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let names: Vec<String> = (0..24u32).map(|i| format!("f{:02}.rs", (i * 7 + 5) % 24)).collect(); // 7 is coprime to 24
        for n in &names {
            std::fs::write(d.join(n), "").unwrap();
        }
        let mut want: Vec<String> = names.clone();
        want.sort();
        let raw: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        let got: Vec<String> = super::ordered_walk(&d)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(got, want, "ordered_walk must yield the tree in name order (raw read_dir order was {raw:?})");
        assert_ne!(raw, want, "this filesystem lists a scrambled directory in name order, so the test cannot fail here: {raw:?}");
    }
}
