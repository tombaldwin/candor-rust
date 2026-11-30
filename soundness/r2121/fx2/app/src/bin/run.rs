fn main() {
    let w = wraplib::WrapD(wraplib::Inner);
    println!("leak={:?}", wrapapp::u_deref_leak(&w));
    println!("alias={:?}", wrapapp::u_import_alias(&w));
    println!("own={:?}", wrapapp::u_own_deref(&wrapapp::Mine(wraplib::WrapD(wraplib::Inner))));
}
