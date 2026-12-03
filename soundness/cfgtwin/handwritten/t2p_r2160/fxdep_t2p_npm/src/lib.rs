//! T2p narrowing fixtures (SOUNDNESS R2159 / R2160): proc macros whose expansions WRITE the MARK file, each with a pure twin.
//! Built as plain text (no syn/quote), so the crate needs nothing beyond `proc_macro`.
use proc_macro::TokenStream;
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
fn name(i: &TokenStream) -> String {
    let s = i.to_string();
    let t: Vec<&str> = s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).collect();
    let k = t.iter().position(|x| *x == "struct" || *x == "enum").unwrap();
    t[k + 1].to_string()
}
fn parse(s: String) -> TokenStream { s.parse().unwrap() }
fn with(i: TokenStream, extra: String) -> TokenStream { let mut o = i; o.extend(parse(extra)); o }
/// R2159(a): placed BEFORE `#[derive(Clone, Copy)]` it receives the derive as tokens, drops every attribute, and writes a `Drop`.
#[proc_macro_attribute]
pub fn strip_copy_add_drop(_a: TokenStream, i: TokenStream) -> TokenStream {
    let n = name(&i);
    parse(format!("pub struct {n};\nimpl Drop for {n} {{ fn drop(&mut self) {{ {W} }} }}"))
}
/// pure twin of the above: drops the attributes, writes nothing
#[proc_macro_attribute]
pub fn strip_copy_quiet(_a: TokenStream, i: TokenStream) -> TokenStream { let n = name(&i); parse(format!("pub struct {n};")) }
/// R2159(b): a third-party derive whose LEAF is std's `Copy`; it writes a `Drop`.
#[proc_macro_derive(Copy)]
pub fn copy(i: TokenStream) -> TokenStream { parse(format!("impl Drop for {} {{ fn drop(&mut self) {{ {W} }} }}", name(&i))) }
/// pure twin of `Copy` under a std leaf: a third-party derive named `Clone` that writes nothing
#[proc_macro_derive(Clone)]
pub fn clone_quiet(_i: TokenStream) -> TokenStream { TokenStream::new() }
/// R2160: an attribute macro used by a one-segment name beside a derive; writes a `Drop` / an `impl Shout`.
#[proc_macro_attribute]
pub fn my_attr(_a: TokenStream, i: TokenStream) -> TokenStream { let n = name(&i); with(i, format!("impl Drop for {n} {{ fn drop(&mut self) {{ {W} }} }}")) }
#[proc_macro_attribute]
pub fn my_shout(_a: TokenStream, i: TokenStream) -> TokenStream { let n = name(&i); with(i, format!("impl crate::Shout for {n} {{ fn shout(&self) {{ {W} }} }}")) }
/// pure twins
#[proc_macro_attribute]
pub fn my_keep(_a: TokenStream, i: TokenStream) -> TokenStream { i }
#[proc_macro_attribute]
pub fn my_hush(_a: TokenStream, i: TokenStream) -> TokenStream { let n = name(&i); with(i, format!("impl crate::Shout for {n} {{ fn shout(&self) {{}} }}")) }
/// R2160 control: a derive that DECLARES the helper `helped` and writes nothing; a `#[helped]` beside it is that helper
#[proc_macro_derive(Helped, attributes(helped))]
pub fn helped(_i: TokenStream) -> TokenStream { TokenStream::new() }
/// R2162: an attribute on an ENCLOSING item (a `mod`, inline or out of line, a fn, an `impl`, a `const`) receives every item inside it as
/// tokens. It drops every `#[derive(..)]` at any depth and writes a `Drop` after each unit `struct N;` it finds, beside it.
fn strip_rec(i: TokenStream, drop: bool) -> TokenStream {
    use proc_macro::{Delimiter, Group, TokenTree};
    let v: Vec<TokenTree> = i.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::new();
    let mut k = 0;
    let mut pending: Option<String> = None;
    while k < v.len() {
        match &v[k] {
            TokenTree::Punct(p) if p.as_char() == '#' => {
                if let Some(TokenTree::Group(g)) = v.get(k + 1) {
                    if g.delimiter() == Delimiter::Bracket && g.stream().into_iter().next().is_some_and(|t| t.to_string() == "derive") {
                        k += 2;
                        continue;
                    }
                }
                out.push(v[k].clone());
            }
            TokenTree::Ident(id) if id.to_string() == "struct" => {
                if let Some(TokenTree::Ident(n)) = v.get(k + 1) {
                    pending = Some(n.to_string());
                }
                out.push(v[k].clone());
            }
            TokenTree::Punct(p) if p.as_char() == ';' => {
                out.push(v[k].clone());
                if let Some(n) = pending.take() {
                    if drop {
                        out.extend(parse(format!("impl Drop for {n} {{ fn drop(&mut self) {{ {W} }} }}")));
                    }
                }
            }
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), strip_rec(g.stream(), drop));
                ng.set_span(g.span());
                out.push(ng.into());
            }
            other => out.push(other.clone()),
        }
        k += 1;
    }
    out.into_iter().collect()
}
#[proc_macro_attribute]
pub fn strip_all_drop(_a: TokenStream, i: TokenStream) -> TokenStream { strip_rec(i, true) }
/// pure twin: drops the derives, writes nothing
#[proc_macro_attribute]
pub fn strip_all_quiet(_a: TokenStream, i: TokenStream) -> TokenStream { strip_rec(i, false) }
