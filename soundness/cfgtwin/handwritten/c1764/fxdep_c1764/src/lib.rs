pub trait Tr { fn m() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); } }
pub trait TrQ { fn mq() { let _ = std::hint::black_box(b"x").len(); } }
