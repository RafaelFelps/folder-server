//! Stand-in for the `libxdo` crate, which Dioxus pulls in on Linux for the Copy/Paste entries of
//! native menus. This app has no menus, and the real crate would make it depend on the native
//! `libxdo.so.3`, which not every distribution has.

pub struct XDo;

#[derive(Debug)]
pub struct Unavailable;

impl XDo {
    pub fn new(_display: Option<&str>) -> Result<Self, Unavailable> {
        Err(Unavailable)
    }

    pub fn send_keysequence(&self, _keys: &str, _delay_microsecs: u32) -> Result<(), Unavailable> {
        Err(Unavailable)
    }
}
