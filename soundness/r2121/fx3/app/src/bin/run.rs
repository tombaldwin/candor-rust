fn main() {
    println!("union_dyn={:?} lone_dyn={:?} via_zz={:?} via_zz_free={:?} holder={:?} zz_direct={:?}",
        uniapp::u_union_dyn(&unilib::zz::Loud), uniapp::u_lone_dyn(&unilib::zz::Loud), uniapp::u_via_zz(),
        uniapp::u_via_zz_free(), uniapp::u_holder(&unilib::Holder), uniapp::u_zz_direct());
}
