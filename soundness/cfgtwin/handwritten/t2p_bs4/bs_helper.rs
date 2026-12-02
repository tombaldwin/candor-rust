pub fn stamp(out: &str) { std::fs::write(format!("{out}/stamp"), "built").unwrap(); }
