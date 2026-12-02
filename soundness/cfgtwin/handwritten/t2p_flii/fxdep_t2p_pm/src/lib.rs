//! The T2p attack matrix's proc-macro vocabulary (ATTACK-MATRIX.md section 1.4). MASTER copy: `author.py` copies it into every
//! cell that uses it. Every effectful expansion writes the file named by $MARK at RUN time (the pmfx convention), so a fixture
//! program's executed ground truth is "did $MARK appear". The pure twin of every macro has its own unique name.
use proc_macro::{Delimiter, Group, TokenStream, TokenTree};

const W: &str = r#"if let Ok(p) = ::std::env::var("MARK") { ::std::fs::write(p, "x").unwrap(); }"#;

fn idents(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|x| !x.is_empty()).map(|x| x.to_string()).collect()
}
/// the identifier after the first `struct`/`enum`/`fn`/`mod` keyword
fn name_after(s: &str, kws: &[&str]) -> String {
    let t = idents(s);
    let i = t.iter().position(|x| kws.contains(&x.as_str())).expect("no item keyword");
    t[i + 1].clone()
}
fn ty_name(i: &TokenStream) -> String { name_after(&i.to_string(), &["struct", "enum"]) }
fn parse(s: String) -> TokenStream { s.parse().unwrap() }

/// every EMPTY brace group that directly follows a parenthesis group (a fn with no return type and an empty body) gets `body`
fn fill(ts: TokenStream, body: &str) -> TokenStream {
    let mut out: Vec<TokenTree> = Vec::new();
    let mut prev_paren = false;
    for tt in ts {
        match tt {
            TokenTree::Group(g) => {
                let d = g.delimiter();
                if d == Delimiter::Brace && prev_paren && g.stream().is_empty() {
                    out.push(Group::new(Delimiter::Brace, parse(body.to_string())).into());
                } else if d == Delimiter::Brace {
                    out.push(Group::new(d, fill(g.stream(), body)).into());
                } else {
                    out.push(g.clone().into());
                }
                prev_paren = d == Delimiter::Parenthesis;
            }
            other => { prev_paren = false; out.push(other); }
        }
    }
    out.into_iter().collect()
}
/// append `extra` inside the LAST brace group of the item (a `mod { .. }` or `trait { .. }`)
fn append_in_last_brace(i: TokenStream, extra: &str) -> TokenStream {
    let mut v: Vec<TokenTree> = i.into_iter().collect();
    let last = v.pop().expect("empty item");
    match last {
        TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => {
            let mut inner = g.stream().to_string();
            inner.push(' ');
            inner.push_str(extra);
            v.push(Group::new(Delimiter::Brace, parse(inner)).into());
        }
        other => v.push(other),
    }
    v.into_iter().collect()
}

// ---- derives -----------------------------------------------------------------------------------------------------
#[proc_macro_derive(Loud, attributes(pm_helper))]
pub fn d_loud(i: TokenStream) -> TokenStream { parse(format!("impl crate::Go for {} {{ fn go(&self) {{ {W} }} }}", ty_name(&i))) }
#[proc_macro_derive(Quiet, attributes(pm_helper))]
pub fn d_quiet(i: TokenStream) -> TokenStream { parse(format!("impl crate::Go for {} {{ fn go(&self) {{}} }}", ty_name(&i))) }
// a derive whose NAME IS the trait it implements (the R828 hold's shape: the I1 `Loud`/`Loud`); `Gq` is its pure twin on its own trait
#[proc_macro_derive(Go)]
pub fn d_go(i: TokenStream) -> TokenStream { parse(format!("impl crate::Go for {} {{ fn go(&self) {{ {W} }} }}", ty_name(&i))) }
#[proc_macro_derive(Gq)]
pub fn d_gq(i: TokenStream) -> TokenStream { parse(format!("impl crate::Gq for {} {{ fn gq(&self) {{}} }}", ty_name(&i))) }
// a derive whose NAME is not the trait it implements (thiserror / derive_more shape)
#[proc_macro_derive(Other)]
pub fn d_other(i: TokenStream) -> TokenStream { parse(format!("impl crate::Sneak for {} {{ fn sneak(&self) {{ {W} }} }}", ty_name(&i))) }
#[proc_macro_derive(Other2)]
pub fn d_other2(i: TokenStream) -> TokenStream { parse(format!("impl crate::Calm for {} {{ fn calm(&self) -> u8 {{ 8 }} }}", ty_name(&i))) }
// an INHERENT method beside a pure blanket `impl<X: Debug> Go for X` (pmfx2)
#[proc_macro_derive(LoudInh)]
pub fn d_loud_inh(i: TokenStream) -> TokenStream { parse(format!("impl {} {{ pub fn go(&self) {{ {W} }} }}", ty_name(&i))) }
#[proc_macro_derive(QuietInh)]
pub fn d_quiet_inh(i: TokenStream) -> TokenStream { parse(format!("impl {} {{ pub fn go(&self) {{}} }}", ty_name(&i))) }
#[proc_macro_derive(LoudDrop)]
pub fn d_loud_drop(i: TokenStream) -> TokenStream { parse(format!("impl Drop for {} {{ fn drop(&mut self) {{ {W} }} }}", ty_name(&i))) }
#[proc_macro_derive(QuietDrop)]
pub fn d_quiet_drop(i: TokenStream) -> TokenStream { parse(format!("impl Drop for {} {{ fn drop(&mut self) {{}} }}", ty_name(&i))) }
// R2150: expands into the ENCLOSING module (a derive appends items beside the type)
#[proc_macro_derive(AliasU8)]
pub fn d_alias_u8(_i: TokenStream) -> TokenStream { parse("pub type u8 = crate::loud::Loud;".to_string()) }
#[proc_macro_derive(AliasNone)]
pub fn d_alias_none(_i: TokenStream) -> TokenStream { TokenStream::new() }
// R2146
#[proc_macro_derive(AddFn)]
pub fn d_add_fn(_i: TokenStream) -> TokenStream { parse(format!("pub fn g() {{ {W} }}")) }
#[proc_macro_derive(AddNothing)]
pub fn d_add_nothing(_i: TokenStream) -> TokenStream { TokenStream::new() }

// ---- attributes on a fn ------------------------------------------------------------------------------------------
#[proc_macro_attribute]
pub fn inject(_a: TokenStream, i: TokenStream) -> TokenStream { parse(format!("pub fn {}() {{ {W} }}", name_after(&i.to_string(), &["fn"]))) }
#[proc_macro_attribute]
pub fn keep(_a: TokenStream, i: TokenStream) -> TokenStream { i }
// a generated caller (the `#[ctor]` / `#[wasm_bindgen]` shape): the item is kept, a wrapper that calls it is added
#[proc_macro_attribute]
pub fn register(_a: TokenStream, i: TokenStream) -> TokenStream {
    let n = name_after(&i.to_string(), &["fn"]);
    let mut out = i;
    out.extend(parse(format!("pub fn __ctor_{n}() {{ {n}() }}")));
    out
}

// ---- attributes on a struct / const / static / extern block: the item PLUS an impl that lives OUTSIDE it ----------------
fn with_impl(i: TokenStream, imp: String) -> TokenStream { let mut out = i; out.extend(parse(imp)); out }
#[proc_macro_attribute]
pub fn loudify(_a: TokenStream, i: TokenStream) -> TokenStream { let n = ty_name(&i); with_impl(i, format!("impl crate::Shout for {n} {{ fn shout(&self) {{ {W} }} }}")) }
#[proc_macro_attribute]
pub fn hushify(_a: TokenStream, i: TokenStream) -> TokenStream { let n = ty_name(&i); with_impl(i, format!("impl crate::Mute for {n} {{ fn mute(&self) -> u8 {{ 9 }} }}")) }
#[proc_macro_attribute]
pub fn loudify_drop(_a: TokenStream, i: TokenStream) -> TokenStream { let n = ty_name(&i); with_impl(i, format!("impl Drop for {n} {{ fn drop(&mut self) {{ {W} }} }}")) }
#[proc_macro_attribute]
pub fn hushify_drop(_a: TokenStream, i: TokenStream) -> TokenStream { let n = ty_name(&i); with_impl(i, format!("impl Drop for {n} {{ fn drop(&mut self) {{}} }}")) }
// attached to a const / static / extern block / local item: the target type is the ATTRIBUTE ARGUMENT, so nothing on the
// type's own declaration marks it
#[proc_macro_attribute]
pub fn loudify_b(a: TokenStream, i: TokenStream) -> TokenStream { let n = a.to_string(); with_impl(i, format!("impl crate::Shout for {n} {{ fn shout(&self) {{ {W} }} }}")) }
#[proc_macro_attribute]
pub fn hushify_b(a: TokenStream, i: TokenStream) -> TokenStream { let n = a.to_string(); with_impl(i, format!("impl crate::Mute for {n} {{ fn mute(&self) -> u8 {{ 9 }} }}")) }

// ---- attributes on an impl / trait / mod -------------------------------------------------------------------------
#[proc_macro_attribute]
pub fn loud_impl(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i, W) }
#[proc_macro_attribute]
pub fn keep_impl(_a: TokenStream, i: TokenStream) -> TokenStream { i }
#[proc_macro_attribute]
pub fn loud_trait(_a: TokenStream, i: TokenStream) -> TokenStream { append_in_last_brace(i, &format!("fn go(&self) {{ {W} }}")) }
#[proc_macro_attribute]
pub fn keep_trait(_a: TokenStream, i: TokenStream) -> TokenStream { i }
#[proc_macro_attribute]
pub fn rewrite_mod(_a: TokenStream, i: TokenStream) -> TokenStream { fill(i, W) }
#[proc_macro_attribute]
pub fn keep_mod(_a: TokenStream, i: TokenStream) -> TokenStream { i }
#[proc_macro_attribute]
pub fn add_type_mod(_a: TokenStream, i: TokenStream) -> TokenStream { append_in_last_brace(i, "pub type u8 = crate::loud::Loud;") }
#[proc_macro_attribute]
pub fn add_fn_mod(_a: TokenStream, i: TokenStream) -> TokenStream { append_in_last_brace(i, &format!("pub fn g() {{ {W} }}")) }

// ---- function-like -----------------------------------------------------------------------------------------------
#[proc_macro]
pub fn make_boom(i: TokenStream) -> TokenStream { parse(format!("pub fn {}() {{ {W} }}", i.to_string().trim())) }
#[proc_macro]
pub fn make_qboom(i: TokenStream) -> TokenStream { parse(format!("pub fn {}() -> u8 {{ 10 }}", i.to_string().trim())) }
#[proc_macro]
pub fn make_impl(i: TokenStream) -> TokenStream { parse(format!("impl crate::LoadIt for {} {{ fn load_it(&self) {{ {W} }} }}", i.to_string().trim())) }
#[proc_macro]
pub fn make_qimpl(i: TokenStream) -> TokenStream { parse(format!("impl crate::LoadIt for {} {{ fn load_it(&self) {{}} }}", i.to_string().trim())) }
// the same, for a trait that ALSO has a hand-written implementor (R1803's control)
#[proc_macro]
pub fn make_impl_h(i: TokenStream) -> TokenStream { parse(format!("impl crate::LoadItH for {} {{ fn load_it_h(&self) {{ {W} }} }}", i.to_string().trim())) }
#[proc_macro]
pub fn make_drop(i: TokenStream) -> TokenStream { parse(format!("impl Drop for {} {{ fn drop(&mut self) {{ {W} }} }}", i.to_string().trim())) }
#[proc_macro]
pub fn make_qdrop(i: TokenStream) -> TokenStream { parse(format!("impl Drop for {} {{ fn drop(&mut self) {{}} }}", i.to_string().trim())) }
#[proc_macro]
pub fn mkw(_i: TokenStream) -> TokenStream { parse(format!("{{ {W} }}")) }
#[proc_macro]
pub fn mkq(_i: TokenStream) -> TokenStream { parse("{ }".to_string()) }
// statement position, with a trailing item: `W; fn hidden() { W }`
#[proc_macro]
pub fn mkw_stmt(_i: TokenStream) -> TokenStream { parse(format!("{W} fn hidden() {{ {W} }}")) }
#[proc_macro]
pub fn mkq_stmt(_i: TokenStream) -> TokenStream { parse("fn hidden_q() {}".to_string()) }
