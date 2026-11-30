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
}
