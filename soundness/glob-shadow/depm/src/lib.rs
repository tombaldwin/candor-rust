// SOUNDNESS R2143 — a DEPENDENCY's `macro_rules!`: an invocation under a body glob of the consumer expands at the CALL SITE, so a name
// its template or its metavariable places there resolves through the glob. This crate has no effects of its own.
#[macro_export]
macro_rules! callx { ($f:ident) => { $f() }; }
#[macro_export]
macro_rules! callg8c_ext { () => { g8c() }; }
#[macro_export]
macro_rules! bindv { ($t:expr) => {{ let _s = $t; }}; }
/// named like a macro the consumer crate ALSO defines (`fxH` `pq/late.rs`) — Fable's R2143 `r1`
#[macro_export]
macro_rules! foo { () => { g8() }; }
/// named like a std prelude macro — Fable's R2143 `r2`
#[macro_export]
macro_rules! println { ($($t:tt)*) => { g8() }; }
/// named like std's `matches!`, but its "pattern" tokens are EVALUATED as an expression — Fable's R2143 round-2 `a3`/`a4`
#[macro_export]
macro_rules! matches { ($e:expr, $($p:tt)*) => { { let _x = $($p)*; let _ = $e; true } }; }
