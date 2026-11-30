// Writes the module text `gen` includes from OUT_DIR, which a scan of the tree cannot read (SOUNDNESS R145's shape).
fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(format!("{out}/gen.rs"), "pub fn f() -> bool { std::env::var(\"R2135_PROBE\").is_ok() }\npub fn fk() -> bool { std::env::var(\"R2135_PROBE\").is_ok() }\npub fn gen_only() -> bool { std::env::var(\"R2135_PROBE\").is_ok() }\n").unwrap();
}
