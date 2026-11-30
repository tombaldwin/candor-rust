// EXECUTED ground truth for SOUNDNESS R2143: `R2143_PROBE=1 cargo run --bin run` prints `true` for every `e*` cell or a `DROP ..`
// line on stderr (e8d, e10b, e13, e18, e19d, e21, e22) and `false` for every `c*` control with nothing on stderr.
fn main() {
    use gshh::k::*;
    let cells: &[(&str, fn() -> bool)] = &[
        ("e8a_local_macro", e8a_local_macro),
        ("e8b_dep_macro_metavar", e8b_dep_macro_metavar),
        ("e8c_dep_macro_template", e8c_dep_macro_template),
        ("e8d_dep_macro_value", e8d_dep_macro_value),
        ("e10b_unit_struct_value", e10b_unit_struct_value),
        ("e11_type_annotation", e11_type_annotation),
        ("e12a_fn_value_local", e12a_fn_value_local),
        ("e12b_fn_value_map", e12b_fn_value_map),
        ("e13_struct_literal", e13_struct_literal),
        ("e14_qself_trait", e14_qself_trait),
        ("e15_turbofish", e15_turbofish),
        ("e16_dyn_trait", e16_dyn_trait),
        ("e17f_format_capture", e17f_format_capture),
        ("e18_enum_glob_drop", e18_enum_glob_drop),
        ("e19d_reexported_enum_drop", e19d_reexported_enum_drop),
        ("e20_reexported_module", e20_reexported_module),
        ("e21_local_template_value", e21_local_template_value),
        ("e22_local_macro_value", e22_local_macro_value),
        ("e24_macro_name", e24_macro_name),
        ("e27_local_impl_trait", e27_local_impl_trait),
        ("c19_reexported_enum", c19_reexported_enum),
        ("c31_glob_lacks_names", c31_glob_lacks_names),
        ("c32_std_macros_local_capture", c32_std_macros_local_capture),
        ("c33_enum_glob_values", c33_enum_glob_values),
        ("c34_dep_macro_enum_glob", c34_dep_macro_enum_glob),
    ];
    for (n, f) in cells {
        eprintln!("-- {n}");
        println!("{n}={}", f());
    }
    pq_main();
}

// SOUNDNESS R2143 round 2 — Fable's `pq` cells (a cell that drops a Loud prints `DROP Loud` right after its `-- name` line)
fn pq_main() {
    use gshh::pq::k::*;
    use gshh::pq::r2::*;
    let mk = || gshh::pq::loud::Loud;
    eprintln!("-- q0_param_drop_baseline"); println!("q0={}", q0_param_drop_baseline(mk()));
    eprintln!("-- q0b_outer_forget"); println!("q0b={}", q0b_outer_forget(mk()));
    eprintln!("-- q1_reexport_payload_param"); println!("q1={}", q1_reexport_payload_param(mk()));
    eprintln!("-- q2_reexport_box_param"); println!("q2={}", q2_reexport_box_param(Box::new(mk())));
    eprintln!("-- q3_reexport_payload_mk"); println!("q3={}", q3_reexport_payload_mk());
    eprintln!("-- q4_direct_payload_param"); println!("q4={}", q4_direct_payload_param(mk()));
    eprintln!("-- q5_reexport_holder_param"); println!("q5={}", q5_reexport_holder_param(gshh::pq::loud::Holder { l: mk() }));
    eprintln!("-- c6_reexport_nothing_loud"); println!("c6={}", c6_reexport_nothing_loud());
    eprintln!("-- r1_local_macro_name_collides_with_dep"); println!("r1={}", r1_local_macro_name_collides_with_dep());
    eprintln!("-- c7_dep_macro_no_glob"); println!("c7={}", c7_dep_macro_no_glob());
    eprintln!("-- r2_dep_macro_named_like_std"); println!("r2={}", r2_dep_macro_named_like_std());
    eprintln!("-- c8_dep_std_named_no_glob"); println!("c8={}", c8_dep_std_named_no_glob());
    eprintln!("-- late::uses_local_foo"); println!("late={}", gshh::pq::late::uses_local_foo());
    eprintln!("-- end");
    pq_more();
}
fn pq_more() {
    use gshh::pq::k::*;
    let mk = || gshh::pq::loud::Loud;
    eprintln!("-- q6_reexport_vec_pop"); println!("q6={}", q6_reexport_vec_pop(vec![mk()]));
    eprintln!("-- c6b_vec_pop_no_glob"); println!("c6b={}", c6b_vec_pop_no_glob(vec![mk()]));
    eprintln!("-- q7_reexport_option"); println!("q7={}", q7_reexport_option(Some(mk())));
    eprintln!("-- c7b_option_no_glob"); println!("c7b={}", c7b_option_no_glob(Some(mk())));
    eprintln!("-- q8_reexport_take"); println!("q8={}", q8_reexport_take(&mut Some(mk())));
    eprintln!("-- c8b_take_no_glob"); println!("c8b={}", c8b_take_no_glob(&mut Some(mk())));
    eprintln!("-- q9_direct_vec_pop"); println!("q9={}", q9_direct_vec_pop(vec![mk()]));
    eprintln!("-- q10_reexport_holder_vec"); println!("q10={}", q10_reexport_holder_vec(vec![gshh::pq::loud::Holder { l: mk() }]));
    eprintln!("-- c10b_holder_vec_no_glob"); println!("c10b={}", c10b_holder_vec_no_glob(vec![gshh::pq::loud::Holder { l: mk() }]));
    eprintln!("-- q11_noglob_enum_payload"); println!("q11={}", q11_noglob_enum_payload(vec![mk()]));
    eprintln!("-- q12_noglob_struct_payload"); println!("q12={}", q12_noglob_struct_payload(vec![mk()]));
    eprintln!("-- c16_matches_pattern_only"); println!("c16={}", c16_matches_pattern_only(&gshh::pq::pm::ErP::B));
    eprintln!("-- q17_matches_guard_value"); println!("q17={}", q17_matches_guard_value(&gshh::pq::pm::ErP::B, vec![mk()]));
    eprintln!("-- end2");
}
