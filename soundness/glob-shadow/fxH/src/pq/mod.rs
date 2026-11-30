// SOUNDNESS R2143 rounds 2-3 — Fable's merge-review probe (`pq/` + `depq/`), ported: enum globs whose variant PAYLOAD owns a Drop
// (q6–q10, q9 direct), the macro-name residuals (r1 a crate-local `foo` out of textual scope vs `use depm::foo`; r2 `use
// depm::println`), and the over-hedge probes q13/q14/c15. Round 3 adds Fable's round-2 cells (`k2`, `r3`, `cst`, `alias`):
// the closure-scrutinee `matches!` (a1), std-named payload aliases (b1 io::Result, b2 a crate alias), `Box<dyn Tr>` (b4), a generic
// payload (b6), a crate-local `Box` (b7), const patterns (a2), a dependency `matches!` (a3), a param vs a glob const (d1). q0–q5 cannot isolate the glob (the engine charges a by-value `Loud`
// parameter / an `mk()` return on every arm) and are kept only as Fable wrote them. EXECUTED: `R2143_PROBE=1 cargo run --bin run`.
pub mod loud;
pub mod other;
pub mod pm;
pub mod zz;
pub mod k;
pub mod r2;
pub mod late;
pub mod alias;
pub mod cst;
pub mod k2;
pub mod r3;
