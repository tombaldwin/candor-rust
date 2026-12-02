mod bs_helper;
fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    bs_helper::stamp(&out);
    println!("cargo:rerun-if-changed=build.rs");
}
