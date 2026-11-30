// SOUNDNESS R2143 — a DEPENDENCY's `macro_rules!`: an invocation under a body glob of the consumer expands at the CALL SITE, so a name
// its template or its metavariable places there resolves through the glob. This crate has no effects of its own.
#[macro_export]
macro_rules! callx { ($f:ident) => { $f() }; }
#[macro_export]
macro_rules! callg8c_ext { () => { g8c() }; }
#[macro_export]
macro_rules! bindv { ($t:expr) => {{ let _s = $t; }}; }
