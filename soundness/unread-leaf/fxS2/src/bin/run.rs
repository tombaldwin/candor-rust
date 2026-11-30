fn main() {
    println!("s15_include_glob={}", s2lib::s15_include_glob());
    println!("s16_include_unresolved={}", s2lib::s16_include_unresolved());
    println!("s17_include_super={}", s2lib::kid::s17_include_super());
    println!("pure:c2_plain={} c2_kid_plain={}", s2lib::c2_plain(), s2lib::kid::c2_kid_plain());
}
