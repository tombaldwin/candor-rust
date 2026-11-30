// SOUNDNESS R2139 (Fable's round-2 probe `pe`): external globs that export NONE of the called names; every cell is pure
// (EXECUTED). These are over-hedge controls: an external glob's exports are not proven here, so each is hedged.
#![allow(dead_code, unused_imports)]
pub mod my {
    pub struct File; impl File { pub fn open(_: &str) -> bool { false } }
    pub struct TcpStream; impl TcpStream { pub fn connect(_: &str) -> bool { false } }
    pub struct Command; impl Command { pub fn new(_: &str) -> bool { false } }
    pub fn remove_file(_: &str) -> bool { false }
    pub fn var(_: &str) -> bool { false }
    pub fn read_to_string(_: &str) -> bool { false }
}
use crate::my::{File, TcpStream, Command, remove_file, var, read_to_string};
pub fn e1_io_file() -> bool { use std::io::*; File::open("x") }
pub fn e2_coll_file() -> bool { use std::collections::*; File::open("x") }
pub fn e3_io_tcp() -> bool { use std::io::*; TcpStream::connect("x") }
pub fn e4_fmt_cmd() -> bool { use std::fmt::*; Command::new("true") }
pub fn e5_path_remove() -> bool { use std::path::*; remove_file("x") }
pub fn e7_io_var() -> bool { use std::io::*; var("X") }
pub fn e8_serde_file() -> bool { use serde::*; File::open("x") }
pub fn e9_tokio_io_file() -> bool { use tokio::io::*; File::open("x") }
pub fn e10_io_cmd() -> bool { use std::io::*; Command::new("true") }
pub fn e11_serde_rts() -> bool { use serde::*; read_to_string("x") }
pub fn e12_tokio_sync_remove() -> bool { use tokio::sync::*; remove_file("x") }
pub fn e13_std_sync_tcp() -> bool { use std::sync::*; TcpStream::connect("x") }
pub fn e14_tokio_net_file() -> bool { use tokio::net::*; File::open("x") }
pub fn c_none() -> bool { File::open("x") || TcpStream::connect("x") || Command::new("x") || remove_file("x") || var("x") || read_to_string("x") }
