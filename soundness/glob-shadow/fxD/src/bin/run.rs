fn main() {
    use gshdeps::*;
    println!("pure:s_net={} s_io={} s_thread={} s_time={} s_unixfs={} s_proc={} s_mem={} s_ffi={} s_fs={} s_env={}",
        s_net(), s_io(), s_thread(), s_time(), s_unixfs(), s_proc(), s_mem(), s_ffi(), s_fs(), s_env());
    println!("pure2:d_tokio_fs={} d_tokio_process={} d_tokio_net={} d_async_std_fs={} d_tokio_root={} c_none={}",
        d_tokio_fs(), d_tokio_process(), d_tokio_net(), d_async_std_fs(), d_tokio_root(), c_none());
}
