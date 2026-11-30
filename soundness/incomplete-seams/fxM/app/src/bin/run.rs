fn main() {
    use mapp::*;
    let r = [
        ("u_zz_direct", u_zz_direct()), ("u_reexport_free", u_reexport_free()), ("u_via_free", u_via_free()),
        ("u_via_method", u_via_method()), ("u_via_dyn", u_via_dyn()), ("u_holder", u_holder(&mlib::Holder)),
        ("u_holder_path", u_holder_path(&mlib::Holder)), ("u_loud_typed", u_loud_typed(&mlib::zz::Loud)),
        ("u_loud_reexport", u_loud_reexport(&mlib::Loud)), ("u_loud_let", u_loud_let()), ("u_loud_ctor", u_loud_ctor()),
        ("u_field", Hold { f: mlib::zz::Loud }.u_field()), ("u_dyn", u_dyn(&mlib::zz::Loud)), ("u_gen", u_gen(&mlib::zz::Loud)),
        ("u_deref", u_deref(&mlib::WrapD(mlib::Inner))), ("u_sib_method", u_sib_method(&mlib::c::Raw)),
        ("u_sib_path", u_sib_path(&mlib::c::Raw)), ("u_alias", u_alias(&mlib::c::Raw)), ("u_pm", u_pm()),
        ("u_pm_direct", u_pm_direct()), ("u_ext", u_ext(&mlib::Quiet)), ("u_via_root", u_via_root()),
    ];
    for (n, v) in r { println!("{n}={v}"); }
}
