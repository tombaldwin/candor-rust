#![allow(dead_code)]
// round 2 — the ubiquitous crate-local alias NAMED like std's `Result`, with a loud error type hidden in it
pub type Result<T> = std::result::Result<T, crate::pq::loud::LoudErr>;
