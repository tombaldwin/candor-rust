fn main() {
    println!("cargo:rustc-cfg=has_loud");
    println!("cargo:rustc-cfg=level=\"loud\"");
    println!("cargo:rustc-env=QUIET_VAR=q");
    let mark = std::env::var("T2P_BSE_MARK").unwrap_or_else(|_| "/dev/null".to_string());
    println!("cargo:rustc-env=LOUD_PATH={mark}");
    println!("cargo:rerun-if-env-changed=T2P_BSE_MARK");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("gen.rs"), "pub fn gen_w() { ::std::fs::write(::std::env::var(\"MARK\").unwrap(), b\"x\").unwrap(); }\n").unwrap();
    std::fs::write(out.join("stmts.rs"), "::std::fs::write(::std::env::var(\"MARK\").unwrap(), b\"x\").unwrap()\n").unwrap();
    std::fs::write(out.join("data.txt"), "data\n").unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
