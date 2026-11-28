pub fn w() { std::fs::write(std::env::var("MARK").unwrap(), b"x").unwrap(); }
pub fn calm() {}
