//! SOUNDNESS R1165 — which std traits a CHAINED dependency's callee can run on the value a consumer hands it, read
//! from the dependency's own SOURCE SIGNATURE where the consumer can see it (a `path` dependency, or the registry
//! checkout Cargo.lock names).
//!
//! The consumer-side disclosure in `scan.rs` (`witness_sites`) fires whenever a local value with an effectful std-trait
//! impl is handed to a chained dependency, because the dependency's report cannot say whether its body runs that impl.
//! This module only ever NARROWS that disclosure, so every answer it is unsure of is `None` ("any trait may run"),
//! and the narrowing is a DENYLIST of proven-inert shapes, never an allowlist:
//!
//!   * the callee's candidates are found by its leaf: a free fn's are the source's free fns of that name; a method's
//!     (`Type::m`) are `Type`'s (under every alias the source gives it) inherent and trait-impl methods, every blanket
//!     impl's and every trait declaration's — and the type must have an INHERENT `m` the source shows (or the path names
//!     the trait), else the method that runs may be a foreign trait's; the answer is the UNION of what each allows;
//!   * a candidate's parameter at the argument's position allows the std traits its generic bounds (inline, `where`,
//!     `impl Trait`, `dyn Trait`, transitively through bound arguments) imply — a bound this module does not know
//!     (a dependency's own trait, `serde::Serialize`, anything with a supertrait it cannot see) is `None`;
//!   * a parameter of a CONCRETE type (no generic, no `impl`/`dyn`) allows nothing: the consumer's type cannot be
//!     passed there;
//!   * a parameter whose binding and generic names the body never mentions (identifier or format-string capture)
//!     allows nothing;
//!   * with no fn candidate at all, a tuple struct / variant of that name is a constructor and allows nothing; and a
//!     `proc-macro` crate exports no runtime item, so nothing it is credited with runs;
//!   * SOUNDNESS R1192 — opacity is judged per ITEM, not per crate: the callee is unreadable only where a definition of IT
//!     may be out of sight — a `pub use` of its leaf or type (or an external glob, for a free fn or a type the crate does
//!     not declare) from outside the crate (a root that is a dependency, std, or nothing the crate declares), a
//!     `macro_rules!` that can name it, a macro invocation naming it or its type, a file that does not parse and names
//!     it. A pass-through `macro_rules!` (`cfg_rt!`) and `cfg_if!` are read as the items they re-emit.
//!   * SOUNDNESS R1200 — the candidates are found by LEAF across the whole crate, not by the PATH the consumer wrote, so the
//!     union is sound only if every definition the path can reach is in sight. Four ways it was not, each now unreadable:
//!     a module-level FOREIGN item macro (any name; `macro_is_known`), an external glob whose OWN module does not declare
//!     the type (a declaration shadows a glob only there), a MODULE segment of the path brought in from outside (`pub use
//!     other::inner`, `pub extern crate other as inner`), and a METHOD-CALL site, where method probing may run a trait
//!     method out of sight over the inherent anchor. Chosen over resolving the path through the module tree because the
//!     coarse rules cost 59 newly-`Unknown` rows over the 981 chained consumers (rustagent-v070).
use crate::*;

#[path = "depsig_strict.rs"]
mod strict;
#[path = "depsig_probe.rs"]
mod probe;

/// The std-witness traits (`model::STD_WITNESS_TRAITS` leaves) a body bounded by `bound` can reach on the value.
/// `Some(empty)` for a MARKER bound that runs nothing; `None` for a bound this table does not know.
fn implied(bound: &str) -> Option<&'static [&'static str]> {
    Some(match bound {
        "Sized" | "Send" | "Sync" | "Unpin" | "Any" | "Fn" | "FnMut" | "FnOnce" | "UnwindSafe" | "RefUnwindSafe" => &[],
        "PartialEq" | "Eq" => &["PartialEq"],
        "PartialOrd" => &["PartialOrd", "PartialEq"],
        "Ord" => &["Ord", "PartialOrd", "PartialEq"],
        "Hash" => &["Hash"],
        "Hasher" => &["Hasher"],
        "Display" | "ToString" => &["Display"],
        "Debug" => &["Debug"],
        "LowerHex" => &["LowerHex"],
        "UpperHex" => &["UpperHex"],
        "Octal" => &["Octal"],
        "Binary" => &["Binary"],
        "LowerExp" => &["LowerExp"],
        "UpperExp" => &["UpperExp"],
        "Pointer" => &["Pointer"],
        "Clone" | "Copy" => &["Clone"],
        "Default" => &["Default"],
        "Iterator" => &["Iterator"],
        "DoubleEndedIterator" => &["Iterator", "DoubleEndedIterator"],
        "ExactSizeIterator" => &["Iterator", "ExactSizeIterator"],
        "IntoIterator" => &["IntoIterator", "Iterator", "DoubleEndedIterator", "ExactSizeIterator"],
        "Extend" => &["Extend"],
        "FromIterator" => &["FromIterator"],
        "Read" => &["Read"],
        "Write" => &["Write"],
        "BufRead" => &["BufRead", "Read"],
        "Seek" => &["Seek"],
        "AsRef" => &["AsRef"],
        "AsMut" => &["AsMut"],
        "Borrow" => &["Borrow"],
        "BorrowMut" => &["BorrowMut", "Borrow"],
        "Deref" => &["Deref"],
        "DerefMut" => &["DerefMut", "Deref"],
        "Into" => &["Into"],
        "TryInto" => &["TryInto"],
        "FromStr" => &["FromStr"],
        "Future" => &["Future"],
        "IntoFuture" => &["IntoFuture", "Future"], // R1181
        "ToSocketAddrs" => &["ToSocketAddrs"],
        "AsFd" => &["AsFd"],
        "AsRawFd" => &["AsRawFd"],
        "IntoRawFd" => &["IntoRawFd"],
        "AsHandle" => &["AsHandle"],
        "AsRawHandle" => &["AsRawHandle"],
        "IntoRawHandle" => &["IntoRawHandle"],
        "AsSocket" => &["AsSocket"],
        "AsRawSocket" => &["AsRawSocket"],
        "IntoRawSocket" => &["IntoRawSocket"],
        "Wake" => &["Wake"],
        "Error" => &["Error", "Display", "Debug"],
        "Index" => &["Index"],
        "IndexMut" => &["IndexMut", "Index"],
        "Add" => &["Add"],
        "Sub" => &["Sub"],
        "Mul" => &["Mul"],
        "Div" => &["Div"],
        "Rem" => &["Rem"],
        "Neg" => &["Neg"],
        "Not" => &["Not"],
        "BitAnd" => &["BitAnd"],
        "BitOr" => &["BitOr"],
        "BitXor" => &["BitXor"],
        "Shl" => &["Shl"],
        "Shr" => &["Shr"],
        "AddAssign" => &["AddAssign"],
        "SubAssign" => &["SubAssign"],
        "MulAssign" => &["MulAssign"],
        "DivAssign" => &["DivAssign"],
        "RemAssign" => &["RemAssign"],
        "BitAndAssign" => &["BitAndAssign"], // R1181
        "BitOrAssign" => &["BitOrAssign"],
        "BitXorAssign" => &["BitXorAssign"],
        "ShlAssign" => &["ShlAssign"],
        "ShrAssign" => &["ShrAssign"],
        _ => return None,
    })
}

/// Every identifier token in a token stream, and every identifier-shaped word inside its literals (a format string's
/// inline capture, `"{t}"`). Used only to ask "is this name mentioned at all", so over-collection is the safe side.
fn token_words(ts: &proc_macro2::TokenStream, out: &mut HashSet<String>) {
    for tt in ts.clone() {
        match tt {
            proc_macro2::TokenTree::Ident(i) => {
                out.insert(i.to_string());
            }
            proc_macro2::TokenTree::Group(g) => token_words(&g.stream(), out),
            proc_macro2::TokenTree::Literal(l) => lit_words(&l.to_string(), out),
            proc_macro2::TokenTree::Punct(_) => {}
        }
    }
}

fn lit_words(s: &str, out: &mut HashSet<String>) {
    for w in s.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if !w.is_empty() {
            out.insert(w.to_string());
        }
    }
}

/// The names a body mentions — identifiers anywhere (macro arguments included) and words inside string literals.
#[derive(Default)]
struct Words(HashSet<String>);

impl<'ast> Visit<'ast> for Words {
    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.0.insert(i.to_string());
    }
    fn visit_lit_str(&mut self, l: &'ast syn::LitStr) {
        lit_words(&l.value(), &mut self.0);
    }
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        syn::visit::visit_macro(self, m);
        token_words(&m.tokens, &mut self.0);
    }
}

/// The identifier-ish names a type mentions (path segments, generic arguments, `impl`/`dyn` bound paths).
#[derive(Default)]
struct TyNames(HashSet<String>);

impl<'ast> Visit<'ast> for TyNames {
    fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
        self.0.insert(i.to_string());
    }
}

/// The trait leaves of a bound list; `?Sized` and lifetimes are dropped (they run nothing).
fn bound_leaves<'a>(bounds: impl Iterator<Item = &'a syn::TypeParamBound>) -> Vec<String> {
    bounds
        .filter_map(|b| match b {
            syn::TypeParamBound::Trait(t) if matches!(t.modifier, syn::TraitBoundModifier::None) => {
                t.path.segments.last().map(|s| s.ident.to_string())
            }
            _ => None,
        })
        .collect()
}

/// Where a candidate sits: what the callee's path must name for this definition to be the one that runs.
#[derive(Clone, PartialEq, Eq)]
enum Site {
    /// a free fn (any module)
    Free,
    /// an inherent `impl X` method; `X`'s outer leaf (`None` when the self type is not a plain path or is a generic)
    Inherent(Option<String>),
    /// a method of `impl Trait for X` (`trait` leaf, `X`'s outer leaf, `None` = a generic or unreadable self type)
    TraitImpl(String, Option<String>),
    /// a method declared (and maybe defaulted) in `trait T`
    TraitDecl(String),
}

/// One fn-like item of the dependency: its generics in scope (impl/trait + own), its inputs, and its body if any.
struct Cand<'a> {
    scope: Vec<&'a syn::Generics>,
    inputs: Vec<&'a syn::FnArg>,
    body: Option<&'a syn::Block>,
    site: Site,
    /// SOUNDNESS R1578 — the written return type (`DepSigs::return_type`), the module the definition sits in (`None` when
    /// the file's module cannot be derived) and whether it sits inside a body (reachable by no path)
    output: &'a syn::ReturnType,
    module: Option<String>,
    nested: bool,
    /// the receiver: `None` none, `Some(0)` `self`, `Some(1)` `&self`, `Some(2)` `&mut self`; and whether the fn is `async`
    recv: Option<u8>,
    is_async: bool,
}

/// SOUNDNESS R1192 — what one `macro_rules!` body can define, read from its tokens: the fixed fn names (`fn name`), whether
/// a fn takes its name from a metavariable (`fn $name`, the name then being some invocation's token), and whether a fn's
/// name is COMPUTED (`fn [<get_ $x>]`, paste-style: it can be any name at all). A `fn(..)` pointer type defines nothing.
#[derive(Default, Clone)]
struct FnNames {
    fixed: HashSet<String>,
    metavar: bool,
    computed: bool,
    /// SOUNDNESS R1200 — the macros this body invokes, as `(root, name)` (`root` `None` for a bare `name!`, `Some("$crate")`
    /// for `$crate::name!`): a FOREIGN one among them can define fns this reading never sees
    invokes: Vec<(Option<String>, String)>,
}

/// SOUNDNESS R1200 — std macros that define no fn a path outside them can reach: expression macros, and the item macros
/// whose items their own tokens name (`thread_local!`). A DENYLIST of proven-inert names; every other macro this crate does
/// not define is FOREIGN. `include!` is deliberately absent: it pastes a file (often `OUT_DIR`'s) of any items.
const INERT_STD_MACROS: &[&str] = &[
    "macro_rules", "thread_local", "compile_error", "global_asm", "asm", "naked_asm", "format", "format_args", "write",
    "writeln", "print", "println", "eprint", "eprintln", "panic", "unreachable", "todo", "unimplemented", "assert",
    "assert_eq", "assert_ne", "debug_assert", "debug_assert_eq", "debug_assert_ne", "matches", "vec", "dbg", "concat",
    "stringify", "env", "option_env", "include_str", "include_bytes", "line", "column", "file", "module_path", "cfg",
    "ready", "addr_of", "addr_of_mut", "try", "const_format_args", "unreachable_unchecked", "debug_assert_matches",
    "assert_matches", "trace_macros", "log_syntax", "concat_idents", "pin", "offset_of",
];

/// `(root, name)` of a `name!` / `a::b::name!` / `$crate::name!` invocation starting at `toks[i]` (an ident followed by
/// `!`), walking back over `::`-joined path segments.
fn invoked_at(toks: &[proc_macro2::TokenTree], i: usize) -> (Option<String>, String) {
    use proc_macro2::TokenTree as T;
    let name = toks[i].to_string();
    let mut j = i;
    let mut root: Option<String> = None;
    // `seg :: name` — the `::` is two `:` puncts
    while j >= 3 {
        match (&toks[j - 1], &toks[j - 2], &toks[j - 3]) {
            (T::Punct(c1), T::Punct(c2), T::Ident(seg)) if c1.as_char() == ':' && c2.as_char() == ':' => {
                root = Some(seg.to_string());
                j -= 3;
            }
            _ => break,
        }
    }
    if root.as_deref() == Some("crate") && j >= 1 && matches!(&toks[j - 1], T::Punct(d) if d.as_char() == '$') {
        root = Some("$crate".to_string());
    }
    (root, name)
}

fn fn_names(ts: &proc_macro2::TokenStream, out: &mut FnNames) {
    let toks: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
    for (i, tt) in toks.iter().enumerate() {
        match tt {
            proc_macro2::TokenTree::Ident(id) if id == "fn" => match toks.get(i + 1) {
                Some(proc_macro2::TokenTree::Ident(n)) => {
                    out.fixed.insert(n.to_string().trim_start_matches("r#").to_string());
                }
                Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '$' => out.metavar = true,
                Some(proc_macro2::TokenTree::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis => {} // `fn(..)` type
                None => {}
                // `fn [<..>]`, `fn #name` (a quote! template) — a name this reading cannot bound
                _ => out.computed = true,
            },
            proc_macro2::TokenTree::Ident(id)
                if matches!(toks.get(i + 1), Some(proc_macro2::TokenTree::Punct(b)) if b.as_char() == '!')
                    && matches!(toks.get(i + 2), Some(proc_macro2::TokenTree::Group(_))) =>
            {
                // `$m!(..)` takes its macro from an invocation: `invoked_at` names the metavariable, which no definition has
                let _ = id;
                out.invokes.push(invoked_at(&toks, i));
            }
            proc_macro2::TokenTree::Group(g) => fn_names(&g.stream(), out),
            _ => {}
        }
    }
}

/// SOUNDNESS R1192 — a `macro_rules!` every arm of which is `($($i:item)*) => { $( #[..]* $i )* }`: it re-emits the
/// items it is handed, so they are read as written instead of making the dependency unreadable (tokio's `cfg_rt!`).
fn is_passthrough(ts: &proc_macro2::TokenStream) -> bool {
    use proc_macro2::TokenTree as T;
    let toks: Vec<T> = ts.clone().into_iter().collect();
    let flat = |g: &proc_macro2::Group| -> Vec<T> { g.stream().into_iter().collect() };
    // `$ ( $ x : item ) *` → Some(x)
    let rep_item = |v: &[T]| -> Option<String> {
        match v {
            [T::Punct(d), T::Group(g), T::Punct(st)] if d.as_char() == '$' && st.as_char() == '*' && g.delimiter() == proc_macro2::Delimiter::Parenthesis => {
                match &flat(g)[..] {
                    [T::Punct(d2), T::Ident(x), T::Punct(c), T::Ident(k)] if d2.as_char() == '$' && c.as_char() == ':' && k == "item" => Some(x.to_string()),
                    _ => None,
                }
            }
            _ => None,
        }
    };
    let mut i = 0;
    let mut arms = 0;
    while i < toks.len() {
        let (Some(T::Group(m)), Some(T::Punct(eq)), Some(T::Punct(gt)), Some(T::Group(t))) = (toks.get(i), toks.get(i + 1), toks.get(i + 2), toks.get(i + 3)) else {
            return false;
        };
        if eq.as_char() != '=' || gt.as_char() != '>' {
            return false;
        }
        let Some(x) = rep_item(&flat(m)) else { return false };
        // transcriber: `$ ( [# [..]]* $ x ) *`
        let tv = flat(t);
        let ok = match &tv[..] {
            [T::Punct(d), T::Group(g), T::Punct(st)] if d.as_char() == '$' && st.as_char() == '*' && g.delimiter() == proc_macro2::Delimiter::Parenthesis => {
                let inner = flat(g);
                let mut j = 0;
                while j + 1 < inner.len() && matches!((&inner[j], &inner[j + 1]), (T::Punct(h), T::Group(b)) if h.as_char() == '#' && b.delimiter() == proc_macro2::Delimiter::Bracket) {
                    j += 2;
                }
                matches!(&inner[j..], [T::Punct(d2), T::Ident(y)] if d2.as_char() == '$' && *y == x)
            }
            _ => false,
        };
        if !ok {
            return false;
        }
        arms += 1;
        i += 4;
        if matches!(toks.get(i), Some(T::Punct(p)) if p.as_char() == ';') {
            i += 1;
        }
    }
    arms > 0
}

/// A sequence of items, for re-reading a pass-through macro's tokens.
struct Items(Vec<syn::Item>);

impl syn::parse::Parse for Items {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut v = Vec::new();
        while !input.is_empty() {
            v.push(input.parse()?);
        }
        Ok(Items(v))
    }
}

/// SOUNDNESS R1192 — `cfg_if::cfg_if!`'s branches (`if #[cfg(..)] { items } else { items }`): every brace group at the top
/// level, each parsed as items. `None` when any does not parse.
fn cfg_if_items(ts: &proc_macro2::TokenStream) -> Option<Vec<syn::Item>> {
    let mut out = Vec::new();
    for tt in ts.clone() {
        if let proc_macro2::TokenTree::Group(g) = tt {
            if g.delimiter() == proc_macro2::Delimiter::Brace {
                out.extend(syn::parse2::<Items>(g.stream()).ok()?.0);
            }
        }
    }
    Some(out)
}

/// Replace every invocation of a pass-through macro (and `cfg_if!`) by the items it re-emits, to a fixpoint, in this item
/// list and every inline module's.
/// SOUNDNESS R1619 — every name a re-emitted item binds is recorded in `expanded`, as `(module, name)` (`module` the item list's
/// module path; `None` when the file's is not derivable): such an item lost the `#[cfg]` its macro (`cfg_if!`, a `cfg_rt!`-style
/// pass-through) put on it, so the per-item typing proof (`strict`) reads it as conditional.
fn expand_items(
    items: &mut Vec<syn::Item>,
    pass: &HashSet<String>,
    local: &HashSet<String>,
    depth: usize,
    module: Option<&str>,
    expanded: &mut HashSet<(Option<String>, String)>,
) {
    let mut i = 0;
    while i < items.len() {
        let rep = match &items[i] {
            syn::Item::Macro(m) if m.ident.is_none() && depth < 16 => {
                let name = m.mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                if pass.contains(&name) {
                    syn::parse2::<Items>(m.mac.tokens.clone()).ok().map(|x| x.0)
                } else if name == "cfg_if" && !local.contains(&name) {
                    cfg_if_items(&m.mac.tokens)
                } else {
                    None
                }
            }
            _ => None,
        };
        match rep {
            Some(mut v) => {
                expand_items(&mut v, pass, local, depth + 1, module, expanded);
                for it in &v {
                    strict::item_names(it, module, expanded);
                }
                let n = v.len();
                items.splice(i..=i, v);
                i += n;
            }
            None => {
                if let syn::Item::Mod(m) = &mut items[i] {
                    let child = module.map(|b| if b.is_empty() { m.ident.to_string() } else { format!("{b}::{}", m.ident) });
                    if let Some((_, c)) = &mut m.content {
                        expand_items(c, pass, local, depth, child.as_deref(), expanded);
                    }
                }
                i += 1;
            }
        }
    }
}

/// The outer path leaf of a type (`&'a Foo<T>` → `Foo`); `None` for anything else.
fn ty_leaf(t: &syn::Type) -> Option<String> {
    match t {
        syn::Type::Reference(r) => ty_leaf(&r.elem),
        syn::Type::Paren(p) => ty_leaf(&p.elem),
        syn::Type::Group(g) => ty_leaf(&g.elem),
        syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// REVIEW7 D2 — attribute names that bring no item into scope, and the std derives (hoisted for SOUNDNESS R1627's consumer reading)
const INERT: &[&str] = &["cfg", "allow", "warn", "deny", "forbid", "expect", "doc", "inline", "cold", "must_use", "deprecated",
    "repr", "non_exhaustive", "macro_export", "macro_use", "automatically_derived", "track_caller", "no_mangle", "export_name",
    "link", "link_name", "link_section", "used", "test", "ignore", "should_panic", "rustfmt", "clippy", "allow_internal_unstable",
    "unstable", "stable", "rustc_const_stable", "feature", "diagnostic", "derive", "target_feature", "no_std", "no_implicit_prelude",
    "recursion_limit", "crate_type", "crate_name", "doc_cfg", "global_allocator", "panic_handler", "naked", "instruction_set",
    "debugger_visualizer", "collapse_debuginfo", "coverage", "optimize", "windows_subsystem", "type_length_limit", "no_main",
    "proc_macro", "proc_macro_derive", "proc_macro_attribute"];
const STD_DERIVES: &[&str] = &["Debug", "Clone", "Copy", "PartialEq", "Eq", "PartialOrd", "Ord", "Hash", "Default"];

/// SOUNDNESS R1192 — the crate-wide facts the per-ITEM rules read, built once per dependency source.
struct SrcIndex {
    files: Vec<syn::File>,
    /// the files `syn` could not parse, as text with their word sets (any of their items may be the callee)
    unparsed: Vec<(String, HashSet<String>)>,
    /// `[lib] proc-macro = true`: the crate exports macros only, so no runtime call can land in it
    proc_macro: bool,
    /// the names a `use` path can start with to leave the crate: std's roots, the manifest's dependencies, `extern crate`s
    extern_roots: HashSet<String>,
    /// every name the crate declares (a module, a type, a trait, a fn, a const, a `use` binding)
    local_names: HashSet<String>,
    /// local `macro_rules!` names, and what their bodies can define (union over same-name definitions)
    macros: HashMap<String, FnNames>,
    /// every identifier in any macro invocation's tokens or `macro_rules!` body (a `fn $name` takes its name from these)
    macro_words: HashSet<String>,
    /// the crate's type-like names (struct, enum, union, trait, type alias)
    types: HashSet<String>,
    /// type-alias edges, both directions (`type A = B<..>`, `use ..::B as A`)
    aliases: HashMap<String, HashSet<String>>,
    /// SOUNDNESS R1200 — local `macro_rules!` names whose body invokes a FOREIGN macro (directly, or through another
    /// such local macro): an invocation of one may define any fn
    tainted: HashSet<String>,
    /// REVIEW7 D2 — `has_unseen_items`, computed once.
    unseen: std::cell::OnceCell<bool>,
    /// SOUNDNESS R1578 — every nominal type declaration's leaf -> the module paths declaring it (`None` when the file's
    /// module path cannot be derived), and whether any `#[path]` attribute makes the file -> module mapping unreliable
    type_decls: HashMap<String, Vec<Option<String>>>,
    path_attr: bool,
    file_mods: Vec<Option<String>>,
    /// SOUNDNESS R1578 (round 2) — per module, the leaves a `use` binds from outside the crate, and the modules an external
    /// `use` glob fills: a written return `Client` there may be ANOTHER crate's `Client`
    ext_use: HashMap<Option<String>, HashMap<String, String>>,
    ext_glob: HashSet<Option<String>>,
    /// SOUNDNESS R1619 — `(module, name)` for every name an item a pass-through macro or `cfg_if!` re-emitted binds
    /// (`expand_items`)
    expanded: HashSet<(Option<String>, String)>,
    /// SOUNDNESS R1619 — the module table the per-item typing proof reads, built on first use
    strict: std::cell::OnceCell<strict::ModTable>,
}

/// SOUNDNESS R1200 — is a `root::name!` invocation one this reading can account for? A local `macro_rules!` (judged at its
/// definition) that invokes no foreign macro, or an inert std macro. Everything else is FOREIGN: its items are not here.
fn macro_is_known(root: Option<&str>, name: &str, local: &HashMap<String, FnNames>, tainted: &HashSet<String>) -> bool {
    match root {
        None if local.contains_key(name) => !tainted.contains(name),
        None => INERT_STD_MACROS.contains(&name),
        Some("crate" | "self" | "super" | "$crate") => local.contains_key(name) && !tainted.contains(name),
        Some("std" | "core" | "alloc") => INERT_STD_MACROS.contains(&name),
        Some(_) => false,
    }
}

/// SOUNDNESS Fable REVIEW8 D3 — the type and const parameter names a list of generic scopes binds.
/// `trait <leaf>` or `trait $x` anywhere in a macro's tokens: the macro may declare (part of) this trait.
fn macro_trait(ts: &proc_macro2::TokenStream, leaf: &str) -> bool {
    let toks: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
    for (i, t) in toks.iter().enumerate() {
        match t {
            proc_macro2::TokenTree::Ident(id) if id == "trait" => match toks.get(i + 1) {
                Some(proc_macro2::TokenTree::Ident(n)) if n == leaf => return true,
                Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '$' => return true,
                _ => {}
            },
            proc_macro2::TokenTree::Group(g) if macro_trait(&g.stream(), leaf) => return true,
            _ => {}
        }
    }
    false
}

fn generic_params(scopes: &[&syn::Generics]) -> HashSet<String> {
    scopes
        .iter()
        .flat_map(|g| g.params.iter())
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            syn::GenericParam::Const(c) => Some(c.ident.to_string()),
            syn::GenericParam::Lifetime(_) => None,
        })
        .collect()
}

/// Bound-dispatch L2 — `SrcIndex::trait_declarers`'s answer for one trait of one source.
#[derive(Clone, Debug, Default)]
struct DeclRead {
    /// the trait asked about, by its crate-root-relative qual (`de::DeserializeOwned`)
    start: String,
    /// it declares the member itself
    own: bool,
    /// supertraits of THIS source that declare it, by qual
    found: Vec<String>,
    /// supertrait paths of another package (`num_traits::Zero`), to be read there
    ask: Vec<String>,
}

impl SrcIndex {
    /// SOUNDNESS F1 (Fable REVIEW rust0416) — when `leaf` does NOT declare `member`, is `member` declared by the BOUND of one
    /// of `leaf`'s associated types (`trait Store { type T: Tx; }`, `t.commit()` on `<S as Store>::T`)? That is the shape the
    /// engine keys under the projection's BASE trait (`Store::commit`), and the answer names the trait that really declares it.
    /// `Some(true)` only on a positive read; everything else is `None` (the caller treats it as a doubt, never as drift).
    fn assoc_bound_declares(&self, leaf: &str, member: &str, depth: usize) -> Option<String> {
        self.assoc_bound_all(leaf, member, depth).pop()
    }

    /// SOUNDNESS R1715 (F2) — EVERY trait bounding one of `leaf`'s associated types that positively declares `member`
    /// (`Serializer::end` is declared by all eight `Serialize*` traits its associated types are bounded by), in source order.
    fn assoc_bound_all(&self, leaf: &str, member: &str, depth: usize) -> Vec<String> {
        if depth > 8 {
            return Vec::new();
        }
        let mut found: Vec<String> = Vec::new();
        for f in &self.files {
            for it in &f.items {
                fn walk<'a>(it: &'a syn::Item, leaf: &str, out: &mut Vec<&'a syn::ItemTrait>) {
                    match it {
                        syn::Item::Trait(t) if t.ident == leaf => out.push(t),
                        syn::Item::Mod(m) => {
                            for i in m.content.iter().flat_map(|(_, v)| v.iter()) {
                                walk(i, leaf, out);
                            }
                        }
                        _ => {}
                    }
                }
                let mut ts = Vec::new();
                walk(it, leaf, &mut ts);
                for t in ts {
                    for ti in &t.items {
                        let syn::TraitItem::Type(ty) = ti else { continue };
                        for b in &ty.bounds {
                            let syn::TypeParamBound::Trait(tb) = b else { continue };
                            let Some(bl) = tb.path.segments.last().map(|s| s.ident.to_string()) else { continue };
                            if self.trait_answer(&bl, member, depth + 1) == Some(true) && !found.contains(&bl) {
                                found.push(bl);
                            }
                        }
                    }
                }
            }
        }
        found
    }

    /// SOUNDNESS R1740 — the traits bounding the ONE associated type that `leaf::via` returns (`Self::A`, or `Result<Self::A,
    /// ..>` / `Option<Self::A>` / `<Self as leaf>::A`, the shapes `?`, `.await` and a plain bind leave a method receiver holding)
    /// that positively declare `member`. serde's `fn serialize_map(..) -> Result<Self::SerializeMap, Self::Error>` with `type
    /// SerializeMap: SerializeMap<..>` makes `s.serialize_map(n)?.end()` `SerializeMap::end` and nothing else, where
    /// `assoc_bound_all` unions all seven `Serialize*::end`. `None` — and the caller keeps that union — on ANY doubt: no
    /// declaration of `via` in a trait named `leaf`, two that disagree, a return that is not one of those shapes, an
    /// associated type the trait does not declare, or a bound list in which nothing positively declares `member`.
    fn assoc_via_bounds(&self, leaf: &str, via: &str, member: &str) -> Option<Vec<String>> {
        let mut traits: Vec<&syn::ItemTrait> = Vec::new();
        fn walk<'a>(it: &'a syn::Item, leaf: &str, out: &mut Vec<&'a syn::ItemTrait>) {
            match it {
                syn::Item::Trait(t) if t.ident == leaf => out.push(t),
                syn::Item::Mod(m) => {
                    for i in m.content.iter().flat_map(|(_, v)| v.iter()) {
                        walk(i, leaf, out);
                    }
                }
                _ => {}
            }
        }
        for f in &self.files {
            for it in &f.items {
                walk(it, leaf, &mut traits);
            }
        }
        // the associated type a return names: `Self::A` / `<Self as T>::A`, possibly the first argument of `Result`/`Option`
        fn assoc_of(ty: &syn::Type, depth: usize) -> Option<String> {
            let syn::Type::Path(tp) = ty else { return None };
            let segs: Vec<&syn::PathSegment> = tp.path.segments.iter().collect();
            if let Some(q) = &tp.qself {
                let syn::Type::Path(qp) = &*q.ty else { return None };
                return (qp.path.is_ident("Self") && segs.len() == q.position + 1).then(|| segs[q.position].ident.to_string());
            }
            if segs.len() == 2 && segs[0].ident == "Self" && segs[1].arguments.is_none() {
                return Some(segs[1].ident.to_string());
            }
            let last = segs.last()?;
            if depth == 0 && segs.len() == 1 && (last.ident == "Result" || last.ident == "Option") {
                let syn::PathArguments::AngleBracketed(a) = &last.arguments else { return None };
                let syn::GenericArgument::Type(t) = a.args.first()? else { return None };
                return assoc_of(t, depth + 1);
            }
            None
        }
        let mut answer: Option<Vec<String>> = None;
        for t in traits {
            let mut ret: Option<Option<String>> = None;
            for ti in &t.items {
                if let syn::TraitItem::Fn(fi) = ti {
                    if fi.sig.ident == via {
                        let a = match &fi.sig.output {
                            syn::ReturnType::Type(_, ty) => assoc_of(ty, 0),
                            syn::ReturnType::Default => None,
                        };
                        if ret.is_some() {
                            return None;
                        }
                        ret = Some(a);
                    }
                }
            }
            let a = ret??; // the method is not declared here (it may be a supertrait's), or its return is not an associated type
            let mut found: Vec<String> = Vec::new();
            let mut declared = false;
            for ti in &t.items {
                let syn::TraitItem::Type(ty) = ti else { continue };
                if ty.ident != a {
                    continue;
                }
                declared = true;
                for b in &ty.bounds {
                    let syn::TypeParamBound::Trait(tb) = b else { continue };
                    let Some(bl) = tb.path.segments.last().map(|s| s.ident.to_string()) else { continue };
                    if self.trait_answer(&bl, member, 1) == Some(true) && !found.contains(&bl) {
                        found.push(bl);
                    }
                }
            }
            if !declared || found.is_empty() {
                return None;
            }
            match &answer {
                Some(prev) if *prev != found => return None,
                _ => answer = Some(found),
            }
        }
        answer
    }

    /// SOUNDNESS F3 (Fable REVIEW2 rust0416) — is the declared RETURN type of `leaf::method`, as this source declares the trait
    /// member, positively a std type (`Result`, `Option`, `bool`, a primitive, `String`, `Vec`, `&str`, `Cow`, …)? That is what
    /// makes a combinator called on the call's result (`visitor.visit_str(v).map_err(..)`) a std method, whatever its name.
    /// `Some(true)` only when every declaration of the member the source shows returns one; a projection (`Self::T`),
    /// `impl Trait`, `dyn`, `Box`, a generic or an undeclared member is `None`.
    fn member_returns_std(&self, leaf: &str, method: &str) -> Option<bool> {
        const STD: &[&str] = &["Result", "Option", "bool", "char", "str", "String", "Vec", "Cow", "u8", "u16", "u32", "u64",
            "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "Ordering", "Duration"];
        // SOUNDNESS Fable REVIEW5 — CLOSED, not merely std-headed. A `Vec<Box<dyn Tx>>`, an `Option<Self::T>`, a `Result<S::Ok, E>`
        // is a std container of something the CONSUMER supplies, and whatever the dependency then does with the payload — a `for`
        // loop, an index, `.first()`, a callable in any spelling — may dispatch on it through a call this engine never keys (the
        // element of a std collection is not typed). So the combinator's drift key is the payload's only disclosure, and it may
        // be dropped only when the declared return is std ALL THE WAY DOWN: every type argument (and tuple element) is itself a
        // closed std type, never `Self`, a generic, a projection, `dyn`, `impl`, `Box` or any non-std path. This is a property
        // of the TYPE that flows out of the inner call, so no later spelling of its use can get around it.
        // SOUNDNESS Fable REVIEW6 D1 — and the NAME must really be std's. A std leaf the owner could have bound to something
        // else (`pub mod al { pub type Result = core::result::Result<Vec<Box<dyn Tx>>, ()>; }`, a crate-root `type Result = ..`,
        // an imported, glob-imported or re-exported alias, a `struct String(..)`, even `type u8 = ..`) is a doubt, never closed:
        // a bare std name counts only when this source declares and imports nothing of that name AND has no glob import (a glob
        // shadows the prelude); a qualified path counts only when it is rooted at `std`/`core`/`alloc` (not rebound here) and
        // ends in a std name. The same question F2 asked of a supertrait leaf, asked of a type.
        // SOUNDNESS Fable REVIEW8 D3 — a GENERIC PARAMETER is a binding too. Where a member's return type is read, the names in
        // scope are the trait's generic parameters and the member's own (`trait SG<Vec: IntoIterator<..>> { fn list(&self) -> Vec; }`,
        // `fn get<Option: ..>(&self) -> Option`, `trait SE<core: Holder> { fn get(&self) -> core::Option; }`, a parameter as a std
        // container's argument). Each is consumer- or caller-supplied by definition, so a bare name, a type argument or a path root
        // that is one of them is never std's. No other generic scope reaches a trait member's signature: an item nested in a fn
        // body cannot name the fn's parameters (E0401), and a trait is not declared inside an impl. A lifetime is not a type name;
        // a const parameter is counted anyway (default doubt). `generic_params` takes both scopes.
        let has_glob = self.has_glob_use();
        fn std_ty(t: &syn::Type, std_name: &dyn Fn(&str) -> bool, has_glob: bool) -> bool {
            let rec = |t: &syn::Type| std_ty(t, std_name, has_glob);
            match t {
                syn::Type::Reference(r) => rec(&r.elem),
                syn::Type::Paren(p) => rec(&p.elem),
                syn::Type::Tuple(tp) => tp.elems.iter().all(rec),
                syn::Type::Slice(sl) => rec(&sl.elem),
                syn::Type::Array(a) => rec(&a.elem),
                syn::Type::Path(p) if p.qself.is_none() && p.path.leading_colon.is_none() => {
                    let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let Some(last) = segs.last() else { return false };
                    let named = if segs.len() == 1 {
                        STD.contains(&last.as_str()) && std_name(last) && !has_glob
                    } else {
                        matches!(segs[0].as_str(), "std" | "core" | "alloc") && std_name(&segs[0]) && STD.contains(&last.as_str())
                    };
                    named
                        && p.path.segments.iter().all(|sg| match &sg.arguments {
                            syn::PathArguments::None => true,
                            syn::PathArguments::AngleBracketed(ab) => ab.args.iter().all(|a| match a {
                                syn::GenericArgument::Type(t) => rec(t),
                                syn::GenericArgument::Lifetime(_) => true,
                                _ => false,
                            }),
                            syn::PathArguments::Parenthesized(_) => false,
                        })
                }
                _ => false,
            }
        }
        #[derive(Default)]
        struct Traits<'a>(Vec<&'a syn::ItemTrait>, String);
        impl<'a> Visit<'a> for Traits<'a> {
            fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                if t.ident == self.1.as_str() {
                    self.0.push(t);
                }
                syn::visit::visit_item_trait(self, t);
            }
        }
        let mut v = Traits(Vec::new(), leaf.to_string());
        for f in &self.files {
            v.visit_file(f);
        }
        let mut seen = false;
        for t in &v.0 {
            for it in &t.items {
                if let syn::TraitItem::Fn(f) = it {
                    if f.sig.ident == method {
                        seen = true;
                        let bound = generic_params(&[&t.generics, &f.sig.generics]);
                        let std_name = |n: &str| {
                            let g = bound.contains(n);
                            if g && candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
                                eprintln!("STDNAME\t{n}\tgeneric=true"); // §E1 REACH COUNTER
                            }
                            !g && self.std_name_provable(n)
                        };
                        match &f.sig.output {
                            syn::ReturnType::Default => {}
                            syn::ReturnType::Type(_, ty) if std_ty(ty, &std_name, has_glob) => {}
                            _ => return None,
                        }
                    }
                }
            }
        }
        seen.then_some(true)
    }

    /// SOUNDNESS Fable REVIEW7 D2 — is `n` PROVABLY the std/prelude name in this source, i.e. could the owner NOT have bound it?
    /// Default doubt: the answer is yes only when nothing this parse cannot see could bring an item of that name into scope.
    /// Every route a Rust owner has to bind a name, and how each is answered here:
    ///   a declared item / alias / struct (incl. under `#[cfg]`, which syn parses regardless) → `local_names`/`types`;
    ///   a `use` / `pub use` chain → `local_names` (the binding); a glob of another package → `has_glob_use`;
    ///   a local `macro_rules!` whose body or invocation names it → `macro_words`;
    ///   a FOREIGN or unaccountable item-position macro (another crate's `macro_rules!`, a function-like proc macro, `include!`,
    ///   `include!(concat!(env!("OUT_DIR"), ..))` from a build.rs) → `has_unseen_items`, whatever it might emit;
    ///   an attribute proc macro or a non-std `#[derive]` on any item → `has_unseen_items`;
    ///   a `#[path]` module (or `cfg_attr(.., path = ..)`), which may live outside this tree → `has_unseen_items`;
    ///   a file `syn` cannot parse → `has_unseen_items`.
    fn std_name_provable(&self, n: &str) -> bool {
        let r = (self.local_names.contains(n), self.types.contains(n), self.macro_binds(n), self.has_unseen_items());
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") && (r.0 || r.1 || r.2 || r.3) {
            eprintln!("STDNAME\t{n}\tlocal={} type={} macro={} unseen={}", r.0, r.1, r.2, r.3); // §E1 REACH COUNTER
        }
        !(r.0 || r.1 || r.2 || r.3)
    }

    /// REVIEW7 D2 — could a LOCAL macro (its `macro_rules!` body, or the tokens of an invocation) BIND `n`? A binding is a declaring
    /// keyword followed by the name or by a metavariable (`type Result`, `struct $n`, `trait $x`, `mod core`), a `use` rename (`as
    /// Result`, `as $n`), or a `use` path ending in it (`::Result;`, `::Result,`, `::Result}`). A mere reference (`::core::result::
    /// Result<..>`, `Sized` in a bound) binds nothing, so a crate whose macros only mention std names keeps its proofs.
    fn macro_binds(&self, n: &str) -> bool {
        fn scan(ts: &proc_macro2::TokenStream, n: &str, words: &HashSet<String>) -> bool {
            let toks: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
            let is = |t: Option<&proc_macro2::TokenTree>, s: &str| matches!(t, Some(proc_macro2::TokenTree::Ident(i)) if i == s);
            // a metavariable (`type $n`, `as $t`) binds whatever an invocation passes: only a name some macro token mentions
            let named = |t: Option<&proc_macro2::TokenTree>| matches!(t, Some(proc_macro2::TokenTree::Ident(i)) if i == n)
                || matches!(t, Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '$') && words.contains(n);
            for (i, t) in toks.iter().enumerate() {
                match t {
                    proc_macro2::TokenTree::Ident(id) if ["type", "struct", "enum", "union", "trait", "mod", "as", "static", "const"]
                        .iter().any(|k| id == k) && named(toks.get(i + 1)) => return true,
                    proc_macro2::TokenTree::Ident(id) if id == n => {
                        let after = toks.get(i + 1);
                        let before_colons = i >= 2 && matches!(&toks[i - 1], proc_macro2::TokenTree::Punct(p) if p.as_char() == ':');
                        let ends = matches!(after, Some(proc_macro2::TokenTree::Punct(p)) if matches!(p.as_char(), ';' | ',')) || after.is_none();
                        if before_colons && ends && toks[..i].iter().any(|x| is(Some(x), "use")) {
                            return true;
                        }
                    }
                    proc_macro2::TokenTree::Group(g) if scan(&g.stream(), n, words) => return true,
                    _ => {}
                }
            }
            false
        }
        struct V<'n>(bool, &'n str, &'n HashSet<String>);
        impl<'a> Visit<'a> for V<'_> {
            fn visit_macro(&mut self, m: &'a syn::Macro) {
                if scan(&m.tokens, self.1, self.2) {
                    self.0 = true;
                }
            }
        }
        let mut v = V(false, n, &self.macro_words);
        for f in &self.files {
            v.visit_file(f);
        }
        v.0
    }

    /// REVIEW7 D2 — does this source contain anything that may bring items into scope that the parse cannot see?
    fn has_unseen_items(&self) -> bool {
        struct V<'a>(bool, &'a SrcIndex);
        impl<'a, 'b> Visit<'b> for V<'a> {
            fn visit_attribute(&mut self, a: &'b syn::Attribute) {
                let segs: Vec<String> = a.path().segments.iter().map(|s| s.ident.to_string()).collect();
                let head = segs.first().cloned().unwrap_or_default();
                if segs.len() > 1 && !matches!(head.as_str(), "rustfmt" | "clippy" | "diagnostic") || !INERT.contains(&head.as_str()) {
                    if candor_report::env::trace("CANDOR_DEPSIG_INSTR") { eprintln!("UNSEEN\tattr\t{}", segs.join("::")); }
                    self.0 = true; // an attribute proc macro, or one this list does not know
                } else if head == "derive" {
                    let toks = a.meta.require_list().map(|l| l.tokens.to_string()).unwrap_or_default();
                    if toks.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
                        .any(|w| !STD_DERIVES.contains(&w) && !matches!(w, "core" | "std" | "fmt" | "cmp" | "hash" | "clone" | "default" | "marker"))
                    {
                        self.0 = true;
                    }
                } else if head == "cfg" || head == "doc" {
                } else if matches!(&a.meta, syn::Meta::NameValue(nv) if nv.path.is_ident("path"))
                    || matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string().contains("path"))
                {
                    self.0 = true;
                }
                if head == "path" {
                    self.0 = true;
                }
                if head == "cfg_attr" {
                    // `#[cfg_attr(docsrs, doc(cfg(..)))]` is the common, inert form; anything that may add a `path`, a derive or an
                    // attribute this list does not know is a doubt. A custom cfg predicate name is a doubt too (conservative).
                    const PRED: &[&str] = &["all", "any", "not", "feature", "target_os", "target_arch", "target_family", "target_env",
                        "target_pointer_width", "target_endian", "target_vendor", "target_feature", "target_has_atomic", "unix",
                        "windows", "debug_assertions", "panic", "docsrs", "miri", "doc_cfg", "doc_auto_cfg"];
                    let toks = a.meta.require_list().map(|l| l.tokens.to_string()).unwrap_or_default();
                    let mut words = std::collections::HashSet::new();
                    let mut in_str = false;
                    let mut cur = String::new();
                    for ch in toks.chars() {
                        if ch == '"' { in_str = !in_str; continue; }
                        if in_str { continue; }
                        if ch.is_alphanumeric() || ch == '_' { cur.push(ch); } else if !cur.is_empty() { words.insert(std::mem::take(&mut cur)); }
                    }
                    if !cur.is_empty() { words.insert(cur); }
                    if words.iter().any(|w| w == "path" || w == "derive" || !(INERT.contains(&w.as_str()) || PRED.contains(&w.as_str()))) {
                        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") { eprintln!("UNSEEN\tcfg_attr\t{toks}"); }
                        self.0 = true;
                    }
                }
            }
            fn visit_item_macro(&mut self, m: &'b syn::ItemMacro) {
                if m.ident.is_none() {
                    // an item-position INVOCATION: accounted for only if it is a local, untainted `macro_rules!` (its words are
                    // in `macro_words`); anything else may emit any item
                    let segs: Vec<String> = m.mac.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let local = segs.len() == 1 && self.1.macros.contains_key(&segs[0]) && !self.1.tainted.contains(&segs[0]);
                    if !local {
                        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") { eprintln!("UNSEEN\tmacro\t{}", segs.join("::")); }
                        self.0 = true;
                    }
                }
                syn::visit::visit_item_macro(self, m);
            }
            fn visit_item_mod(&mut self, m: &'b syn::ItemMod) {
                syn::visit::visit_item_mod(self, m);
            }
        }
        if !self.unparsed.is_empty() {
            return true;
        }
        if let Some(v) = self.unseen.get() {
            return *v;
        }
        let mut v = V(false, self);
        for f in &self.files {
            v.visit_file(f);
        }
        let _ = self.unseen.set(v.0);
        v.0
    }

    /// Fable REVIEW6 — does any file of this source glob-import ANOTHER package (`use other::*`, `use other::prelude::*`)? A glob
    /// shadows the prelude, so a bare std name read under one is not known to be std's. A glob of std/core/alloc can only bring std
    /// items, and a crate-internal one (`crate::`/`self::`/`super::`, or a path through a module this source declares) only names
    /// the source itself DECLARES, which `local_names` already holds; neither is a doubt. An unparsed file is.
    fn has_glob_use(&self) -> bool {
        fn glob_root(t: &syn::UseTree, root: Option<String>, out: &mut Vec<String>) {
            match t {
                syn::UseTree::Glob(_) => out.push(root.unwrap_or_default()),
                syn::UseTree::Path(p) => glob_root(&p.tree, root.or_else(|| Some(p.ident.to_string())), out),
                syn::UseTree::Group(g) => g.items.iter().for_each(|i| glob_root(i, root.clone(), out)),
                _ => {}
            }
        }
        let glob = |t: &syn::UseTree| -> bool {
            let mut roots = Vec::new();
            glob_root(t, None, &mut roots);
            roots.iter().any(|r| !matches!(r.as_str(), "std" | "core" | "alloc" | "crate" | "self" | "super")
                && !(self.local_names.contains(r) && !self.extern_roots.contains(r)))
        };
        struct V<'g>(bool, &'g dyn Fn(&syn::UseTree) -> bool);
        impl<'a> Visit<'a> for V<'_> {
            fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
                if (self.1)(&u.tree) {
                    self.0 = true;
                }
            }
        }
        let mut v = V(false, &glob);
        for f in &self.files {
            v.visit_file(f);
        }
        v.0 || !self.unparsed.is_empty()
    }

    /// R1351 — does this source NAME `leaf` at all (a declaration, a `use` binding, a macro token, an unparsed file)?
    fn names_leaf(&self, leaf: &str) -> bool {
        self.local_names.contains(leaf) || self.macro_words.contains(leaf) || self.unparsed.iter().any(|(_, w)| w.contains(leaf))
    }

    /// SOUNDNESS R1351 — `DepSigs::trait_declares` for one source. See there for what is a proof and what is a doubt.
    fn trait_answer(&self, leaf: &str, member: &str, depth: usize) -> Option<bool> {
        if depth > 8 || self.unparsed.iter().any(|(_, w)| w.contains(leaf)) {
            return None;
        }
        #[derive(Default)]
        struct Traits<'a>(Vec<&'a syn::ItemTrait>, String, bool);
        impl<'a> Visit<'a> for Traits<'a> {
            fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                if t.ident == self.1.as_str() {
                    self.0.push(t);
                }
                syn::visit::visit_item_trait(self, t);
            }
            fn visit_macro(&mut self, m: &'a syn::Macro) {
                if macro_trait(&m.tokens, &self.1) {
                    self.2 = true;
                }
            }
        }
        let mut v = Traits(Vec::new(), leaf.to_string(), false);
        for f in &self.files {
            v.visit_file(f);
        }
        if v.2 {
            return None; // a macro may declare this trait, or more of it
        }
        if v.0.is_empty() {
            return None; // re-exported from elsewhere, or made by a macro: not read here
        }
        let mut answer = Some(false);
        for t in &v.0 {
            for it in &t.items {
                match it {
                    syn::TraitItem::Fn(f) if f.sig.ident == member => return Some(true),
                    syn::TraitItem::Fn(_) | syn::TraitItem::Const(_) | syn::TraitItem::Type(_) => {}
                    _ => return None, // a macro item (or an unparsed one) may declare anything
                }
            }
            // supertraits: the inline list and `where Self: ..`
            let mut bounds: Vec<&syn::TypeParamBound> = t.supertraits.iter().collect();
            if let Some(w) = &t.generics.where_clause {
                for p in &w.predicates {
                    if let syn::WherePredicate::Type(pt) = p {
                        if matches!(&pt.bounded_ty, syn::Type::Path(tp) if tp.qself.is_none() && tp.path.is_ident("Self")) {
                            bounds.extend(pt.bounds.iter());
                        }
                    }
                }
            }
            for b in bounds {
                let syn::TypeParamBound::Trait(tb) = b else { continue };
                let segs: Vec<String> = tb.path.segments.iter().map(|s| s.ident.to_string()).collect();
                let Some(sl) = segs.last() else { continue };
                let root = if segs.len() > 1 { segs[0].as_str() } else { "" };
                let sub = match root {
                    // REVIEW6 — a root this source rebinds (`extern crate x as std`, a `mod core`) is not std's.
                    "std" | "core" | "alloc" if !self.std_name_provable(root) || generic_params(&[&t.generics]).contains(root) => None,
                    "std" | "core" | "alloc" => std_trait_has(sl, member, 0),
                    "crate" | "self" | "super" => self.trait_answer(sl, member, depth + 1),
                    "" if self.types.contains(sl.as_str()) => self.trait_answer(sl, member, depth + 1),
                    // SOUNDNESS F2 (Fable REVIEW rust0416) — a bare leaf the source BINDS with `use` (`use serde::de::Error;
                    // trait MyErr: Error`) is another package's trait, not std's of the same leaf: not read here.
                    "" if self.local_names.contains(sl.as_str()) => None,
                    // REVIEW6 — …and a glob import may bring a same-named trait from anywhere (a glob shadows the prelude).
                    "" if self.has_glob_use() || !self.std_name_provable(sl) || generic_params(&[&t.generics]).contains(sl.as_str()) => None,
                    "" => std_trait_has(sl, member, 0),
                    _ => None, // another package's trait: not read here
                };
                match sub {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => answer = None,
                }
            }
        }
        answer
    }

    /// Bound-dispatch L2 (SOUNDNESS R1954 / R1966 / R1976) — WHICH TRAIT OF THIS SOURCE DECLARES `member` when a call reaches it
    /// through trait `leaf` (declared in module `want_mod` where the leaf is declared more than once)? `trait_answer`'s question
    /// with the declaring trait's IDENTITY as the answer, under the same proof discipline: `None` is a doubt (an unparsed file or
    /// a macro that may declare a trait, a macro item in a trait body, a supertrait path this reading cannot place — a glob, a
    /// re-export, an alias, a generic — or a std supertrait that declares the member, which has no key spelling). Otherwise
    /// `Some(DeclRead)`: `own` when `leaf` itself declares it; `found` the crate-root-relative quals (`de::Deserialize`) of the
    /// supertraits of this source that declare it; `ask` the supertrait paths of ANOTHER package (`num_traits::Zero`, as this
    /// source's `use` map spells them) whose declarations the caller must read in that package. `found` and `ask` both empty is
    /// a PROOF that no trait in the closure declares the member.
    fn trait_declarers(&self, leaf: &str, want_mod: Option<&str>, member: &str) -> Option<DeclRead> {
        let why = |t: &str| {
            if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
                eprintln!("DSL2WHY\t{leaf}.{member}\t{t}"); // §E1 — which doubt kept the key
            }
        };
        if self.unparsed.iter().any(|(_, w)| w.contains(leaf)) {
            why("unparsed");
            return None;
        }
        type Mod = Option<String>;
        struct V<'a> {
            stack: Vec<String>,
            base: Option<&'a str>,
            reliable: bool,
            traits: Vec<(Mod, &'a syn::ItemTrait)>,
            uses: HashMap<Mod, HashMap<String, Vec<String>>>,
            globs: HashSet<Mod>,
            mods: HashSet<(Mod, String)>,
            macro_any: bool,
            macro_names: HashSet<String>,
        }
        impl V<'_> {
            fn module(&self) -> Mod {
                if !self.reliable {
                    return None;
                }
                self.base.map(|b| {
                    let mut v: Vec<&str> = if b.is_empty() { vec![] } else { vec![b] };
                    v.extend(self.stack.iter().map(String::as_str));
                    v.join("::")
                })
            }
            fn use_tree(&mut self, t: &syn::UseTree, pre: &mut Vec<String>) {
                match t {
                    syn::UseTree::Path(p) => {
                        pre.push(p.ident.to_string());
                        self.use_tree(&p.tree, pre);
                        pre.pop();
                    }
                    syn::UseTree::Name(n) => {
                        let mut v = pre.clone();
                        let nm = n.ident.to_string();
                        if nm == "self" {
                            if let Some(l) = v.last().cloned() {
                                self.uses.entry(self.module()).or_default().insert(l, v);
                            }
                        } else {
                            v.push(nm.clone());
                            self.uses.entry(self.module()).or_default().insert(nm, v);
                        }
                    }
                    syn::UseTree::Rename(r) => {
                        let mut v = pre.clone();
                        if r.ident != "self" {
                            v.push(r.ident.to_string());
                        }
                        self.uses.entry(self.module()).or_default().insert(r.rename.to_string(), v);
                    }
                    syn::UseTree::Glob(_) => {
                        // a glob of std (prelude-shaped names only, `std_name_provable` guards a local shadow) or of this crate's own
                        // modules (a local trait of a std name is in `local_names`, same guard) cannot bring ANOTHER package's trait
                        if !pre.first().is_some_and(|r| matches!(r.as_str(), "std" | "core" | "alloc" | "crate" | "self" | "super")) {
                            self.globs.insert(self.module());
                        }
                    }
                    syn::UseTree::Group(g) => g.items.iter().for_each(|i| self.use_tree(i, pre)),
                }
            }
            fn mac(&mut self, ts: &proc_macro2::TokenStream) {
                let toks: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
                for (i, t) in toks.iter().enumerate() {
                    match t {
                        proc_macro2::TokenTree::Ident(id) if id == "trait" => match toks.get(i + 1) {
                            Some(proc_macro2::TokenTree::Ident(n)) => {
                                self.macro_names.insert(n.to_string());
                            }
                            Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '$' => self.macro_any = true,
                            _ => {}
                        },
                        proc_macro2::TokenTree::Group(g) => self.mac(&g.stream()),
                        _ => {}
                    }
                }
            }
        }
        impl<'a> Visit<'a> for V<'a> {
            fn visit_item_mod(&mut self, i: &'a syn::ItemMod) {
                if i.attrs.iter().any(|a| a.path().is_ident("path")) {
                    self.reliable = false;
                }
                self.mods.insert((self.module(), i.ident.to_string()));
                if i.content.is_some() {
                    self.stack.push(i.ident.to_string());
                    syn::visit::visit_item_mod(self, i);
                    self.stack.pop();
                }
            }
            fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                self.traits.push((self.module(), t));
                syn::visit::visit_item_trait(self, t);
            }
            fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
                self.use_tree(&u.tree, &mut Vec::new());
            }
            fn visit_item_fn(&mut self, _: &'a syn::ItemFn) {} // an item inside a body is reachable by no path
            fn visit_impl_item_fn(&mut self, _: &'a syn::ImplItemFn) {}
            fn visit_macro(&mut self, m: &'a syn::Macro) {
                self.mac(&m.tokens);
            }
            fn visit_item_macro(&mut self, m: &'a syn::ItemMacro) {
                self.mac(&m.mac.tokens);
            }
        }
        let mut v = V {
            stack: Vec::new(), base: None, reliable: !self.path_attr, traits: Vec::new(), uses: HashMap::new(),
            globs: HashSet::new(), mods: HashSet::new(), macro_any: false, macro_names: HashSet::new(),
        };
        for (f, m) in self.files.iter().zip(self.file_mods.iter()) {
            v.base = m.as_deref();
            v.stack.clear();
            v.visit_file(f);
        }
        // a macro that may declare a trait of any name (`trait $t`) is a doubt about every trait here
        if v.macro_any {
            why("macro-any-trait");
            return None;
        }
        let decls = |m: &Mod, l: &str| -> Vec<(Mod, &syn::ItemTrait)> {
            v.traits.iter().filter(|(tm, t)| t.ident == l && (m.is_none() || tm == m)).map(|(tm, t)| (tm.clone(), *t)).collect()
        };
        let qual = |m: &Mod, l: &str| -> Option<String> {
            m.as_ref().map(|m| if m.is_empty() { l.to_string() } else { format!("{m}::{l}") })
        };
        let start = {
            let all = decls(&None, leaf);
            match all.len() {
                0 => {
                    why("no-decl");
                    return None; // re-exported from elsewhere, or macro-made: not read here
                }
                1 => all[0].clone(),
                _ => {
                    let w: Vec<_> = all.into_iter().filter(|(m, _)| m.as_deref() == want_mod).collect();
                    let [one] = w.as_slice() else {
                        why("ambiguous-start");
                        return None;
                    };
                    one.clone()
                }
            }
        };
        enum Res {
            Here(Mod, String),
            Ext(String),
            Std(String),
        }
        // one written supertrait path, read in module `m`; `None` a doubt
        fn resolve(v: &V<'_>, ix: &SrcIndex, m: &Mod, segs: &[String], depth: usize) -> Option<Res> {
            let (first, last) = (segs.first()?, segs.last()?);
            if depth > 6 {
                return None;
            }
            let parent = |m: &Mod| -> Mod { m.as_ref().and_then(|m| if m.is_empty() { None } else { Some(m.rsplit_once("::").map(|x| x.0.to_string()).unwrap_or_default()) }) };
            let join = |base: Mod, mid: &[String]| -> Mod {
                base.map(|b| {
                    let mut p: Vec<String> = if b.is_empty() { vec![] } else { vec![b] };
                    p.extend(mid.iter().cloned());
                    p.join("::")
                })
            };
            if segs.len() == 1 {
                if let Some(u) = v.uses.get(m).and_then(|u| u.get(first.as_str())) {
                    if u.len() == 1 && u[0] == *first {
                        return None;
                    }
                    let u = u.clone();
                    return resolve(v, ix, m, &u, depth + 1);
                }
                if m.is_some() && v.traits.iter().any(|(tm, t)| tm == m && t.ident == first.as_str()) {
                    return Some(Res::Here(m.clone(), first.clone()));
                }
                if v.globs.contains(m) || m.is_none() {
                    return None; // a glob (or an unplaceable module) may bring any trait of this name
                }
                if std_trait_members(first).is_some() && ix.std_name_provable(first) {
                    return Some(Res::Std(first.clone()));
                }
                return None;
            }
            let mid = &segs[1..segs.len() - 1];
            match first.as_str() {
                "std" | "core" | "alloc" if ix.std_name_provable(first) => Some(Res::Std(last.clone())),
                "std" | "core" | "alloc" => None,
                "crate" => Some(Res::Here(join(Some(String::new()), mid), last.clone())),
                "self" => Some(Res::Here(join(m.clone(), mid), last.clone())),
                "super" => {
                    // `super::super::X`
                    let mut base = parent(m);
                    let mut rest = &segs[1..];
                    while rest.first().is_some_and(|s| s == "super") {
                        base = parent(&base);
                        rest = &rest[1..];
                    }
                    if rest.is_empty() {
                        return None;
                    }
                    Some(Res::Here(join(base, &rest[..rest.len() - 1]), last.clone()))
                }
                "Self" => None,
                f => {
                    if let Some(u) = v.uses.get(m).and_then(|u| u.get(f)) {
                        let mut p = u.clone();
                        p.extend(segs[1..].iter().cloned());
                        return resolve(v, ix, m, &p, depth + 1);
                    }
                    if v.mods.contains(&(m.clone(), f.to_string())) && m.is_some() {
                        return Some(Res::Here(join(m.clone(), &segs[..segs.len() - 1]), last.clone()));
                    }
                    if ix.extern_roots.contains(f) && !ix.local_names.contains(f) {
                        return Some(Res::Ext(segs.join("::")));
                    }
                    None
                }
            }
        }
        let mut out = DeclRead { start: qual(&start.0, leaf)?, own: false, found: Vec::new(), ask: Vec::new() };
        let mut work: Vec<((Mod, &syn::ItemTrait), usize)> = vec![(start, 0)];
        let mut seen: HashSet<(Mod, String)> = HashSet::new();
        while let Some(((m, t), d)) = work.pop() {
            if d > 16 || !seen.insert((m.clone(), t.ident.to_string())) {
                continue;
            }
            if v.macro_names.contains(&t.ident.to_string()) {
                why("macro-trait");
                return None; // a macro may declare (more of) this trait
            }
            let mut declares = false;
            for it in &t.items {
                match it {
                    syn::TraitItem::Fn(f) if f.sig.ident == member => declares = true,
                    syn::TraitItem::Fn(_) | syn::TraitItem::Const(_) | syn::TraitItem::Type(_) => {}
                    _ => {
                        why("macro-item");
                        return None; // a macro item (or an unparsed one) may declare anything
                    }
                }
            }
            if declares {
                if d == 0 {
                    out.own = true;
                    return Some(out);
                }
                let q = qual(&m, &t.ident.to_string())?;
                if !out.found.contains(&q) {
                    out.found.push(q);
                }
                continue;
            }
            let mut bounds: Vec<&syn::TypeParamBound> = t.supertraits.iter().collect();
            if let Some(w) = &t.generics.where_clause {
                for p in &w.predicates {
                    if let syn::WherePredicate::Type(pt) = p {
                        if matches!(&pt.bounded_ty, syn::Type::Path(tp) if tp.qself.is_none() && tp.path.is_ident("Self")) {
                            bounds.extend(pt.bounds.iter());
                        }
                    }
                }
            }
            let gp = generic_params(&[&t.generics]);
            for b in bounds {
                let syn::TypeParamBound::Trait(tb) = b else { continue };
                if matches!(tb.modifier, syn::TraitBoundModifier::Maybe(_)) {
                    continue; // `?Sized`
                }
                let segs: Vec<String> = tb.path.segments.iter().map(|s| s.ident.to_string()).collect();
                if segs.first().is_some_and(|f| gp.contains(f)) {
                    why("generic-super");
                    return None;
                }
                let r = if tb.path.leading_colon.is_some() {
                    let f = segs.first()?;
                    if matches!(f.as_str(), "std" | "core" | "alloc") {
                        Some(Res::Std(segs.last()?.clone()))
                    } else {
                        Some(Res::Ext(segs.join("::")))
                    }
                } else {
                    resolve(&v, self, &m, &segs, 0)
                };
                let Some(r) = r else {
                    why(&format!("unplaced-super:{}", segs.join("::")));
                    return None;
                };
                match r {
                    Res::Std(l) => match std_trait_has(&l, member, 0) {
                        Some(false) => {}
                        a => {
                            why(&format!("std-super:{l}:{a:?}"));
                            return None; // std declares it (no key can name a std member), or a std trait this list does not know
                        }
                    },
                    Res::Ext(p) => {
                        if !out.ask.contains(&p) {
                            out.ask.push(p);
                        }
                    }
                    Res::Here(hm, hl) => {
                        // exactly the declaration the path names: a path that names none here is a `pub use` re-export
                        // (possibly of ANOTHER package's same-leaf trait, Fable `bl7_reexp_q`), never read by its leaf
                        let mut ds = if hm.is_some() { decls(&hm, &hl) } else { Vec::new() };
                        if ds.len() != 1 {
                            why(&format!("super-not-at-path:{hm:?}::{hl}"));
                            return None;
                        }
                        work.push((ds.remove(0), d + 1));
                    }
                }
            }
        }
        Some(out)
    }

    fn build(src: &Path) -> Option<SrcIndex> {
        let mut files = Vec::new();
        let mut file_mods: Vec<Option<String>> = Vec::new();
        let mut unparsed = Vec::new();
        // SOUNDNESS R1765 — build output and dot-directories by the scan walk's own rule (`deps::pruned_tooling_dir`), not
        // every directory named `target`: a module there (cc's `src/target/`) holds candidates the union must see.
        let configured = crate::deps::configured_target_dirs(src);
        let walk = crate::deps::ordered_walk(src).into_iter().filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            e.depth() == 0
                || !(crate::deps::pruned_tooling_dir(e, &configured) || n == "tests" || n == "benches" || n == "examples")
        });
        for e in walk.flatten() {
            if e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "rs") {
                let Ok(text) = std::fs::read_to_string(e.path()) else { return None };
                match syn::parse_file(&text) {
                    Ok(f) => {
                        // SOUNDNESS R1578 — the module a file holds, from the conventional layout under `src/`
                        file_mods.push(e.path().strip_prefix(src.join("src")).ok().map(|r| {
                            let mut segs: Vec<String> = r.iter().map(|c| c.to_string_lossy().to_string()).collect();
                            let last = segs.pop().unwrap_or_default();
                            let stem = last.trim_end_matches(".rs").to_string();
                            if !(segs.is_empty() && (stem == "lib" || stem == "main")) && stem != "mod" {
                                segs.push(stem);
                            }
                            segs.join("::")
                        }));
                        files.push(f)
                    }
                    Err(_) => {
                        let mut w = HashSet::new();
                        lit_words(&text, &mut w);
                        unparsed.push((text, w));
                    }
                }
            }
        }
        if files.is_empty() {
            return None;
        }
        // The manifest: proc-macro-ness and the dependency names a `use` root can leave the crate through.
        let mut extern_roots: HashSet<String> = ["std", "core", "alloc", "proc_macro", "test"].iter().map(|s| s.to_string()).collect();
        let doc = std::fs::read_to_string(src.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok())?;
        let proc_macro = doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true);
        let mut tables: Vec<&toml::Table> = Vec::new();
        for k in ["dependencies", "dev-dependencies", "build-dependencies", "dev_dependencies", "build_dependencies"] {
            tables.extend(doc.get(k).and_then(toml::Value::as_table));
        }
        if let Some(t) = doc.get("target").and_then(toml::Value::as_table) {
            for e in t.values().filter_map(toml::Value::as_table) {
                for k in ["dependencies", "dev-dependencies", "build-dependencies", "dev_dependencies", "build_dependencies"] {
                    tables.extend(e.get(k).and_then(toml::Value::as_table));
                }
            }
        }
        for t in tables {
            for (k, v) in t {
                extern_roots.insert(k.replace('-', "_"));
                if let Some(p) = v.as_table().and_then(|t| t.get("package")).and_then(|p| p.as_str()) {
                    extern_roots.insert(p.replace('-', "_"));
                }
            }
        }
        // Pass 1: local macro definitions.
        #[derive(Default)]
        struct Defs(HashMap<String, FnNames>, HashSet<String>, HashSet<String>);
        impl<'ast> Visit<'ast> for Defs {
            fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
                if let Some(id) = &m.ident {
                    let n = id.to_string();
                    let mut f = FnNames::default();
                    fn_names(&m.mac.tokens, &mut f);
                    let e = self.0.entry(n.clone()).or_default();
                    e.fixed.extend(f.fixed);
                    e.metavar |= f.metavar;
                    e.computed |= f.computed;
                    e.invokes.extend(f.invokes);
                    if is_passthrough(&m.mac.tokens) {
                        self.1.insert(n);
                    } else {
                        self.2.insert(n);
                    }
                }
                syn::visit::visit_item_macro(self, m);
            }
        }
        let mut defs = Defs::default();
        for f in &files {
            defs.visit_file(f);
        }
        // SOUNDNESS R1200 — a local macro invoking a foreign one (or a tainted local one) is tainted, to a fixpoint
        let mut tainted: HashSet<String> = HashSet::new();
        loop {
            let before = tainted.len();
            for (n, f) in &defs.0 {
                if !tainted.contains(n) && f.invokes.iter().any(|(r, m)| !macro_is_known(r.as_deref(), m, &defs.0, &tainted)) {
                    tainted.insert(n.clone());
                }
            }
            if tainted.len() == before {
                break;
            }
        }
        // a name with any NON-pass-through definition is not expanded
        let pass: HashSet<String> = defs.1.difference(&defs.2).cloned().collect();
        let local: HashSet<String> = defs.0.keys().cloned().collect();
        let mut expanded: HashSet<(Option<String>, String)> = HashSet::new();
        for (f, m) in files.iter_mut().zip(file_mods.iter()) {
            expand_items(&mut f.items, &pass, &local, 0, m.as_deref(), &mut expanded);
        }
        // Pass 2: names, aliases, extern crates, macro words.
        #[derive(Default)]
        struct Facts {
            names: HashSet<String>,
            types: HashSet<String>,
            externs: HashSet<String>,
            words: HashSet<String>,
            alias: Vec<(String, String)>,
        }
        impl Facts {
            fn tokens(&mut self, ts: &proc_macro2::TokenStream) {
                token_words(ts, &mut self.words);
            }
            fn ty(&mut self, i: &syn::Ident) {
                self.names.insert(i.to_string());
                self.types.insert(i.to_string());
            }
        }
        fn use_names(t: &syn::UseTree, out: &mut Facts) {
            match t {
                syn::UseTree::Path(p) => use_names(&p.tree, out),
                syn::UseTree::Name(n) => {
                    out.names.insert(n.ident.to_string());
                }
                syn::UseTree::Rename(r) => {
                    out.names.insert(r.rename.to_string());
                    out.alias.push((r.rename.to_string(), r.ident.to_string()));
                }
                syn::UseTree::Glob(_) => {}
                syn::UseTree::Group(g) => g.items.iter().for_each(|i| use_names(i, out)),
            }
        }
        impl<'ast> Visit<'ast> for Facts {
            fn visit_item_mod(&mut self, i: &'ast syn::ItemMod) {
                self.names.insert(i.ident.to_string());
                syn::visit::visit_item_mod(self, i);
            }
            fn visit_item_struct(&mut self, i: &'ast syn::ItemStruct) {
                self.ty(&i.ident);
                syn::visit::visit_item_struct(self, i);
            }
            fn visit_item_enum(&mut self, i: &'ast syn::ItemEnum) {
                self.ty(&i.ident);
                syn::visit::visit_item_enum(self, i);
            }
            fn visit_item_union(&mut self, i: &'ast syn::ItemUnion) {
                self.ty(&i.ident);
                syn::visit::visit_item_union(self, i);
            }
            fn visit_item_trait(&mut self, i: &'ast syn::ItemTrait) {
                self.ty(&i.ident);
                syn::visit::visit_item_trait(self, i);
            }
            fn visit_item_type(&mut self, i: &'ast syn::ItemType) {
                self.ty(&i.ident);
                if let Some(l) = ty_leaf(&i.ty) {
                    self.alias.push((i.ident.to_string(), l));
                }
                syn::visit::visit_item_type(self, i);
            }
            fn visit_item_fn(&mut self, i: &'ast syn::ItemFn) {
                self.names.insert(i.sig.ident.to_string());
                syn::visit::visit_item_fn(self, i);
            }
            fn visit_item_const(&mut self, i: &'ast syn::ItemConst) {
                self.names.insert(i.ident.to_string());
                syn::visit::visit_item_const(self, i);
            }
            fn visit_item_static(&mut self, i: &'ast syn::ItemStatic) {
                self.names.insert(i.ident.to_string());
                syn::visit::visit_item_static(self, i);
            }
            fn visit_item_extern_crate(&mut self, i: &'ast syn::ItemExternCrate) {
                self.externs.insert(i.rename.as_ref().map(|r| r.1.to_string()).unwrap_or_else(|| i.ident.to_string()));
                self.externs.insert(i.ident.to_string());
            }
            fn visit_item_use(&mut self, i: &'ast syn::ItemUse) {
                use_names(&i.tree, self);
            }
            fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
                if m.ident.is_some() {
                    // a `macro_rules!` body: its words may name a `fn $name`; its own fn names are judged per definition
                    token_words(&m.mac.tokens, &mut self.words);
                } else {
                    self.tokens(&m.mac.tokens);
                }
            }
            fn visit_macro(&mut self, m: &'ast syn::Macro) {
                self.tokens(&m.tokens);
                syn::visit::visit_macro(self, m);
            }
        }
        let mut facts = Facts::default();
        for f in &files {
            facts.visit_file(f);
        }
        extern_roots.extend(facts.externs.iter().cloned());
        let mut aliases: HashMap<String, HashSet<String>> = HashMap::new();
        for (a, b) in facts.alias {
            aliases.entry(a.clone()).or_default().insert(b.clone());
            aliases.entry(b).or_default().insert(a);
        }
        // SOUNDNESS R1578 — nominal type declarations by leaf, with the declaring module.
        struct Decls<'m> {
            stack: Vec<String>,
            base: Option<&'m str>,
            out: HashMap<String, Vec<Option<String>>>,
            path_attr: bool,
            /// per module (`None` = not derivable): the leaves a `use` binds from OUTSIDE the crate, and whether a `use`
            /// glob from outside the crate fills it
            ext_use: HashMap<Option<String>, HashMap<String, String>>,
            ext_glob: HashSet<Option<String>>,
            external: &'m dyn Fn(&str) -> bool,
        }
        impl Decls<'_> {
            fn module(&self) -> Option<String> {
                self.base.map(|b| {
                    let mut v: Vec<&str> = if b.is_empty() { vec![] } else { vec![b] };
                    v.extend(self.stack.iter().map(String::as_str));
                    v.join("::")
                })
            }
            fn uses(&mut self, t: &syn::UseTree, root: Option<&str>) {
                match t {
                    syn::UseTree::Path(p) => {
                        let r = root.map(str::to_string).unwrap_or_else(|| p.ident.to_string());
                        self.uses(&p.tree, Some(&r));
                    }
                    syn::UseTree::Name(n) => {
                        if root.is_some_and(|r| (self.external)(r)) {
                            self.ext_use.entry(self.module()).or_default().insert(n.ident.to_string(), root.unwrap_or_default().to_string());
                        }
                    }
                    syn::UseTree::Rename(r) => {
                        if root.is_some_and(|x| (self.external)(x)) {
                            self.ext_use.entry(self.module()).or_default().insert(r.rename.to_string(), root.unwrap_or_default().to_string());
                        }
                    }
                    syn::UseTree::Glob(_) => {
                        // a std glob (`use std::io::prelude::*`) brings std names only — `place` reads those as std
                        if root.is_some_and(|r| (self.external)(r) && !matches!(r, "std" | "core" | "alloc")) {
                            self.ext_glob.insert(self.module());
                        }
                    }
                    syn::UseTree::Group(g) => g.items.iter().for_each(|i| self.uses(i, root)),
                }
            }
            fn put(&mut self, i: &syn::Ident) {
                let m = self.base.map(|b| {
                    let mut v: Vec<&str> = if b.is_empty() { vec![] } else { vec![b] };
                    v.extend(self.stack.iter().map(String::as_str));
                    v.join("::")
                });
                self.out.entry(i.to_string()).or_default().push(m);
            }
        }
        impl<'ast> Visit<'ast> for Decls<'_> {
            fn visit_item_mod(&mut self, i: &'ast syn::ItemMod) {
                if i.attrs.iter().any(|a| a.path().is_ident("path")) {
                    self.path_attr = true;
                }
                if i.content.is_some() {
                    self.stack.push(i.ident.to_string());
                    syn::visit::visit_item_mod(self, i);
                    self.stack.pop();
                }
            }
            fn visit_item_struct(&mut self, i: &'ast syn::ItemStruct) { self.put(&i.ident); }
            fn visit_item_enum(&mut self, i: &'ast syn::ItemEnum) { self.put(&i.ident); }
            fn visit_item_union(&mut self, i: &'ast syn::ItemUnion) { self.put(&i.ident); }
            // an alias names another type: its leaf never maps to one declaration (`type Result<T> = ..`)
            fn visit_item_type(&mut self, i: &'ast syn::ItemType) { self.out.entry(i.ident.to_string()).or_default().push(None); }
            fn visit_item_trait(&mut self, i: &'ast syn::ItemTrait) { self.put(&i.ident); }
            fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {} // an item inside a body is reachable by no path
            fn visit_impl_item_fn(&mut self, _: &'ast syn::ImplItemFn) {}
            fn visit_trait_item_fn(&mut self, _: &'ast syn::TraitItemFn) {}
            fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
                self.uses(&u.tree, None);
            }
        }
        let names = &facts.names;
        let roots = &extern_roots;
        let external = |r: &str| -> bool {
            match r {
                "crate" | "self" | "super" | "Self" => false,
                r => roots.contains(r) || !names.contains(r),
            }
        };
        let mut decls = Decls {
            stack: Vec::new(), base: None, out: HashMap::new(), path_attr: false, ext_use: HashMap::new(),
            ext_glob: HashSet::new(), external: &external,
        };
        for (f, m) in files.iter().zip(file_mods.iter()) {
            decls.base = m.as_deref();
            decls.stack.clear();
            decls.visit_file(f);
        }
        let (type_decls, path_attr, ext_use, ext_glob) = (decls.out, decls.path_attr, decls.ext_use, decls.ext_glob);
        Some(SrcIndex {
            type_decls,
            path_attr,
            ext_use,
            ext_glob,
            file_mods,
            files,
            unparsed,
            proc_macro,
            extern_roots,
            local_names: facts.names,
            macros: defs.0,
            macro_words: facts.words,
            types: facts.types,
            aliases,
            tainted,
            unseen: std::cell::OnceCell::new(),
            expanded,
            strict: std::cell::OnceCell::new(),
        })
    }

    /// The names the callee's type segment may be spelled as in this source (its alias component).
    fn type_names(&self, t: &str) -> HashSet<String> {
        let mut out: HashSet<String> = HashSet::new();
        let mut work = vec![t.to_string()];
        while let Some(n) = work.pop() {
            if out.insert(n.clone()) {
                work.extend(self.aliases.get(&n).into_iter().flatten().cloned());
            }
        }
        out
    }

    /// Does a `use` path rooted at `root` leave the crate? Only a root this source cannot place inside itself does.
    fn external_root(&self, root: &str) -> bool {
        match root {
            "crate" | "self" | "super" | "Self" => false,
            r => self.extern_roots.contains(r) || !self.local_names.contains(r),
        }
    }
}

/// SOUNDNESS R1192 — the callee's definition as the per-ITEM rules see it: its leaf, and the type segment the consumer's path
/// put in front of it (`LocalSet::spawn_local` → `LocalSet`), when that segment is a type.
struct Want {
    leaf: String,
    /// the callee's type, under every alias the source gives it; empty for a free fn
    tys: HashSet<String>,
    /// SOUNDNESS R1200 — the MODULE segments the path walks before the type / leaf (`inner::f` → `inner`): one brought in
    /// from outside the crate (`pub use other::inner`, `pub extern crate other as inner`) holds definitions not here
    mods: Vec<String>,
    /// SOUNDNESS R1578 — reading a RETURN type: a known local `macro_rules!` invocation is judged on its IDENT tokens
    /// only (a literal cannot become an identifier there; its definition is judged on its own)
    typing: bool,
}

/// SOUNDNESS R1200 — does this item list (a file, or an inline module's body) itself bind one of `names` in the namespace
/// a glob would fill, with no `#[cfg]` that may remove it? Such a binding shadows every glob of the list, so an external glob
/// there cannot supply the name. `types`: a struct / enum / union / trait / type alias / module; else a fn. An explicit
/// `use` binding of the name counts too (an explicit import shadows a glob; where IT leaves the crate is judged on its own).
fn list_binds(items: &[syn::Item], names: &HashSet<String>, types: bool) -> bool {
    let cfgd = |a: &[syn::Attribute]| a.iter().any(|x| x.path().is_ident("cfg"));
    fn use_binds(t: &syn::UseTree, names: &HashSet<String>) -> bool {
        match t {
            syn::UseTree::Path(p) => use_binds(&p.tree, names),
            syn::UseTree::Name(n) => names.contains(&n.ident.to_string()),
            syn::UseTree::Rename(r) => names.contains(&r.rename.to_string()),
            syn::UseTree::Glob(_) => false,
            syn::UseTree::Group(g) => g.items.iter().any(|i| use_binds(i, names)),
        }
    }
    items.iter().any(|it| match it {
        syn::Item::Struct(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Enum(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Union(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Trait(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Type(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Mod(i) if types => !cfgd(&i.attrs) && names.contains(&i.ident.to_string()),
        syn::Item::Fn(i) if !types => !cfgd(&i.attrs) && names.contains(&i.sig.ident.to_string()),
        syn::Item::Use(u) => !cfgd(&u.attrs) && use_binds(&u.tree, names),
        _ => false,
    })
}

struct Collect<'a, 'i> {
    idx: &'i SrcIndex,
    want: &'i Want,
    stack: Vec<&'a syn::Generics>,
    /// the trait and self type of the `impl` being walked
    imp: Vec<(Option<String>, Option<String>)>,
    fns: Vec<Cand<'a>>,
    ctor: bool,
    /// a definition of the callee may be somewhere this reading cannot see; the reason, for the reach counter
    opaque: Option<String>,
    /// SOUNDNESS R1200 — the item list being walked (a file, or an inline module's body), innermost last
    lists: Vec<&'a [syn::Item]>,
    /// SOUNDNESS R1200 — inside a fn / const / static body, where an item is reachable by no path from outside
    body: usize,
    /// SOUNDNESS R1200 — the first module-level invocation of a FOREIGN macro (`macro_is_known`): it may define a free fn
    /// of any name, its own tokens naming none of them (`mmac::make_free!()`)
    foreign: Option<String>,
    /// SOUNDNESS R1578 — the module of the file being walked and the inline modules inside it
    base: Option<String>,
    modstack: Vec<String>,
}

impl<'a, 'i> Collect<'a, 'i> {
    fn sig(&mut self, sig: &'a syn::Signature, body: Option<&'a syn::Block>, site: Site) {
        if sig.ident == self.want.leaf.as_str() {
            let mut scope = self.stack.clone();
            scope.push(&sig.generics);
            let module = self.base.as_ref().map(|b| {
                let mut v: Vec<&str> = if b.is_empty() { vec![] } else { vec![b.as_str()] };
                v.extend(self.modstack.iter().map(String::as_str));
                v.join("::")
            });
            let recv = sig.receiver().map(|r| match (&r.reference, r.mutability.is_some(), &*r.ty) {
                (Some(_), true, _) => 2,
                (Some(_), false, _) => 1,
                (None, _, syn::Type::Path(p)) if p.path.is_ident("Self") => 0,
                (None, _, syn::Type::Reference(t)) => if t.mutability.is_some() { 2 } else { 1 },
                _ => 9, // `self: Box<Self>` / `Pin<&mut Self>` …: no probe rule here
            });
            self.fns.push(Cand { scope, inputs: sig.inputs.iter().collect(), body, site, output: &sig.output, module, nested: self.body > 0, recv, is_async: sig.asyncness.is_some() });
        }
    }

    fn dark(&mut self, why: impl FnOnce() -> String) {
        if self.opaque.is_none() {
            self.opaque = Some(why());
        }
    }

    /// A macro invocation may make any fn its tokens name, a fn of a COMPUTED name (`fn [<..>]`), and any fn of a type its
    /// tokens name (`bitflags! { struct Flags }` makes `Flags::from_bits`); in an `impl` block it may add any method to
    /// that impl's self type. A local `macro_rules!` is judged again at its definition.
    fn invocation(&mut self, mac: &syn::Macro, impl_self: Option<Option<&str>>) {
        let mut w = HashSet::new();
        let name = mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
        let root = (mac.path.segments.len() > 1).then(|| mac.path.segments[0].ident.to_string());
        if self.want.typing && macro_is_known(root.as_deref(), &name, &self.idx.macros, &self.idx.tainted) {
            fn idents(ts: &proc_macro2::TokenStream, out: &mut HashSet<String>) {
                for tt in ts.clone() {
                    match tt {
                        proc_macro2::TokenTree::Ident(i) => {
                            out.insert(i.to_string());
                        }
                        proc_macro2::TokenTree::Group(g) => idents(&g.stream(), out),
                        _ => {}
                    }
                }
            }
            idents(&mac.tokens, &mut w);
        } else {
            token_words(&mac.tokens, &mut w);
        }
        let mut f = FnNames::default();
        fn_names(&mac.tokens, &mut f);
        let tys = &self.want.tys;
        let names_ty = tys.iter().any(|t| w.contains(t));
        let in_ty = match impl_self {
            Some(Some(t)) => tys.contains(t),
            Some(None) => !tys.is_empty(), // an impl of a self type this reading cannot name
            None => false,
        };
        if w.contains(&self.want.leaf) || f.computed || names_ty || in_ty {
            self.dark(|| format!("mac:{name}"));
        }
    }
}

impl<'a> Visit<'a> for Collect<'a, '_> {
    fn visit_file(&mut self, f: &'a syn::File) {
        self.lists.push(&f.items);
        syn::visit::visit_file(self, f);
        self.lists.pop();
    }
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        match &m.content {
            Some((_, items)) => {
                self.lists.push(items);
                self.modstack.push(m.ident.to_string());
                syn::visit::visit_item_mod(self, m);
                self.modstack.pop();
                self.lists.pop();
            }
            None => syn::visit::visit_item_mod(self, m),
        }
    }
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.sig(&f.sig, Some(&f.block), Site::Free);
        self.body += 1;
        syn::visit::visit_item_fn(self, f);
        self.body -= 1;
    }
    fn visit_item_const(&mut self, c: &'a syn::ItemConst) {
        self.body += 1;
        syn::visit::visit_item_const(self, c);
        self.body -= 1;
    }
    fn visit_item_static(&mut self, c: &'a syn::ItemStatic) {
        self.body += 1;
        syn::visit::visit_item_static(self, c);
        self.body -= 1;
    }
    fn visit_item_impl(&mut self, i: &'a syn::ItemImpl) {
        self.stack.push(&i.generics);
        let generic_self = ty_leaf(&i.self_ty).filter(|l| {
            !i.generics.params.iter().any(|p| matches!(p, syn::GenericParam::Type(t) if t.ident == l.as_str()))
        });
        let tr = i.trait_.as_ref().and_then(|t| t.1.segments.last()).map(|s| s.ident.to_string());
        self.imp.push((tr.clone(), generic_self.clone()));
        for it in &i.items {
            match it {
                syn::ImplItem::Fn(f) => {
                    let site = match &tr {
                        Some(t) => Site::TraitImpl(t.clone(), generic_self.clone()),
                        None => Site::Inherent(generic_self.clone()),
                    };
                    self.sig(&f.sig, Some(&f.block), site);
                }
                syn::ImplItem::Macro(m) => self.invocation(&m.mac, Some(generic_self.as_deref())),
                _ => {}
            }
        }
        syn::visit::visit_item_impl(self, i);
        self.imp.pop();
        self.stack.pop();
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        // the signature was taken by `visit_item_impl` with the impl's generics in scope; walk the body for nested items
        self.body += 1;
        syn::visit::visit_block(self, &f.block);
        self.body -= 1;
    }
    fn visit_impl_item_macro(&mut self, _m: &'a syn::ImplItemMacro) {
        // judged by `visit_item_impl`, which knows the self type
    }
    fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
        self.stack.push(&t.generics);
        let tn = t.ident.to_string();
        for it in &t.items {
            match it {
                syn::TraitItem::Fn(f) => self.sig(&f.sig, f.default.as_ref(), Site::TraitDecl(tn.clone())),
                syn::TraitItem::Macro(m) => self.invocation(&m.mac, Some(Some(tn.as_str()))),
                _ => {}
            }
        }
        self.body += 1;
        for it in &t.items {
            if let syn::TraitItem::Fn(f) = it {
                if let Some(b) = &f.default {
                    syn::visit::visit_block(self, b);
                }
            }
        }
        self.body -= 1;
        self.stack.pop();
    }
    fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
        if s.ident == self.want.leaf.as_str() && matches!(s.fields, syn::Fields::Unnamed(_)) {
            self.ctor = true;
        }
    }
    fn visit_variant(&mut self, v: &'a syn::Variant) {
        if v.ident == self.want.leaf.as_str() {
            self.ctor = true;
        }
    }
    fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
        if !matches!(u.vis, syn::Visibility::Inherited) {
            let idx = self.idx;
            let ext = |r: &str| idx.external_root(r);
            // An external glob cannot supply a method of a type this crate DECLARES (a local item shadows a glob, and the
            // other crate cannot implement for it what the anchor below does not see); a free fn, or a type the crate
            // does not declare, may come through it.
            // SOUNDNESS R1200 — but a declaration shadows a glob only in ITS OWN module: `pub use other::*` at the root beside
            // a `Foo` declared in a private module supplies the root's `Foo`, which is the other crate's. So the exemption
            // holds only where THIS glob's own item list binds the type, uncfg'd (`CANDOR_R1200_GLOB_OFF` restores R1192's
            // crate-wide reading, for falsification only).
            let list: &[syn::Item] = self.lists.last().copied().unwrap_or(&[]);
            let declared = self.want.tys.iter().any(|t| idx.types.contains(t));
            let globs = if candor_report::env::switch("CANDOR_R1200_GLOB_OFF") {
                !declared
            } else {
                !(declared && list_binds(list, &self.want.tys, true))
            };
            if use_may_import(&u.tree, &self.want.leaf, None, &ext, globs) {
                self.dark(|| "use:leaf".to_string());
            } else if self.want.tys.iter().any(|t| use_may_import(&u.tree, t, None, &ext, globs)) {
                self.dark(|| "use:type".to_string());
            } else if !candor_report::env::switch("CANDOR_R1200_MOD_OFF")
                && self.want.mods.iter().any(|m| {
                    let one: HashSet<String> = std::iter::once(m.clone()).collect();
                    use_may_import(&u.tree, m, None, &ext, !list_binds(list, &one, true))
                })
            {
                // SOUNDNESS R1200 — a module the path walks through comes from outside (`pub use other::inner`, or a glob
                // of a list that does not itself declare it)
                self.dark(|| "use:mod".to_string());
            }
        }
    }
    fn visit_item_extern_crate(&mut self, e: &'a syn::ItemExternCrate) {
        // SOUNDNESS R1200 — `pub extern crate other as name;` makes `name::..` the other crate's
        if !matches!(e.vis, syn::Visibility::Inherited) && !candor_report::env::switch("CANDOR_R1200_MOD_OFF") {
            let n = e.rename.as_ref().map(|r| r.1.to_string()).unwrap_or_else(|| e.ident.to_string());
            if n == self.want.leaf || self.want.tys.contains(&n) || self.want.mods.contains(&n) {
                self.dark(|| "extern:crate".to_string());
            }
        }
    }
    fn visit_item_macro(&mut self, m: &'a syn::ItemMacro) {
        match &m.ident {
            Some(id) => {
                // a `macro_rules!` definition: only a fn it can actually name hides the callee
                if let Some(d) = self.idx.macros.get(&id.to_string()) {
                    let leaf = &self.want.leaf;
                    if d.fixed.contains(leaf) || d.computed || d.metavar && self.idx.macro_words.contains(leaf) {
                        self.dark(|| format!("macdef:{id}"));
                    }
                }
            }
            None => {
                self.invocation(&m.mac, None);
                if self.body == 0 && self.foreign.is_none() {
                    let segs: Vec<String> = m.mac.path.segments.iter().map(|s| s.ident.to_string()).collect();
                    let name = segs.last().cloned().unwrap_or_default();
                    let root = (segs.len() > 1).then(|| segs[0].clone());
                    if !macro_is_known(root.as_deref(), &name, &self.idx.macros, &self.idx.tainted) {
                        self.foreign = Some(segs.join("::"));
                    }
                }
            }
        }
    }
}

/// Does this `use` tree bring `leaf` (or a glob) in from a path rooted outside the crate (`external` judges a root)?
fn use_may_import(t: &syn::UseTree, leaf: &str, root: Option<&str>, external: &dyn Fn(&str) -> bool, globs: bool) -> bool {
    let out = |r: Option<&str>| r.is_none_or(external);
    match t {
        syn::UseTree::Path(p) => {
            let r = root.map(str::to_string).unwrap_or_else(|| p.ident.to_string());
            use_may_import(&p.tree, leaf, Some(&r), external, globs)
        }
        syn::UseTree::Name(n) => n.ident == leaf && out(root),
        syn::UseTree::Rename(r) => r.rename == leaf && out(root.or(Some(&r.ident.to_string()))),
        syn::UseTree::Glob(_) => globs && out(root),
        syn::UseTree::Group(g) => g.items.iter().any(|i| use_may_import(i, leaf, root, external, globs)),
    }
}

/// What one candidate allows at input `pos`: `Some(set)` (possibly empty) or `None` (any). `Err(())` when the
/// candidate has no input at `pos` (it is not the callee of a call with that many arguments).
fn cand_allows(c: &Cand<'_>, pos: usize) -> Result<Option<BTreeSet<String>>, ()> {
    let arg = c.inputs.get(pos).ok_or(())?;
    let syn::FnArg::Typed(pt) = arg else { return Ok(None) }; // the receiver: the consumer's type implements this trait
    let generic_names: HashSet<String> = c
        .scope
        .iter()
        .flat_map(|g| g.params.iter())
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            _ => None,
        })
        .collect();
    let mut tn = TyNames::default();
    tn.visit_type(&pt.ty);
    if tn.0.contains("Self") {
        return Ok(None);
    }
    // The bounds reachable from the parameter's type, closed over generics their own arguments name.
    let mut leaves: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut work: Vec<String> = tn.0.iter().filter(|n| generic_names.contains(*n)).cloned().collect();
    // `impl Trait` / `dyn Trait` in the parameter's own type.
    struct Inline<'b>(&'b mut Vec<String>, &'b mut Vec<String>, &'b HashSet<String>);
    impl<'ast> Visit<'ast> for Inline<'_> {
        fn visit_type_impl_trait(&mut self, t: &'ast syn::TypeImplTrait) {
            self.0.extend(bound_leaves(t.bounds.iter()));
            let mut n = TyNames::default();
            for b in &t.bounds {
                n.visit_type_param_bound(b);
            }
            self.1.extend(n.0.into_iter().filter(|x| self.2.contains(x)));
        }
        fn visit_type_trait_object(&mut self, t: &'ast syn::TypeTraitObject) {
            self.0.extend(bound_leaves(t.bounds.iter()));
            let mut n = TyNames::default();
            for b in &t.bounds {
                n.visit_type_param_bound(b);
            }
            self.1.extend(n.0.into_iter().filter(|x| self.2.contains(x)));
        }
    }
    let had_inline = {
        let before = leaves.len();
        Inline(&mut leaves, &mut work, &generic_names).visit_type(&pt.ty);
        leaves.len() != before
    };
    if work.is_empty() && !had_inline {
        return Ok(Some(BTreeSet::new())); // a concrete type: the consumer's value cannot be passed here
    }
    let mentioned_generics: Vec<String> = work.clone();
    while let Some(g) = work.pop() {
        if !seen.insert(g.clone()) {
            continue;
        }
        for gens in &c.scope {
            for p in &gens.params {
                if let syn::GenericParam::Type(t) = p {
                    if t.ident == g.as_str() {
                        leaves.extend(bound_leaves(t.bounds.iter()));
                        let mut n = TyNames::default();
                        for b in &t.bounds {
                            n.visit_type_param_bound(b);
                        }
                        work.extend(n.0.into_iter().filter(|x| generic_names.contains(x) && !seen.contains(x)));
                    }
                }
            }
            if let Some(w) = &gens.where_clause {
                for pred in &w.predicates {
                    if let syn::WherePredicate::Type(pt2) = pred {
                        let mut bn = TyNames::default();
                        bn.visit_type(&pt2.bounded_ty);
                        if bn.0.contains(&g) {
                            leaves.extend(bound_leaves(pt2.bounds.iter()));
                            let mut n = TyNames::default();
                            for b in &pt2.bounds {
                                n.visit_type_param_bound(b);
                            }
                            n.0.extend(bn.0);
                            work.extend(n.0.into_iter().filter(|x| generic_names.contains(x) && !seen.contains(x)));
                        }
                    }
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    for l in &leaves {
        match implied(l) {
            Some(ts) => out.extend(ts.iter().map(|t| t.to_string())),
            None => return Ok(None),
        }
    }
    // A parameter neither whose binding nor whose generic names the body mentions cannot have a member run on it.
    if !out.is_empty() {
        if let Some(b) = c.body {
            let mut w = Words::default();
            w.visit_block(b);
            let mut binds = TyNames::default();
            binds.visit_pat(&pt.pat);
            let used = binds.0.iter().any(|n| w.0.contains(n)) || mentioned_generics.iter().any(|g| w.0.contains(g));
            if !used {
                return Ok(Some(BTreeSet::new()));
            }
        }
    }
    Ok(Some(out))
}

/// SOUNDNESS R1186 — `(kind, target leaf)` pairs a callee can convert a value into; `None` = any.
pub(crate) type ConvTargets = Option<BTreeSet<(String, String)>>;

/// SOUNDNESS R2160 — a proc-macro crate's derives and the helper attributes each declares (`derive_helper_decls`).
type HelperDecls = HashMap<String, Vec<String>>;

/// T2p — a dependency's proc-macro evidence (`DepSigs::t2p_dep_facts`).
#[derive(Default)]
pub(crate) struct T2pDepFacts {
    /// ADT leaves a third-party derive or attribute macro may give a `Drop` (less written destructors and single `Copy` types)
    pub(crate) open_types: std::collections::HashSet<String>,
    /// modules (crate-relative) a proc macro may extend
    pub(crate) pm_mods: std::collections::HashSet<String>,
    /// every fn name the source declares and every name a `use` binds (`*` for any glob): a name in here is not proven hidden
    pub(crate) fn_names: std::collections::HashSet<String>,
}

/// Per-scan cache of parsed dependency sources, keyed by the source directory.
#[derive(Default)]
pub(crate) struct DepSigs {
    /// SOUNDNESS R2064 — `is_proc_macro_dep` answers, per package.
    pm_dep: HashMap<String, bool>,
    idx: HashMap<std::path::PathBuf, Option<SrcIndex>>,
    dirs: HashMap<String, Vec<std::path::PathBuf>>,
    /// SOUNDNESS R1186 — `conversion_targets` answers, per (alias, callee, position).
    conv: HashMap<(String, String, usize), ConvTargets>,
    /// SOUNDNESS R1351 — `trait_declares` answers.
    tdecl: HashMap<(String, String, usize), Option<bool>>,
    /// R1351 — source trees over `TRAIT_SRC_CAP`, which `trait_declares` does not parse.
    too_big: HashMap<std::path::PathBuf, bool>,
    /// SOUNDNESS R1578 — `return_type` answers, per (alias, callee).
    rets: HashMap<(String, String), Option<DepRet>>,
    /// set while `return_type` asks `judged` (`Want::typing`)
    typing: bool,
    /// SOUNDNESS R1578 (round 2, the owner's ruling) — while typing, the ONE source `judged` reads: the version the project's
    /// Cargo.lock pins, present on disk (`lock_source`), never the semver union `source_dirs` falls back to
    typing_dirs: Option<Vec<std::path::PathBuf>>,
    /// per alias: the lock-pinned source (or `None` when there is none to read) — see `lock_source`
    locked: HashMap<String, Option<DepSource>>,
    /// the lock-pinned sources this scan READ to type a value, by package, with how many call sites each typed — the
    /// report's `dependencySources`
    pub(crate) consulted: std::collections::BTreeMap<String, DepSource>,
    /// SOUNDNESS R1627 — `probe_clear` answers, per (consumer dir, method)
    probes: HashMap<(String, String), Result<(), String>>,
    /// SOUNDNESS R1715 — `facade` answers, per package (real name): the paths its root file re-exports from its dependencies
    facades: HashMap<String, Option<std::rc::Rc<Facade>>>,
    /// SOUNDNESS R1739 — `facade_at` answers per SOURCE DIRECTORY, for `distinct_in_tree` (never for a join)
    facades_at: HashMap<std::path::PathBuf, Option<std::rc::Rc<Facade>>>,
    /// T2p — `t2p_dep_facts` answers per SOURCE DIRECTORY
    t2p: HashMap<std::path::PathBuf, Option<std::rc::Rc<T2pDepFacts>>>,
    /// SOUNDNESS R2160 — a proc-macro crate's declared derive helpers (`derive_helpers`), per SOURCE DIRECTORY
    t2p_helpers: HashMap<std::path::PathBuf, Option<std::rc::Rc<HelperDecls>>>,
    /// Bound-dispatch L2 — `declaring_trait_locked` answers, per (alias, trait path, member)
    l2decl: HashMap<(String, String, String), Option<KeyDecl>>,
}

/// `DepSigs::l2_read`: (the asked trait declares the member itself, its qual, the declaring traits as `(package, qual)`).
type L2Read = (bool, String, Vec<(String, String)>);

/// Bound-dispatch L2 (SOUNDNESS R1954 / R1966 / R1976) — what the LOCK-PINNED source of the package a `dispatchesOn` key names
/// says about the key's trait and member (`DepSigs::declaring_trait_locked`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum KeyDecl {
    /// the trait the key names declares the member: the key is the declaring trait's
    Own,
    /// it does not; these supertraits do, as `(package, crate-root-relative qual)` (`("serde_core", "de::Deserialize")`)
    Moved(Vec<(String, String)>),
    /// PROOF: neither the trait nor any trait in its supertrait closure declares the member
    NotDeclared,
}

/// SOUNDNESS R1715 — the re-export surface of the package whose source is at `src_dir` (its manifest's `[lib] path`, or
/// `src/lib.rs`, and the file modules that root declares). `None` when the manifest or the root file cannot be read or parsed.
fn facade_at(src_dir: &Path) -> Option<std::rc::Rc<Facade>> {
    let manifest = std::fs::read_to_string(src_dir.join("Cargo.toml")).ok()?.parse::<toml::Table>().ok()?;
    let lib = manifest.get("lib").and_then(|l| l.get("path")).and_then(|p| p.as_str()).unwrap_or("src/lib.rs");
    let text = std::fs::read_to_string(src_dir.join(lib)).ok()?;
    let file = syn::parse_file(&text).ok()?;
    let norm = |s: &str| s.replace('-', "_");
    let mut deps: HashMap<String, String> = HashMap::new();
    for table in crate::deps::manifest_dependency_tables(&manifest) {
        for (k, v) in table {
            let pkg = v.as_table().and_then(|t| t.get("package")).and_then(|p| p.as_str()).unwrap_or(k);
            deps.insert(norm(k), norm(pkg));
        }
    }
    // a root `extern crate X as Y;` binds `Y` to the dependency `X` everywhere in the crate (the extern prelude)
    for it in &file.items {
        if let syn::Item::ExternCrate(e) = it {
            if let (Some((_, y)), Some(real)) = (&e.rename, deps.get(&e.ident.to_string()).cloned()) {
                deps.insert(y.to_string(), real);
            }
        }
    }
    let mut f = Facade {
        proc_macro: manifest.get("lib").and_then(|l| l.get("proc-macro")).and_then(|p| p.as_bool()) == Some(true),
        ..Facade::default()
    };
    let root_dir = src_dir.join(lib).parent().map(|p| p.to_path_buf());
    if candor_report::env::switch("CANDOR_R1736_OFF") {
        f.walk(&file.items, "", &deps, 0);
    } else {
        f.walk_in(&file.items, "", &deps, 0, root_dir.as_deref(), &mut 0);
    }
    Some(std::rc::Rc::new(f))
}

/// SOUNDNESS R2160 — every `#[proc_macro_derive(Name, attributes(..))]` in the proc-macro crate at `src_dir` (its `src/`, bounded), and
/// every synstructure `decl_derive!([Name, attributes(..)] => f)` (whose expansion is exactly that attribute; not where the crate
/// defines a `decl_derive!` of its own),
/// as `Name` → declared helpers. `None` if a file does not parse or the crate is too large: an undecidable declaration.
fn derive_helper_decls(src_dir: &Path) -> Option<HashMap<String, Vec<String>>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let mut n = 0usize;
    for e in crate::deps::ordered_walk(src_dir.join("src")).into_iter().filter_map(Result::ok) {
        if !(e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "rs")) {
            continue;
        }
        n += 1;
        if n > 512 {
            return None;
        }
        let file = syn::parse_file(&std::fs::read_to_string(e.path()).ok()?).ok()?;
        // a crate that defines its own `decl_derive!` is not read through synstructure's meaning of it
        let own_decl = file.items.iter().any(|it| matches!(it, syn::Item::Macro(m) if m.mac.path.is_ident("macro_rules") && m.ident.as_ref().is_some_and(|i| i == "decl_derive")));
        // the argument list of `#[proc_macro_derive(Name, attributes(a, b))]` (or synstructure's `decl_derive!([Name, attributes(..)] => f)`)
        fn record(ts: proc_macro2::TokenStream, out: &mut HashMap<String, Vec<String>>) {
            use syn::parse::Parser;
            let Ok(ms) = syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated.parse2(ts) else { return };
            let Some(name) = ms.first().and_then(|m| m.path().get_ident()).map(|i| i.to_string()) else { return };
            let mut hs = Vec::new();
            for m in ms.iter().skip(1) {
                if let syn::Meta::List(l) = m {
                    if l.path.is_ident("attributes") {
                        if let Ok(ps) = l.parse_args_with(syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated) {
                            hs.extend(ps.iter().filter_map(|p| p.get_ident()).map(|i| i.to_string()));
                        }
                    }
                }
            }
            out.entry(name).or_default().extend(hs);
        }
        struct V<'a>(&'a mut HashMap<String, Vec<String>>, bool);
        impl<'ast> syn::visit::Visit<'ast> for V<'_> {
            fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
                for a in f.attrs.iter().filter(|a| a.path().is_ident("proc_macro_derive")) {
                    if let syn::Meta::List(l) = &a.meta {
                        record(l.tokens.clone(), self.0);
                    }
                }
                syn::visit::visit_item_fn(self, f);
            }
            fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
                let segs: Vec<String> = m.mac.path.segments.iter().map(|s| s.ident.to_string()).collect();
                let synstructure = segs == ["synstructure", "decl_derive"] || (segs == ["decl_derive"] && !self.1);
                if synstructure {
                    if let Some(proc_macro2::TokenTree::Group(g)) = m.mac.tokens.clone().into_iter().next() {
                        if g.delimiter() == proc_macro2::Delimiter::Bracket {
                            record(g.stream(), self.0);
                        }
                    }
                }
            }
        }
        syn::visit::Visit::visit_file(&mut V(&mut out, own_decl), &file);
    }
    Some(out)
}

/// SOUNDNESS R1715 — what a dependency's ROOT FILE re-exports from ITS OWN dependencies, read from the lock-pinned source:
/// serde 1.0.228's `pub use serde_core::{de, ser, Deserialize, Serialize, ..};` (written inside the zero-argument
/// `macro_rules! crate_root` its root invokes as `crate_root!();`). Every path value is headed by the REAL package name of
/// one of the facade's own manifest dependencies (a `package =` rename and a root `extern crate X as Y;` are followed); a
/// head that is not one of its dependencies (a local module, std) is not recorded. Every `#[cfg]` arm is kept: the reading
/// may only add a join (SPEC §2 ⟨0.42⟩ `dependencySources`, "THE READING MAY ONLY ADD").
#[derive(Default, Debug)]
pub(crate) struct Facade {
    /// `{module path}::{name}` (root items: `{name}`) -> the dependency paths that name re-exports
    pub(crate) names: HashMap<String, Vec<String>>,
    /// module path (`""` the root) -> the dependency paths it glob-re-exports (`pub use dep::m::*;`)
    pub(crate) globs: HashMap<String, Vec<String>>,
    /// the names the root file itself DECLARES in each module (an item shadows a glob in rustc)
    pub(crate) declared: std::collections::HashSet<String>,
    /// SOUNDNESS R1743 — the package is a `proc-macro` crate (`[lib] proc-macro = true`): it exports macros only, never a
    /// trait, so a facade's same-named re-export from it (`pub use serde_derive::Serialize`) is the derive, not the owner
    pub(crate) proc_macro: bool,
    /// SOUNDNESS R1748 — `{module}::{Trait}` for a trait a `macro_rules!` DEFINED in that module emits at its transcriber's top
    /// level and that module INVOKES (serde_core's `declare_error_trait!(Error: ..)` in both `de` and `ser`). Read only by the
    /// distinctness proofs (`declares_own_at`), never by a join.
    pub(crate) macro_declared: std::collections::HashSet<String>,
    /// SOUNDNESS R1748 — the same three facts for PRIVATE modules (`mod std_error;`), walked with their own file budget so the
    /// public surface's reading is unchanged. A private module's path is no consumer's spelling, so no join reads these; the
    /// distinctness proofs do (an item in a private module is still an item, and a `pub use` there still makes it a re-export).
    pub(crate) pdeclared: std::collections::HashSet<String>,
    pub(crate) pnames: HashMap<String, Vec<String>>,
    pub(crate) pglobs: HashMap<String, Vec<String>>,
    /// SOUNDNESS R1748 — `{module}::{Trait}` -> the fn members that declaration writes (plain or macro-emitted, public or
    /// private). A trait path with no entry has an unknown member list.
    pub(crate) trait_members: HashMap<String, std::collections::HashSet<String>>,
    private: bool,
    private_files: usize,
}

/// SOUNDNESS R1736 — the most module FILES one facade read follows (a facade is a re-export surface, not a whole crate).
const FACADE_FILE_CAP: usize = 256;

/// SOUNDNESS R1715 — a `macro_rules!` whose FIRST arm has an empty matcher: its transcriber, which an empty invocation
/// (`crate_root!();`) re-emits verbatim. Any other shape is `None` (its expansion is not read).
fn zero_arg_transcriber(ts: &proc_macro2::TokenStream) -> Option<proc_macro2::TokenStream> {
    use proc_macro2::TokenTree as T;
    let toks: Vec<T> = ts.clone().into_iter().collect();
    match (toks.first(), toks.get(1), toks.get(2), toks.get(3)) {
        (Some(T::Group(m)), Some(T::Punct(eq)), Some(T::Punct(gt)), Some(T::Group(t)))
            if eq.as_char() == '=' && gt.as_char() == '>' && m.stream().is_empty() =>
        {
            Some(t.stream())
        }
        _ => None,
    }
}

impl Facade {
    fn walk(&mut self, items: &[syn::Item], module: &str, deps: &HashMap<String, String>, depth: usize) {
        self.walk_in(items, module, deps, depth, None, &mut 0);
    }

    /// SOUNDNESS R1736 — `dir` is the directory a `mod x;` declared in `items` is read from (rustc's rule: the root file's
    /// directory, `<dir>/x.rs` or `<dir>/x/mod.rs`, a `#[path]` relative to `dir`), `files` the number of module files read
    /// so far (bounded by `FACADE_FILE_CAP`). `None`: only the item tree in hand is walked (the R1715 reading).
    fn walk_in(
        &mut self,
        items: &[syn::Item],
        module: &str,
        deps: &HashMap<String, String>,
        depth: usize,
        dir: Option<&std::path::Path>,
        files: &mut usize,
    ) {
        let key = |n: &str| if module.is_empty() { n.to_string() } else { format!("{module}::{n}") };
        let mut zero: HashMap<String, proc_macro2::TokenStream> = HashMap::new();
        for it in items {
            if let syn::Item::Macro(m) = it {
                if let (Some(id), true) = (&m.ident, m.mac.path.is_ident("macro_rules")) {
                    if let Some(t) = zero_arg_transcriber(&m.mac.tokens) {
                        zero.insert(id.to_string(), t);
                    }
                }
            }
            // SOUNDNESS R1739 — …and a zero-argument `macro_rules!` defined in a `#[macro_use] mod x;` FILE module of this
            // level: serde_core 1.0.228 defines `crate_root!` in `src/crate_root.rs` (`#[macro_use] mod crate_root;`) and
            // invokes it at the root, so its `pub mod de;` was never seen and `de::Visitor` read as undeclared.
            if let (syn::Item::Mod(m), Some(d)) = (it, dir) {
                if m.content.is_none() && m.attrs.iter().any(|a| a.path().is_ident("macro_use"))
                    && !candor_report::env::switch("CANDOR_R1739_OFF")
                {
                    let name = m.ident.to_string();
                    let a = d.join(format!("{name}.rs"));
                    let file = if a.is_file() { a } else { d.join(&name).join("mod.rs") };
                    if let Some(f) = std::fs::read_to_string(&file).ok().and_then(|t| syn::parse_file(&t).ok()) {
                        for it2 in &f.items {
                            if let syn::Item::Macro(m2) = it2 {
                                if let (Some(id), true) = (&m2.ident, m2.mac.path.is_ident("macro_rules")) {
                                    if let Some(t) = zero_arg_transcriber(&m2.mac.tokens) {
                                        zero.entry(id.to_string()).or_insert(t);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // SOUNDNESS R1748 — the trait names each `macro_rules!` of this level emits at the top of a transcriber (`pub trait
        // Error ..`, not one nested in a `mod {}`), and the ones this level invokes.
        let mut decl_macros: HashMap<String, Vec<(String, std::collections::HashSet<String>)>> = HashMap::new();
        for it in items {
            if let syn::Item::Macro(m) = it {
                if let (Some(id), true) = (&m.ident, m.mac.path.is_ident("macro_rules")) {
                    let mut names = Vec::new();
                    for tt in m.mac.tokens.clone() {
                        let proc_macro2::TokenTree::Group(g) = tt else { continue };
                        if g.delimiter() != proc_macro2::Delimiter::Brace && g.delimiter() != proc_macro2::Delimiter::Parenthesis {
                            continue;
                        }
                        let toks: Vec<proc_macro2::TokenTree> = g.stream().into_iter().collect();
                        for (i, w) in toks.windows(2).enumerate() {
                            if let (proc_macro2::TokenTree::Ident(a), proc_macro2::TokenTree::Ident(b)) = (&w[0], &w[1]) {
                                if a == "trait" {
                                    // the members: `fn <ident>` at the top of the trait's body, the first brace group after it
                                    let mut mem = std::collections::HashSet::new();
                                    if let Some(body) = toks[i + 2..].iter().find_map(|t| match t {
                                        proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace => Some(g.stream()),
                                        _ => None,
                                    }) {
                                        let bt: Vec<proc_macro2::TokenTree> = body.into_iter().collect();
                                        for w2 in bt.windows(2) {
                                            if let (proc_macro2::TokenTree::Ident(f), proc_macro2::TokenTree::Ident(n)) = (&w2[0], &w2[1]) {
                                                if f == "fn" {
                                                    mem.insert(n.to_string());
                                                }
                                            }
                                        }
                                    }
                                    names.push((b.to_string(), mem));
                                }
                            }
                        }
                    }
                    if !names.is_empty() {
                        decl_macros.insert(id.to_string(), names);
                    }
                }
            }
        }
        for it in items {
            if let syn::Item::Macro(m) = it {
                if m.ident.is_none() {
                    if let Some(ns) = m.mac.path.get_ident().and_then(|i| decl_macros.get(&i.to_string())) {
                        for (n, mem) in ns {
                            self.trait_members.entry(key(n)).or_default().extend(mem.iter().cloned());
                            if self.private { self.pdeclared.insert(key(n)); } else { self.macro_declared.insert(key(n)); }
                        }
                    }
                }
            }
        }
        for it in items {
            match it {
                syn::Item::Use(u) if matches!(u.vis, syn::Visibility::Public(_)) => {
                    let mut out = Vec::new();
                    flat_use(&u.tree, Vec::new(), &mut out);
                    for (bound, path) in out {
                        let Some(head) = path.first() else { continue };
                        let Some(real) = deps.get(head.as_str()) else { continue };
                        let mut p = vec![real.clone()];
                        p.extend(path[1..].iter().cloned());
                        match bound {
                            Some(b) if self.private => self.pnames.entry(key(&b)).or_default().push(p.join("::")),
                            None if self.private => self.pglobs.entry(module.to_string()).or_default().push(p.join("::")),
                            Some(b) => self.names.entry(key(&b)).or_default().push(p.join("::")),
                            None => self.globs.entry(module.to_string()).or_default().push(p.join("::")),
                        }
                    }
                }
                syn::Item::ExternCrate(e) if matches!(e.vis, syn::Visibility::Public(_)) => {
                    let x = e.ident.to_string();
                    let y = e.rename.as_ref().map(|(_, r)| r.to_string()).unwrap_or_else(|| x.clone());
                    if let Some(real) = deps.get(x.as_str()) {
                        if self.private { self.pnames.entry(key(&y)).or_default().push(real.clone()); } else { self.names.entry(key(&y)).or_default().push(real.clone()); }
                    }
                }
                syn::Item::Mod(m) => {
                    let name = m.ident.to_string();
                    if self.private { self.pdeclared.insert(key(&name)); } else { self.declared.insert(key(&name)); }
                    if !self.private && !matches!(m.vis, syn::Visibility::Public(_)) {
                        // SOUNDNESS R1748 — a private module is walked for the proofs only, on its own budget
                        if candor_report::env::switch("CANDOR_R1748_OFF") {
                            continue;
                        }
                        self.private = true;
                        let mut pf = self.private_files;
                        self.walk_in(std::slice::from_ref(it), module, deps, depth, dir, &mut pf);
                        self.private_files = pf;
                        self.private = false;
                        continue;
                    }
                    match &m.content {
                        Some((_, inner)) => {
                            let sub = dir.map(|d| d.join(&name));
                            self.walk_in(inner, &key(&name), deps, depth, sub.as_deref(), files);
                        }
                        // SOUNDNESS R1736 — a FILE module (`pub mod body;`, hyper 1.x re-exports `http_body::Body` in
                        // `src/body/mod.rs`). Unread, "no matching re-export" was taken as proof the traits are distinct: reqwest's
                        // `impl hyper::body::Body` missed `http_body#Body::poll_frame` WITH a lockfile.
                        None => {
                            let Some(d) = dir else { continue };
                            if *files >= FACADE_FILE_CAP || depth >= 8 {
                                continue;
                            }
                            let explicit = m.attrs.iter().find(|a| a.path().is_ident("path")).and_then(|a| match &a.meta {
                                syn::Meta::NameValue(nv) => match &nv.value {
                                    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(d.join(s.value())),
                                    _ => None,
                                },
                                _ => None,
                            });
                            let (file, sub) = match explicit {
                                Some(f) => {
                                    let sub = f.parent().map(|p| p.to_path_buf());
                                    (f, sub)
                                }
                                None => {
                                    let a = d.join(format!("{name}.rs"));
                                    if a.is_file() {
                                        (a, Some(d.join(&name)))
                                    } else {
                                        let b = d.join(&name).join("mod.rs");
                                        (b, Some(d.join(&name)))
                                    }
                                }
                            };
                            let Ok(text) = std::fs::read_to_string(&file) else { continue };
                            let Ok(f) = syn::parse_file(&text) else { continue };
                            *files += 1;
                            if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
                                eprintln!("DSFACADEMOD\t{}\t{}", key(&name), file.display()); // §E1 REACH COUNTER
                            }
                            self.walk_in(&f.items, &key(&name), deps, depth + 1, sub.as_deref(), files);
                        }
                    }
                }
                syn::Item::Macro(m) if m.ident.is_none() && m.mac.tokens.is_empty() && depth < 4 => {
                    let Some(name) = m.mac.path.get_ident().map(|i| i.to_string()) else { continue };
                    let Some(t) = zero.get(&name) else { continue };
                    if let Ok(x) = syn::parse2::<Items>(t.clone()) {
                        self.walk_in(&x.0, module, deps, depth + 1, dir, files);
                    }
                }
                other => {
                    if let syn::Item::Trait(t) = other {
                        let e = self.trait_members.entry(key(&t.ident.to_string())).or_default();
                        for ti in &t.items {
                            if let syn::TraitItem::Fn(f) = ti {
                                e.insert(f.sig.ident.to_string());
                            }
                        }
                    }
                    if let Some(n) = crate::decls::declared_item_name(other, true) {
                        if self.private { self.pdeclared.insert(key(&n)); continue; }
                        self.declared.insert(key(&n));
                    }
                }
            }
        }
    }
}

/// A `use` tree flattened to `(bound name, path segments)`; a glob is `(None, base)`. `self` in a group binds the group's
/// own path under its last segment.
fn flat_use(t: &syn::UseTree, pre: Vec<String>, out: &mut Vec<(Option<String>, Vec<String>)>) {
    match t {
        syn::UseTree::Path(p) => {
            let mut v = pre;
            v.push(p.ident.to_string());
            flat_use(&p.tree, v, out);
        }
        syn::UseTree::Name(n) if n.ident == "self" => {
            if let Some(last) = pre.last().cloned() {
                out.push((Some(last), pre));
            }
        }
        syn::UseTree::Name(n) => {
            let mut v = pre;
            v.push(n.ident.to_string());
            out.push((Some(n.ident.to_string()), v));
        }
        syn::UseTree::Rename(r) => {
            let mut v = pre;
            if r.ident != "self" {
                v.push(r.ident.to_string());
            }
            if r.rename != "_" {
                out.push((Some(r.rename.to_string()), v));
            }
        }
        syn::UseTree::Glob(_) => out.push((None, pre)),
        syn::UseTree::Group(g) => {
            for i in &g.items {
                flat_use(i, pre.clone(), out);
            }
        }
    }
}

/// SOUNDNESS R1578 — one dependency source the scan read to type a value (the report's `dependencySources` element).
#[derive(Clone, Debug)]
pub(crate) struct DepSource {
    pub(crate) package: String,
    pub(crate) version: String,
    /// `registry` (the lock's `registry+` source, read from `$CARGO_HOME/registry/src`) or `path` (a lock entry with no
    /// `source`, read at the manifest's `path`)
    pub(crate) origin: &'static str,
    pub(crate) dir: std::path::PathBuf,
    /// call sites this source typed
    pub(crate) typed: u32,
}

/// SOUNDNESS R1351 — the CLOSED method lists of the std traits a package trait commonly names as a supertrait, and their
/// own supertraits. A trait absent from this table is unknown (`None`), which is what keeps it a denylist of proofs:
/// `Iterator`, `Future`, `Read`, `Hasher`, … have members this table does not list, so a supertrait naming one proves
/// nothing.
fn std_trait_members(leaf: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match leaf {
        "Sized" | "Send" | "Sync" | "Unpin" | "UnwindSafe" | "RefUnwindSafe" | "Fn" | "FnMut" | "FnOnce" => (&[], &[]),
        "Copy" => (&[], &["Clone"]),
        "Clone" => (&["clone", "clone_from"], &[]),
        "PartialEq" => (&["eq", "ne"], &[]),
        "Eq" => (&[], &["PartialEq"]),
        "PartialOrd" => (&["partial_cmp", "lt", "le", "gt", "ge"], &["PartialEq"]),
        "Ord" => (&["cmp", "max", "min", "clamp"], &["Eq", "PartialOrd"]),
        "Hash" => (&["hash", "hash_slice"], &[]),
        "Debug" | "Display" | "LowerHex" | "UpperHex" | "Octal" | "Binary" | "Pointer" | "LowerExp" | "UpperExp" => (&["fmt"], &[]),
        "Default" => (&["default"], &[]),
        "Add" => (&["add"], &[]),
        "Sub" => (&["sub"], &[]),
        "Mul" => (&["mul"], &[]),
        "Div" => (&["div"], &[]),
        "Rem" => (&["rem"], &[]),
        "Neg" => (&["neg"], &[]),
        "Not" => (&["not"], &[]),
        "BitAnd" => (&["bitand"], &[]),
        "BitOr" => (&["bitor"], &[]),
        "BitXor" => (&["bitxor"], &[]),
        "Shl" => (&["shl"], &[]),
        "Shr" => (&["shr"], &[]),
        "AddAssign" => (&["add_assign"], &[]),
        "SubAssign" => (&["sub_assign"], &[]),
        "MulAssign" => (&["mul_assign"], &[]),
        "DivAssign" => (&["div_assign"], &[]),
        "RemAssign" => (&["rem_assign"], &[]),
        "BitAndAssign" => (&["bitand_assign"], &[]),
        "BitOrAssign" => (&["bitor_assign"], &[]),
        "BitXorAssign" => (&["bitxor_assign"], &[]),
        "ShlAssign" => (&["shl_assign"], &[]),
        "ShrAssign" => (&["shr_assign"], &[]),
        "From" => (&["from"], &[]),
        "Into" => (&["into"], &[]),
        "TryFrom" => (&["try_from"], &[]),
        "TryInto" => (&["try_into"], &[]),
        "AsRef" => (&["as_ref"], &[]),
        "AsMut" => (&["as_mut"], &[]),
        "Borrow" => (&["borrow"], &[]),
        "BorrowMut" => (&["borrow_mut"], &["Borrow"]),
        "Deref" => (&["deref"], &[]),
        "DerefMut" => (&["deref_mut"], &["Deref"]),
        "ToString" => (&["to_string"], &[]),
        "ToOwned" => (&["to_owned", "clone_into"], &[]),
        "FromStr" => (&["from_str"], &[]),
        "Sum" => (&["sum"], &[]),
        "Product" => (&["product"], &[]),
        "Drop" => (&["drop"], &[]),
        "Error" => (&["source", "description", "cause", "provide"], &["Debug", "Display"]),
        _ => return None,
    })
}

/// R1351 — the largest dependency source `trait_declares` parses (bytes of `.rs`).
const TRAIT_SRC_CAP: u64 = 24 * 1024 * 1024;

fn src_bytes(d: &Path) -> u64 {
    walkdir::WalkDir::new(d)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "rs"))
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

/// R1351 — whether a std trait (by leaf) has `member`, through its own closed list and its std supertraits. `None` when
/// the table does not know the trait.
fn std_trait_has(leaf: &str, member: &str, depth: usize) -> Option<bool> {
    if depth > 8 {
        return None;
    }
    let (ms, sup) = std_trait_members(leaf)?;
    if ms.contains(&member) {
        return Some(true);
    }
    for s in sup {
        if std_trait_has(s, member, depth + 1)? {
            return Some(true);
        }
    }
    Some(false)
}

impl DepSigs {
    /// The source directories of the dependency the consumer at `dir` spells `alias` (real package `real`): a manifest
    /// `path` (own manifest, then the workspace root's `[workspace.dependencies]`), else every registry checkout the
    /// lockfile names. Empty when none is found.
    fn source_dirs(&mut self, dir: &str, alias: &str, real: &str) -> Vec<std::path::PathBuf> {
        if let Some(v) = self.dirs.get(alias) {
            return v.clone();
        }
        let norm = |s: &str| s.replace('-', "_");
        let mut out: Vec<std::path::PathBuf> = Vec::new();
        let root = crate::deps::find_workspace_root(Path::new(dir));
        let mut manifests: Vec<std::path::PathBuf> = vec![Path::new(dir).to_path_buf()];
        if let Some(r) = &root {
            manifests.push(r.clone());
        }
        let mut reqs: Vec<String> = Vec::new();
        'm: for m in &manifests {
            let Ok(text) = std::fs::read_to_string(m.join("Cargo.toml")) else { continue };
            let Ok(doc) = text.parse::<toml::Table>() else { continue };
            for table in crate::deps::manifest_dependency_tables(&doc) {
                for (k, v) in table {
                    if norm(k) != alias {
                        continue;
                    }
                    if let Some(p) = v.as_table().and_then(|t| t.get("path")).and_then(|p| p.as_str()) {
                        out.push(m.join(p));
                        break 'm;
                    }
                    if let Some(r) = v.as_str().or_else(|| v.as_table().and_then(|t| t.get("version")).and_then(|r| r.as_str())) {
                        reqs.push(r.to_string());
                    }
                }
            }
        }
        if out.is_empty() {
            let regs = crate::deps::dirs_cargo_registry_src();
            let mut lock_dirs = vec![Path::new(dir).to_path_buf()];
            if let Some(r) = &root {
                lock_dirs.push(r.clone());
            }
            for ld in lock_dirs {
                let Ok(lock) = std::fs::read_to_string(ld.join("Cargo.lock")) else { continue };
                let mut name = String::new();
                for line in lock.lines() {
                    let l = line.trim();
                    if l.starts_with('[') {
                        name.clear();
                    } else if let Some(v) = l.strip_prefix("name = ") {
                        name = v.trim_matches('"').to_string();
                    } else if let Some(v) = l.strip_prefix("version = ") {
                        if norm(&name) == real {
                            let v = v.trim_matches('"');
                            if let Some(p) = regs.iter().map(|r| r.join(format!("{name}-{v}"))).find(|p| p.is_dir()) {
                                if !out.contains(&p) {
                                    out.push(p);
                                }
                            }
                        }
                    }
                }
                if !out.is_empty() {
                    break;
                }
            }
        }
        // No lockfile entry (a library tree, a registry checkout): every registry checkout of the package that is
        // semver-compatible with a manifest requirement — a UNION, so the narrowing must hold for each of them.
        if out.is_empty() && !reqs.is_empty() {
            let compat = |v: &[u64]| -> Vec<u64> {
                match v {
                    [0, 0, p, ..] => vec![0, 0, *p],
                    [0, m, ..] => vec![0, *m],
                    [x, ..] => vec![*x],
                    _ => vec![],
                }
            };
            let nums = |s: &str| -> Vec<u64> {
                let s = s.trim_start_matches(|c: char| "^=~> ".contains(c));
                let core = s.split(['-', '+', ',', ' ']).next().unwrap_or("");
                let mut v: Vec<u64> = core.split('.').map_while(|x| x.parse().ok()).collect();
                v.resize(3, 0);
                v
            };
            for r in &reqs {
                if r.contains('*') || r.contains('<') || r.contains(',') {
                    continue; // a range this reading cannot bound: no narrowing source from it
                }
                let want = compat(&nums(r));
                for reg in crate::deps::dirs_cargo_registry_src() {
                    // SOUNDNESS R1722 — filesystem order is not a property of the tree.
                    let mut ents: Vec<_> = std::fs::read_dir(&reg).into_iter().flatten().flatten().collect();
                    if !candor_report::env::switch("CANDOR_R1722_OFF") {
                        ents.sort_by_key(|e| e.file_name());
                    }
                    for e in ents {
                        let n = e.file_name().to_string_lossy().to_string();
                        let Some((name, ver)) = n.rsplit_once('-').filter(|(_, v)| v.chars().next().is_some_and(|c| c.is_ascii_digit())) else { continue };
                        if norm(name) == real && !ver.contains('-') && compat(&nums(ver)) == want && !out.contains(&e.path()) {
                            out.push(e.path());
                        }
                    }
                }
            }
        }
        self.dirs.insert(alias.to_string(), out.clone());
        out
    }

    fn index(&mut self, src: &Path) -> Option<&SrcIndex> {
        if !self.idx.contains_key(src) {
            let v = SrcIndex::build(src);
            self.idx.insert(src.to_path_buf(), v);
        }
        self.idx.get(src).and_then(|o| o.as_ref())
    }

    /// SOUNDNESS R1192 — the callee's definitions in every source of the dependency, judged per ITEM, then `judge` asked of
    /// each: `Some(answer)` (the union; empty is a proof that nothing runs) or `None` ("any"), with the reason for the reach
    /// counter. The shared rules of `allowed` and `conversion_targets`:
    ///   * a `proc-macro` crate exports no runtime item, so no call lands in it (a consumer's misread path, `use
    ///     thiserror::Error` beside a local `Error`): nothing runs;
    ///   * the callee is unreadable when a definition of it may be somewhere this reading cannot see — a file that does not
    ///     parse and names it, a `pub use` of it (or its type, or a glob) from outside the crate, a `macro_rules!` that can
    ///     name it (a fixed `fn leaf`, a `fn $name` whose name some macro token supplies, a computed name), a macro
    ///     invocation naming it or its type, or one in an `impl` of its type;
    ///   * a callee on a TYPE (`LocalSet::spawn_local`) must have an INHERENT definition the source shows on that type (or
    ///     the path names the trait, `Trait::m`): otherwise the method that runs may be any trait's of that name in scope
    ///     at the consumer, through a blanket impl (`Digest::update`), or derived. Its candidates are that type's methods, every
    ///     blanket impl's, and every local trait's declaration; a free fn's are the free fns of that name;
    ///   * a tuple struct / variant of that name with no fn of it is a constructor: nothing runs.
    fn judged<T: Ord + Clone>(
        &mut self,
        dir: &str,
        alias: &str,
        real: &str,
        callee: &str,
        pos: usize,
        judge: impl Fn(&Cand<'_>, usize) -> Result<Option<BTreeSet<T>>, ()>,
    ) -> (Option<BTreeSet<T>>, String) {
        // SOUNDNESS R1200 — a `.` before the callee marks a METHOD-CALL site (`scan.rs`)
        let (method_site, callee) = match callee.strip_prefix('.') {
            Some(c) => (true, c),
            None => (false, callee),
        };
        let segs: Vec<&str> = callee.split("::").collect();
        let leaf = segs.last().copied().unwrap_or(callee).to_string();
        let typing = self.typing;
        let srcs = match &self.typing_dirs {
            Some(d) => d.clone(),
            None => self.source_dirs(dir, alias, real),
        };
        if srcs.is_empty() {
            return (None, "nosrc".into());
        }
        let mut out = BTreeSet::new();
        for s in srcs {
            let Some(idx) = self.index(&s) else { return (None, "unreadable".into()) };
            if idx.proc_macro {
                continue;
            }
            let ty_seg = (segs.len() >= 2).then(|| segs[segs.len() - 2]).filter(|t| {
                idx.types.contains(*t) || t.chars().next().is_some_and(char::is_uppercase) || !idx.local_names.contains(*t)
            });
            let mods: Vec<String> = segs[..segs.len() - 1 - usize::from(ty_seg.is_some())].iter().map(|s| s.to_string()).collect();
            let want = Want { leaf: leaf.clone(), tys: ty_seg.map(|t| idx.type_names(t)).unwrap_or_default(), mods, typing };
            for (text, w) in &idx.unparsed {
                if w.contains(&want.leaf) || want.tys.iter().any(|t| w.contains(t)) || w.contains("macro_rules") || text.contains("::*") {
                    return (None, "parse".into());
                }
            }
            let mut c = Collect {
                idx, want: &want, stack: Vec::new(), imp: Vec::new(), fns: Vec::new(), ctor: false, opaque: None,
                lists: Vec::new(), body: 0, foreign: None, base: None, modstack: Vec::new(),
            };
            for (i, f) in idx.files.iter().enumerate() {
                c.base = idx.file_mods.get(i).cloned().flatten();
                c.modstack.clear();
                c.visit_file(f);
            }
            if let Some(why) = c.opaque {
                return (None, why);
            }
            // SOUNDNESS R1200 — a FREE fn's candidates are the free fns of its name, and a foreign item macro may have made one
            // this reading never sees, in any module (`mmac::make_free!()` at the root beside a visible `twin::f`); its tokens
            // name nothing, so `invocation` cannot see it. Methods too: a foreign macro can write `impl crate::Foo<B> { fn m }`
            // beside a visible `impl Foo<A> { fn m }` (distinct instantiations are not duplicates). Measured: applying it to
            // methods as well costs 1 more newly-`Unknown` row over the chained corpus, so the duplicate-definition argument
            // is not leaned on.
            if !candor_report::env::switch("CANDOR_R1200_FMAC_OFF") {
                if let Some(m) = &c.foreign {
                    return (None, format!("fmac:{m}"));
                }
            }
            if c.fns.is_empty() && c.ctor {
                continue;
            }
            let tys = &want.tys;
            let (cands, anchored): (Vec<&Cand<'_>>, bool) = if tys.is_empty() {
                let v: Vec<&Cand<'_>> = c.fns.iter().filter(|x| x.site == Site::Free).collect();
                let a = !v.is_empty();
                (v, a)
            } else {
                let on = |o: &Option<String>| o.as_ref().is_some_and(|t| tys.contains(t));
                let v: Vec<&Cand<'_>> = c
                    .fns
                    .iter()
                    .filter(|x| match &x.site {
                        Site::Free => false,
                        Site::Inherent(t) => on(t),
                        Site::TraitImpl(tr, t) => t.is_none() || on(t) || tys.contains(tr),
                        Site::TraitDecl(_) => true,
                    })
                    .collect();
                let a = v.iter().any(|x| match &x.site {
                    Site::Inherent(t) => on(t),
                    // a trait impl on the type does not anchor: another trait of the same method name, in scope at the
                    // consumer and blanket-implemented, may be the one that runs
                    Site::TraitImpl(tr, _) => tys.contains(tr),
                    Site::TraitDecl(tr) => tys.contains(tr),
                    Site::Free => false,
                });
                (v, a)
            };
            if !anchored {
                return (None, format!("noanchor:{}", c.fns.len()));
            }
            // SOUNDNESS R1200 — at a METHOD-CALL site the anchor does not settle which `m` runs. Method resolution probes the
            // receiver by value, then `&`, then `&mut`, and takes the FIRST step any method matches; an inherent method wins only
            // against a trait method found at the SAME step. So a by-value `fn m(self, ..)` of any trait in scope at the consumer
            // (a blanket `impl<T> Ext for T` in a third crate, never in this source) beats an inherent `fn m(&self, ..)` on a
            // value receiver — and which step the inherent sits at depends on the receiver's reference-ness, which the site does
            // not carry. A path call (`Type::m(..)`) has no such probe: the inherent is the callee.
            if method_site && !candor_report::env::switch("CANDOR_R1200_METH_OFF") {
                return (None, "meth:probe".into());
            }
            let mut fitted = 0usize;
            for cand in cands {
                match judge(cand, pos) {
                    Ok(Some(set)) => {
                        fitted += 1;
                        out.extend(set);
                    }
                    Ok(None) => return (None, "bound".into()),
                    Err(()) => {}
                }
            }
            if fitted == 0 {
                return (None, "arity".into());
            }
        }
        (Some(out), "read".into())
    }

    fn say(&self, what: &str, alias: &str, callee: &str, pos: usize, why: &str) {
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
            eprintln!("DSWHY\t{what}\t{alias}\t{callee}\t{pos}\t{why}"); // §E1 REACH COUNTER
        }
    }

    /// The std-witness traits the dependency's callee (`callee`, the path after the crate) can run on the value at
    /// argument position `pos` (the receiver is 0 for a method). `None` = cannot narrow.
    pub(crate) fn allowed(&mut self, dir: &str, alias: &str, real: &str, callee: &str, pos: usize) -> Option<BTreeSet<String>> {
        let (v, why) = self.judged(dir, alias, real, callee, pos, cand_allows);
        self.say("allo", alias, callee, pos, &why);
        v
    }

    /// SOUNDNESS R1351 / R1353 — does the dependency's trait `leaf` (as the dependency spelled `alias`, real package `real`)
    /// declare a METHOD named `member`, itself or through a supertrait? Read from the trait's own declaration in the
    /// dependency's SOURCE — the authority, rather than a list of member names (§G). `Some(false)` is a PROOF: every
    /// declaration of that leaf in every source of the package was read, none declares the member, and every supertrait
    /// was either read the same way (a trait of this package) or is a std trait whose member list is closed and known
    /// (`std_trait_members`). Every doubt is `None`: no source, no declaration of the leaf (re-exported from elsewhere, or
    /// macro-made), a file that does not parse and names it, a macro anywhere naming it, a macro item in the trait body, a
    /// supertrait of another package or an unlisted std trait. A caller may narrow on `Some(false)` only.
    pub(crate) fn trait_declares(&mut self, dir: &str, alias: &str, real: &str, leaf: &str, member: &str) -> Option<bool> {
        let key = (format!("\u{1}tdecl\u{1}{alias}\u{1}{leaf}"), member.to_string(), 0usize);
        if let Some(v) = self.tdecl.get(&key) {
            return *v;
        }
        let dirs = self.source_dirs(dir, alias, real);
        // A source in which the leaf is not even NAMED is a version of the package that does not have the trait; the key came
        // from code that compiled against one that does, so that source says nothing. All such (or none) is a doubt.
        let mut answer: Option<bool> = None;
        let mut read_one = false;
        for d in &dirs {
            // A COST bound, and a doubt rather than a proof: a source tree this large (the `windows` bindings) is not
            // parsed for a reason string — the key is named.
            let big = match self.too_big.get(d) {
                Some(b) => *b,
                None => {
                    let b = !self.idx.contains_key(d.as_path()) && src_bytes(d) > TRAIT_SRC_CAP;
                    self.too_big.insert(d.clone(), b);
                    b
                }
            };
            if big {
                answer = None;
                break;
            }
            let a = match self.index(d) {
                Some(ix) if !ix.names_leaf(leaf) => continue,
                Some(ix) => ix.trait_answer(leaf, member, 0),
                None => None,
            };
            match a {
                Some(true) => {
                    answer = Some(true);
                    break;
                }
                Some(false) if !read_one || answer == Some(false) => answer = Some(false),
                _ => answer = None,
            }
            read_one = true;
            if answer.is_none() {
                break;
            }
        }
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
            eprintln!("DSTRAIT\t{alias}\t{leaf}\t{member}\t{answer:?}"); // §E1 REACH COUNTER
        }
        self.tdecl.insert(key, answer);
        answer
    }

    /// SOUNDNESS F3 — `SrcIndex::member_returns_std` over every source of the package: `Some(true)` only if every source that
    /// declares the member says so.
    pub(crate) fn returns_std(&mut self, dir: &str, alias: &str, real: &str, leaf: &str, method: &str) -> Option<bool> {
        let dirs = self.source_dirs(dir, alias, real);
        let mut any = false;
        for d in &dirs {
            if self.too_big.get(d).copied().unwrap_or(false) {
                return None;
            }
            match self.index(d).map(|ix| ix.member_returns_std(leaf, method)) {
                Some(Some(true)) => any = true,
                Some(None) if self.index(d).is_some_and(|ix| ix.names_leaf(leaf)) => return None,
                Some(None) => {}
                _ => return None,
            }
        }
        any.then_some(true)
    }

    /// SOUNDNESS F1 (Fable REVIEW rust0416) — `SrcIndex::assoc_bound_declares` over every source of the package: the trait
    /// (by leaf) whose associated-type bound declares `member`, if any source shows one.
    pub(crate) fn assoc_member_trait(&mut self, dir: &str, alias: &str, real: &str, leaf: &str, member: &str) -> Option<String> {
        let dirs = self.source_dirs(dir, alias, real);
        for d in &dirs {
            if self.too_big.get(d).copied().unwrap_or(false) {
                continue;
            }
            if let Some(t) = self.index(d).and_then(|ix| ix.assoc_bound_declares(leaf, member, 0)) {
                return Some(t);
            }
        }
        None
    }

    /// SOUNDNESS R1715 (F2) — the traits `leaf`'s ASSOCIATED TYPES are bounded by that declare `member`, read from the
    /// LOCK-PINNED source only (`lock_source`), and only where that source does not show `leaf` itself declaring it. serde's
    /// `S::SerializeMap` is bounded `SerializeMap<..>`, so `s.serialize_map(n)?.serialize_entry(k, v)` — a call the consumer
    /// keyed `Serializer::serialize_entry` by carrying `S`'s bound onto the returned value — names `SerializeMap::
    /// serialize_entry`. `None` with no lock-pinned source, an unparsed file, or any doubt.
    pub(crate) fn assoc_member_traits_locked(&mut self, dir: &str, alias: &str, real: &str, leaf: &str, member: &str, via: Option<&str>) -> Vec<String> {
        let Some(src) = self.lock_source(dir, alias, real) else { return Vec::new() };
        let Some(ix) = self.index(&src.dir) else { return Vec::new() };
        // A member the trait PROVABLY declares is its own; anything else ("does not", or a doubt from a macro in the trait
        // body) may be an associated type's, and those positively declaring it are ADDED beside the key — never instead of it.
        if ix.trait_answer(leaf, member, 0) == Some(true) {
            return Vec::new();
        }
        // SOUNDNESS R1740 — the receiver is the return of ONE known method: only the associated type that method returns.
        if let Some(n) = via.and_then(|v| ix.assoc_via_bounds(leaf, v, member)) {
            if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
                eprintln!("DSASSOCVIA\t{alias}\t{leaf}.{member}\t{via:?}\t{n:?}"); // §E1 REACH COUNTER
            }
            return n;
        }
        let v = ix.assoc_bound_all(leaf, member, 0);
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
            eprintln!("DSASSOC\t{alias}\t{leaf}.{member}\t{v:?}"); // §E1 REACH COUNTER
        }
        v
    }

    /// SOUNDNESS R1186 — what the dependency's callee can CONVERT the value at `pos` into, as `(kind, target leaf)`:
    /// kind `From` for an `Into<X>` bound on the parameter's generic or an `X: From<..>` bound naming it, `TryFrom` for
    /// `TryInto`/`TryFrom`; target `*` when `X` is (or names) a generic parameter or has no nominal leaf. `Some(empty)`
    /// is a PROOF that no conversion runs (a concrete parameter, bounds that are all known non-conversion std traits, a
    /// parameter the body never mentions, a constructor); every doubt — an unknown bound, which may carry a conversion
    /// as a supertrait or an associated type, a receiver, `Self`, an unreadable source — is `None`. The same DENYLIST
    /// discipline as `allowed`, over the same candidates.
    /// SOUNDNESS R1578 (round 2, owner's ruling 2026-11-09) — the dependency's source this scan may READ to type a value: the
    /// version the project's own Cargo.lock (or its workspace root's) pins for `real`, and only when that source is on disk —
    /// a `registry+` entry at `$CARGO_HOME/registry/src/<index>/<name>-<version>`, or a lock entry with no `source` (a path
    /// dependency) at the manifest's `path`. No lock, two locked versions of the package, a `git+` source, or a pinned
    /// version that is not checked out: `None`, and the value stays untyped exactly as before R1578. Never the semver union
    /// `source_dirs` falls back to for narrowing: a charge must not depend on which other versions a machine happens to hold.
    ///
    /// SOUNDNESS R1603 — the checkout must be the one the LOCK names. Cargo leaves no `.cargo-checksum.json` in a registry
    /// checkout (that file is `cargo vendor`'s), but it keeps the downloaded `.crate` at
    /// `registry/cache/<index>/<name>-<version>.crate`, whose SHA-256 is the lock's `checksum`; `registry_checkout` accepts only
    /// the `registry/src/<index>/` whose cache twin hashes to the lock's value. A same-name, same-version checkout from another
    /// registry (different bytes, so a different checksum), a lock entry with no checksum, or a `.crate` that is absent: `None`,
    /// the pre-⟨0.42⟩ answer.
    fn lock_source(&mut self, dir: &str, alias: &str, real: &str) -> Option<DepSource> {
        if let Some(v) = self.locked.get(alias) {
            return v.clone();
        }
        let norm = |s: &str| s.replace('-', "_");
        let root = crate::deps::find_workspace_root(Path::new(dir));
        let mut found: Option<DepSource> = None;
        let mut lock_dirs = vec![Path::new(dir).to_path_buf()];
        lock_dirs.extend(root.clone());
        'l: for ld in lock_dirs {
            let Ok(lock) = std::fs::read_to_string(ld.join("Cargo.lock")) else { continue };
            let mut entries: Vec<LockEntry> = Vec::new();
            let mut cur: Option<LockEntry> = None;
            for line in lock.lines().map(str::trim) {
                if line.starts_with('[') {
                    entries.extend(cur.take());
                    if line == "[[package]]" {
                        cur = Some(LockEntry::default());
                    }
                } else if let Some(c) = cur.as_mut() {
                    if let Some(v) = line.strip_prefix("name = ") {
                        c.0 = v.trim_matches('"').to_string();
                    } else if let Some(v) = line.strip_prefix("version = ") {
                        c.1 = v.trim_matches('"').to_string();
                    } else if let Some(v) = line.strip_prefix("source = ") {
                        c.2 = Some(v.trim_matches('"').to_string());
                    } else if let Some(v) = line.strip_prefix("checksum = ") {
                        c.3 = Some(v.trim_matches('"').to_string());
                    }
                }
            }
            entries.extend(cur.take());
            let mine: Vec<&LockEntry> = entries.iter().filter(|e| norm(&e.0) == real).collect();
            if mine.is_empty() {
                continue;
            }
            if mine.len() != 1 {
                break 'l; // two locked versions: which one this alias names is the manifest's to say, not ours to guess
            }
            let (name, version, source, checksum) = mine[0].clone();
            found = match source.as_deref() {
                Some(src) if src.starts_with("registry+") => registry_checkout(&name, &version, checksum.as_deref())
                    .map(|d| DepSource { package: name.clone(), version: version.clone(), origin: "registry", dir: d, typed: 0 }),
                Some(_) => None, // git / other sources: not read
                None => {
                    // a path dependency: the manifest's `path`, whose own manifest must name the locked version
                    let mut out = None;
                    let mut manifests = vec![Path::new(dir).to_path_buf()];
                    manifests.extend(root.clone());
                    'm: for m in &manifests {
                        let Ok(text) = std::fs::read_to_string(m.join("Cargo.toml")) else { continue };
                        let Ok(doc) = text.parse::<toml::Table>() else { continue };
                        for table in crate::deps::manifest_dependency_tables(&doc) {
                            for (k, v) in table {
                                if norm(k) != alias {
                                    continue;
                                }
                                if let Some(p) = v.as_table().and_then(|t| t.get("path")).and_then(|p| p.as_str()) {
                                    let d = m.join(p);
                                    let ver = std::fs::read_to_string(d.join("Cargo.toml")).ok()
                                        .and_then(|t| t.parse::<toml::Table>().ok())
                                        .and_then(|t| t.get("package")?.get("version")?.as_str().map(str::to_string));
                                    if ver.as_deref() == Some(version.as_str()) {
                                        out = Some(DepSource { package: name.clone(), version: version.clone(), origin: "path", dir: d, typed: 0 });
                                    }
                                    break 'm;
                                }
                            }
                        }
                    }
                    out
                }
            };
            break;
        }
        self.locked.insert(alias.to_string(), found.clone());
        found
    }

    /// SOUNDNESS R1578 — what a dependency callee RETURNS, read from its written signature in the lock-pinned source
    /// (`lock_source`, or nothing). `method` `None`: the callee is a FREE fn, `callee` its path after the crate (only the
    /// free fns of the module that path names) — or, when the segment before the leaf is a type, an ASSOCIATED fn
    /// (`Type::f`, round 4: an inherent item with no receiver; a path call has no method probe). `method` `Some((m, form))`: the INHERENT method `m` of the type `callee`
    /// names, called on a receiver of `form` (`o` owned, `r` `&`, `m` `&mut`) — typed only where Rust's method probe
    /// provably reaches that inherent before any trait method in scope at the consumer (R1200): an inherent wins at the
    /// FIRST probe step only if its receiver is exactly the receiver expression's type, so `o` needs `self`, `r` needs
    /// `&self`, `m` needs `&mut self`; any other pairing — or an unknown form — is a refusal.
    ///
    /// Every candidate must agree (`async`-ness, wrappers, type); the type is placed by `place` below. Every doubt is
    /// `None` and the caller keeps today's behaviour.
    pub(crate) fn ret_of(&mut self, dir: &str, alias: &str, real: &str, callee: &str, method: Option<(&str, char)>) -> Option<DepRet> {
        let key = (alias.to_string(), format!("{callee}\u{3}{method:?}"));
        if let Some(v) = self.rets.get(&key) {
            return v.clone();
        }
        let v = self.ret_uncached(dir, alias, real, callee, method);
        self.rets.insert(key, v.clone());
        v
    }

    /// SOUNDNESS R1580 (round 5) — every type of the lock-pinned source that defines a method named `m` (in an inherent or a
    /// trait `impl`), as `<module>::<Type>` quals; `Some(empty)` when the source defines no such method. `None` — "any type
    /// may" — with no lock-pinned source, a file that does not parse, a macro whose tokens or body name `m` (it may define
    /// one this reading cannot see), an `impl` whose self type is not a plain declared type, or a type it cannot place.
    pub(crate) fn method_owners(&mut self, dir: &str, alias: &str, real: &str, m: &str) -> Option<Vec<String>> {
        let src = self.lock_source(dir, alias, real)?;
        let idx = self.index(&src.dir)?;
        if !idx.unparsed.is_empty() || idx.macro_words.contains(m) || idx.macros.values().any(|f| f.fixed.contains(m) || f.metavar || f.computed) {
            return None;
        }
        struct V<'a> { m: &'a str, leaves: Vec<Option<String>> }
        impl<'ast> Visit<'ast> for V<'_> {
            fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
                if i.items.iter().any(|it| matches!(it, syn::ImplItem::Fn(f) if f.sig.ident == self.m)) {
                    self.leaves.push(match &*i.self_ty {
                        syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().map(|s| s.ident.to_string()),
                        _ => None,
                    });
                }
                syn::visit::visit_item_impl(self, i);
            }
        }
        let mut v = V { m, leaves: Vec::new() };
        for f in &idx.files {
            v.visit_file(f);
        }
        let mut out = Vec::new();
        for l in v.leaves {
            let l = l?;
            let decl = idx.type_decls.get(&l)?;
            if decl.len() != 1 || idx.path_attr {
                return None;
            }
            let md = decl[0].clone()?;
            out.push(if md.is_empty() { l } else { format!("{md}::{l}") });
        }
        out.sort();
        out.dedup();
        Some(out)
    }

    /// SOUNDNESS R1715 — the root-file re-exports of the package `real` (as the consumer's Cargo.lock pins it, `lock_source`),
    /// or `None` with no lock-pinned source, no readable root file, or a root that does not parse. Cached per package.
    pub(crate) fn facade(&mut self, dir: &str, alias: &str, real: &str) -> Option<std::rc::Rc<Facade>> {
        if let Some(v) = self.facades.get(real) {
            return v.clone();
        }
        let v = self.lock_source(dir, alias, real).and_then(|src| facade_at(&src.dir));
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
            eprintln!("DSFACADE\t{real}\t{:?}", v.as_ref().map(|f| (f.names.len(), f.globs.len()))); // §E1 REACH COUNTER
        }
        self.facades.insert(real.to_string(), v.clone());
        v
    }

    /// SOUNDNESS R1739 — the source of dependency `alias` (package `real`) that is PART OF THE TREE: the lock-pinned source
    /// (`lock_source`), else a PATH dependency's directory named by the consumer's (or its workspace root's) manifest, whose
    /// own manifest names the package. Never a registry checkout chosen by a semver requirement: a withdrawing reading on
    /// such a source would make the verdict a function of what the machine holds (SPEC ⟨0.42⟩ `dependencySources`, "What
    /// the permission does NOT cover"; executed Fable F2/F3 2026-11-14 — serde 1.0.219 DECLARES `de::Visitor`, 1.0.228
    /// re-exports it, same semver line).
    fn tree_source(&mut self, dir: &str, alias: &str, real: &str) -> Option<DepSource> {
        if let Some(s) = self.lock_source(dir, alias, real) {
            return Some(s);
        }
        let norm = |s: &str| s.replace('-', "_");
        let root = crate::deps::find_workspace_root(Path::new(dir));
        let mut manifests = vec![Path::new(dir).to_path_buf()];
        manifests.extend(root);
        for m in &manifests {
            let Ok(text) = std::fs::read_to_string(m.join("Cargo.toml")) else { continue };
            let Ok(doc) = text.parse::<toml::Table>() else { continue };
            for table in crate::deps::manifest_dependency_tables(&doc) {
                for (k, v) in table {
                    if norm(k) != alias {
                        continue;
                    }
                    let Some(p) = v.as_table().and_then(|t| t.get("path")).and_then(|p| p.as_str()) else { continue };
                    let d = m.join(p);
                    let man = std::fs::read_to_string(d.join("Cargo.toml")).ok()?.parse::<toml::Table>().ok()?;
                    let pkg = man.get("package")?;
                    if norm(pkg.get("name")?.as_str()?) != real {
                        return None;
                    }
                    let version = pkg.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    return Some(DepSource { package: real.to_string(), version, origin: "path", dir: d, typed: 0 });
                }
            }
        }
        None
    }

    /// SOUNDNESS R1739 — are dependency `d`'s trait at `d_tp` and the dispatch owner `o`'s trait at `o_tp` provably TWO
    /// traits, from the tree alone? BOTH packages need a tree source (`tree_source`: lock-pinned, or a path dependency), and each
    /// must DECLARE the item at its path, with no `pub use` of another crate at that path or any enclosing module and no glob
    /// there: two declarations are two items, whichever way a re-export could have run. Nothing weaker: "the owner is not a path
    /// package, so it cannot re-export a path package's trait" was tried and is false (Fable round 2, executed `gitcase/app_f`):
    /// a `[patch]` in `.cargo/config.toml`, `$CARGO_HOME/config.toml`, `paths`, `--config` or `[source]` replacement unifies a
    /// git or registry facade's dependency with the consumer's path crate, and none of those is in the tree. Every source read
    /// for a proof is recorded in `dependencySources` (R1578). Any doubt: `false`, the join stands. Only ever used to WITHDRAW a
    /// same-tail candidate; never to add one. `d` and `o` are compared as REAL package names, so a `package =` rename is one
    /// package (Fable F1).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn distinct_in_tree(&mut self, dir: &str, d_alias: &str, d_real: &str, d_tp: &str, o_alias: &str, o_real: &str, o_tp: &str) -> bool {
        if d_real == o_real {
            return false;
        }
        let Some(dsrc) = self.tree_source(dir, d_alias, d_real) else { return false };
        if !self.declares_own_at(&dsrc.dir, d_tp) {
            return false;
        }
        let Some(osrc) = self.tree_source(dir, o_alias, o_real).filter(|s| self.declares_own_at(&s.dir, o_tp)) else { return false };
        for s in [dsrc, osrc] {
            self.consulted.entry(s.package.clone()).or_insert_with(|| s.clone()).typed += 1;
        }
        true
    }

    /// SOUNDNESS R1748 — are `p1` and `p2` (two trait paths inside package `real`) two DIFFERENT items, per the package's TREE
    /// source (`tree_source`: lock-pinned, or a path dependency)? Both must be the package's own declarations (`declares_own_at`).
    /// Both must declare `member` (`Facade::trait_members`). The source read is recorded in `dependencySources`. Any doubt: `false`.
    pub(crate) fn distinct_paths_in_owner(&mut self, dir: &str, alias: &str, real: &str, p1: &str, p2: &str, member: &str) -> bool {
        if p1 == p2 {
            return false;
        }
        let Some(src) = self.tree_source(dir, alias, real) else { return false };
        // …and the DISPATCHED trait must itself declare the member: a key naming a trait that does not (serde_core's
        // `std_error::Error::custom`, a producer's mis-resolution of the bound `E: de::Error`) stands for some OTHER trait's
        // dispatch, so it proves nothing about which implementors it reaches (csv 1.4.0, chained: dropping there lost
        // `DeserializeError::custom` edges on 18 rows).
        let declares_member = |s: &mut Self, p: &str| {
            s.facades_at.get(&src.dir).cloned().flatten()
                .is_some_and(|f| f.trait_members.get(p).is_some_and(|m| m.contains(member)))
        };
        let ok = self.declares_own_at(&src.dir, p1) && self.declares_own_at(&src.dir, p2)
            && declares_member(self, p1) && declares_member(self, p2);
        if ok {
            self.consulted.entry(src.package.clone()).or_insert_with(|| src.clone()).typed += 1;
        }
        ok
    }

    fn declares_own_at(&mut self, src_dir: &std::path::Path, tpath: &str) -> bool {
        let fac = match self.facades_at.get(src_dir) {
            Some(v) => v.clone(),
            None => {
                let v = facade_at(src_dir);
                self.facades_at.insert(src_dir.to_path_buf(), v.clone());
                v
            }
        };
        let Some(fac) = fac else { return false };
        let segs: Vec<&str> = tpath.split("::").collect();
        (fac.declared.contains(tpath) || fac.macro_declared.contains(tpath) || fac.pdeclared.contains(tpath))
            && !(1..=segs.len()).any(|i| { let k = segs[..i].join("::"); fac.names.contains_key(&k) || fac.pnames.contains_key(&k) })
            // `declared` does not keep the item's namespace: a same-named fn or macro beside a glob that supplies the TRAIT
            // would read as a declaration of it. Any glob in an enclosing module is a doubt.
            && !(0..segs.len()).any(|i| { let k = segs[..i].join("::"); fac.globs.contains_key(&k) || fac.pglobs.contains_key(&k) })
    }

    /// SOUNDNESS R1715 — every crate that `path` (a trait path inside package `real`, `de::Visitor`) may NAME, by following
    /// `real`'s root-file re-exports into its dependencies and theirs (three hops): `(owner, path inside owner, the packages
    /// whose source was read to get there)`. A longest-prefix explicit re-export wins at each hop; a glob is followed only
    /// where no explicit name at that module matches and the module does not declare the next segment itself. Empty when
    /// nothing re-exports it (the path is the package's own).
    pub(crate) fn facade_owners(&mut self, dir: &str, alias: &str, real: &str, path: &str) -> Vec<(String, String, Vec<String>)> {
        let mut out = Vec::new();
        let mut work: Vec<(String, String, String, Vec<String>)> = vec![(alias.to_string(), real.to_string(), path.to_string(), Vec::new())];
        let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
        while let Some((al, re, p, via)) = work.pop() {
            if via.len() >= 3 || !seen.insert((re.clone(), p.clone())) {
                continue;
            }
            let Some(fac) = self.facade(dir, &al, &re) else { continue };
            let segs: Vec<&str> = p.split("::").collect();
            let mut next: Vec<String> = Vec::new();
            for i in (1..=segs.len()).rev() {
                let pre = segs[..i].join("::");
                if let Some(ts) = fac.names.get(&pre) {
                    for t in ts {
                        let mut np = t.clone();
                        if i < segs.len() {
                            np.push_str("::");
                            np.push_str(&segs[i..].join("::"));
                        }
                        next.push(np);
                    }
                    break;
                }
                // a glob in the module `segs[..i-1]` may supply `segs[i-1]`, unless that module declares it
                let m = segs[..i - 1].join("::");
                if let Some(gs) = fac.globs.get(&m) {
                    if !fac.declared.contains(&pre) && !fac.names.contains_key(&pre) {
                        for g in gs {
                            next.push(format!("{g}::{}", segs[i - 1..].join("::")));
                        }
                    }
                }
            }
            for np in next {
                let Some((owner, rest)) = np.split_once("::") else { continue };
                if owner == re {
                    continue;
                }
                let mut v = via.clone();
                v.push(al.clone());
                out.push((owner.to_string(), rest.to_string(), v.clone()));
                work.push((owner.to_string(), owner.to_string(), rest.to_string(), v));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Count one call site typed through `alias`'s source (`dependencySources[].typed`).
    /// SOUNDNESS R2064 — is dependency `alias` (package `real`) a `proc-macro` crate (`[lib] proc-macro = true` in its tree
    /// source's manifest: lock-pinned, or a path dependency)? A source read that answers yes is recorded in `dependencySources`,
    /// as every read that moves a report is. No tree source: `false` (the κ ledger's `invisible` stands, as before).
    pub(crate) fn is_proc_macro_dep(&mut self, dir: &str, alias: &str, real: &str) -> bool {
        if let Some(v) = self.pm_dep.get(real) {
            return *v;
        }
        let src = self.tree_source(dir, alias, real);
        let pm = src.as_ref().is_some_and(|s| {
            std::fs::read_to_string(s.dir.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok()).is_some_and(|doc| {
                doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true)
            })
        });
        if let (true, Some(s)) = (pm, src) {
            self.consulted.entry(s.package.clone()).or_insert_with(|| s.clone()).typed += 1;
        }
        self.pm_dep.insert(real.to_string(), pm);
        pm
    }

    /// SOUNDNESS R2064's residual (a proc macro re-exported through a non-proc-macro FACADE: `facade::mkw!()` over `pub use
    /// pm::mkw;`) — the path `name` (a root item of dependency `alias`/`real`) re-exports, when its crate is a `proc-macro` crate:
    /// a path dependency of the facade whose manifest says `proc-macro = true`, or a lock-pinned one (`is_proc_macro_dep`). The
    /// facade source read is recorded in `dependencySources` (R1578). `None` for anything else (the κ ledger's `invisible` stands).
    pub(crate) fn facade_proc_macro_source(&mut self, dir: &str, alias: &str, real: &str, name: &str) -> Option<String> {
        let src = self.tree_source(dir, alias, real)?;
        let f = match self.facades_at.get(&src.dir) {
            Some(v) => v.clone(),
            None => {
                let v = facade_at(&src.dir);
                self.facades_at.insert(src.dir.clone(), v.clone());
                v
            }
        }?;
        let targets = f.names.get(name)?.clone();
        let norm = |s: &str| s.replace('-', "_");
        let manifest = std::fs::read_to_string(src.dir.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok());
        for t in targets {
            let Some(root) = t.split("::").next() else { continue };
            let path_pm = manifest.as_ref().is_some_and(|m| {
                crate::deps::manifest_dependency_tables(m).into_iter().flat_map(|tb| tb.iter()).any(|(k, v)| {
                    norm(k) == root
                        && v.as_table().and_then(|tb| tb.get("path")).and_then(|p| p.as_str()).is_some_and(|p| {
                            std::fs::read_to_string(src.dir.join(p).join("Cargo.toml"))
                                .ok()
                                .and_then(|x| x.parse::<toml::Table>().ok())
                                .is_some_and(|doc| {
                                    doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true)
                                })
                        })
                })
            });
            if path_pm || self.is_proc_macro_dep(dir, root, root) {
                self.consulted.entry(src.package.clone()).or_insert_with(|| src.clone()).typed += 1;
                return Some(t);
            }
        }
        None
    }

    /// T2p (SOUNDNESS R1805 chained, and the chained type position) — what a dependency's own proc macros may add that its REPORT
    /// cannot hold, read from its tree source (`tree_source`: lock-pinned, or a path dependency) with the SAME item walk the scan uses
    /// on its own files (`mbe::t2p_open_facts`). An item-position invocation counts when its root is a proc-macro dependency OF THE
    /// DEPENDENCY (its manifest's path dependency, or a lock-pinned one). Bounded (`T2P_DEP_FILE_CAP` files); an unreadable or
    /// over-cap source is `None` (nothing is added). Recorded in `dependencySources` when it answers a hedge.
    pub(crate) fn t2p_dep_facts(&mut self, dir: &str, alias: &str, real: &str) -> Option<(std::rc::Rc<T2pDepFacts>, DepSource)> {
        let src = self.tree_source(dir, alias, real)?;
        if let Some(v) = self.t2p.get(&src.dir) {
            return v.clone().map(|f| (f, src));
        }
        let v = self.t2p_read(dir, &src).map(std::rc::Rc::new);
        self.t2p.insert(src.dir.clone(), v.clone());
        v.map(|f| (f, src))
    }

    fn t2p_read(&mut self, dir: &str, src: &DepSource) -> Option<T2pDepFacts> {
        const T2P_DEP_FILE_CAP: usize = 512;
        let root = src.dir.join("src");
        let mut files = Vec::new();
        for e in crate::deps::ordered_walk(&root).into_iter().filter_map(Result::ok) {
            if e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "rs") {
                files.push(e.path().to_path_buf());
                if files.len() > T2P_DEP_FILE_CAP {
                    return None;
                }
            }
        }
        let sep = '\u{1f}';
        let mut keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut fns: std::collections::HashSet<String> = std::collections::HashSet::new();
        for f in &files {
            let Ok(text) = std::fs::read_to_string(f) else { return None };
            let Ok(file) = syn::parse_file(&text) else { return None };
            let rel = f.strip_prefix(&src.dir).unwrap_or(f);
            let modpath = crate::lang::module_path(rel);
            let mut uses: HashMap<String, String> = HashMap::new();
            crate::lang::collect_item_uses(&file.items, false, &mut uses, &mut HashMap::new());
            keys.extend(crate::mbe::t2p_open_facts(&file.items, &file.attrs, &modpath, &uses, false));
            struct V<'a>(&'a mut std::collections::HashSet<String>);
            impl<'ast> syn::visit::Visit<'ast> for V<'_> {
                fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
                    self.0.insert(f.sig.ident.to_string());
                    syn::visit::visit_item_fn(self, f);
                }
                fn visit_use_name(&mut self, n: &'ast syn::UseName) {
                    self.0.insert(n.ident.to_string());
                }
                fn visit_use_rename(&mut self, n: &'ast syn::UseRename) {
                    self.0.insert(n.rename.to_string());
                }
                fn visit_use_glob(&mut self, _: &'ast syn::UseGlob) {
                    self.0.insert("*".to_string());
                }
            }
            syn::visit::Visit::visit_file(&mut V(&mut fns), &file);
        }
        // the dependency's own proc-macro dependencies: its manifest's path dependencies that are `proc-macro` crates, or lock-pinned
        let manifest = std::fs::read_to_string(src.dir.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok());
        let norm = |s: &str| s.replace('-', "_");
        let mut pm_roots: std::collections::HashSet<String> = std::collections::HashSet::new();
        if let Some(m) = &manifest {
            for tb in crate::deps::manifest_dependency_tables(m) {
                for (k, v) in tb {
                    let path_pm = v.as_table().and_then(|t| t.get("path")).and_then(|p| p.as_str()).is_some_and(|p| {
                        std::fs::read_to_string(src.dir.join(p).join("Cargo.toml")).ok().and_then(|x| x.parse::<toml::Table>().ok()).is_some_and(|doc| {
                            doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true)
                        })
                    });
                    if path_pm || self.is_proc_macro_dep(dir, &norm(k), &norm(k)) {
                        pm_roots.insert(norm(k));
                    }
                }
            }
        }
        let mut out = T2pDepFacts::default();
        let mut decl: HashMap<String, usize> = HashMap::new();
        let mut copy: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut drop_impl: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut copy_void: std::collections::HashSet<String> = std::collections::HashSet::new();
        // SOUNDNESS R2160 — a one-segment attribute beside a derive the dependency imports or globs, or any such attribute under a
        // `#[macro_use] extern crate`, may be a macro (`cond` keys hold its evidence; a dependency's derives are not judged here), and
        // a `Copy` beside such a helper (`copyh`) is no longer proven under the latter
        let macro_use = keys.iter().any(|k| k.starts_with(&format!("{sep}macrouse{sep}")));
        let mut cond_opened: std::collections::HashSet<String> = std::collections::HashSet::new();
        {
            let lifted: Vec<String> = keys
                .iter()
                .filter_map(|k| k.strip_prefix(&format!("{sep}cond{sep}")))
                .filter_map(|r| r.split_once(sep))
                .filter(|(c, _)| c.starts_with('a') || macro_use)
                .map(|(_, i)| i.to_string())
                .collect();
            for k in &lifted {
                if let Some(t) = k.strip_prefix(&format!("{sep}tattr{sep}")).and_then(|r| r.split_once(sep)).map(|(_, t)| t) {
                    cond_opened.insert(t.to_string());
                }
            }
            keys.extend(lifted);
        }
        for k in &keys {
            let Some(rest) = k.strip_prefix(sep) else { continue };
            let mut it = rest.splitn(3, sep);
            let (Some(tag), Some(src_), Some(v)) = (it.next(), it.next(), it.next()) else { continue };
            // the dependency's macros are not curated here (its own manifest and lock are not this scan's identity evidence)
            let counted = |s: &str| {
                s.starts_with("attr=") || s.starts_with("derive=") || s.strip_prefix("bang:").and_then(|b| b.split("::").next()).is_some_and(|r| pm_roots.contains(r))
            };
            match tag {
                // a derive under `cfg_attr` counts here whatever its predicate: the dependency's features are not this scan's to decide
                "derive" | "attr" if src_ == "*" => {
                    out.open_types.insert(v.to_string());
                }
                // a derive whose leaf only is std's (`pm::Copy`): uncurated here, so open (SOUNDNESS R2159(b))
                "cfgderive" | "dpath" => {
                    out.open_types.insert(v.to_string());
                }
                "cfgdmod" => {
                    out.pm_mods.insert(v.to_string());
                }
                "adtq" => *decl.entry(v.to_string()).or_default() += 1,
                "copy" => {
                    copy.insert(v.to_string());
                }
                "copyh" if !cond_opened.contains(v) => {
                    copy.insert(v.to_string());
                }
                "dropimpl" => {
                    drop_impl.insert(v.to_string());
                }
                // SOUNDNESS R2162 — a type declared inside an item an attribute macro decorates (`mbe::t2p_enclosed_keys`): open, and
                // its `Copy` no evidence
                "copyx" if counted(src_) => {
                    out.open_types.insert(v.to_string());
                    copy_void.insert(v.to_string());
                }
                "pmmod" if counted(src_) => {
                    out.pm_mods.insert(v.to_string());
                }
                _ => {}
            }
        }
        out.open_types.retain(|t| !drop_impl.contains(t) && (copy_void.contains(t) || !(decl.get(t) == Some(&1) && copy.contains(t))));
        out.fn_names = fns;
        Some(out)
    }

    /// SOUNDNESS R2160 — the derive HELPER attributes the derive `rest` of dependency `alias`/`real` DECLARES
    /// (`#[proc_macro_derive(Name, attributes(a, b))]`), read as DATA from the source of the proc-macro crate that defines it: the
    /// dependency itself when it is a proc-macro crate (`rest` = `Name`), or, through a facade's re-export (`Facade::names`, the
    /// facade's tree source: `sea_orm::entity::prelude::DeriveEntityModel` → `sea_orm_macros::DeriveEntityModel`), the crate that
    /// re-export names. Several re-export readings (cfg arms) answer only the helpers EVERY one declares. `None` with no readable
    /// source, an unparsable file, or a path this cannot follow: the one-segment attribute then reads as a macro.
    pub(crate) fn derive_helpers(&mut self, dir: &str, alias: &str, real: &str, rest: &str) -> Option<Vec<String>> {
        let src = self.tree_source(dir, alias, real)?;
        self.helpers_via(dir, src, rest)
    }

    /// `derive_helpers` for a derive the SCANNED crate itself re-exports (`crate::convert::FromColorUnclamped` over palette's
    /// `pub use palette_derive::*`-style re-export, read by the same `facade_at` walk over the crate's own source).
    pub(crate) fn derive_helpers_local(&mut self, dir: &str, rest: &str) -> Option<Vec<String>> {
        let src = DepSource { package: String::new(), version: String::new(), origin: "tree", dir: Path::new(dir).to_path_buf(), typed: 0 };
        self.helpers_via(dir, src, rest)
    }

    /// SOUNDNESS R2160 — may the SCANNED crate's module `m` bind `name` to a dependency's item (a `pub use dep::..::name`, or any glob
    /// re-export in `m`)? `false` means the path names a LOCAL item or nothing, and a local item is never a derive macro (a proc
    /// macro cannot be used in the crate that defines it), so the derive is the macro-namespace one from elsewhere. `true` on doubt.
    pub(crate) fn local_may_reexport(&mut self, dir: &str, rest: &str) -> bool {
        let d = Path::new(dir).to_path_buf();
        let f = match self.facades_at.get(&d) {
            Some(v) => v.clone(),
            None => {
                let v = facade_at(&d);
                self.facades_at.insert(d.clone(), v.clone());
                v
            }
        };
        let Some(f) = f else { return true };
        let m = rest.rsplit_once("::").map_or("", |(m, _)| m);
        f.names.contains_key(rest) || f.globs.get(m).is_some_and(|g| !g.is_empty()) || f.pnames.contains_key(rest) || f.pglobs.get(m).is_some_and(|g| !g.is_empty())
    }

    /// SOUNDNESS R2160 — the attribute-macro NAMES a `#[macro_use] extern crate <alias>` may put in scope: a proc-macro crate's
    /// `#[proc_macro_attribute]` fns, or a library's root re-exports (`pub use pm::my_attr;` — EXECUTED: `#[macro_use]` imports a
    /// re-exported attribute macro). `None` (anything may be) with no readable source, a root GLOB re-export, or a parse failure.
    pub(crate) fn macro_use_attr_names(&mut self, dir: &str, alias: &str, real: &str) -> Option<std::collections::HashSet<String>> {
        let src = self.tree_source(dir, alias, real)?;
        let pm = std::fs::read_to_string(src.dir.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok()).is_some_and(|doc| {
            doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true)
        });
        let out = if pm {
            let mut names = std::collections::HashSet::new();
            let mut n = 0usize;
            for e in crate::deps::ordered_walk(src.dir.join("src")).into_iter().filter_map(Result::ok) {
                if !(e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "rs")) {
                    continue;
                }
                n += 1;
                if n > 512 {
                    return None;
                }
                let file = syn::parse_file(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                struct V<'a>(&'a mut std::collections::HashSet<String>);
                impl<'ast> syn::visit::Visit<'ast> for V<'_> {
                    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
                        if f.attrs.iter().any(|a| a.path().is_ident("proc_macro_attribute")) {
                            self.0.insert(f.sig.ident.to_string());
                        }
                        syn::visit::visit_item_fn(self, f);
                    }
                }
                syn::visit::Visit::visit_file(&mut V(&mut names), &file);
            }
            names
        } else {
            // a library's ROOT bindings in the macro namespace are its root `pub use`s (a library defines no attribute macro): every
            // name one binds, whatever it names (over-approximate); a root glob re-export or an unexpanded root item macro (which may
            // write one) is undecidable
            let manifest = std::fs::read_to_string(src.dir.join("Cargo.toml")).ok()?.parse::<toml::Table>().ok()?;
            let lib = manifest.get("lib").and_then(|l| l.get("path")).and_then(|p| p.as_str()).unwrap_or("src/lib.rs");
            let file = syn::parse_file(&std::fs::read_to_string(src.dir.join(lib)).ok()?).ok()?;
            fn bound(t: &syn::UseTree, out: &mut std::collections::HashSet<String>) -> bool {
                match t {
                    syn::UseTree::Path(p) => bound(&p.tree, out),
                    syn::UseTree::Name(n) => {
                        out.insert(n.ident.to_string());
                        true
                    }
                    syn::UseTree::Rename(r) => {
                        out.insert(r.rename.to_string());
                        true
                    }
                    syn::UseTree::Glob(_) => false,
                    syn::UseTree::Group(g) => g.items.iter().all(|i| bound(i, out)),
                }
            }
            let mut names = std::collections::HashSet::new();
            for it in &file.items {
                match it {
                    syn::Item::Use(u) if !matches!(u.vis, syn::Visibility::Inherited) => {
                        if !bound(&u.tree, &mut names) {
                            return None;
                        }
                    }
                    syn::Item::Macro(m) if !m.mac.path.is_ident("macro_rules") => return None,
                    _ => {}
                }
            }
            names
        };
        self.note_consulted(&src);
        Some(out)
    }

    fn helpers_via(&mut self, dir: &str, src: DepSource, rest: &str) -> Option<Vec<String>> {
        let is_pm = |d: &Path| {
            std::fs::read_to_string(d.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok()).is_some_and(|doc| {
                doc.get("lib").and_then(|l| l.get("proc-macro").or_else(|| l.get("proc_macro"))).and_then(|v| v.as_bool()) == Some(true)
            })
        };
        // (proc-macro crate source, derive name) for each reading
        let mut glob_read = false;
        let targets: Vec<(DepSource, String)> = if is_pm(&src.dir) {
            if rest.contains("::") {
                return None; // a proc-macro crate exports its macros at the root only
            }
            vec![(src.clone(), rest.to_string())]
        } else {
            let f = match self.facades_at.get(&src.dir) {
                Some(v) => v.clone(),
                None => {
                    let v = facade_at(&src.dir);
                    self.facades_at.insert(src.dir.clone(), v.clone());
                    v
                }
            }?;
            // a name the module re-exports by name, else through a GLOB re-export of a proc-macro crate that defines it
            // (`pub use asn1_rs_derive::*;` for `asn1_rs::DerSequence`): every such crate that defines the derive is a reading
            let ts = match f.names.get(rest) {
                Some(t) => t.clone(),
                None => {
                    // not re-exported by name at that path (a LOCAL glob chain, `pub use derive::*;` over `pub use
                    // asn1_rs_derive::*;`, is not recorded per path): take EVERY reading the facade's whole surface offers for that
                    // leaf — each by-name re-export of it in any module, and each glob of a dependency CRATE (whether it defines
                    // the derive is read below). A derive cannot be defined in the facade itself, so these are all its sources; a
                    // glob of a dependency's MODULE path is not followed (undecidable).
                    let leaf = rest.rsplit("::").next().unwrap_or(rest);
                    glob_read = true;
                    let mut v: Vec<String> = Vec::new();
                    for (k, t) in f.names.iter().chain(f.pnames.iter()) {
                        if k.rsplit("::").next() == Some(leaf) {
                            v.extend(t.iter().cloned());
                        }
                    }
                    for g in f.globs.values().chain(f.pglobs.values()).flatten() {
                        if g.contains("::") {
                            return None;
                        }
                        v.push(format!("{g}::{leaf}"));
                    }
                    v.sort();
                    v.dedup();
                    v
                }
            };
            // the facade's own dependency: its manifest's PATH dependency of that name, else the consumer's lock-pinned source
            let manifest = std::fs::read_to_string(src.dir.join("Cargo.toml")).ok().and_then(|t| t.parse::<toml::Table>().ok());
            let norm = |s: &str| s.replace('-', "_");
            let mut v = Vec::new();
            for t in ts {
                let (root, name) = t.split_once("::")?;
                if name.contains("::") {
                    return None;
                }
                let path_dep = manifest.as_ref().and_then(|m| {
                    crate::deps::manifest_dependency_tables(m).into_iter().flat_map(|tb| tb.iter()).find_map(|(k, v)| {
                        let pkg = v.as_table().and_then(|x| x.get("package")).and_then(|p| p.as_str()).unwrap_or(k);
                        (norm(pkg) == root).then(|| v.as_table().and_then(|x| x.get("path")).and_then(|p| p.as_str()).map(|p| src.dir.join(p)))?
                    })
                });
                let pm_src = match path_dep {
                    Some(d) => {
                        let version = std::fs::read_to_string(d.join("Cargo.toml"))
                            .ok()
                            .and_then(|t| t.parse::<toml::Table>().ok())
                            .and_then(|t| t.get("package")?.get("version")?.as_str().map(str::to_string))
                            .unwrap_or_default();
                        DepSource { package: root.to_string(), version, origin: "path", dir: d, typed: 0 }
                    }
                    None => self.tree_source(dir, root, root)?,
                };
                v.push((pm_src, name.to_string()));
            }
            v
        };
        let mut out: Option<std::collections::BTreeSet<String>> = None;
        for (pm_src, name) in targets {
            if !is_pm(&pm_src.dir) {
                return None;
            }
            let decl = match self.t2p_helpers.get(&pm_src.dir) {
                Some(v) => v.clone(),
                None => {
                    let v = derive_helper_decls(&pm_src.dir).map(std::rc::Rc::new);
                    self.t2p_helpers.insert(pm_src.dir.clone(), v.clone());
                    v
                }
            }?;
            let Some(hs) = decl.get(&name) else {
                if glob_read {
                    continue; // that glob supplies no derive of this name
                }
                return None;
            };
            let hs: std::collections::BTreeSet<String> = hs.iter().cloned().collect();
            self.note_consulted(&pm_src);
            out = Some(match out {
                None => hs,
                Some(prev) => prev.intersection(&hs).cloned().collect(),
            });
        }
        if src.origin != "tree" {
            self.note_consulted(&src);
        }
        out.map(|s| s.into_iter().collect())
    }

    pub(crate) fn note_consulted(&mut self, src: &DepSource) {
        self.consulted.entry(src.package.clone()).or_insert_with(|| src.clone()).typed += 1;
    }

    pub(crate) fn note_typed(&mut self, alias: &str) {
        if let Some(Some(src)) = self.locked.get(alias) {
            self.consulted.entry(src.package.clone()).or_insert_with(|| src.clone()).typed += 1;
        }
    }

    fn ret_uncached(&mut self, dir: &str, alias: &str, real: &str, callee: &str, method: Option<(&str, char)>) -> Option<DepRet> {
        let Some(src) = self.lock_source(dir, alias, real) else {
            self.say("ret", alias, callee, 0, "nolock");
            return None;
        };
        // `need`: `None` a free fn; `Some(3)` an ASSOCIATED fn (`Type::f(..)`, no receiver — a path call has no method
        // probe: the type's inherent item is the one it names); `Some(0..=2)` a method on a receiver of that form.
        let (path, want_mod, need): (String, Option<String>, Option<u8>) = match method {
            None => {
                let segs: Vec<&str> = callee.split("::").collect();
                if segs.len() >= 2 && crate::lang::is_type_ident(segs[segs.len() - 2]) {
                    (callee.to_string(), None, Some(3))
                } else {
                    (callee.to_string(), Some(segs[..segs.len() - 1].join("::")), None)
                }
            }
            Some((m, form)) => {
                let need = match form {
                    'o' => 0,
                    'r' => 1,
                    'm' => 2,
                    // SOUNDNESS R1627 — any receiver form: the caller proved no trait in scope supplies the method
                    'a' => 4,
                    _ => {
                        self.say("ret", alias, callee, 0, "form?");
                        return None;
                    }
                };
                (format!("{callee}::{m}"), None, Some(need))
            }
        };
        self.typing = true;
        self.typing_dirs = Some(vec![src.dir.clone()]);
        let (v, why) = self.judged(dir, alias, real, &path, 0, |c: &Cand<'_>, p| {
            if c.nested {
                return Err(());
            }
            match need {
                None => {
                    if !matches!(c.site, Site::Free) || c.module != want_mod {
                        return Err(());
                    }
                }
                Some(k) => {
                    // only the type's INHERENT items: for a method, only with the receiver the probe reaches first; for an
                    // associated fn, only one that takes no receiver
                    if !matches!(c.site, Site::Inherent(Some(_))) {
                        return Err(());
                    }
                    let ok = if k == 4 { c.recv.is_some() } else { c.recv == if k == 3 { None } else { Some(k) } };
                    if !ok {
                        return Ok(None);
                    }
                }
            }
            cand_returns(c, p)
        });
        self.typing = false;
        self.typing_dirs = None;
        let Some(set) = v else {
            // SOUNDNESS R1619 — `judged` refused for a reason about definitions OUT OF SIGHT somewhere in the crate (a foreign
            // item macro, a macro naming the item, an external glob): the per-item proof (`strict`) can still type it.
            let hidden = ["fmac:", "mac:", "macdef:", "use:leaf", "use:type"].iter().any(|p| why.starts_with(p));
            if hidden && !candor_report::env::switch("CANDOR_R1619_OFF") {
                match self.strict_ret(&src.dir, &path, need) {
                    Ok(r) => {
                        if candor_report::env::trace("CANDOR_R1619_INSTR") {
                            eprintln!("R1619STRICT\t{alias}\t{path}\t{why}\t{r:?}"); // §E1 REACH COUNTER
                        }
                        self.say("ret", alias, &path, 0, &format!("{why}|strict:read:{r:?}"));
                        return Some(r);
                    }
                    Err(e) => {
                        self.say("ret", alias, &path, 0, &format!("{why}|strict:{e}"));
                        return None;
                    }
                }
            }
            self.say("ret", alias, &path, 0, &why);
            return None;
        };
        let parsed: Vec<Vec<&str>> = set.iter().map(|e| e.split('\u{1}').collect()).collect();
        if parsed.iter().any(|p| p.len() != 4) {
            return None;
        }
        // agreement on async-ness, wrappers and the written leaf
        let sig: BTreeSet<(&str, &str, &str)> =
            parsed.iter().map(|p| (p[0], p[2], p[3].rsplit("::").next().unwrap_or(p[3]))).collect();
        if sig.len() != 1 {
            self.say("ret", alias, &path, 0, &format!("union:{}", sig.len()));
            return None;
        }
        let idx = self.index(&src.dir)?;
        let mut placed: Option<RetTy> = None;
        for p in &parsed {
            let segs: Vec<&str> = p[3].split("::").collect();
            let t = place(idx, p[1], &segs)?;
            match &placed {
                Some(x) if *x != t => return None,
                _ => placed = Some(t),
            }
        }
        let ty = placed?;
        let (a, w, _) = sig.into_iter().next()?;
        let r = DepRet { is_async: a == "a", wraps: w.chars().collect(), ty };
        self.say("ret", alias, &path, 0, &format!("read:{r:?}"));
        Some(r)
    }

    /// SOUNDNESS R1605 — the RECEIVER-LESS associated fns trait `leaf` DECLARES in the lock-pinned source of `alias`
    /// (`lock_source`, the owner's ruling: nothing else is read to type a value), each with the return its DECLARATION
    /// names — the signature every implementor, derive-generated or written, must keep, so no implementor body is consulted
    /// and no macro elsewhere in the source can change it (which is why this does not go through `judged`, whose refusals
    /// are about a macro making ANOTHER fn of the same name: here the trait is named, and it is declared once).
    ///
    /// `None` — nothing typed — with no lock-pinned source, a file that does not parse and names the leaf, no declaration
    /// or two, a macro whose tokens may declare the trait (`macro_trait`), a macro item in its body, or a declaring file
    /// whose module cannot be derived. A member is left out when its return is not one plain owned nominal path (possibly
    /// inside `Result`/`Option`): `Self`, a generic parameter, a reference, `impl`/`dyn`, a tuple; or when it is `async`,
    /// or `place` cannot put the type in the source.
    pub(crate) fn trait_assoc_rets(&mut self, dir: &str, alias: &str, real: &str, leaf: &str) -> Option<TraitAssoc> {
        let Some(src) = self.lock_source(dir, alias, real) else {
            self.say("tassoc", alias, leaf, 0, "nolock");
            return None;
        };
        let got: Result<TraitAssoc, String> = (|| {
            let Some(idx) = self.index(&src.dir) else { return Err("unreadable".to_string()) };
            if idx.unparsed.iter().any(|(_, w)| w.contains(leaf)) {
                return Err("parse".to_string());
            }
            struct Traits<'a> {
                leaf: &'a str,
                found: Vec<(&'a syn::ItemTrait, Option<String>)>,
                base: Option<String>,
                stack: Vec<String>,
                mac: bool,
                meta: bool,
                carries: bool,
            }
            impl<'a> Visit<'a> for Traits<'a> {
                fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                    if t.ident == self.leaf {
                        let m = self.base.as_ref().map(|b| {
                            let mut v: Vec<String> = if b.is_empty() { Vec::new() } else { vec![b.clone()] };
                            v.extend(self.stack.iter().cloned());
                            v.join("::")
                        });
                        self.found.push((t, m));
                    }
                    syn::visit::visit_item_trait(self, t);
                }
                fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
                    self.stack.push(m.ident.to_string());
                    syn::visit::visit_item_mod(self, m);
                    self.stack.pop();
                }
                fn visit_macro(&mut self, m: &'a syn::Macro) {
                    // `trait <leaf>` written in a macro declares (part of) the trait; `trait $x` declares one named by an
                    // invocation, which can be this one only if some invocation carries the leaf as a token
                    if macro_trait(&m.tokens, self.leaf) {
                        if m.path.is_ident("macro_rules") && !names_ident(&m.tokens, &format!("trait {}", self.leaf)) {
                            self.meta = true;
                        } else {
                            self.mac = true;
                        }
                    }
                    if !m.path.is_ident("macro_rules") && names_ident(&m.tokens, self.leaf) {
                        self.carries = true;
                    }
                }
            }
            fn names_ident(ts: &proc_macro2::TokenStream, want: &str) -> bool {
                let want: Vec<&str> = want.split(' ').collect();
                let toks: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
                for (i, t) in toks.iter().enumerate() {
                    if let proc_macro2::TokenTree::Group(g) = t {
                        if names_ident(&g.stream(), &want.join(" ")) {
                            return true;
                        }
                    }
                    if want.iter().enumerate().all(|(k, w)| matches!(toks.get(i + k), Some(proc_macro2::TokenTree::Ident(id)) if id == w)) {
                        return true;
                    }
                }
                false
            }
            let mut v = Traits { leaf, found: Vec::new(), base: None, stack: Vec::new(), mac: false, meta: false, carries: false };
            for (i, f) in idx.files.iter().enumerate() {
                v.base = idx.file_mods.get(i).cloned().flatten();
                v.stack.clear();
                v.visit_file(f);
            }
            if v.mac || (v.meta && v.carries) {
                return Err("macro".to_string());
            }
            let [(t, module)] = v.found.as_slice() else { return Err(format!("decls:{}", v.found.len())) };
            let Some(module) = module else { return Err("module?".to_string()) };
            let mut out = Vec::new();
            let mut names = Vec::new();
            for it in &t.items {
                let f = match it {
                    syn::TraitItem::Fn(f) => f,
                    syn::TraitItem::Const(_) | syn::TraitItem::Type(_) => continue,
                    _ => return Err("macro-item".to_string()),
                };
                if f.sig.receiver().is_some() {
                    continue;
                }
                names.push(f.sig.ident.to_string());
                if f.sig.asyncness.is_some() {
                    continue;
                }
                let syn::ReturnType::Type(_, ty) = &f.sig.output else { continue };
                let generics = generic_params(&[&t.generics, &f.sig.generics]);
                let mut ty: &syn::Type = ty;
                let mut wraps: Vec<char> = Vec::new();
                let segs: Option<Vec<String>> = loop {
                    match ty {
                        syn::Type::Paren(p) => ty = &p.elem,
                        syn::Type::Group(g) => ty = &g.elem,
                        syn::Type::Path(p) if p.qself.is_none() && p.path.leading_colon.is_none() => {
                            let Some(last) = p.path.segments.last() else { break None };
                            let l = last.ident.to_string();
                            if (l == "Result" || l == "Option") && wraps.len() < 4 {
                                if let syn::PathArguments::AngleBracketed(ab) = &last.arguments {
                                    if let Some(syn::GenericArgument::Type(inner)) = ab.args.first() {
                                        wraps.push(if l == "Result" { 'R' } else { 'O' });
                                        ty = inner;
                                        continue;
                                    }
                                }
                                break None;
                            }
                            break Some(p.path.segments.iter().map(|s| s.ident.to_string()).collect());
                        }
                        _ => break None,
                    }
                };
                let Some(segs) = segs else { continue };
                let Some(l) = segs.last() else { continue };
                if l == "Self" || segs.iter().any(|s| s == "Self") || generics.contains(l) {
                    continue;
                }
                let sv: Vec<&str> = segs.iter().map(String::as_str).collect();
                if let Some(ty) = place(idx, module, &sv) {
                    out.push((f.sig.ident.to_string(), DepRet { is_async: false, wraps, ty }));
                }
            }
            Ok((names, out))
        })();
        match got {
            Ok(v) => {
                self.say("tassoc", alias, leaf, 0, &format!("read:{v:?}"));
                Some(v)
            }
            Err(why) => {
                self.say("tassoc", alias, leaf, 0, &why);
                None
            }
        }
    }

    /// SOUNDNESS R1605/R1606 — the METHOD STEPS a value of the dependency's type `ty_leaf` can take, each with the type it
    /// provably yields, read from the lock-pinned source: `{method -> placed type qual}`. A step is answered only when every
    /// declaration that could be the one a consumer's call reaches agrees on the result —
    ///   * every INHERENT `fn m` on an `impl` of `ty_leaf` (its `Self` is `ty_leaf`), and
    ///   * every `fn m` declared with a receiver by a trait the source CAN implement for the type (its `Self` is the
    ///     receiver's type): one implemented for it visibly, a blanket `impl<T> Tr for T`, or a trait an item macro names
    ///     (sea_orm's `impl_query_trait!(QueryFilter)` makes `Select`'s). The orphan rule leaves this source's trait on this
    ///     source's type to this source. Which of them the call resolves to depends on the consumer's scope, so all must
    ///     agree —
    ///
    /// and the result is `Self`, or one plain owned nominal path `place` puts in the source (no generic parameter, no
    /// `Self::Assoc`, no reference, not `async`, not inside `Result`/`Option`: a terminal like `one(db)` is left out, so a
    /// binding over it stays untyped). `QueryFilter::filter` -> `Select`, `PaginatorTrait::paginate` -> `Paginator`,
    /// `UpdateMany::col_expr` (inherent) -> `UpdateMany`.
    ///
    /// Refused wholesale (empty): no lock-pinned source, the type declared twice, or a std iteration trait visibly
    /// implemented for it. Refused per step: a file that does not parse and names `m`, an `impl` of the type holding a macro
    /// item, an item macro naming the type and `m` (or a `macro_rules!` naming the type and writing `fn $x`), a trait body
    /// macro that can define `m`, a trait declared twice. A trait from a THIRD crate in scope at the consumer is not visible
    /// here (R1200's caveat); it is the stated residual.
    pub(crate) fn step_map(&mut self, dir: &str, alias: &str, real: &str, ty_leaf: &str) -> Vec<(String, String)> {
        let key = (alias.to_string(), format!("\u{5}steps\u{5}{ty_leaf}"));
        if let Some(Some(v)) = self.rets.get(&key).map(|r| r.as_ref().map(|r| match &r.ty { RetTy::Dep(q) => q.clone(), _ => String::new() })) {
            return v.split('\u{6}').filter(|x| !x.is_empty()).filter_map(|x| x.split_once('=').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
        }
        let out = self.step_map_uncached(dir, alias, real, ty_leaf);
        let enc: Vec<String> = out.iter().map(|(m, t)| format!("{m}={t}")).collect();
        self.rets.insert(key, Some(DepRet { is_async: false, wraps: Vec::new(), ty: RetTy::Dep(enc.join("\u{6}")) }));
        self.say("steps", alias, ty_leaf, 0, &format!("{}", out.len()));
        out
    }

    fn step_map_uncached(&mut self, dir: &str, alias: &str, real: &str, ty_leaf: &str) -> Vec<(String, String)> {
        let Some(src) = self.lock_source(dir, alias, real) else { return Vec::new() };
        let Some(idx) = self.index(&src.dir) else { return Vec::new() };
        if idx.type_decls.get(ty_leaf).is_none_or(|d| d.len() != 1) {
            return Vec::new();
        }
        fn names(ts: &proc_macro2::TokenStream, w: &str) -> bool {
            ts.clone().into_iter().any(|t| match t {
                proc_macro2::TokenTree::Ident(i) => i == w,
                proc_macro2::TokenTree::Group(g) => names(&g.stream(), w),
                _ => false,
            })
        }
        fn fn_metavar(ts: &proc_macro2::TokenStream) -> bool {
            let v: Vec<proc_macro2::TokenTree> = ts.clone().into_iter().collect();
            v.iter().enumerate().any(|(k, t)| match t {
                proc_macro2::TokenTree::Ident(i) if i == "fn" => {
                    matches!(v.get(k + 1), Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '$')
                }
                proc_macro2::TokenTree::Group(g) => fn_metavar(&g.stream()),
                _ => false,
            })
        }
        // one walk: the type's inherent fns (with the module they sit in), the traits it visibly implements, every trait
        // declaration (with its module), and the macro hazards
        struct V<'a> {
            ty: &'a str,
            base: Option<String>,
            stack: Vec<String>,
            inherent: Vec<(&'a syn::Signature, Option<String>)>,
            impl_traits: Vec<String>,
            blanket_traits: Vec<String>,
            decls: Vec<(&'a syn::ItemTrait, Option<String>)>,
            impl_mac: bool,
            item_macs: Vec<&'a proc_macro2::TokenStream>,
            def_macs: Vec<&'a proc_macro2::TokenStream>,
        }
        impl V<'_> {
            fn module(&self) -> Option<String> {
                self.base.as_ref().map(|b| {
                    let mut v: Vec<String> = if b.is_empty() { Vec::new() } else { vec![b.clone()] };
                    v.extend(self.stack.iter().cloned());
                    v.join("::")
                })
            }
        }
        impl<'a> Visit<'a> for V<'a> {
            fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
                self.stack.push(m.ident.to_string());
                syn::visit::visit_item_mod(self, m);
                self.stack.pop();
            }
            fn visit_item_impl(&mut self, i: &'a syn::ItemImpl) {
                let self_leaf = match &*i.self_ty {
                    syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().map(|s| s.ident.to_string()),
                    _ => None,
                };
                let generic_self = self_leaf.as_ref().is_some_and(|l| i.generics.type_params().any(|t| t.ident == l));
                if generic_self {
                    if let Some((_, p, _)) = &i.trait_ {
                        if let Some(l) = p.segments.last() {
                            self.blanket_traits.push(l.ident.to_string());
                        }
                    }
                }
                if self_leaf.as_deref() == Some(self.ty) {
                    if i.items.iter().any(|it| matches!(it, syn::ImplItem::Macro(_) | syn::ImplItem::Verbatim(_))) {
                        self.impl_mac = true;
                    }
                    match &i.trait_ {
                        None => {
                            let m = self.module();
                            for it in &i.items {
                                if let syn::ImplItem::Fn(f) = it {
                                    self.inherent.push((&f.sig, m.clone()));
                                }
                            }
                        }
                        Some((_, p, _)) => {
                            if let Some(l) = p.segments.last() {
                                self.impl_traits.push(l.ident.to_string());
                            }
                        }
                    }
                }
                syn::visit::visit_item_impl(self, i);
            }
            fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                self.decls.push((t, self.module()));
                syn::visit::visit_item_trait(self, t);
            }
            fn visit_item_macro(&mut self, i: &'a syn::ItemMacro) {
                if i.mac.path.is_ident("macro_rules") {
                    self.def_macs.push(&i.mac.tokens);
                } else {
                    self.item_macs.push(&i.mac.tokens);
                }
            }
        }
        let mut v = V {
            ty: ty_leaf, base: None, stack: Vec::new(), inherent: Vec::new(), impl_traits: Vec::new(), blanket_traits: Vec::new(), decls: Vec::new(),
            impl_mac: false, item_macs: Vec::new(), def_macs: Vec::new(),
        };
        for (i, f) in idx.files.iter().enumerate() {
            v.base = idx.file_mods.get(i).cloned().flatten();
            v.stack.clear();
            v.visit_file(f);
        }
        if v.impl_mac || v.impl_traits.iter().any(|t| matches!(t.as_str(), "Iterator" | "Stream" | "StreamExt" | "IntoIterator")) {
            return Vec::new();
        }
        let mut trait_count: HashMap<String, usize> = HashMap::new();
        for (d, _) in &v.decls {
            *trait_count.entry(d.ident.to_string()).or_insert(0) += 1;
        }
        // The traits that can be implemented for the type at all: the orphan rule leaves an impl of THIS source's trait for
        // THIS source's type to this source, so it is one it writes — visibly, as a blanket `impl<T> Tr for T`, or through
        // an item macro whose tokens name the trait (`impl_query_trait!(QueryFilter)`). A trait none of these reach cannot
        // be the one a call on the type resolves to, and is left out of the agreement below.
        let possible = |tr: &str| -> bool {
            v.impl_traits.iter().any(|t| t == tr) || v.blanket_traits.iter().any(|t| t == tr) || v.item_macs.iter().any(|t| names(t, tr))
        };
        // the result one declaration names: `Some(None)` = `Self`, `Some(Some(segs))` = a nominal path, `None` = refused
        fn result(sig: &syn::Signature, scope: &[&syn::Generics]) -> Option<Option<Vec<String>>> {
            if sig.asyncness.is_some() {
                return None;
            }
            let syn::ReturnType::Type(_, t) = &sig.output else { return None };
            let mut t: &syn::Type = t;
            while let syn::Type::Paren(p) = t {
                t = &p.elem;
            }
            let syn::Type::Path(p) = t else { return None };
            if p.qself.is_some() || p.path.leading_colon.is_some() {
                return None;
            }
            if p.path.is_ident("Self") {
                return Some(None);
            }
            let segs: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
            let l = segs.last()?;
            if segs.iter().any(|s| s == "Self") || matches!(l.as_str(), "Result" | "Option") || generic_params(scope).contains(l) {
                return None;
            }
            Some(Some(segs))
        }
        let ty_qual = {
            let d = idx.type_decls.get(ty_leaf).and_then(|d| d[0].clone()).unwrap_or_default();
            if d.is_empty() { ty_leaf.to_string() } else { format!("{d}::{ty_leaf}") }
        };
        v.inherent.retain(|(s, _)| s.receiver().is_some());
        let mut cand: std::collections::BTreeSet<String> = v.inherent.iter().map(|(s, _)| s.ident.to_string()).collect();
        for (d, _) in v.decls.iter().filter(|(d, _)| possible(&d.ident.to_string())) {
            for it in &d.items {
                if let syn::TraitItem::Fn(f) = it {
                    if f.sig.receiver().is_some() {
                        cand.insert(f.sig.ident.to_string());
                    }
                }
            }
        }
        let mut out = Vec::new();
        'm: for m in cand {
            if idx.unparsed.iter().any(|(_, w)| w.contains(&m))
                || v.item_macs.iter().any(|t| names(t, ty_leaf) && names(t, &m))
                || v.def_macs.iter().any(|t| names(t, ty_leaf) && (names(t, &m) || fn_metavar(t)))
            {
                continue;
            }
            let mut got: Option<String> = None;
            let mut agree = |r: String| -> bool {
                match &got {
                    Some(g) if *g != r => false,
                    _ => {
                        got = Some(r);
                        true
                    }
                }
            };
            for (sig, module) in v.inherent.iter().filter(|(s, _)| s.ident == m.as_str()) {
                let r = match result(sig, &[&sig.generics]) {
                    Some(None) => ty_qual.clone(),
                    Some(Some(segs)) => {
                        let sv: Vec<&str> = segs.iter().map(String::as_str).collect();
                        match module.as_deref().and_then(|md| place(idx, md, &sv)) {
                            Some(RetTy::Dep(q)) => q,
                            _ => continue 'm,
                        }
                    }
                    None => continue 'm,
                };
                if !agree(r) {
                    continue 'm;
                }
            }
            for (d, module) in v.decls.iter().filter(|(d, _)| possible(&d.ident.to_string())) {
                for it in &d.items {
                    match it {
                        syn::TraitItem::Fn(f) if f.sig.ident == m.as_str() && f.sig.receiver().is_some() => {
                            if trait_count.get(&d.ident.to_string()).copied().unwrap_or(0) > 1 {
                                continue 'm;
                            }
                            let r = match result(&f.sig, &[&d.generics, &f.sig.generics]) {
                                Some(None) => ty_qual.clone(),
                                Some(Some(segs)) => {
                                    let sv: Vec<&str> = segs.iter().map(String::as_str).collect();
                                    match module.as_deref().and_then(|md| place(idx, md, &sv)) {
                                        Some(RetTy::Dep(q)) => q,
                                        _ => continue 'm,
                                    }
                                }
                                None => continue 'm,
                            };
                            if !agree(r) {
                                continue 'm;
                            }
                        }
                        syn::TraitItem::Macro(mm) => {
                            let name = mm.mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                            match idx.macros.get(&name) {
                                Some(f) if !f.fixed.contains(&m) && !f.computed && !(f.metavar && names(&mm.mac.tokens, &m)) => {}
                                _ => continue 'm,
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(g) = got {
                out.push((m, g));
            }
        }
        out
    }

    /// SOUNDNESS R1607 — does trait `leaf`'s declaration in the LOCK-PINNED source of `alias` (`lock_source`; the owner's
    /// ruling — never the semver union `trait_declares` reads to narrow) name a fn `member`, itself or through a supertrait
    /// this source declares? `Some(true)` / `Some(false)` read; `None` with no lock-pinned source, no single declaration, a
    /// macro that may declare the trait, or a macro item in its body.
    pub(crate) fn trait_declares_locked(&mut self, dir: &str, alias: &str, real: &str, leaf: &str, member: &str) -> Option<bool> {
        let src = self.lock_source(dir, alias, real)?;
        let idx = self.index(&src.dir)?;
        if idx.unparsed.iter().any(|(_, w)| w.contains(leaf)) {
            return None;
        }
        struct T<'a>(Vec<&'a syn::ItemTrait>, bool);
        impl<'a> Visit<'a> for T<'a> {
            fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
                self.0.push(t);
                syn::visit::visit_item_trait(self, t);
            }
        }
        let mut v = T(Vec::new(), false);
        for f in &idx.files {
            v.visit_file(f);
        }
        let mut work = vec![leaf.to_string()];
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(l) = work.pop() {
            if !seen.insert(l.clone()) || seen.len() > 16 {
                continue;
            }
            let ds: Vec<&&syn::ItemTrait> = v.0.iter().filter(|t| t.ident == l.as_str()).collect();
            let [d] = ds.as_slice() else {
                if l == leaf {
                    return None;
                }
                continue; // a supertrait of another package: not ours to read
            };
            for it in &d.items {
                match it {
                    syn::TraitItem::Fn(f) if f.sig.ident == member => return Some(true),
                    syn::TraitItem::Macro(_) => return None,
                    _ => {}
                }
            }
            for b in &d.supertraits {
                if let syn::TypeParamBound::Trait(t) = b {
                    if let Some(s) = t.path.segments.last() {
                        work.push(s.ident.to_string());
                    }
                }
            }
        }
        let _ = v.1;
        Some(false)
    }

    /// Bound-dispatch L2 (SOUNDNESS R1954 / R1966 / R1976) — WHICH TRAIT DECLARES `member`, for a `dispatchesOn` key minted as
    /// `<alias>#<trait_path>::<member>`, read from the LOCK-PINNED source of `alias` (the owner's ⟨0.42⟩ rule, as
    /// `trait_declares_locked`) and, for a supertrait of another package, from THAT package's lock-pinned source (the same
    /// Cargo.lock). `None` is every doubt (`SrcIndex::trait_declarers`): no lock-pinned source, a source over `TRAIT_SRC_CAP`, a
    /// trait or supertrait this reading cannot place, a macro that may declare one, a std supertrait that declares the member,
    /// and a package reached more than three hops away. The packages read are recorded with `note_typed` by the caller.
    pub(crate) fn declaring_trait_locked(&mut self, dir: &str, alias: &str, real: &str, trait_path: &str, member: &str) -> Option<KeyDecl> {
        let k = (alias.to_string(), trait_path.to_string(), member.to_string());
        if let Some(v) = self.l2decl.get(&k) {
            return v.clone();
        }
        let v = self.l2_read(dir, alias, real, trait_path, member, 0).map(|(own, _, found)| {
            if own {
                KeyDecl::Own
            } else if found.is_empty() {
                KeyDecl::NotDeclared
            } else {
                KeyDecl::Moved(found)
            }
        });
        if candor_report::env::trace("CANDOR_DEPSIG_INSTR") {
            eprintln!("DSL2\t{alias}#{trait_path}::{member}\t{v:?}"); // §E1 REACH COUNTER
        }
        self.l2decl.insert(k, v.clone());
        v
    }

    /// The packages `declaring_trait_locked` read for one key's answer (the key's own, and every other package it walked into).
    pub(crate) fn l2_packages(&self, alias: &str, found: &[(String, String)]) -> Vec<String> {
        let mut v = vec![alias.to_string()];
        for (p, _) in found {
            if !v.contains(p) {
                v.push(p.clone());
            }
        }
        v
    }

    /// `(own, the asked trait's qual, the declaring traits)` for one package, recursing into `ask`.
    fn l2_read(&mut self, dir: &str, alias: &str, real: &str, trait_path: &str, member: &str, depth: usize) -> Option<L2Read> {
        if depth > 3 {
            return None;
        }
        let src = self.lock_source(dir, alias, real)?;
        if src_bytes(&src.dir) > TRAIT_SRC_CAP && !self.idx.contains_key(src.dir.as_path()) {
            return None;
        }
        let (leaf, want_mod) = match trait_path.rsplit_once("::") {
            Some((m, l)) => (l, Some(m)),
            None => (trait_path, None),
        };
        let r = self.index(&src.dir)?.trait_declarers(leaf, want_mod, member)?;
        if r.own {
            return Some((true, r.start, Vec::new()));
        }
        let mut found: Vec<(String, String)> = r.found.iter().map(|q| (alias.to_string(), q.clone())).collect();
        for p in &r.ask {
            let (root, rest) = p.split_once("::")?;
            if root == alias || root == real {
                return None; // the package naming itself by its crate name: not a path this reading places
            }
            let (own, start, sub) = self.l2_read(dir, root, root, rest, member, depth + 1)?;
            if own {
                found.push((root.to_string(), start));
            } else {
                found.extend(sub);
            }
        }
        found.sort();
        found.dedup();
        Some((false, r.start, found))
    }

    pub(crate) fn conversion_targets(&mut self, dir: &str, alias: &str, real: &str, callee: &str, pos: usize) -> ConvTargets {
        let key = (alias.to_string(), callee.to_string(), pos);
        if let Some(v) = self.conv.get(&key) {
            return v.clone();
        }
        let (v, why) = self.judged(dir, alias, real, callee, pos, cand_converts);
        self.say("conv", alias, callee, pos, &why);
        self.conv.insert(key, v.clone());
        v
    }
}

/// SOUNDNESS R1578 — `<a|->\u{1}<module>\u{1}<wrappers>\u{1}<written path>` for a candidate whose return is one plain OWNED
/// nominal path, possibly inside `Result<..>` / `Option<..>` (the wrappers outermost first, `R` / `O`); `Self` is read as the
/// impl's self type. `Ok(None)` for every other shape — a reference included, since a borrowed value is not the owned
/// receiver a later step would assume, and a generic parameter, `impl`, `dyn`, a tuple.
fn cand_returns(c: &Cand<'_>, _pos: usize) -> Result<Option<BTreeSet<String>>, ()> {
    let syn::ReturnType::Type(_, ty) = c.output else { return Ok(None) };
    let Some(m) = &c.module else { return Ok(None) };
    let mut t: &syn::Type = ty;
    let mut wraps = String::new();
    let segs = loop {
        match t {
            syn::Type::Paren(p) => t = &p.elem,
            syn::Type::Group(g) => t = &g.elem,
            // SOUNDNESS R1627 — `&mut Self` / `&Self` (a builder step): the OUTERMOST layer only, over a plain nominal (`M` / `S`)
            syn::Type::Reference(r) if wraps.is_empty() && !candor_report::env::switch("CANDOR_R1627_OFF") && !candor_report::env::switch("CANDOR_R1627_REF_OFF") => {
                // only `Self` (the builder idiom): any other referent is a different change (reach measured, R1691)
                if !matches!(&*r.elem, syn::Type::Path(p) if p.qself.is_none() && p.path.is_ident("Self")) {
                    return Ok(None);
                }
                wraps.push(if r.mutability.is_some() { 'M' } else { 'S' });
                t = &r.elem;
            }
            syn::Type::Path(p) if p.qself.is_none() && p.path.leading_colon.is_none() => {
                let last = p.path.segments.last().ok_or(())?;
                let leaf = last.ident.to_string();
                if (leaf == "Result" || leaf == "Option") && wraps.len() < 4 {
                    if let syn::PathArguments::AngleBracketed(ab) = &last.arguments {
                        if let Some(syn::GenericArgument::Type(inner)) = ab.args.first() {
                            wraps.push(if leaf == "Result" { 'R' } else { 'O' });
                            t = inner;
                            continue;
                        }
                    }
                    return Ok(None);
                }
                let mut v: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
                if v.last().is_some_and(|l| l == "Self") {
                    if v.len() != 1 {
                        return Ok(None); // `Self::Assoc`
                    }
                    match &c.site {
                        Site::Inherent(Some(t)) | Site::TraitImpl(_, Some(t)) => v = vec![t.clone()],
                        _ => return Ok(None),
                    }
                }
                break v;
            }
            _ => return Ok(None),
        }
    };
    let leaf = segs.last().cloned().unwrap_or_default();
    if generic_params(&c.scope).contains(&leaf) {
        return Ok(None);
    }
    let a = if c.is_async { "a" } else { "-" };
    Ok(Some(BTreeSet::from([format!("{a}\u{1}{m}\u{1}{wraps}\u{1}{}", segs.join("::"))])))
}

/// SOUNDNESS R1605 — `DepSigs::trait_assoc_rets`: every receiver-less member the declaration names, and the placed return
/// of each that has one.
pub(crate) type TraitAssoc = (Vec<String>, Vec<(String, DepRet)>);

/// SOUNDNESS R1578 — what a dependency callee returns (`DepSigs::ret_of`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DepRet {
    /// an `async fn`: the call is a future, and only `.await` yields the rest
    pub(crate) is_async: bool,
    /// `Result` / `Option` wrappers, outermost first (`R` / `O`)
    pub(crate) wraps: Vec<char>,
    pub(crate) ty: RetTy,
}

/// SOUNDNESS R1578 — the placed type: one the dependency declares (its crate-relative qual), or a std type (its leaf).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RetTy {
    Dep(String),
    Std(String),
}

/// SOUNDNESS R1578 — where a written return path, in module `module` of the dependency `idx`, names its type:
///   * rooted at `std` / `core` / `alloc` -> `Std`; rooted at any other crate -> refused;
///   * rooted inside the crate (`crate`/`self`/`super`/a local module) -> the leaf must be declared exactly once;
///   * one segment: a `use` of that leaf from std/core/alloc in that module -> `Std`; from another crate, or a module an
///     external glob fills -> refused; declared exactly once in the crate -> `Dep`; a std PRELUDE type -> `Std`;
///   * a declaration must sit in a module the `src/` layout names, with no `#[path]` and no alias of the leaf.
fn place(idx: &SrcIndex, module: &str, segs: &[&str]) -> Option<RetTy> {
    let leaf = *segs.last()?;
    let std_root = |r: &str| matches!(r, "std" | "core" | "alloc");
    let declared = || -> Option<RetTy> {
        match idx.type_decls.get(leaf) {
            Some(d) if d.len() == 1 && !idx.path_attr && !idx.aliases.contains_key(leaf) => {
                let m = d[0].clone()?;
                Some(RetTy::Dep(if m.is_empty() { leaf.to_string() } else { format!("{m}::{leaf}") }))
            }
            _ => None,
        }
    };
    if segs.len() >= 2 {
        if std_root(segs[0]) {
            return Some(RetTy::Std(leaf.to_string()));
        }
        if !matches!(segs[0], "crate" | "self" | "super") && idx.external_root(segs[0]) {
            return None;
        }
        return declared();
    }
    let m = Some(module.to_string());
    if let Some(root) = idx.ext_use.get(&m).and_then(|u| u.get(leaf)) {
        return std_root(root).then(|| RetTy::Std(leaf.to_string()));
    }
    if idx.ext_glob.contains(&m) {
        return None;
    }
    if idx.type_decls.contains_key(leaf) {
        return declared();
    }
    matches!(leaf, "String" | "Vec" | "Box" | "Option" | "Result").then(|| RetTy::Std(leaf.to_string()))
}

/// SOUNDNESS R1186 — the conversion target a bound's type argument names: its outer nominal leaf, or `*` when it is
/// (or names) one of the candidate's generic parameters, `Self`, or no plain path at all.
fn conv_target(t: &syn::Type, generic_names: &HashSet<String>) -> String {
    let mut n = TyNames::default();
    n.visit_type(t);
    if n.0.iter().any(|x| generic_names.contains(x) || x == "Self") {
        return "*".to_string();
    }
    let mut t = t;
    while let syn::Type::Reference(r) = t {
        t = &r.elem;
    }
    match t {
        syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_else(|| "*".to_string()),
        _ => "*".to_string(),
    }
}

/// SOUNDNESS R1186 — the first type argument of a bound's last path segment (`Into<String>` → `String`).
fn bound_type_arg(b: &syn::TraitBound) -> Option<&syn::Type> {
    match &b.path.segments.last()?.arguments {
        syn::PathArguments::AngleBracketed(a) => a.args.iter().find_map(|g| match g {
            syn::GenericArgument::Type(t) => Some(t),
            _ => None,
        }),
        _ => None,
    }
}

/// SOUNDNESS R1186 — `cand_allows`'s twin for conversions: `Some(targets)` (possibly empty), `None` (any), `Err(())`
/// when the candidate has no input at `pos`.
fn cand_converts(c: &Cand<'_>, pos: usize) -> Result<Option<BTreeSet<(String, String)>>, ()> {
    let arg = c.inputs.get(pos).ok_or(())?;
    let syn::FnArg::Typed(pt) = arg else { return Ok(None) };
    let generic_names: HashSet<String> = c
        .scope
        .iter()
        .flat_map(|g| g.params.iter())
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            _ => None,
        })
        .collect();
    let mut tn = TyNames::default();
    tn.visit_type(&pt.ty);
    if tn.0.contains("Self") {
        return Ok(None);
    }
    let mut out: BTreeSet<(String, String)> = BTreeSet::new();
    // One bound on a type the value flows through: a conversion it runs, a known std trait that runs none, or doubt.
    let judge = |b: &syn::TraitBound, out: &mut BTreeSet<(String, String)>| -> bool {
        let Some(l) = b.path.segments.last().map(|s| s.ident.to_string()) else { return true };
        match l.as_str() {
            "Into" | "TryInto" => {
                let t = bound_type_arg(b).map(|t| conv_target(t, &generic_names)).unwrap_or_else(|| "*".to_string());
                out.insert((if l == "Into" { "From" } else { "TryFrom" }.to_string(), t));
                true
            }
            _ => implied(&l).is_some(),
        }
    };
    let mut work: Vec<String> = tn.0.iter().filter(|n| generic_names.contains(*n)).cloned().collect();
    // `impl Trait` / `dyn Trait` in the parameter's own type.
    let mut inline: Vec<&syn::TraitBound> = Vec::new();
    struct Inline<'b, 'ast>(&'b mut Vec<&'ast syn::TraitBound>);
    impl<'ast> Visit<'ast> for Inline<'_, 'ast> {
        fn visit_type_impl_trait(&mut self, t: &'ast syn::TypeImplTrait) {
            for b in &t.bounds {
                if let syn::TypeParamBound::Trait(tb) = b {
                    self.0.push(tb);
                }
            }
            syn::visit::visit_type_impl_trait(self, t);
        }
        fn visit_type_trait_object(&mut self, t: &'ast syn::TypeTraitObject) {
            for b in &t.bounds {
                if let syn::TypeParamBound::Trait(tb) = b {
                    self.0.push(tb);
                }
            }
            syn::visit::visit_type_trait_object(self, t);
        }
    }
    Inline(&mut inline).visit_type(&pt.ty);
    if work.is_empty() && inline.is_empty() {
        return Ok(Some(BTreeSet::new())); // a concrete type: the consumer's value cannot be passed here
    }
    for b in &inline {
        if matches!(b.modifier, syn::TraitBoundModifier::None) && !judge(b, &mut out) {
            return Ok(None);
        }
        let mut n = TyNames::default();
        n.visit_trait_bound(b);
        work.extend(n.0.into_iter().filter(|x| generic_names.contains(x)));
    }
    let mentioned_generics: Vec<String> = work.clone();
    // The generics the value flows through: the parameter's own, closed over the generics their bounds name.
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(g) = work.pop() {
        if !seen.insert(g.clone()) {
            continue;
        }
        for gens in &c.scope {
            let mut preds: Vec<(Vec<String>, Vec<&syn::TraitBound>)> = Vec::new();
            for p in &gens.params {
                if let syn::GenericParam::Type(t) = p {
                    let bs = t.bounds.iter().filter_map(|b| match b {
                        syn::TypeParamBound::Trait(tb) => Some(tb),
                        _ => None,
                    });
                    preds.push((vec![t.ident.to_string()], bs.collect()));
                }
            }
            if let Some(w) = &gens.where_clause {
                for pred in &w.predicates {
                    if let syn::WherePredicate::Type(pt2) = pred {
                        let mut bn = TyNames::default();
                        bn.visit_type(&pt2.bounded_ty);
                        let bs = pt2.bounds.iter().filter_map(|b| match b {
                            syn::TypeParamBound::Trait(tb) => Some(tb),
                            _ => None,
                        });
                        preds.push((bn.0.into_iter().collect(), bs.collect()));
                    }
                }
            }
            for (bounded, bs) in preds {
                for b in bs {
                    if !matches!(b.modifier, syn::TraitBoundModifier::None) {
                        continue;
                    }
                    let mut an = TyNames::default();
                    an.visit_trait_bound(b);
                    let on_g = bounded.contains(&g);
                    // a bound whose ARGUMENTS name `g` (`U: From<T>`, `DErr: From<E>`, `S: Sink<T>`)
                    let names_g = an.0.contains(&g) && !on_g;
                    if on_g {
                        if !judge(b, &mut out) {
                            return Ok(None);
                        }
                        work.extend(an.0.iter().filter(|x| generic_names.contains(*x) && !seen.contains(*x)).cloned());
                        if bounded.len() > 1 {
                            work.extend(bounded.iter().filter(|x| generic_names.contains(*x) && !seen.contains(*x)).cloned());
                        }
                    } else if names_g {
                        let l = b.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                        match l.as_str() {
                            "From" | "TryFrom" => {
                                let t = if bounded.iter().any(|x| generic_names.contains(x) || x == "Self") {
                                    "*".to_string()
                                } else {
                                    // the bounded type's own outer leaf, as the predicate wrote it
                                    gens.where_clause
                                        .as_ref()
                                        .and_then(|w| w.predicates.iter().find_map(|p| match p {
                                            syn::WherePredicate::Type(pt2) if pt2.bounds.iter().any(|x| matches!(x, syn::TypeParamBound::Trait(tb) if std::ptr::eq(tb, b))) => Some(conv_target(&pt2.bounded_ty, &generic_names)),
                                            _ => None,
                                        }))
                                        .unwrap_or_else(|| "*".to_string())
                                };
                                out.insert((l.clone(), t));
                            }
                            // a std trait taking `g` as an argument runs no conversion of it (`F: Fn(T)`, `PartialEq<T>`)
                            _ if implied(&l).is_some() => {}
                            _ => return Ok(None),
                        }
                    }
                }
            }
        }
    }
    // A parameter neither whose binding nor whose generic names the body mentions cannot be converted.
    if !out.is_empty() {
        if let Some(b) = c.body {
            let mut w = Words::default();
            w.visit_block(b);
            let mut binds = TyNames::default();
            binds.visit_pat(&pt.pat);
            let used = binds.0.iter().any(|n| w.0.contains(n)) || mentioned_generics.iter().any(|g| w.0.contains(g));
            if !used {
                return Ok(Some(BTreeSet::new()));
            }
        }
    }
    Ok(Some(out))
}

/// One `[[package]]` of a Cargo.lock: name, version, `source`, `checksum`.
type LockEntry = (String, String, Option<String>, Option<String>);

/// SOUNDNESS R1603 — the registry checkout of `name-version` whose downloaded `.crate` (cargo's `registry/cache/<index>/`)
/// hashes to the lock's `checksum`, as `registry/src/<same index>/<name>-<version>`. `None` for a missing or malformed
/// checksum, no matching `.crate`, or no extracted checkout beside it. Checksum equality, not the index directory's name, is
/// the test: the directory name is a hash of the registry URL cargo does not expose, and identical bytes are identical source
/// wherever a mirror put them. A checkout edited after extraction is not detected (cargo records nothing to compare it to).
fn registry_checkout(name: &str, version: &str, checksum: Option<&str>) -> Option<std::path::PathBuf> {
    let want = checksum.filter(|c| c.len() == 64 && c.bytes().all(|b| b.is_ascii_hexdigit()))?.to_ascii_lowercase();
    let home = candor_report::env::operator("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| Path::new(&candor_report::env::operator("HOME").unwrap_or_default()).join(".cargo"));
    let mut idxs: Vec<std::path::PathBuf> = std::fs::read_dir(home.join("registry").join("cache")).ok()?.flatten().map(|e| e.path()).collect();
    idxs.sort();
    for idx in idxs {
        let Ok(bytes) = std::fs::read(idx.join(format!("{name}-{version}.crate"))) else { continue };
        if sha256_hex(&bytes) != want {
            continue;
        }
        let src = home.join("registry").join("src").join(idx.file_name()?).join(format!("{name}-{version}"));
        if src.join("Cargo.toml").is_file() {
            return Some(src);
        }
    }
    None
}

/// SHA-256 (FIPS 180-4), lower-case hex. Local so the scanner takes no hashing dependency for one comparison.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
        0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
        0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod r1603_sha256 {
    #[test]
    fn known_vectors() {
        assert_eq!(super::sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(super::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // two blocks (the padding crosses a block boundary)
        assert_eq!(
            super::sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
