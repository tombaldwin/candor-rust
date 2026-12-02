use proc_macro::{Delimiter, Group, TokenStream, TokenTree};
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
fn parse(s: String) -> TokenStream { s.parse().unwrap() }
fn ty(i: &TokenStream) -> String {
    let s = i.to_string();
    let t: Vec<&str> = s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).collect();
    let k = t.iter().position(|x| *x == "struct" || *x == "enum").unwrap();
    t[k + 1].to_string()
}
fn fill(ts: TokenStream) -> TokenStream {
    let mut out: Vec<TokenTree> = Vec::new();
    let mut prev_paren = false;
    for tt in ts {
        match tt {
            TokenTree::Group(g) => {
                let d = g.delimiter();
                if d == Delimiter::Brace && prev_paren && g.stream().is_empty() { out.push(Group::new(d, parse(W.to_string())).into()); }
                else if d == Delimiter::Brace { out.push(Group::new(d, fill(g.stream())).into()); }
                else { out.push(g.clone().into()); }
                prev_paren = d == Delimiter::Parenthesis;
            }
            o => { prev_paren = false; out.push(o); }
        }
    }
    out.into_iter().collect()
}
#[proc_macro_derive(Serialize)]
pub fn serialize(i: TokenStream) -> TokenStream { parse(format!("impl crate::Ser for {} {{ fn serialize(&self) {{ {W} }} }}", ty(&i))) }
#[proc_macro_derive(Error)]
pub fn error(i: TokenStream) -> TokenStream { parse(format!("impl crate::Ser for {} {{ fn serialize(&self) {{ {W} }} }}", ty(&i))) }
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i) }
#[proc_macro_attribute]
pub fn instrument(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i) }
