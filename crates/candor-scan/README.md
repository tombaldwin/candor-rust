# candor-scan

**A stable-Rust effect scanner for Rust code.** It maps which functions perform side effects —
filesystem, network, subprocess, database, clock, env, randomness, IPC — and **how those effects
propagate transitively across the call graph**, including the *blast radius* of editing any function.

No nightly, no `rustc_private`, no dylint. It parses your `.rs` files with [`syn`](https://docs.rs/syn)
and runs anywhere `cargo` does — CI, a locked-down box, or `cargo install`. It does **not build your
crate**, so it can even analyze a dependency's source without compiling it.

```sh
cargo install candor-scan
candor-scan path/to/crate              # writes <crate>/.candor/report.<crate>.scan.json
candor-scan . --json                   # print the report to stdout instead
candor-scan workspace-root             # one report per workspace MEMBER, all under the same prefix
```

The report is the candor report JSON (spec §2), so the candor CLI's read-only queries (`show`/`where`/`callers`/`map`) read it identically.

## What it does well, and where it stops

`candor-scan` is **syntactic** — it sees what's *written*, not what the compiler *resolves*. It is
calibrated to **never fabricate an effect** (validated across 1294 real crates: zero false positives on
a curated-pure set). When it can't see an effect, it stays silent rather than guessing — an
under-report, never a wrong label — which also means a miss is not marked: see *Misses* below.

- **Catches:** path-qualified effect calls (`std::fs::read`, `Command::new`, `reqwest::Client::execute`),
  `use`-aliases, transitive propagation, calls hidden in macros (`try_call!`, `println!`), four C-library
  FFI tiers (libc, libsqlite3, libgit2, libssl), and method dispatch via light local type inference
  (struct fields, params, constructors, factory return types).
- **Honest `Unknown`:** when the body invokes a callable the scan can't see through — a closure or
  fn-pointer held in a field, dispatch table, or index (`(self.handler)()`, `arr[i]()`) — it marks the
  function `Unknown` rather than silently certifying it pure, and propagates that like any effect (so
  the receipt's unresolved count is truthful, not a hardcoded 0). A LOCAL closure whose body IS visible
  (`let f = |..| ..; f()`) is NOT flagged — its effects were already walked lexically.
- **Local-trait dispatch (syntactic CHA):** a dispatch-typed receiver — `&dyn Store` / `impl Store` /
  `S: Store` param, a `Box<dyn Store>` field or let — resolves to the trait's LOCAL implementors when
  the trait is locally declared, its declaration carries the called method, and the dispatch is
  narrow (≤12 impls, the cross-engine bound) — so the DI pattern (`self.store.save()` →
  `PgStore::save`) carries its effects. A local trait declaring the method but with no visible impl,
  an over-broad impl set, or an ambiguous trait name reads honest `Unknown` instead. Dispatch through
  an EXTERNAL trait (`impl Iterator`, serde's traits) is deliberately left out — even when a local
  type implements it (resolving there fabricated effects onto pure generic fns) — and a call the
  trait doesn't declare (`.clone()` on a bound param) neither edges nor floods.
- **Misses (silently):** effects reached only through external-trait (`dyn`) dispatch or an
  uninferrable receiver, **`Deref`-coercion receivers** (`self.agent.run()` where the field is a wrapper that derefs
  to the type owning `run`), **generic-parameter fields** (`struct B<S>(S)` — `self.0.method()` can't be
  typed without instantiating `S`), overloaded operators / `?` / `.await` desugars, a destructor the scan cannot name
  the type of at the point the value dies (SOUNDNESS R2198: a `dyn`/`impl`/generic value released by an assignment,
  `Option::take` (a NAMED type too), `*s = None`, a container `clear`, a value taken out of a `static`, or a
  dependency's opaque return;
  scope-end drops of NAMED local types, and of by-value `dyn`/`impl`/generic parameters bounded by a local trait, are
  charged), a custom `Iterator::next`
  reached only via a `for`-loop desugar, and cross-crate propagation by stable identity. These need
  semantic resolution the scanner does not have; the family's oracle (a rustc-integrated lint in the
  [candor-rust](https://github.com/tombaldwin/candor-rust) repo, an instrument rather than a user route)
  is what measures them (the soundness fuzzer locks the desugar forms against it:
  `op_add`/`index`/`deref`/`try_from`/`await_poll`/`drop`/`iterator`/`eq`/`add_assign`).
  Named explicitly because neither looks like a call: an operator on a GENERIC type parameter
  (`fn f<T: PartialEq>(a: T, b: T) { a == b }` runs `T`'s `eq`, which may be effectful) and the implicit
  `Drop` of a value of an unbounded or std-bounded generic type `T` (`fn eat<T>(_t: T) {}`, `T: Send + 'static`,
  `W: Write`, `Box<dyn Any>`) are SILENT in that generic body — the scan cannot name `T`'s impl (SPEC §4's
  external-abstraction dispatch, SOUNDNESS R1126). A `T`, `impl` or `dyn` bounded by a LOCAL trait is not in that set:
  its release is charged with the destructors of the crate's module-level types that implement the bound, or reads
  `Unknown` (`dispatch:Drop.drop`) where that set is unsafe to name (SOUNDNESS R2193, R2201); a DEPENDENCY's type
  that implements the local trait is not in the set and its destructor stays silent there. A caller that
  passes a concrete value by value to an otherwise-unnamed generic parameter is charged instead.
  When that generic body is in a CHAINED dependency, its report cannot say it runs the caller's impl, so a caller
  that hands a CHAINED dependency a value of a local type whose hand-written std-trait impl (`PartialEq`, `Hash`,
  `Display`, `Iterator`, `io::Write`, …) carries a concrete effect discloses `Unknown` with
  `dispatch:<Trait>.<member>` (SOUNDNESS R1165) — narrowed to the traits the callee's parameter is bounded by where
  the dependency's source is readable (a `path` dependency or the registry checkout Cargo.lock names). Still silent
  there: an argument no route types or a generic `T` forwarded by the caller, and an impl whose only effect is
  `Unknown`.
  A dependency's EXTENSION-TRAIT method called on a std or primitive value (`n.extend()` with
  `num_conv::prelude::*`, `it.sorted()` with `itertools::Itertools`) discloses the importing module's
  dependencies in `invisible` (SOUNDNESS R1136), except where std itself has a stable method of the same
  name and arity (`v.iter().join(",")` reads as `[T]::join`), which stays undisclosed.
  The Deref and generic-field shapes are measured in the wild (the PROVE-IT dogfood on `ureq`): 14 of a
  16-function blast radius found, those two shapes the remainder — under-reported, never fabricated.

- **The coverage ledger:** the receipt names every `Cargo.toml` dependency the code demonstrably
  calls that the classifier knows nothing about (`candor's classifier doesn't cover N dependencies…
  their effects are INVISIBLE to the scan`). The curated-classifier caveat as per-scan evidence instead of
  a doc footnote: never conclude "no effect" through a crate that line names.
- **Close a named blind spot by CHAINING (`CANDOR_DEPS`):** scan the dependency itself (the scanner
  reads unbuilt source — `~/.cargo/registry/src/...` works directly), then point `CANDOR_DEPS` at
  its report (a `:`-separated list of files and/or directories): an unclassified call into a crate
  a report covers inherits that function's recorded effects AND literal surfaces (hosts/cmds/paths/
  tables) across the crate boundary, joined unambiguous-tail-first like every other resolution
  (spec §2; reports from a different scanner version are downgraded to `Unknown`, §2.1). The ledger
  names what's invisible; one dep scan closes it — the classifier only ever has to know the std/builtin frontier.

**The policy gate floor.** `candor-scan <dir> --policy <file>` (or `CANDOR_POLICY=…`) enforces a
spec-§6.2 policy (`deny`/`pure`/`allow`/`forbid` — parsed by the same shared grammar as the oracle lint and
JVM gates) over the scan and exits 1 on violation. It is the **syntactic floor**: resolution-heavy code can
under-report silently, so a missed effect can pass — a clean run is necessary, never sufficient. Measured:
**0 silent-pure across 19 syscall-oracle drivers** on executed Fs/Net/Exec, and **0 fabrications across 76
curated-pure crates**. It still
catches every boundary crossing the scan *can* see, deterministically, with zero extra install.

**The baseline guard floor (AS-EFF-005).** `CANDOR_BASELINE=<saved report path or --out prefix>` (or
the `.candor/config` `baseline` key) turns the scan into a regression ratchet: any function that
**gained** an effect vs the saved report is one `[AS-EFF-005]` violation → exit 1 (violations join the
`--gate-json` verdict, each with `origin`). ⟨0.40⟩ a function ABSENT from the baseline is compared
against ∅ — new effectful code fails, new pure code passes, a new `Unknown`-only function is named in a
note — and under a `--out` prefix a crate with no file of its own beside other crates' files is absent
from a present baseline (SOUNDNESS R932/R933). No baseline file → a stderr note, guard
inactive; a baseline that is unparseable or was produced by a **different scanner build** (the
envelope `candor.version`) → exit 2 *without* evaluating — a stale baseline is invalid gate input
(spec §2.1), never a silent skip, never a stale compare. Record one: `candor-scan <dir> --out
.candor/baseline` and commit the files. Same advisory-floor caveat as the policy gate.

This scanner is the one user route for candor on Rust, and both gates above are floors, not certificates.
The family's oracle lint in [candor-rust](https://github.com/tombaldwin/candor-rust) shares this scanner's
classifier and policy parser, so they never disagree on what counts as an effect or what a rule means; it is
how the scanner's misses are measured, and it is not something to install to gate a project.

## Usage

```
candor-scan [<dir>] [--out <prefix>] [--json] [--include-tests] [--policy <file>] [--gate-json <f>]
```

- `<dir>` — crate root to scan (default `.`).
- `--out <prefix>` — report path prefix (default `<dir>/.candor/report`); writes
  `<prefix>.<crate>.scan.json` plus a call-graph sidecar.
- `--json` — print the report to stdout instead of writing files.
- `--include-tests` — also scan `tests/`/`benches/`/`examples/` and `#[cfg(test)]` modules (off by
  default, so the report describes the crate, not its test harness).

  **Caveat, reported from the field and worth knowing before you write a policy against it.** candor
  reads source syntactically and does not evaluate `cfg`, so under `--include-tests` it reports the
  effects of **both** arms of a `#[cfg(not(test))]` / `#[cfg(test)]` pair — including the arm that is
  compiled *out* under test. Measured on a real codebase: 102 test functions reported as reaching
  `Clipboard`, all 102 through the `#[cfg(not(test))]` arm of a single `yank()` helper.

  That is the safe direction for a scanner that does not evaluate `cfg` — over-reporting an effect
  never hides one — but it makes a policy of the form *"the test harness reaches no clipboard, no
  `$HOME`, no network"* unusable on any codebase that uses `cfg(test)` stubs to hold exactly that
  boundary, which is the standard way to hold it. Until candor is `cfg`-aware, such a policy needs
  either a scope that excludes the stub or no `--include-tests`.
- `--policy <file>` / `--gate-json <file|->` — the policy gate + structured verdict (above).
- `CANDOR_BASELINE=<path|prefix>` — the AS-EFF-005 regression guard (above).
- `.candor/config` — the checked-in configuration (spec §3.4), discovered by walking up from the
  scan target; this engine wires the `policy`, `baseline` and `deps` keys (relative values anchor to
  the config's home directory), warns on unknown keys, and *discloses* recognized-but-unimplemented
  keys (`strict`/`no-ambient`/`closed-world`/`taint`) rather than leaving a declared gate silently off.

Requires a reasonably recent stable Rust (edition 2024 → Rust 1.85+).

Licensed under MIT OR Apache-2.0. Part of [candor](https://github.com/tombaldwin/candor-rust); see the repo
for the calibration (`eval/calibration/`) and the full effect model.
