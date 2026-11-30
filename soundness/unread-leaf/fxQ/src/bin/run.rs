fn main() {
    println!("u7_include={}", qlib::u7_include());
    println!("u8_include_glob={}", qlib::kid8::u8_include_glob());
    println!("pure:c_q_local={} o_local={}", qlib::c_q_local(), qlib::o::o_local());
}
