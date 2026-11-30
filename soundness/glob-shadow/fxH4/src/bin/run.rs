fn main() {
    use gshh4::k4::*;
    let mk = || gshh4::loud::Loud;
    eprintln!("-- t1_cfg_twin_alias"); println!("t1={}", t1_cfg_twin_alias(vec![mk()]));
    eprintln!("-- c_t1_no_glob"); println!("c_t1={}", c_t1_no_glob(vec![mk()]));
    eprintln!("-- t1b_cfg_twin_use"); println!("t1b={}", t1b_cfg_twin_use(vec![mk()]));
    eprintln!("-- t3_cfg_twin_struct"); println!("t3={}", t3_cfg_twin_struct(vec![mk()]));
    eprintln!("-- t2_cfg_twin_super_path"); println!("t2={}", t2_cfg_twin_super_path(vec![mk()]));
    eprintln!("-- t5_cfg_twin_crate_path"); println!("t5={}", t5_cfg_twin_crate_path(vec![mk()]));
    eprintln!("-- t6_prim_bound_by_use"); println!("t6={}", t6_prim_bound_by_use(vec![mk()]));
    eprintln!("-- t7_recursive_enum_loud"); println!("t7={}", t7_recursive_enum_loud(vec![mk()]));
    eprintln!("-- t8_attr_macro_alias_u8"); println!("t8={}", t8_attr_macro_alias_u8(vec![mk()]));
    eprintln!("-- t9_body_enum_shadows_module_enum"); println!("t9={}", t9_body_enum_shadows_module_enum(vec![mk()]));
    eprintln!("-- t10_drop_free_enum_payload"); println!("t10={}", t10_drop_free_enum_payload(vec![1u8]));
    eprintln!("-- end");
}
