fn main() {
    use gshlib::k;
    println!("t1_named_use={}", k::t1_named_use());
    println!("t2_classified={}", k::t2_classified());
    println!("t3_renamed_use={}", k::t3_renamed_use());
    println!("t4_std_glob={}", k::t4_std_glob());
    println!("t5_block_use={}", k::t5_block_use());
    println!("t6_modlevel_glob={}", k::t6_modlevel_glob());
    println!("t7_macro={}", k::t7_macro());
    println!("t8_let_closure={}", k::t8_let_closure());
    println!("t9_prelude={}", k::t9_prelude());
    println!("t10_pubcrate={}", k::t10_pubcrate());
    println!("t11_transitive={}", k::t11_transitive());
    println!("t12_root_item={}", gshlib::t12_root_item());
    println!("t13_module_head={}", gshlib::t13_module_head());
    println!("t14_param={}", k::t14_param(|| false));
    println!("t15_nested_fn={}", k::t15_nested_fn());
    println!("pure:c1_private={} c2_types_ns={} c3_same_block={} c4_nested_use={} c5_glob_lacks={} c6_no_glob={} c7_module_head={}",
        k::c1_private(), k::c2_types_ns(), k::c3_same_block(), k::c4_nested_use(), k::c5_glob_lacks(), k::c6_no_glob(),
        gshlib::c7_module_head());
    println!("pure2:c8_same_block_let={} c9_std_fs_lacks={} c10_std_other={}", k::c8_same_block_let(), k::c9_std_fs_lacks(), k::c10_std_other());
    println!("pure3:c11_nested_own_use={} c12_enum_glob={}", k::c11_nested_own_use(), k::c12_enum_glob());
}
