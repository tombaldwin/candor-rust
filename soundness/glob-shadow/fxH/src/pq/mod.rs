// SOUNDNESS R2143 round 2 — Fable's merge-review probe (`pq/` + `depq/`), ported: enum globs whose variant PAYLOAD owns a Drop
// (q6–q10, q9 direct), the macro-name residuals (r1 a crate-local `foo` out of textual scope vs `use depm::foo`; r2 `use
// depm::println`), and the over-hedge probes q13/q14/c15. q0–q5 cannot isolate the glob (the engine charges a by-value `Loud`
// parameter / an `mk()` return on every arm) and are kept only as Fable wrote them. EXECUTED: `R2143_PROBE=1 cargo run --bin run`.
pub mod loud;
pub mod other;
pub mod pm;
pub mod zz;
pub mod k;
pub mod r2;
pub mod late;
