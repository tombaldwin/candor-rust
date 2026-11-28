pub mod de { pub trait Deserialize: Sized { fn deserialize(d: u8) -> Self; } }
