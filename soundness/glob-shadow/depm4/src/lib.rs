// SOUNDNESS R2143 round 4 — Fable's round-3 `pq4m` (t8): an attribute proc-macro whose expansion ADDS a module-level `type u8 = ..` beside the item it decorates.
use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn alias_u8(_a: TokenStream, item: TokenStream) -> TokenStream {
    let mut out: TokenStream = "pub type u8 = crate::loud::Loud;".parse().unwrap();
    out.extend(item);
    out
}
