fn main() {
    use gshvis::k::*;
    println!("p4_pub_use={} p9_pub_mod_rename={} p7_pubsuper_seen={}", p4_pub_use(), p9_pub_mod_rename(), gshvis::outer::p7_pubsuper_seen());
    println!("pure:p1_priv_use={} p2_priv_glob={} p3_priv_mod={} p5_pub_glob_priv_fn={} p6_pubsuper_unseen={} c_none={}",
        p1_priv_use(), p2_priv_glob(), p3_priv_mod(), p5_pub_glob_priv_fn(), p6_pubsuper_unseen(), c_none());
}
