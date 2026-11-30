fn main() {
    use gshr::*;
    println!("r1_std_prefix_real={} r2_calibrated_unchained={} r3_local_reexport_ext_glob={} r3b_local_reexport_std_prefix={} c_none={}",
        r1_std_prefix_real(), r2_calibrated_unchained(), r3_local_reexport_ext_glob(), r3b_local_reexport_std_prefix(), c_none());
}
