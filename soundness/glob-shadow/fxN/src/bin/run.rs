fn main() {
    use gshn::*;
    println!("n1_uncalled={} n2_called={} n3_nested_glob_called={} n4_nested_glob_uncalled={} n5_param_masked={} n6_outer_glob_nested_call={} c_none={}",
        n1_uncalled(), n2_called(), n3_nested_glob_called(), n4_nested_glob_uncalled(), n5_param_masked(gshn::other::g), n6_outer_glob_nested_call(), c_none());
}
