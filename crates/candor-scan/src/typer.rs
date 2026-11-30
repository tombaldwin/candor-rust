//! T2a — candor-rust-typer's answers, read from a HAND-OFF FILE and UNIONED into this scan's own graph. ADD-ONLY.
//!
//! rust-real-typer-design §1.3 "Addition", lane T2a. candor-scan's own policy is `deny Net Db Exec Ipc`
//! (`.candor/policy`, checked by `ci/self-gate.sh`), so it never runs the typer: an operator, a CI step or a launcher
//! runs `candor-rust-typer run <tree> --out <h.json>` first and names the file here with `--typer-oracle <h.json>`
//! (an OPERATOR channel only: draft ⟨0.45⟩ S-G's third rule lists "an index or store path that the typer's answers are
//! read from, including the hand-off file" among the settings the tree may not supply, so no `.candor/config` key and
//! no file in the tree names it).
//!
//! THE HAND-OFF CHECK (draft ⟨0.45⟩ S-A, the hand-off rule), all of it before the scan runs, refusing at exit 2 with the
//! difference named and the remedy, and never reading a hand-off in part:
//! - `handoff.format` must be `1`, `handoff.digest` `sha256`;
//! - the WRITER component of `handoff.typer` (the first `; `-separated one) must equal `candor-rust-typer <this
//!   candor-scan's version>` EXACTLY: the pair ships as one engine;
//! - EVERY file `handoff.files` lists is re-digested at that path under the scanned root, whether or not this scan
//!   reads it: the typer's answers about one file can depend on another (a symlinked or walker-excluded one). One
//!   difference, or a path that no longer resolves, is a tree that moved after the typer ran.
//!
//! THE JOIN (`union`), after the hand arm's per-function loop and before propagation, so the fixpoint, every surface
//! accumulator and every disclosure filter downstream see the typer's edges as they see the hand arm's. Every write is
//! an INSERT into a map the hand arm already filled; nothing here removes, replaces or narrows an entry (draft S-A's last
//! rule: until the removal clause exists a typer answer MAY ONLY ADD). Per resolved answer, unioned over every typed
//! configuration (non-host configurations included: a mis-binding there is a fabrication, visible and audited):
//! - a callee in THIS scan's files → an edge to the candor unit whose `loc` lies innermost in the callee's ra range;
//! - a callee in another crate (a dependency, or another workspace member) → rule (ii): the dependency KEY is added,
//!   joined against a chained report exactly as the hand arm's own dependency join is (`apply_dep_fn`); a crate with
//!   no trustworthy report is a κ-ledger entry (`invisible`), as a floored hand-arm call into it is. Rule (i): such an
//!   edge never certifies anything by itself; a key the covered report does not hold is its purity claim, as §2 rule 3;
//! - a standard-library callee → candor-classify's answer for it, a CONCRETE effect only, and `incomplete` for each
//!   locator effect the hand arm had not charged the unit with (the typer saw the call, not its locator);
//! - a trait member with a generic or `dyn` Self, a bodiless callee, and every not-typed answer → nothing. That is
//!   dispatch (T4), the hedge (T2b) and the disclosure contract (T3), never this lane. Rule (iii): the hand arm's model
//!   edges (hooks, CHA, the R1165 witness, κ, drop glue) all ran before this and are untouched.
//!
//! THE FILE DISCLOSURE (draft S-F, `untyped:typer-unread`): a file this scan analyses that the hand-off does not list got
//! no answer from the typer, and is an `unanalyzed` entry, so a configured gate over it is INCOMPLETE (exit 2), and no
//! answer about another file is borrowed for it.
use crate::*;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) const WRITER_NAME: &str = "candor-rust-typer";
/// The hand-off BODY format this binary reads (the writer's `oracle` member).
pub(crate) const BODY_FORMAT: &str = "candor-rust-typer-oracle/3";
/// The draft ⟨0.45⟩ S-A hand-off HEADER format this binary reads.
pub(crate) const HANDOFF_FORMAT: u64 = 1;
/// The S-F reason for an analysed file the hand-off does not list.
pub(crate) const TYPER_UNREAD: &str = "untyped:typer-unread";

pub(crate) fn expected_writer() -> String {
    format!("{WRITER_NAME} {}", env!("CARGO_PKG_VERSION"))
}

/// One resolved answer the typer gave a call site.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Ans {
    pub(crate) callee: String,
    /// `(file, start, end)`: root-relative for a file in the tree, `sysroot:…`/`dep:…`/`git:…` otherwise
    pub(crate) at: Option<(String, u32, u32)>,
    pub(crate) kind: String,
    pub(crate) origin: String,
    pub(crate) target_kind: String,
    pub(crate) self_src: Option<String>,
    pub(crate) self_concrete: bool,
    /// the DEFINING path of the type the member runs on (`std::process::ExitStatus`), when it is a nominal type
    pub(crate) self_path: Option<String>,
}

pub(crate) struct Handoff {
    /// the canonical scanned root the hand-off's paths are relative to (the operator's scan target)
    pub(crate) root: PathBuf,
    /// draft S-A `typedBy`, copied verbatim onto every report this run writes
    pub(crate) typed_by: Value,
    /// root-relative paths of every file the typer read
    pub(crate) files: BTreeSet<String>,
    /// the typer's fn declarations `(file, start, end)` (member crates), for innermost attribution of candor's units
    pub(crate) decls: BTreeMap<String, Vec<(u32, u32)>>,
    /// caller declaration range -> the resolved answers of every site in it, unioned over configurations
    /// … each with the configurations that gave it (the lane's partition of what the union added, `CANDOR_T2A_INSTR`)
    pub(crate) by_caller: BTreeMap<(String, u32, u32), BTreeMap<Ans, BTreeSet<String>>>,
}

static HANDOFF: OnceLock<Option<Handoff>> = OnceLock::new();

pub(crate) fn install(h: Option<Handoff>) {
    let _ = HANDOFF.set(h);
}

pub(crate) fn get() -> Option<&'static Handoff> {
    HANDOFF.get().and_then(|h| h.as_ref())
}

pub(crate) fn parse_at(s: &str) -> Option<(String, u32, u32)> {
    let (f, r) = s.rsplit_once(':')?;
    let (a, b) = r.split_once('-')?;
    Some((f.to_string(), a.parse().ok()?, b.parse().ok()?))
}

/// A root-relative path the hand-off may name: relative, `/`-separated, no `..`, no empty or `.` segment.
fn safe_rel(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.contains('\\') && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Read and CHECK a hand-off. `Err` is the refusal's text (what differs, then the remedy); nothing of a refused
/// hand-off is kept.
pub(crate) fn load(path: &str, root: &Path) -> Result<Handoff, String> {
    let remedy = format!(
        "remedy: re-run `{WRITER_NAME} run <tree> --out {path}` over this tree, or update the engines so candor-scan and {WRITER_NAME} are one version (`candor update`)"
    );
    let text = std::fs::read_to_string(path).map_err(|e| format!("--typer-oracle {path}: cannot read the hand-off ({e})"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("--typer-oracle {path}: not a JSON document ({e})"))?;
    let h = v.get("handoff").and_then(|x| x.as_object()).ok_or_else(|| format!("--typer-oracle {path}: no `handoff` header; {remedy}"))?;
    match h.get("format").and_then(|x| x.as_u64()) {
        Some(HANDOFF_FORMAT) => {}
        other => {
            return Err(format!("--typer-oracle {path}: hand-off format {} is not one this candor-scan reads ({HANDOFF_FORMAT}); {remedy}",
                other.map(|n| n.to_string()).unwrap_or_else(|| "absent".into())))
        }
    }
    if h.get("digest").and_then(|x| x.as_str()) != Some("sha256") {
        return Err(format!("--typer-oracle {path}: hand-off digest {:?} is not `sha256`; {remedy}", h.get("digest")));
    }
    let typer = h.get("typer").and_then(|x| x.as_str()).unwrap_or("");
    let writer = typer.split("; ").next().unwrap_or("");
    if writer != expected_writer() {
        return Err(format!("--typer-oracle {path}: written by `{writer}`, and this candor-scan reads `{}` only; {remedy}", expected_writer()));
    }
    let typed_by = h.get("typedBy").filter(|t| t.is_object()).cloned().ok_or_else(|| format!("--typer-oracle {path}: the header has no `typedBy`; {remedy}"))?;
    if typed_by.get("typer").and_then(|x| x.as_str()) != Some(typer) {
        return Err(format!("--typer-oracle {path}: `typedBy.typer` differs from the header's `typer`; {remedy}"));
    }
    if v.get("oracle").and_then(|x| x.as_str()) != Some(BODY_FORMAT) {
        return Err(format!("--typer-oracle {path}: body format {:?} is not {BODY_FORMAT:?}; {remedy}", v.get("oracle")));
    }
    let listed = h.get("files").and_then(|x| x.as_array()).ok_or_else(|| format!("--typer-oracle {path}: the header has no `files` list; {remedy}"))?;
    let mut files = BTreeSet::new();
    let mut moved: Vec<String> = vec![];
    for f in listed {
        let (Some(p), Some(d)) = (f.get("path").and_then(|x| x.as_str()), f.get("digest").and_then(|x| x.as_str())) else {
            return Err(format!("--typer-oracle {path}: a `files` entry without `path`/`digest`; {remedy}"));
        };
        if !safe_rel(p) {
            return Err(format!("--typer-oracle {path}: `files` names {p:?}, which is not a path inside the scanned root; {remedy}"));
        }
        match std::fs::read(root.join(p)) {
            Ok(b) if crate::depsig::sha256_hex(&b) == d => {}
            Ok(_) => moved.push(format!("{p} (content differs)")),
            Err(_) => moved.push(format!("{p} (no longer resolves)")),
        }
        files.insert(p.to_string());
    }
    if !moved.is_empty() {
        let n = moved.len();
        moved.truncate(5);
        return Err(format!(
            "--typer-oracle {path}: the tree moved after the typer ran: {n} listed file(s) differ under {}: {}{}; {remedy}",
            root.display(),
            moved.join(", "),
            if n > 5 { ", …" } else { "" }
        ));
    }
    // SOUNDNESS R2117 — SPEC ⟨0.38⟩ R982/R977. The configurations whose feature set is the manifest's DEFAULT describe
    // the build; a configuration the covering set gave other features (`all`, `no-default`) exists to type items the
    // default build compiles out. A site in a fn some default configuration defines takes answers from the default
    // configurations only (platform atoms still range over all of them, ⟨0.38⟩); a site in a fn no default
    // configuration defines (R977: analysed anyway) takes answers from every configuration that typed it.
    let default_cfgs: BTreeSet<String> = v
        .pointer("/plan/configurations")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter(|c| c.get("features").and_then(|x| x.as_str()) == Some("default"))
        .filter_map(|c| c.get("id").and_then(|x| x.as_str()).map(String::from))
        .collect();
    let mut decls: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    let mut decl_cfgs: BTreeMap<(String, u32, u32), BTreeSet<String>> = BTreeMap::new();
    for d in v.get("decls").and_then(|x| x.as_array()).into_iter().flatten() {
        if let Some((f, a, b)) = d.get("at").and_then(|x| x.as_str()).and_then(parse_at) {
            decls.entry(f.clone()).or_default().push((a, b));
            let cs = d.get("configs").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from));
            decl_cfgs.entry((f, a, b)).or_default().extend(cs);
        }
    }
    for v in decls.values_mut() {
        v.sort();
        v.dedup();
    }
    let mut by_caller: BTreeMap<(String, u32, u32), BTreeMap<Ans, BTreeSet<String>>> = BTreeMap::new();
    for s in v.get("sites").and_then(|x| x.as_array()).into_iter().flatten() {
        let Some(caller) = s.get("caller").and_then(|x| x.as_str()).and_then(parse_at) else { continue };
        let in_default = decl_cfgs.get(&caller).is_some_and(|cs| cs.iter().any(|c| default_cfgs.contains(c)));
        for (cid, a) in s.get("answers").and_then(|x| x.as_object()).into_iter().flatten() {
            if a.get("r").and_then(|x| x.as_str()) != Some("resolved") {
                continue;
            }
            if in_default && !default_cfgs.contains(cid) {
                continue;
            }
            let g = |k: &str| a.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            by_caller.entry(caller.clone()).or_default().entry(Ans {
                callee: g("callee"),
                at: a.get("callee_at").and_then(|x| x.as_str()).and_then(parse_at),
                kind: g("kind"),
                origin: g("origin"),
                target_kind: g("target_kind"),
                self_src: a.get("self_src").and_then(|x| x.as_str()).map(String::from),
                self_concrete: a.get("self_concrete").and_then(|x| x.as_bool()).unwrap_or(false),
                self_path: a.get("self_path").and_then(|x| x.as_str()).map(String::from),
            }).or_default().insert(cid.clone());
        }
    }
    Ok(Handoff { root: root.to_path_buf(), typed_by, files, decls, by_caller })
}

// ------------------------------------------------------------------------------------------------ ra path spellings
/// `k::m::<Ty<A, B> as Tr<X>>::f` -> ["k", "m", "<Ty<A, B> as Tr<X>>", "f"], `<…>` kept whole.
pub(crate) fn split_path(p: &str) -> Vec<String> {
    let (mut out, mut buf, mut d) = (vec![], String::new(), 0i32);
    let b = p.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c == '<' {
            d += 1;
        } else if c == '>' {
            d -= 1;
        }
        if d == 0 && p[i..].starts_with("::") {
            out.push(std::mem::take(&mut buf));
            i += 2;
            continue;
        }
        let ch = p[i..].chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
    }
    out.push(buf);
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

fn strip_generics(t: &str) -> &str {
    t.split('<').next().unwrap_or(t).trim()
}

/// One impl segment `<…>` -> (self-type leaf, trait path or "").
fn impl_seg(s: &str) -> (String, String) {
    let inner = &s[1..s.len() - 1];
    if let Some(t) = inner.strip_prefix("dyn ") {
        let t = strip_generics(t.split(" + ").next().unwrap_or(t));
        return (t.rsplit("::").next().unwrap_or(t).to_string(), t.to_string());
    }
    let mut d = 0i32;
    for (i, c) in inner.char_indices() {
        d += (c == '<') as i32 - (c == '>') as i32;
        if d == 0 && inner[i..].starts_with(" as ") {
            let st = inner[..i].trim_start_matches('&').trim_start_matches("mut ").trim();
            let st = strip_generics(st);
            return (st.rsplit("::").next().unwrap_or(st).to_string(), strip_generics(&inner[i + 4..]).to_string());
        }
    }
    let st = strip_generics(inner.trim_start_matches('&').trim_start_matches("mut ").trim());
    (st.rsplit("::").next().unwrap_or(st).to_string(), String::new())
}

/// The candor unit keys a callee in ANOTHER crate may carry in that crate's own report (crate prefix dropped), most
/// specific first: the impl's self type as written (`self_src`), then ra's canonical spelling, then the forms candor
/// keys an impl on a reference/tuple/slice self type by (no type segment), and a raw-identifier leaf.
pub(crate) fn dep_keys(a: &Ans) -> Vec<String> {
    let segs = split_path(&a.callee);
    if segs.len() < 2 {
        return vec![];
    }
    let body = &segs[1..];
    let mut out: Vec<String> = vec![];
    let mods: Vec<String> = body[..body.len() - 1].iter().filter(|s| !s.starts_with('<')).cloned().collect();
    let leaf = body.last().unwrap().clone();
    let impl_s = body.iter().find(|s| s.starts_with('<') && s.ends_with('>'));
    let mut push = |k: String| {
        if !k.is_empty() && !out.contains(&k) {
            out.push(k);
        }
    };
    match impl_s {
        Some(seg) => {
            let (st, tr) = impl_seg(seg);
            let mut m = mods.clone();
            if let Some(ss) = &a.self_src {
                let t = ss.trim();
                if t.starts_with('&') || t.starts_with('(') || t.starts_with('[') {
                    push([m.clone(), vec![leaf.clone()]].concat().join("::"));
                } else {
                    let ty = strip_generics(t.trim_start_matches("dyn ").split('+').next().unwrap_or(t));
                    push([m.clone(), vec![ty.rsplit("::").next().unwrap_or(ty).to_string(), leaf.clone()]].concat().join("::"));
                }
            }
            if a.kind == "trait_decl" {
                // a provided method: candor keys it under the trait (`m::Tr::f`)
                let t = tr.rsplit("::").next().unwrap_or(&tr).to_string();
                push([m.clone(), vec![t, leaf.clone()]].concat().join("::"));
            }
            // ra's canonical self type; never the bare `m::f` spelling (in a report that key is the LEAF/tail2 union of
            // every same-named member, a fabrication for anything but a reference/tuple/slice self type, above)
            m.push(st);
            m.push(leaf.clone());
            push(m.join("::"));
        }
        None => push([mods, vec![leaf.clone()]].concat().join("::")),
    }
    let raw: Vec<String> = out.iter().map(|k| match k.rsplit_once("::") {
        Some((h, l)) => format!("{h}::r#{l}"),
        None => format!("r#{k}"),
    }).collect();
    for r in raw {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// The spellings candor-classify is asked for a callee: how a classifier names a sink, `<type path>::<member>` for a
/// member of a nominal type (its DEFINING path, from the typer's `self_path`) and the fn path for a free fn, each also
/// as `std::…` where it is defined in `core`/`alloc` (std re-exports those modules at the same paths). Never ra's impl
/// segment under its module, and never the TRAIT's path for a member of a concrete type: a module-prefix rule reads
/// `std::os::unix::process::ExitStatusExt::from_raw` as `Exec`, a fabrication (measured: cfgtwin `l3g_glob_process_q`).
pub(crate) fn classify_spellings(a: &Ans) -> Vec<String> {
    let segs = split_path(&a.callee);
    let Some(leaf) = segs.last() else { return vec![] };
    let base = match &a.self_path {
        Some(t) => format!("{t}::{leaf}"),
        None if segs.iter().any(|s| s.starts_with('<')) => return vec![],
        None => segs.join("::"),
    };
    let mut out = vec![base.clone()];
    for pre in ["core::", "alloc::"] {
        if let Some(rest) = base.strip_prefix(pre) {
            out.push(format!("std::{rest}"));
        }
    }
    out
}

fn is_sysroot_crate(c: &str) -> bool {
    matches!(c, "std" | "core" | "alloc" | "proc_macro" | "test")
}

// ------------------------------------------------------------------------------------------------ the join
/// What the join did, for the human channel and the lane's reach counts (`CANDOR_T2A_INSTR`).
#[derive(Default, Debug)]
pub(crate) struct Tally {
    pub(crate) answers: usize,
    pub(crate) caller_unmapped: usize,
    pub(crate) caller_ambiguous: usize,
    pub(crate) local_edges: usize,
    pub(crate) local_unmapped: usize,
    pub(crate) local_collision: usize,
    pub(crate) dep_joined: usize,
    pub(crate) dep_miss_covered: usize,
    pub(crate) dep_kappa_declined: usize,
    pub(crate) dep_classified: usize,
    pub(crate) dep_disclosure_only: usize,
    pub(crate) local_disclosure_only: usize,
    pub(crate) std_charged: usize,
    pub(crate) skipped_dispatch: usize,
    pub(crate) skipped_bodiless: usize,
}

/// The per-scan inputs the join reads.
pub(crate) struct JoinIn<'a> {
    pub(crate) dir: &'a str,
    pub(crate) fns: &'a [FnInfo],
    /// this scan's analysed files, relative to `dir`
    pub(crate) files: &'a [String],
    pub(crate) deps: &'a std::collections::HashSet<String>,
    pub(crate) dep_renames: &'a HashMap<String, String>,
    pub(crate) deps_idx: &'a DepIndex,
}

/// `dir` relative to the hand-off root, as a prefix for this scan's relative paths ("" at the root). `None` when the
/// scan target is not under the hand-off's root.
pub(crate) fn prefix_of(h: &Handoff, dir: &str) -> Option<String> {
    let d = std::fs::canonicalize(dir).ok()?;
    let r = d.strip_prefix(&h.root).ok()?;
    let s = r.to_string_lossy().replace('\\', "/");
    Some(if s.is_empty() { s } else { format!("{s}/") })
}

/// A `file:line:col` loc (1-based line; 1-based column in chars) as a byte offset into `text`.
fn loc_offset(text: &str, line: usize, col: usize) -> Option<u32> {
    let mut off = 0usize;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i + 1 == line {
            let b: usize = l.chars().take(col.saturating_sub(1)).map(|c| c.len_utf8()).sum();
            return u32::try_from(off + b).ok();
        }
        off += l.len();
    }
    None
}

/// S-F: this scan's analysed files the hand-off does not list (relative to `dir`, as the report spells them).
pub(crate) fn unread_files(h: &Handoff, dir: &str, files: &[String]) -> Vec<String> {
    let Some(pre) = prefix_of(h, dir) else { return files.to_vec() };
    files.iter().filter(|f| !h.files.contains(&format!("{pre}{f}"))).cloned().collect()
}

#[allow(clippy::too_many_arguments)]
/// `CANDOR_T2A_INSTR`: one line per effect the union adds directly, and per edge it keeps: the lane's partition of bucket 1
/// by mechanism and by the configurations that gave the answer. Never read by any route.
fn trace_add(on: bool, caller: &str, mech: &str, what: &str, cfgs: &str) {
    if on {
        eprintln!("T2AADD\t{caller}\t{mech}\t{what}\t{cfgs}"); // §E1 REACH COUNTER
    }
}

pub(crate) fn union(
    h: &Handoff,
    inp: &JoinIn<'_>,
    hand_inferred: &HashMap<String, BTreeSet<&'static str>>,
    calls: &mut HashMap<String, BTreeSet<String>>,
    dep_seen: &mut HashMap<String, usize>,
    sink: DepSink<'_>,
) -> Tally {
    let mut t = Tally::default();
    let instr = candor_report::env::trace("CANDOR_T2A_INSTR");
    let Some(pre) = prefix_of(h, inp.dir) else { return t };
    let mine: BTreeSet<String> = inp.files.iter().map(|f| format!("{pre}{f}")).collect();
    // candor's units, attributed to the INNERMOST typer declaration whose range holds their `loc`
    let mut texts: HashMap<String, String> = HashMap::new();
    let mut units: BTreeMap<(String, u32, u32), Vec<String>> = BTreeMap::new();
    for f in inp.fns {
        let mut it = f.loc.rsplitn(3, ':');
        let (Some(col), Some(line), Some(file)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(col), Ok(line)) = (col.parse::<usize>(), line.parse::<usize>()) else { continue };
        let rf = format!("{pre}{file}");
        let Some(ranges) = h.decls.get(&rf) else { continue };
        let text = texts.entry(rf.clone()).or_insert_with(|| std::fs::read_to_string(Path::new(inp.dir).join(file)).unwrap_or_default());
        let Some(off) = loc_offset(text, line, col) else { continue };
        if let Some(&(a, b)) = ranges.iter().filter(|(a, b)| *a <= off && off < *b).min_by_key(|(a, b)| b - a) {
            units.entry((rf, a, b)).or_default().push(f.qual.clone());
        }
    }
    // A candor KEY that names more than one source fn cannot carry one of them: an edge to it reaches every body behind
    // it, and only one runs. candor keys distinct impls alike where the self types differ only in generic arguments or
    // are spelled by a macro (`impl Tr for Box<i8>` / `Box<u8>` are both `Box::m`; `impl Rec for nz!(u8)` / `nz!(u16)`
    // are four `record` rows at one loc), so the typer's precise edge would join the effectful twin's body
    // (measured: rust-ra-shadow fixtures R1829 and R1848, the pure twins read `Fs`). Such a key takes no edge here; the
    // hand arm's own answer for the site stands.
    let mut per_qual_fns: HashMap<&str, usize> = HashMap::new();
    for f in inp.fns {
        *per_qual_fns.entry(f.qual.as_str()).or_default() += 1;
    }
    let mut per_qual_decls: HashMap<&str, usize> = HashMap::new();
    for qs in units.values() {
        for q in qs.iter().collect::<BTreeSet<_>>() {
            *per_qual_decls.entry(q.as_str()).or_default() += 1;
        }
    }
    let unit_of = |k: &(String, u32, u32)| -> Result<&String, bool> {
        match units.get(k).map(|v| v.as_slice()) {
            Some([one]) if per_qual_fns.get(one.as_str()) == Some(&1) && per_qual_decls.get(one.as_str()) == Some(&1) => Ok(one),
            Some([]) | None => Err(false),
            Some(_) => Err(true),
        }
    };
    let crate_alias = |ra: &str| -> Option<String> {
        let n = ra.replace('-', "_");
        inp.deps.iter().find(|d| d.replace('-', "_") == n).cloned().or_else(|| {
            inp.dep_renames.iter().find(|(_, real)| real.replace('-', "_") == n).map(|(alias, _)| alias.clone())
        })
    };
    let DepSink { direct, hosts, cmds, paths, tables, incomplete, unknown_why, blind_direct, dep_invisible, unknown_via_dep } = sink;
    // the hand arm's own direct effects, before this join touched them (the `incomplete` rule below reads them)
    let hand_direct: HashMap<String, BTreeSet<&'static str>> = direct.clone();
    let mut cand_edges: Vec<(String, String, String)> = vec![];
    for (ck, answers) in &h.by_caller {
        if !mine.contains(&ck.0) {
            continue;
        }
        let caller = match unit_of(ck) {
            Ok(q) => q.clone(),
            Err(amb) => {
                if amb {
                    t.caller_ambiguous += answers.len();
                } else {
                    t.caller_unmapped += answers.len();
                }
                continue;
            }
        };
        for (a, cfgs) in answers {
            let cfgs = cfgs.iter().cloned().collect::<Vec<_>>().join(",");
            t.answers += 1;
            if a.target_kind == "Bodiless" {
                t.skipped_bodiless += 1;
                continue;
            }
            if a.kind == "trait_decl" && !a.self_concrete {
                t.skipped_dispatch += 1;
                continue;
            }
            let krate = split_path(&a.callee).first().cloned().unwrap_or_default();
            if a.origin == "sysroot" || is_sysroot_crate(&krate) {
                let mut effs: BTreeSet<&'static str> = BTreeSet::new();
                for sp in classify_spellings(a) {
                    let k = sp.split("::").next().unwrap_or("");
                    for e in candor_classify::classify_all(k, &sp).unwrap_or_default() {
                        if e != "Unknown" {
                            effs.insert(e);
                        }
                    }
                }
                for e in effs {
                    let had = hand_direct.get(&caller).is_some_and(|s| s.contains(e));
                    if !had {
                        direct.entry(caller.clone()).or_default().insert(e);
                        // the typer saw the call and not its locator: a locator effect it alone charges is masking-incomplete
                        if candor_classify::also_hides_locator(e) {
                            incomplete.entry(caller.clone()).or_default().insert(e);
                        }
                        t.std_charged += 1;
                        trace_add(instr, &caller, "std-classify", &format!("{e}:{}", a.callee), &cfgs);
                    }
                }
                continue;
            }
            match &a.at {
                Some(at) if mine.contains(&at.0) => match unit_of(at) {
                    // SOUNDNESS R2112 — only an edge that CARRIES something: a callee the hand arm's fixpoint charges
                    // (a concrete effect or an `Unknown`). An edge to a callee that is pure apart from an `invisible`
                    // or a `dispatchesOn` key propagates that disclosure alone, which makes rows APPEAR in this report
                    // that the hand arm omitted, and a chained consumer joining such a row withdraws the dispatch hedge
                    // it gives a member with no row (measured on the chained census against 0.44.1: 571 consumer rows
                    // lost an `Unknown`, 564 of them to `[]` + `invisible`). Declining the edge adds nothing; it removes
                    // nothing the hand arm reports
                    // (decided after the loop, against the fixpoint WITH this union's own additions: a callee the hand
                    // arm reads pure can gain an effect from its own typed sites)
                    Ok(q) => cand_edges.push((caller.clone(), q.clone(), cfgs.clone())),
                    Err(true) => t.local_collision += 1,
                    Err(false) => t.local_unmapped += 1,
                },
                _ => {
                    // another crate: rule (ii), the key is ADDED and joined as the hand arm joins one
                    let Some(alias) = crate_alias(&krate) else {
                        t.local_unmapped += 1;
                        continue;
                    };
                    let real = inp.dep_renames.get(&alias).cloned().unwrap_or_else(|| alias.clone());
                    let covered = inp.deps_idx.crates.contains(&real) || inp.deps_idx.crates.contains(&real.replace('-', "_"));
                    let mut hit = false;
                    for k in dep_keys(a) {
                        for cr in [real.clone(), real.replace('-', "_")] {
                            if let Some(de) = inp.deps_idx.by_key.get(&format!("{cr}#{k}")) {
                                // the same rule for a joined entry: only one that carries an effect or an `Unknown`
                                hit = true;
                                if de.effects.is_empty() {
                                    t.dep_disclosure_only += 1;
                                    break;
                                }
                                trace_add(instr, &caller, "dep-join", &format!("{}:{cr}#{k}", de.effects.iter().copied().collect::<Vec<_>>().join("+")), &cfgs);
                                apply_dep_fn(de, &caller, DepSink {
                                    direct: &mut *direct, hosts: &mut *hosts, cmds: &mut *cmds, paths: &mut *paths,
                                    tables: &mut *tables, incomplete: &mut *incomplete, unknown_why: &mut *unknown_why,
                                    blind_direct: &mut *blind_direct, dep_invisible: &mut *dep_invisible,
                                    unknown_via_dep: &mut *unknown_via_dep,
                                });
                                hit = true;
                                break;
                            }
                        }
                        if hit {
                            break;
                        }
                    }
                    // a named external sink is classified by its definition path as well (concrete effects only)
                    let mut classified = false;
                    for sp in classify_spellings(a) {
                        let effs = candor_classify::classify_all(&alias, &sp.replacen(&krate, &alias, 1)).unwrap_or_default();
                        classified |= effs.iter().any(|e| *e != "Unknown");
                        for e in effs {
                            if e != "Unknown" && !hand_direct.get(&caller).is_some_and(|s| s.contains(e)) && direct.entry(caller.clone()).or_default().insert(e) {
                                if candor_classify::also_hides_locator(e) {
                                    incomplete.entry(caller.clone()).or_default().insert(e);
                                }
                                t.std_charged += 1;
                                trace_add(instr, &caller, "dep-classify", &format!("{e}:{}", a.callee), &cfgs);
                            }
                        }
                    }
                    if hit {
                        t.dep_joined += 1;
                    } else if covered {
                        t.dep_miss_covered += 1;
                    } else if classified {
                        t.dep_classified += 1;
                    } else {
                        // no report to join and no classifier answer: the hand arm would file a κ-ledger entry
                        // (`invisible`) for a floored call. The union does NOT (SOUNDNESS R2112, above): a disclosure-only
                        // addition materialises rows a chained consumer then joins in place of its own hedge. Counted.
                        let _ = (&mut *dep_seen, &mut *blind_direct);
                        t.dep_kappa_declined += 1;
                    }
                }
            }
        }
    }
    // the local edges: only those into a callee the fixpoint charges (an effect or an `Unknown`), the fixpoint taken over
    // the hand arm's edges, every candidate edge and this union's direct additions. An edge into a callee whose fixpoint is
    // empty moves no effect anywhere, only a disclosure (R2112), so leaving every such edge out changes no fixpoint
    let mut with_cand = calls.clone();
    for (a, b, _) in &cand_edges {
        with_cand.entry(a.clone()).or_default().insert(b.clone());
    }
    let all: Vec<String> = inp.fns.iter().map(|f| f.qual.clone()).collect();
    let fix = propagate(direct, &with_cand, &all);
    for (a, b, cfgs) in cand_edges {
        if !fix.get(&b).is_some_and(|e| !e.is_empty()) {
            t.local_disclosure_only += 1;
        } else if calls.entry(a.clone()).or_default().insert(b.clone()) {
            t.local_edges += 1;
            let mech = if hand_inferred.get(&b).is_some_and(|e| !e.is_empty()) { "edge-to-hand-charged" } else { "edge-to-typer-charged" };
            trace_add(instr, &a, mech, &b, &cfgs);
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings() {
        assert_eq!(split_path("k::m::<Ty<A, B> as Tr<X>>::f"), vec!["k", "m", "<Ty<A, B> as Tr<X>>", "f"]);
        let a = |c: &str, kind: &str, ss: Option<&str>| Ans {
            callee: c.into(), at: None, kind: kind.into(), origin: "dep".into(), target_kind: "DepSource".into(),
            self_src: ss.map(String::from), self_concrete: true, self_path: None,
        };
        assert_eq!(dep_keys(&a("tt::<Inner>::queue", "inherent", Some("Inner")))[0], "Inner::queue");
        assert_eq!(dep_keys(&a("tt::inner::<Inner as Q>::queue", "trait_impl", Some("Inner")))[0], "inner::Inner::queue");
        assert!(dep_keys(&a("tt::m::<dyn Tr>::go", "trait_decl", None)).contains(&"m::Tr::go".to_string()));
        assert!(dep_keys(&a("tt::m::<&Pool as Ex>::run", "trait_impl", Some("&Pool"))).contains(&"m::run".to_string()));
        assert_eq!(dep_keys(&a("tt::m::free", "free", None))[0], "m::free");
        let mut w = a("std::fs::<File as Write>::write", "trait_impl", Some("File"));
        w.self_path = Some("std::fs::File".into());
        assert_eq!(classify_spellings(&w), vec!["std::fs::File::write"]);
        let mut x = a("std::os::unix::process::<ExitStatus as ExitStatusExt>::from_raw", "trait_impl", Some("ExitStatus"));
        x.self_path = Some("std::process::ExitStatus".into());
        assert_eq!(classify_spellings(&x), vec!["std::process::ExitStatus::from_raw"]);
        assert_eq!(classify_spellings(&a("std::fs::write", "free", None)), vec!["std::fs::write"]);
        let mut v = a("alloc::vec::<Vec<T, A>>::push", "inherent", None);
        v.self_path = Some("alloc::vec::Vec".into());
        assert_eq!(classify_spellings(&v), vec!["alloc::vec::Vec::push", "std::vec::Vec::push"]);
        assert!(classify_spellings(&a("core::iter::<dyn Iterator>::nth", "trait_decl", None)).is_empty());
        assert!(safe_rel("src/lib.rs") && !safe_rel("../x") && !safe_rel("/etc/hosts") && !safe_rel("a//b"));
        assert_eq!(loc_offset("ab\ncd\n", 2, 2), Some(4));
        assert_eq!(loc_offset("é\nx", 2, 1), Some(3));
    }
}
