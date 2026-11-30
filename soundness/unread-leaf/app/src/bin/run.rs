fn main() {
    for (n, v) in [("a_u01", uapp::a_u01()), ("a_u02", uapp::a_u02()), ("a_u09", uapp::a_u09()), ("a_u06a", uapp::a_u06a()), ("a_u13", uapp::a_u13()),
        ("a_u05", uapp::a_u05()), ("a_u04", uapp::a_u04()), ("a_u07", uapp::a_u07()), ("a_u08", uapp::a_u08()), ("a_u10", uapp::a_u10()),
        ("a_u11", uapp::a_u11()), ("a_fwd3", uapp::a_fwd3(&klib::zz::Z)), ("a_m01", uapp::a_m01()), ("a_m05", uapp::a_m05()), ("a_m07", uapp::a_m07()), ("pure:a_pure_u", uapp::a_pure_u()), ("pure:a_pure_root", uapp::a_pure_root())] {
        println!("{n}={v}");
    }
}
