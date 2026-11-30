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
    eprintln!("-- round2");
    pq_round2();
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

fn pq_round2() {
    use gshh::pq::k2::*;
    use gshh::pq::loud::{LoudEq, LoudErr};
    use gshh::pq::r3::*;
    let mk = || gshh::pq::loud::Loud;
    eprintln!("-- a1_matches_closure_params"); println!("a1={}", a1_matches_closure_params(vec![mk()]));
    eprintln!("-- c_a1_closure_params_no_glob"); println!("c_a1={}", c_a1_closure_params_no_glob(vec![mk()]));
    let w = W { k: LoudEq(1) };
    eprintln!("-- a2_const_pattern_drop_type"); println!("a2={}", w.a2_const_pattern_drop_type());
    eprintln!("-- a2b_const_pattern_plain_match"); println!("a2b={}", w.a2b_const_pattern_plain_match());
    std::mem::forget(w);
    eprintln!("-- a3_dep_matches_named_use"); println!("a3={}", a3_dep_matches_named_use(vec![mk()]));
    eprintln!("-- c_a3_dep_matches_no_glob"); println!("c_a3={}", c_a3_dep_matches_no_glob(vec![mk()]));
    eprintln!("-- a6_matches_scrutinee_value"); println!("a6={}", a6_matches_scrutinee_value(vec![mk()]));
    eprintln!("-- b1_reexport_io_result_payload"); println!("b1={}", b1_reexport_io_result_payload(vec![LoudErr]));
    eprintln!("-- c_b1_io_result_no_glob"); println!("c_b1={}", c_b1_io_result_no_glob(vec![LoudErr]));
    eprintln!("-- b2_reexport_local_alias_result"); println!("b2={}", b2_reexport_local_alias_result(vec![LoudErr]));
    eprintln!("-- c_b2_local_alias_no_glob"); println!("c_b2={}", c_b2_local_alias_no_glob(vec![LoudErr]));
    eprintln!("-- b4_reexport_dyn_payload"); println!("b4={}", b4_reexport_dyn_payload(vec![mk()]));
    eprintln!("-- b6_reexport_generic_payload"); println!("b6={}", b6_reexport_generic_payload(vec![mk()]));
    eprintln!("-- b7_reexport_shadowed_box"); println!("b7={}", b7_reexport_shadowed_box(vec![mk()]));
    eprintln!("-- c_b7_shadowed_box_no_glob"); println!("c_b7={}", c_b7_shadowed_box_no_glob(vec![mk()]));
    eprintln!("-- d1_param_vs_glob_const (empty vec)"); println!("d1={}", d1_param_vs_glob_const(vec![]));
    eprintln!("-- c_d1_param_no_glob (empty vec)"); println!("c_d1={}", c_d1_param_no_glob(vec![]));
    eprintln!("-- d2_pattern_ident_vs_glob_const (Some(5))"); println!("d2={}", d2_pattern_ident_vs_glob_const(Some(5)));
    eprintln!("-- c_d2_pattern_ident_no_glob (Some(5))"); println!("c_d2={}", c_d2_pattern_ident_no_glob(Some(5)));
    eprintln!("-- end");
}
