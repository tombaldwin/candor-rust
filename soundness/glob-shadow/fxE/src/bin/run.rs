fn main() {
    use gshe::*;
    println!("pure: e1={} e2={} e3={} e4={} e5={} e7={} e8={} e9={} e10={} e11={} e12={} e13={} e14={} c_none={}",
        e1_io_file(), e2_coll_file(), e3_io_tcp(), e4_fmt_cmd(), e5_path_remove(), e7_io_var(), e8_serde_file(), e9_tokio_io_file(),
        e10_io_cmd(), e11_serde_rts(), e12_tokio_sync_remove(), e13_std_sync_tcp(), e14_tokio_net_file(), c_none());
}
