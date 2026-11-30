#![allow(dead_code, non_upper_case_globals)]
// round 2 — a MODULE glob of this supplies consts: one of a Drop type usable as a PATTERN (structural match), one named like a
// fn parameter (`v`), one named like a match-arm binding (`x`)
use crate::pq::loud::{LoudEq, LoudL};
pub const LQ: LoudEq = LoudEq(1);
pub const v: LoudL = LoudL;
pub const x: u8 = 3;
pub fn g_cst() -> bool { false }
