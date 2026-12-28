//! Components from Rust/UI (https://rust-ui.com, MIT license, see `LICENSE` in this folder).
//!
//! Rust/UI components are meant to be copied into the project and adapted. Parts this app does
//! not use were left out. `Button`, `Input` and `Switch` were changed: links do not need a
//! router, and the parent component owns the value of the inputs.

// The components keep all their variants, even those not used yet.
#![allow(dead_code)]

mod alert;
mod badge;
mod breadcrumb;
mod button;
mod card;
mod collapsible;
mod empty;
mod icon;
mod input;
mod item;
mod label;
mod progress;
mod separator;
mod spinner;
mod switch;
mod table;

pub use alert::*;
pub use badge::*;
pub use breadcrumb::*;
pub use button::*;
pub use card::*;
pub use collapsible::*;
pub use empty::*;
pub use icon::*;
pub use input::*;
pub use item::*;
pub use label::*;
pub use progress::*;
pub use separator::*;
pub use spinner::*;
pub use switch::*;
pub use table::*;

/// Compiled Tailwind stylesheet, shared by the window and the web page.
/// Run `npm run css` after changing classes (see README).
pub const STYLESHEET: &str = include_str!("../../assets/style.css");
