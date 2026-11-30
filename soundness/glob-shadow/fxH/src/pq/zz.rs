#![allow(non_snake_case, dead_code)]
use crate::pq::loud::Loud;
pub fn g8() -> bool { crate::pq::loud::probe() }
// a DIRECTLY declared enum (not re-exported) whose variant payload owns a loud Drop; no `impl Drop` on the enum
pub enum ErD { A(Loud), B }
