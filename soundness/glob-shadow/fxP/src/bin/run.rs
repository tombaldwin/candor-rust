fn main() {
    use gshp::k::*;
    let r = [
        ("a::k::v1_in_scope", gshp::a::k::v1_in_scope()), ("k::v1_out_of_scope", v1_out_of_scope()),
        ("a::k::v9_in_scope_use", gshp::a::k::v9_in_scope_use()), ("k::v9_out_of_scope_use", v9_out_of_scope_use()),
        ("par::v2_in_par", gshp::par::v2_in_par()), ("k::v2_outside", v2_outside()),
        ("par::v11_in_par", gshp::par::v11_in_par()), ("k::v11_pubsuper_glob_outside", v11_pubsuper_glob_outside()),
        ("k::v3_cycle_a", v3_cycle_a()), ("k::v3_cycle_b", v3_cycle_b()), ("k::v3_cycle_none", v3_cycle_none()),
        ("k::v4_pubcrate_mod_chain", v4_pubcrate_mod_chain()), ("k::v4_pubcrate_use_chain", v4_pubcrate_use_chain()),
        ("k::v5_shadow_priv_use_over_pub_glob", v5_shadow_priv_use_over_pub_glob()), ("k::v5_shadow_h_control", v5_shadow_h_control()),
        ("k::v6_type_only_pub", v6_type_only_pub()), ("k::v6_type_only_priv", v6_type_only_priv()),
        ("k::v7_struct_assoc", v7_struct_assoc()), ("k::v8_pubself_use", v8_pubself_use()),
        ("a::k3::v10_diamond", gshp::a::k3::v10_diamond()), ("a::k4::v10_diamond_rev", gshp::a::k4::v10_diamond_rev()), ("k::c_none", c_none()),
    ];
    for (n, v) in r { println!("{n}={v}"); }
}
