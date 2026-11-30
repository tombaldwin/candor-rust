fn main() {
    println!("via_deep_r2122={}", nlib::via_deep_r2122());
    println!("via_use_r2122={}", nlib::via_use_r2122());
    println!("via_crate_r2122={}", nlib::via_crate_r2122());
    println!("via_glob_r2122={}", nlib::via_glob_r2122());
    println!("via_rel_r2122={}", nlib::deep::via_rel_r2122());
    println!("via_self_r2122={}", nlib::deep::via_self_r2122());
}
