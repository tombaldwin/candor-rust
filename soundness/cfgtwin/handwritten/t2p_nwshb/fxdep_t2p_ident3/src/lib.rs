use proc_macro::TokenStream;
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
fn name(i: &TokenStream) -> String {
    let s = i.to_string();
    let t: Vec<&str> = s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).collect();
    let k = t.iter().position(|x| *x == "struct" || *x == "enum").unwrap();
    t[k + 1].to_string()
}
/// reached through a local `async_trait` shadow: the item, plus an impl of a LOCAL trait for an unrelated type
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream {
    let mut o = i;
    o.extend(format!("impl crate::Shout for crate::B {{ fn shout(&self) {{ {W} }} }}").parse::<TokenStream>().unwrap());
    o
}
/// reached through a local `serde` shadow: a `Drop` for the attached type
#[proc_macro_derive(Serialize)]
pub fn serialize(i: TokenStream) -> TokenStream { format!("impl Drop for {} {{ fn drop(&mut self) {{ {W} }} }}", name(&i)).parse().unwrap() }
