fn main() {
    use gshh3::k3::*;
    let mk = || gshh3::loud::Loud;
    eprintln!("-- a4_macro_use_dep_matches"); println!("a4={}", a4_macro_use_dep_matches(vec![mk()]));
    eprintln!("-- a4n_macro_use_dep_matches_drop_free"); println!("a4n={}", a4n_macro_use_dep_matches_drop_free(vec![1u8]));
    eprintln!("-- c_a4_no_glob"); println!("c_a4={}", c_a4_no_glob(vec![mk()]));
    eprintln!("-- b1_reexport_io_result_payload"); println!("b1={}", b1_reexport_io_result_payload(vec![gshh3::loud::LoudErr]));
    eprintln!("-- c_b1_io_result_no_glob"); println!("c_b1={}", c_b1_io_result_no_glob(vec![gshh3::loud::LoudErr]));
    eprintln!("-- b3_reexport_thread_result_payload"); println!("b3={}", b3_reexport_thread_result_payload(vec![mk()]));
    eprintln!("-- c_b3_thread_result_no_glob"); println!("c_b3={}", c_b3_thread_result_no_glob(vec![mk()]));
    eprintln!("-- end");
}
