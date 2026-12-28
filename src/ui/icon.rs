use dioxus::prelude::*;
use icons::{DioxusIcon, IconType};

/// Decorative icon. The wrapper hides the title that the icons crate adds to each SVG
/// from screen readers.
#[component]
pub fn Icon(icon: IconType, #[props(into, optional)] class: Option<String>) -> Element {
    rsx! {
        span { class: "contents", "aria-hidden": "true",
            DioxusIcon { icon, class }
        }
    }
}

/// The app logo, same drawing as `assets/icon.ico`.
#[component]
pub fn Logo(#[props(into, optional)] class: Option<String>) -> Element {
    rsx! {
        svg { class, view_box: "0 0 256 256", "aria-hidden": "true",
            rect { x: "5", y: "5", width: "246", height: "246", rx: "52", fill: "#2ea043" }
            path {
                fill: "#fff",
                d: "M41 74q0-12 12-12h58q12 0 12 12v5h78q14 0 14 14v93q0 13-14 13H55q-14 0-14-13z",
            }
            path {
                fill: "#1c6b2c",
                d: "M102 102l26 30h-15v42H91v-42H77zM153 179l-26-31h16v-41h21v41h15z",
            }
        }
    }
}
