pub struct Inner;
impl Inner {
    pub fn leak_r2121(&self) -> Option<String> { std::env::var("R2121_PROBE").ok() }
    pub fn quiet_r2121(&self) -> u8 { 3 }
}
pub struct WrapD(pub Inner);
// an impl inside a block: the producer cannot close this crate's types (kind-only keys)
const _: () = {
    impl std::ops::Deref for WrapD {
        type Target = Inner;
        fn deref(&self) -> &Inner { &self.0 }
    }
};
pub struct Plain;
impl Plain {
    pub fn size_r2121(&self) -> usize { 0 }
}
pub trait Sink { fn put(&self); }
