// SOUNDNESS R2143 — the chained consumer of fxH: every wrapper runs the producer cell (EXECUTED, `bin/run.rs`).
pub fn a8b() -> bool { gshh::k::e8b_dep_macro_metavar() }
pub fn a8c() -> bool { gshh::k::e8c_dep_macro_template() }
pub fn a10b() -> bool { gshh::k::e10b_unit_struct_value() }
pub fn a11() -> bool { gshh::k::e11_type_annotation() }
pub fn a12a() -> bool { gshh::k::e12a_fn_value_local() }
pub fn a13() -> bool { gshh::k::e13_struct_literal() }
pub fn a17f() -> bool { gshh::k::e17f_format_capture() }
pub fn a18() -> bool { gshh::k::e18_enum_glob_drop() }
pub fn a19d() -> bool { gshh::k::e19d_reexported_enum_drop() }
pub fn a24() -> bool { gshh::k::e24_macro_name() }
// round 2 (Fable's `pq` cells): enum payload drops and the macro-name residuals, through the chain
pub fn aq6() -> bool { gshh::pq::k::q6_reexport_vec_pop(vec![gshh::pq::loud::Loud]) }
pub fn aq9() -> bool { gshh::pq::k::q9_direct_vec_pop(vec![gshh::pq::loud::Loud]) }
pub fn ar1() -> bool { gshh::pq::k::r1_local_macro_name_collides_with_dep() }
pub fn ar2() -> bool { gshh::pq::r2::r2_dep_macro_named_like_std() }
// controls
pub fn ac19() -> bool { gshh::k::c19_reexported_enum() }
pub fn ac31() -> bool { gshh::k::c31_glob_lacks_names() }
