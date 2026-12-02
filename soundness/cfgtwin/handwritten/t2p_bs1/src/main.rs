#![allow(unused, dead_code, non_snake_case, non_camel_case_types, unused_imports, unused_variables)]

#[cfg(has_loud)] pub fn f_arm() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }
#[cfg(not(has_loud))] pub fn f_arm() {}
#[cfg(has_quiet)] pub fn f_arm_q() {}
#[cfg(not(has_quiet))] pub fn f_arm_q() {}
#[cfg(level = "loud")] pub fn f_val() { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); }
#[cfg(not(level = "loud"))] pub fn f_val() {}
pub fn t2p_bsc_arm_e() { f_arm() }
pub fn t2p_bsc_arm_p() { f_arm_q() }
pub fn t2p_bsc_val_e() { f_val() }
pub fn t2p_bsc_cfgmacro_e() { if cfg!(has_loud) { ::std::fs::write(::std::env::var("MARK").unwrap(), b"x").unwrap(); } }
pub fn t2p_bse_env_e() { std::fs::write(env!("LOUD_PATH"), "x").unwrap(); }
pub fn t2p_bse_env_p() -> &'static str { env!("QUIET_VAR") }

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "t2p_bsc_arm_e" => { let _ = t2p_bsc_arm_e(); }
        "t2p_bsc_arm_p" => { let _ = t2p_bsc_arm_p(); }
        "t2p_bsc_val_e" => { let _ = t2p_bsc_val_e(); }
        "t2p_bsc_cfgmacro_e" => { let _ = t2p_bsc_cfgmacro_e(); }
        "t2p_bse_env_e" => { let _ = t2p_bse_env_e(); }
        "t2p_bse_env_p" => { let _ = t2p_bse_env_p(); }
        _ => panic!("unknown probe"),
    }
}
