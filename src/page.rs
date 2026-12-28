//! The web page that lists a folder, rendered on the server with the same components as the window.

use std::time::SystemTime;

use dioxus::prelude::*;
use icons::IconType;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

use crate::ui::*;

/// Characters that must be encoded inside a URL path segment.
const SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'/')
    .add(b'\\')
    .add(b'&')
    .add(b'\'')
    .add(b'+');

const ROOT_NAME: &str = "Shared folder";
const SCRIPT: &str = include_str!("page.js");

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Full HTML document for the folder at `url_path` (already decoded).
pub fn render(url_path: &str, entries: Vec<Entry>, allow_upload: bool) -> String {
    let folders: Vec<String> =
        url_path.split('/').filter(|s| !s.is_empty() && *s != ".").map(str::to_string).collect();
    let title = escape(folders.last().map_or(ROOT_NAME, String::as_str));
    let mut dom = VirtualDom::new_with_props(Page, PageProps { folders, entries, allow_upload });
    dom.rebuild_in_place();
    let body = dioxus_ssr::render(&dom);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title} - Folder Server</title><style>{STYLESHEET}</style></head>\
         <body>{body}<script>{SCRIPT}</script></body></html>"
    )
}

#[component]
fn Page(folders: Vec<String>, entries: Vec<Entry>, allow_upload: bool) -> Element {
    let title = folders.last().cloned().unwrap_or_else(|| ROOT_NAME.to_string());
    let dirs = entries.iter().filter(|e| e.is_dir).count();
    let summary = format!("{}, {}", count(dirs, "folder"), count(entries.len() - dirs, "file"));

    rsx! {
        header { class: "border-b bg-card",
            div { class: "mx-auto flex max-w-6xl items-center gap-2.5 px-4 py-3.5 text-[15px] font-semibold md:px-8",
                Logo { class: "size-7" }
                "Folder Server"
            }
        }
        main { class: "mx-auto grid max-w-6xl items-start gap-5 px-4 py-5 md:grid-cols-[280px_minmax(0,1fr)] md:gap-8 md:p-8",
            aside { class: "flex min-w-0 flex-col gap-4",
                div { class: "flex flex-col gap-2",
                    if !folders.is_empty() {
                        FolderPath { folders: folders.clone() }
                    }
                    h1 { class: "text-2xl font-semibold tracking-tight wrap-anywhere", "{title}" }
                    p { class: "text-sm text-muted-foreground", "{summary}" }
                }
                if allow_upload {
                    UploadArea {}
                }
            }
            section { class: "flex min-w-0 flex-col gap-3.5",
                if !entries.is_empty() {
                    div { class: "relative",
                        span { class: "pointer-events-none absolute left-3 top-3.5 text-muted-foreground",
                            Icon { icon: IconType::Search, class: "size-4" }
                        }
                        // 16px text: smaller inputs make iOS zoom in when focused.
                        Input {
                            id: "filter",
                            r#type: "search",
                            class: "h-11 bg-card pl-9 text-base",
                            placeholder: "Filter files",
                            aria_label: "Filter files",
                        }
                    }
                }
                if !folders.is_empty() || !entries.is_empty() {
                    Card { class: "gap-0 divide-y overflow-hidden py-0",
                        // Outside the list, so the filter never hides it.
                        if !folders.is_empty() {
                            div { ParentRow {} }
                        }
                        if !entries.is_empty() {
                            div {
                                ul { id: "entries", class: "divide-y",
                                    for entry in entries.clone() {
                                        EntryRow { entry }
                                    }
                                }
                                p {
                                    id: "no-match",
                                    hidden: true,
                                    class: "p-8 text-center text-sm text-muted-foreground",
                                    "No files match this filter."
                                }
                            }
                        }
                    }
                }
                if entries.is_empty() {
                    Empty {
                        EmptyHeader {
                            EmptyMedia { variant: EmptyMediaVariant::Icon,
                                Icon { icon: IconType::FolderOpen }
                            }
                            EmptyTitle { "Empty folder" }
                            if allow_upload {
                                EmptyDescription { "Files you upload will show up here." }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// First row of every folder but the root: goes up one folder.
#[component]
fn ParentRow() -> Element {
    rsx! {
        Item { size: ItemSize::Xs, class: "flex-nowrap gap-1 rounded-none py-1.5 pr-1.5 hover:bg-muted/50",
            a { class: "flex min-w-0 flex-1 items-center gap-3 rounded-md py-1 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
                href: "../",
                ItemMedia { variant: ItemMediaVariant::Icon, class: "size-9 rounded-md border-0",
                    Icon { icon: IconType::CornerLeftUp, class: "text-folder" }
                }
                ItemContent { class: "min-w-0 gap-0.5",
                    ItemTitle { class: "text-[15px]", ".." }
                    ItemDescription { class: "text-[13px]", "Parent folder" }
                }
            }
        }
    }
}

/// Links to each parent folder.
#[component]
fn FolderPath(folders: Vec<String>) -> Element {
    let mut href = String::from("/");
    let mut parents = vec![(ROOT_NAME.to_string(), href.clone())];
    let Some((current, above)) = folders.split_last() else { return rsx! {} };
    for name in above {
        href.push_str(&encode(name));
        href.push('/');
        parents.push((name.clone(), href.clone()));
    }
    rsx! {
        Breadcrumb {
            BreadcrumbList { class: "wrap-anywhere",
                for (name , href) in parents {
                    BreadcrumbItem {
                        BreadcrumbLink { class: "py-1 hover:underline", href, "{name}" }
                    }
                    BreadcrumbSeparator {}
                }
                BreadcrumbItem {
                    BreadcrumbPage { class: "font-medium", "{current}" }
                }
            }
        }
    }
}

#[component]
fn EntryRow(entry: Entry) -> Element {
    let Entry { name, is_dir, size, modified } = entry;
    let encoded = encode(&name);
    // "./" keeps a name such as "a:b" from being read as a URL scheme.
    let href = if is_dir { format!("./{encoded}/") } else { format!("./{encoded}") };
    let details = if is_dir {
        "Folder".to_string()
    } else {
        let date = modified.map(|m| chrono::DateTime::<chrono::Local>::from(m).format(", %b %d, %Y").to_string());
        human_size(size) + &date.unwrap_or_default()
    };
    let icon = if is_dir { IconType::Folder } else { file_icon(&name) };
    let icon_class = if is_dir { "text-folder" } else { "" };

    rsx! {
        li { "data-entry": "{name}",
            Item { size: ItemSize::Xs, class: "flex-nowrap gap-1 rounded-none py-1.5 pr-1.5 hover:bg-muted/50",
                a { class: "flex min-w-0 flex-1 items-center gap-3 rounded-md py-1 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
                    href: "{href}",
                    ItemMedia { variant: ItemMediaVariant::Icon, class: "size-9 rounded-md border-0",
                        Icon { icon, class: icon_class }
                    }
                    ItemContent { class: "min-w-0 gap-0.5",
                        ItemTitle { class: "text-[15px] wrap-anywhere", "{name}" }
                        ItemDescription { class: "text-[13px]", "{details}" }
                    }
                }
                ItemActions {
                    if is_dir {
                        span { class: "flex size-11 items-center justify-center text-muted-foreground",
                            Icon { icon: IconType::ChevronRight, class: "size-4" }
                        }
                    } else {
                        Button {
                            variant: ButtonVariant::Ghost,
                            class: "size-11",
                            href: "{href}",
                            download: true,
                            aria_label: "Download {name}",
                            title: "Download",
                            Icon { icon: IconType::Download, class: "size-4" }
                        }
                    }
                }
            }
        }
    }
}

/// Upload button, drop area and progress. `page.js` fills the queue using the template.
#[component]
fn UploadArea() -> Element {
    rsx! {
        div {
            id: "upload",
            class: "flex flex-wrap items-center justify-center gap-3 rounded-xl border-[1.5px] border-dashed border-muted-foreground p-4 text-sm text-muted-foreground transition-colors data-[over]:border-success data-[over]:bg-success/10 md:flex-col md:p-7",
            Button { id: "upload-button", class: "h-11",
                Icon { icon: IconType::Upload, class: "size-4" }
                "Upload files"
            }
            span { class: "pointer-coarse:hidden", "or drop them here" }
            input { id: "upload-input", r#type: "file", multiple: true, hidden: true }
        }
        div { id: "upload-queue", hidden: true,
            Card { size: CardSize::Sm,
                CardHeader {
                    CardTitle { class: "text-[15px]", "Uploads" }
                }
                CardContent {
                    div { id: "upload-items", class: "flex flex-col gap-4", "aria-live": "polite" }
                }
            }
        }
        template { id: "upload-item",
            div { class: "group flex flex-col gap-2 text-[13px]",
                div { class: "flex justify-between gap-3",
                    span { "data-name": "file", class: "font-medium wrap-anywhere" }
                    span {
                        "data-name": "status",
                        class: "text-right text-muted-foreground tabular-nums group-data-[state=error]:text-destructive group-data-[state=done]:text-success-dark",
                        "0%"
                    }
                }
                Progress { value: 0.0 }
            }
        }
    }
}

fn file_icon(name: &str) -> IconType {
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    match (mime.type_().as_str(), mime.essence_str()) {
        ("image", _) => IconType::Image,
        ("video", _) => IconType::Video,
        ("audio", _) => IconType::Music,
        (_, m) if m.contains("zip") || m.contains("compressed") || m.contains("x-tar") => IconType::Archive,
        (_, m) if m.contains("spreadsheet") || m.contains("excel") || m == "text/csv" => IconType::FileSpreadsheet,
        ("text", _) | (_, "application/pdf") => IconType::FileText,
        (_, m) if m.contains("word") || m.contains("opendocument.text") => IconType::FileText,
        _ => IconType::File,
    }
}

fn encode(name: &str) -> String {
    utf8_percent_encode(name, SEGMENT).to_string()
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn human_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", UNITS[i]) }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry { name: name.into(), is_dir: false, size: 1536, modified: None }
    }

    #[test]
    fn escapes_names() {
        let html = render("/<b>x/", vec![file("<img src=x onerror=alert(1)>\".txt")], false);
        assert!(!html.contains("<img") && !html.contains("<b>x"), "{html}");
        assert!(html.contains("./%3Cimg%20src=x%20onerror=alert(1)%3E%22.txt"));
    }

    #[test]
    fn links_to_parents() {
        let html = render("/one two/three/", vec![file("a.txt")], false);
        assert!(html.contains("href=\"/one%20two/\""), "{html}");
        assert!(html.contains("<title>three - Folder Server</title>"));
        assert!(html.contains("1.5 KB") && html.contains("0 folders, 1 file"));
    }

    #[test]
    fn goes_up_except_from_the_root() {
        let up = "href=\"../\"";
        assert!(!render("/", vec![file("a.txt")], false).contains(up));
        let html = render("/sub/", vec![file("a.txt")], false);
        assert!(html.find(up).unwrap() < html.find("./a.txt").unwrap());
        assert!(render("/empty/", vec![], false).contains(up));
    }

    #[test]
    fn upload_area_is_optional() {
        assert!(!render("/", vec![], false).contains("id=\"upload\""));
        assert!(render("/", vec![], true).contains("id=\"upload\""));
    }
}
