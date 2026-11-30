// SOUNDNESS R2139 round 2 (Fable's merge review): an external glob supplies only names the target module exports, and a
// synthesised path must not reach a classifier PREFIX rule on a name the engine cannot confirm. Every glob here exports no `g`:
// rustc reports each one `unused import` and runs the outer pure `g` (EXECUTED, offline: `cargo run --offline --bin run`).
#![allow(dead_code)]
pub mod other { pub fn g() -> bool { false } }
use crate::other::g;
pub fn s_net() -> bool { use std::net::*; let _: Option<TcpStream> = None; g() }
pub fn s_io() -> bool { use std::io::*; let _: Option<Stdin> = None; g() }
pub fn s_thread() -> bool { use std::thread::*; g() }
pub fn s_time() -> bool { use std::time::*; g() }
pub fn s_unixfs() -> bool { use std::os::unix::fs::*; g() }
pub fn s_proc() -> bool { use std::process::*; g() }
pub fn s_mem() -> bool { use std::mem::*; g() }
pub fn s_ffi() -> bool { use std::ffi::*; g() }
pub fn s_fs() -> bool { use std::fs::*; g() }
pub fn s_env() -> bool { use std::env::*; g() }
pub fn d_tokio_fs() -> bool { use tokio::fs::*; g() }
pub fn d_tokio_process() -> bool { use tokio::process::*; g() }
pub fn d_tokio_net() -> bool { use tokio::net::*; g() }
pub fn d_async_std_fs() -> bool { use async_std::fs::*; g() }
pub fn d_tokio_root() -> bool { use tokio::*; g() }
pub fn c_none() -> bool { g() }
