// same-crate `macro_rules!` used by `k`
macro_rules! callit { ($f:ident) => { $f() }; }
// a TEMPLATE that names an item (not a call): `S10b` resolves at the call site, into the body glob
macro_rules! mk21 { () => { S10b }; }
// a metavariable placed in VALUE position
macro_rules! let22 { ($t:expr) => { let _s = $t; }; }
