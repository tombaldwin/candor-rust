//! `keymap`: the def -> key map, measured (rust-real-typer-design §1.5). Units and keys stay candor-scan's; this
//! maps each ra fn decl of the oracle (`<file>:<start>-<end>`, bytes) to the candor-scan row whose `loc`
//! (`<file>:<line>:<col>`) falls inside it, innermost decl first, and lists the misses both ways and the collisions.
//! It reads candor-scan's `--out` report; it changes nothing.
//!
//!   candor-rust-typer keymap --tree <tree> --oracle <oracle.json> --report <cs.<pkg>.scan.json> [--list]
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use serde_json::{Value, json};

pub fn main(args: &[String]) -> Result<i32> {
    let opt = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let tree = opt("--tree").context("--tree")?;
    let oracle: Value = serde_json::from_str(&std::fs::read_to_string(opt("--oracle").context("--oracle")?)?)?;
    let report: Value = serde_json::from_str(&std::fs::read_to_string(opt("--report").context("--report")?)?)?;
    let list = args.iter().any(|a| a == "--list");
    // decl spans as (file, first line, last line)
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut spans: Vec<(String, usize, usize, String, bool)> = vec![];
    for d in oracle["decls"].as_array().unwrap() {
        let at = d["at"].as_str().unwrap();
        let (file, rng) = at.rsplit_once(':').unwrap();
        let (a, b) = rng.split_once('-').unwrap();
        let (a, b): (usize, usize) = (a.parse()?, b.parse()?);
        let text = texts.entry(file.to_string()).or_insert_with(|| std::fs::read_to_string(format!("{tree}/{file}")).unwrap_or_default());
        let ln = |x: usize| text.as_bytes()[..x.min(text.len())].iter().filter(|c| **c == b'\n').count() + 1;
        spans.push((file.to_string(), ln(a), ln(b), at.to_string(), d["macro"] == true));
    }
    let mut by_decl: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut miss_cs = vec![];
    let mut n_rows = 0;
    for f in report["functions"].as_array().unwrap() {
        let Some(loc) = f["loc"].as_str() else { continue };
        n_rows += 1;
        let mut it = loc.rsplitn(3, ':');
        let (_col, line, file) = (it.next(), it.next().and_then(|x| x.parse::<usize>().ok()), it.next().unwrap_or(""));
        let Some(line) = line else { continue };
        let best = spans.iter().filter(|s| s.0 == file && s.1 <= line && line <= s.2 && !s.4).min_by_key(|s| s.2 - s.1);
        match best {
            Some(s) => by_decl.entry(s.3.clone()).or_default().push(f["fn"].as_str().unwrap_or("").to_string()),
            None => miss_cs.push(f["fn"].as_str().unwrap_or("").to_string()),
        }
    }
    let collisions: Vec<(&String, &Vec<String>)> = by_decl.iter().filter(|(_, v)| v.len() > 1).collect();
    let mapped: BTreeSet<&String> = by_decl.keys().collect();
    let miss_ra: Vec<&String> = spans.iter().filter(|s| !s.4).map(|s| &s.3).filter(|a| !mapped.contains(a)).collect();
    let mut v = json!({"cs_rows_with_loc": n_rows, "ra_decls": spans.iter().filter(|s| !s.4).count(), "ra_decls_in_macro": spans.iter().filter(|s| s.4).count(),
        "mapped_decls": by_decl.len(), "cs_unmapped": miss_cs.len(), "ra_unmapped": miss_ra.len(), "collisions": collisions.len()});
    if list {
        v["cs_unmapped_list"] = json!(miss_cs);
        v["ra_unmapped_list"] = json!(miss_ra);
        v["collision_list"] = json!(collisions);
    }
    println!("{v}");
    Ok(0)
}
