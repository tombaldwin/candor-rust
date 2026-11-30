fn main() {
    use gshhapp::*;
    for (n, f) in [("a8b", a8b as fn() -> bool), ("a8c", a8c), ("a10b", a10b), ("a11", a11), ("a12a", a12a), ("a13", a13), ("a17f", a17f), ("a18", a18), ("a19d", a19d), ("a24", a24), ("aq6", aq6), ("aq9", aq9), ("ar1", ar1), ("ar2", ar2), ("ac19", ac19), ("ac31", ac31)] {
        eprintln!("-- {n}");
        println!("{n}={}", f());
    }
}
