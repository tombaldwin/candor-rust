pub struct Scheme;
impl Scheme { pub const HTTP: Scheme = Scheme; }
pub struct Uri;
impl Uri { pub fn scheme(&self) -> Option<&Scheme> { None } }
