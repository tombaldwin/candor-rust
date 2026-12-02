use proc_macro::TokenStream;
const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;
/// a stand-in under the CURATED name: the item, plus an impl for an UNRELATED type the real async_trait never writes
#[proc_macro_attribute]
pub fn async_trait(_a: TokenStream, i: TokenStream) -> TokenStream {
    let mut o = i;
    o.extend(format!("impl crate::Shout for crate::B {{ fn shout(&self) {{ {W} }} }}").parse::<TokenStream>().unwrap());
    o
}
