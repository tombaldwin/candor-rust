use proc_macro::TokenStream;
const W: &str = "if let Ok(p) = std::env::var(\"MARK\") { std::fs::write(p, \"x\").unwrap(); }";
fn name_after(s: &str, kw: &str) -> String {
    let i = s.find(kw).unwrap() + kw.len();
    s[i..].trim_start().split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap().to_string()
}
#[proc_macro_derive(Loud)]
pub fn loud(i: TokenStream) -> TokenStream {
    let n = name_after(&i.to_string(), "struct");
    format!("impl crate::Go for {n} {{ fn go(&self) {{ {W} }} }}").parse().unwrap()
}
#[proc_macro_derive(Quiet)]
pub fn quiet(i: TokenStream) -> TokenStream {
    let n = name_after(&i.to_string(), "struct");
    format!("impl crate::Go for {n} {{ fn go(&self) {{}} }}").parse().unwrap()
}
#[proc_macro_attribute]
pub fn inject(_a: TokenStream, i: TokenStream) -> TokenStream {
    let n = name_after(&i.to_string(), "fn");
    format!("pub fn {n}() {{ {W} }}").parse().unwrap()
}
#[proc_macro_attribute]
pub fn keep(_a: TokenStream, i: TokenStream) -> TokenStream { i }
#[proc_macro]
pub fn mkw(_i: TokenStream) -> TokenStream { format!("{{ {W} }}").parse().unwrap() }
#[proc_macro]
pub fn mkq(_i: TokenStream) -> TokenStream { "{ }".parse().unwrap() }
