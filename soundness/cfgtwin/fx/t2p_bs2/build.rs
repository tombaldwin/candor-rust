fn main() {
    println!("cargo:rustc-cfg=has_loud");
    println!("cargo:rerun-if-changed=build.rs");
}
