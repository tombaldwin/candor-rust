fn main() {
    println!("a_t1={} a_t2={} a_t4={} a_t13={} a20_dep_glob={}", gshapp::a_t1(), gshapp::a_t2(), gshapp::a_t4(), gshapp::a_t13(), gshapp::a20_dep_glob());
    println!("pure:a_c1={} a_c20_no_glob={}", gshapp::a_c1(), gshapp::a_c20_no_glob());
}
