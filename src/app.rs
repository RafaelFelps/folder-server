//! The window: settings on the left, connection details and recent requests on the right.

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::prelude::*;
use icons::IconType;
use tokio::sync::Notify;
use tokio::task::spawn_blocking;

use crate::firewall;
#[cfg(windows)]
use crate::firewall::PortStatus;
use crate::network::{Address, lan_addresses};
use crate::server::{LogEntry, RunningServer, Shared};
use crate::ui::*;
use crate::{APP_NAME, config};

const MIN_PORT: u16 = 1024;
const MAX_ROWS: usize = 100;

/// Everything the window shows. Cheap to copy: each field is a handle.
#[derive(Clone, Copy, PartialEq)]
struct State {
    folder: Signal<Option<PathBuf>>,
    /// Text of the port field, which may not be a valid port while the user types.
    port: Signal<String>,
    show_hidden: Signal<bool>,
    allow_upload: Signal<bool>,
    running: Signal<Option<RunningServer>>,
    addresses: Signal<Vec<Address>>,
    error: Signal<Option<String>>,
    log: Signal<Vec<LogEntry>>,
    #[cfg(windows)]
    firewall: Signal<FirewallState>,
    shared: Signal<Arc<Shared>>,
}

#[cfg(windows)]
#[derive(Default)]
struct FirewallState {
    /// Text of the operation in progress, if any.
    busy: Option<&'static str>,
    report: Option<Result<firewall::Report, String>>,
    /// Result of the last action.
    message: Option<Result<String, String>>,
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum FirewallAction {
    Check,
    Allow(u16),
    Remove,
}

impl State {
    fn valid_port(&self) -> Option<u16> {
        self.port.read().trim().parse().ok().filter(|p| *p >= MIN_PORT)
    }

    fn start(mut self) {
        self.error.set(None);
        let Some(folder) = self.folder.cloned() else {
            self.error.set(Some("Choose a folder first.".into()));
            return;
        };
        let Some(port) = self.valid_port() else {
            self.error.set(Some(format!("Choose a port between {MIN_PORT} and {}.", u16::MAX)));
            return;
        };
        match RunningServer::start(Ipv4Addr::UNSPECIFIED, &folder, port, self.shared.cloned()) {
            Ok(server) => {
                self.addresses.set(lan_addresses(server.port));
                self.running.set(Some(server));
                config::save(Some(&folder), port);
            }
            Err(e) => self.error.set(Some(e)),
        }
    }

    fn stop(mut self) {
        let server = self.running.write().take();
        if let Some(server) = server {
            server.stop();
        }
    }

    async fn choose_folder(mut self) {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Choose the folder to share");
        if let Some(folder) = self.folder.cloned() {
            dialog = dialog.set_directory(folder);
        }
        if let Some(folder) = dialog.pick_folder().await {
            self.folder.set(Some(folder.path().to_path_buf()));
            self.error.set(None);
        }
    }

    /// Runs a firewall operation in the background, then reads the rules again.
    #[cfg(windows)]
    async fn run_firewall(mut self, action: FirewallAction) {
        const CHECKING: &str = "Checking the firewall...";
        if self.firewall.peek().busy.is_some() {
            return;
        }
        if !matches!(action, FirewallAction::Check) {
            {
                let mut state = self.firewall.write();
                state.busy = Some("Waiting for administrator permission...");
                state.message = None;
            }
            let result = spawn_blocking(move || match action {
                FirewallAction::Allow(port) => firewall::allow(&firewall::exe_path(), port)
                    .map(|_| format!("Port {port} is now allowed in the firewall.")),
                _ => firewall::remove().map(|_| "Firewall rule removed.".to_string()),
            })
            .await;
            self.firewall.write().message = Some(result.unwrap_or_else(|e| Err(e.to_string())));
        }
        self.firewall.write().busy = Some(CHECKING);
        let report = spawn_blocking(|| firewall::check(&firewall::exe_path())).await;
        let mut state = self.firewall.write();
        state.busy = None;
        state.report = Some(report.unwrap_or_else(|e| Err(e.to_string())));
    }
}

#[component]
pub fn App() -> Element {
    let log_changed = use_hook(|| Arc::new(Notify::new()));
    let shared = use_signal({
        let log_changed = log_changed.clone();
        move || {
            Arc::new(Shared {
                show_hidden: AtomicBool::new(false),
                allow_upload: AtomicBool::new(false),
                log: Arc::new(Mutex::new(Default::default())),
                on_event: Box::new(move || log_changed.notify_one()),
            })
        }
    });
    let saved = use_hook(config::load);
    let state = State {
        folder: use_signal(|| saved.0),
        port: use_signal(|| saved.1.to_string()),
        show_hidden: use_signal(|| false),
        allow_upload: use_signal(|| false),
        running: use_signal(|| None),
        addresses: use_signal(Vec::new),
        error: use_signal(|| None),
        log: use_signal(Vec::new),
        #[cfg(windows)]
        firewall: use_signal(FirewallState::default),
        shared,
    };

    #[cfg(windows)]
    use_future(move || state.run_firewall(FirewallAction::Check));
    // The server threads only signal that the log changed; it is copied here, on the window's thread.
    use_future(move || {
        let log_changed = log_changed.clone();
        let mut state = state;
        async move {
            loop {
                log_changed.notified().await;
                let rows = shared.peek().log.lock().unwrap().iter().take(MAX_ROWS).cloned().collect();
                state.log.set(rows);
            }
        }
    });

    rsx! {
        div { class: "flex h-dvh overflow-hidden select-none",
            SettingsPanel { state }
            main { class: "flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto p-5",
                ConnectionCard { state }
                RequestsCard { state }
            }
        }
    }
}

#[component]
fn SettingsPanel(state: State) -> Element {
    let running = state.running.read().is_some();
    let folder = state.folder.read().as_ref().map(|p| p.display().to_string());
    let port_ok = state.valid_port().is_some();

    rsx! {
        aside { class: "flex w-[360px] shrink-0 flex-col border-r bg-card",
            header { class: "mx-5 flex items-center gap-3 border-b py-5",
                Logo { class: "size-8.5 shrink-0" }
                h1 { class: "flex-1 text-lg leading-tight font-semibold", "{APP_NAME}" }
                if running {
                    Badge { variant: BadgeVariant::Success, class: "gap-1.5 py-1",
                        span { class: "size-1.5 rounded-full bg-success" }
                        "Running"
                    }
                } else {
                    Badge { variant: BadgeVariant::Secondary, class: "py-1", "Stopped" }
                }
            }

            div { class: "flex flex-1 flex-col gap-4.5 overflow-y-auto p-5",
                div { class: "flex flex-col gap-2",
                    Label { html_for: "folder", "Shared folder" }
                    div { class: "flex gap-2",
                        Input {
                            id: "folder",
                            class: "font-mono text-[13px]",
                            readonly: true,
                            placeholder: "No folder selected",
                            value: folder.clone().unwrap_or_default(),
                            title: folder,
                        }
                        Button {
                            variant: ButtonVariant::Outline,
                            disabled: running,
                            onclick: move |_| state.choose_folder(),
                            "Choose..."
                        }
                    }
                }
                div { class: "flex flex-col gap-2",
                    Label { html_for: "port", "Port" }
                    Input {
                        id: "port",
                        r#type: "number",
                        class: "w-30 font-mono text-[13px]",
                        disabled: running,
                        invalid: !port_ok,
                        value: state.port.cloned(),
                        oninput: move |e: FormEvent| state.port.clone().set(e.value()),
                    }
                    if !port_ok {
                        p { class: "text-xs text-destructive", "Use a port between {MIN_PORT} and {u16::MAX}." }
                    }
                }
                Separator {}
                SwitchRow {
                    label: "Show hidden files",
                    title: if cfg!(windows) {
                        "Files whose name starts with \".\" or that are marked hidden/system in Windows."
                    } else {
                        "Files and folders whose name starts with \".\"."
                    },
                    checked: state.show_hidden,
                    onchange: move |on| {
                        state.show_hidden.clone().set(on);
                        state.shared.peek().show_hidden.store(on, Ordering::Relaxed);
                    },
                    if *state.show_hidden.read() {
                        span { class: "text-warning-dark", "Settings and credentials may be exposed" }
                    } else {
                        "Off keeps settings and credentials private"
                    }
                }
                SwitchRow {
                    label: "Allow uploads",
                    title: "Adds an upload button to the page. Nothing is overwritten: if the name already exists, the file is saved as \"name (1)\".",
                    checked: state.allow_upload,
                    onchange: move |on| {
                        state.allow_upload.clone().set(on);
                        state.shared.peek().allow_upload.store(on, Ordering::Relaxed);
                    },
                    if *state.allow_upload.read() {
                        span { class: "text-warning-dark", "Anyone on the network can add files" }
                    } else {
                        "Other devices can only download"
                    }
                }
                Separator {}
                FirewallSection { state }
            }

            footer { class: "flex flex-col gap-3 p-5 pt-3",
                if let Some(error) = state.error.cloned() {
                    Alert { variant: AlertVariant::Destructive,
                        Icon { icon: IconType::TriangleAlert, class: "absolute top-3.5 left-4 size-4" }
                        AlertDescription { class: "pl-7", "{error}" }
                    }
                }
                if running {
                    Button {
                        variant: ButtonVariant::Destructive,
                        class: "h-11 w-full",
                        onclick: move |_| state.stop(),
                        Icon { icon: IconType::Square, class: "size-4" }
                        "Stop server"
                    }
                } else {
                    Button { class: "h-11 w-full", onclick: move |_| state.start(),
                        Icon { icon: IconType::Play, class: "size-4" }
                        "Start server"
                    }
                }
            }
        }
    }
}

/// A switch with its label and a line of explanation (`children`).
#[component]
fn SwitchRow(
    label: String,
    title: String,
    checked: ReadSignal<bool>,
    onchange: EventHandler<bool>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "flex items-center justify-between gap-4", title,
            div { class: "flex flex-col gap-0.5",
                span { class: "text-sm font-medium", "{label}" }
                span { class: "text-xs text-muted-foreground", {children} }
            }
            Switch { checked: checked(), onchange, aria_label: label }
        }
    }
}

#[cfg(windows)]
#[component]
fn FirewallSection(state: State) -> Element {
    let port = state.valid_port();
    let firewall = state.firewall.read();
    let report = firewall.report.as_ref().and_then(|r| r.as_ref().ok());
    let status = report.zip(port).map(|(r, port)| r.status(port));

    let (icon, color, text) = match (&firewall.report, port, &status) {
        (_, None, _) | (None, _, _) => (IconType::ShieldAlert, "text-muted-foreground", String::new()),
        (Some(Err(e)), _, _) => {
            (IconType::ShieldAlert, "text-warning-dark", format!("Could not check the firewall: {e}"))
        }
        (_, Some(port), Some(PortStatus::Allowed { ours: true })) => {
            (IconType::ShieldCheck, "text-success", format!("Port {port} is allowed on the local network"))
        }
        (_, Some(port), Some(PortStatus::Allowed { ours: false })) => {
            (IconType::ShieldCheck, "text-success", format!("Port {port} is allowed by an existing Windows rule"))
        }
        (_, _, Some(PortStatus::Blocked)) => (
            IconType::ShieldAlert,
            "text-destructive",
            "Windows is blocking this program. Someone probably clicked \"Cancel\" on the firewall prompt.".into(),
        ),
        (_, Some(port), _) => (
            IconType::ShieldAlert,
            "text-warning-dark",
            format!("Port {port} is not allowed: other devices may not be able to connect"),
        ),
    };
    let to_allow = port.filter(|_| !matches!(status, Some(PortStatus::Allowed { .. })));
    let our_ports = report.filter(|r| r.has_ours()).map(|r| r.our_ports().join(", "));

    rsx! {
        section { class: "flex gap-3",
            // The key replaces the icon when the status changes: its class is only read once.
            span { key: "{color}", class: "mt-0.5 {color}",
                Icon { icon, class: "size-4.5" }
            }
            div { class: "flex min-w-0 flex-1 flex-col gap-2.5",
                div { class: "flex flex-col gap-0.5",
                    h2 { class: "text-sm font-medium", "Windows Firewall" }
                    if let Some(busy) = firewall.busy {
                        p { class: "flex items-center gap-2 text-xs text-muted-foreground",
                            Spinner { class: "size-3.5" }
                            "{busy}"
                        }
                    } else {
                        p { class: "text-xs text-muted-foreground wrap-anywhere", "{text}" }
                    }
                }
                if firewall.busy.is_none() {
                    div { class: "flex flex-wrap gap-2",
                        if let Some(port) = to_allow {
                            Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Sm,
                                title: "Creates a Windows Firewall rule for this program, limited to devices on your local network, and removes old block rules for it. Windows will ask for administrator permission.",
                                onclick: move |_| state.run_firewall(FirewallAction::Allow(port)),
                                "Allow port {port}"
                            }
                        }
                        if let Some(ports) = our_ports {
                            Button {
                                variant: ButtonVariant::Outline,
                                size: ButtonSize::Sm,
                                title: "Deletes the rule created by this program (port {ports}). Windows will ask for administrator permission.",
                                onclick: move |_| state.run_firewall(FirewallAction::Remove),
                                "Remove rule"
                            }
                        }
                        Button {
                            variant: ButtonVariant::Ghost,
                            size: ButtonSize::IconSm,
                            aria_label: "Check the firewall again",
                            title: "Check again",
                            onclick: move |_| state.run_firewall(FirewallAction::Check),
                            Icon { icon: IconType::RefreshCw, class: "size-4" }
                        }
                    }
                }
                match &firewall.message {
                    Some(Ok(message)) => rsx! {
                        p { class: "text-xs text-success-dark", "{message}" }
                    },
                    Some(Err(message)) => rsx! {
                        p { class: "text-xs text-destructive", "{message}" }
                    },
                    None => rsx! {},
                }
            }
        }
    }
}

/// Changing the firewall needs root on Linux, so this shows the command instead of running it.
#[cfg(not(windows))]
#[component]
fn FirewallSection(state: State) -> Element {
    use firewall::Status;

    let port = use_memo(move || state.valid_port());
    let mut status = use_resource(move || {
        let port = port();
        async move { spawn_blocking(move || port.map(firewall::check)).await.ok().flatten() }
    });
    let Some(port) = port() else { return rsx! {} };
    let current = status.read().clone().flatten();
    let (icon, color, text) = match &current {
        None => (IconType::ShieldAlert, "text-muted-foreground", String::new()),
        Some(Status::Inactive) => {
            (IconType::ShieldCheck, "text-success", "No active firewall (ufw or firewalld) was found".into())
        }
        Some(Status::Allowed) => {
            (IconType::ShieldCheck, "text-success", format!("Port {port} is allowed in firewalld"))
        }
        Some(Status::Active { name, .. }) => (
            IconType::ShieldAlert,
            "text-warning-dark",
            format!("{name} is active. If other devices cannot connect, allow port {port} with this command:"),
        ),
    };

    rsx! {
        section { class: "flex gap-3",
            // The key replaces the icon when the status changes: its class is only read once.
            span { key: "{color}", class: "mt-0.5 {color}",
                Icon { icon, class: "size-4.5" }
            }
            div { class: "flex min-w-0 flex-1 flex-col gap-2.5",
                div { class: "flex flex-col gap-0.5",
                    h2 { class: "text-sm font-medium", "Firewall" }
                    if current.is_none() {
                        p { class: "flex items-center gap-2 text-xs text-muted-foreground",
                            Spinner { class: "size-3.5" }
                            "Checking the firewall..."
                        }
                    } else {
                        p { class: "text-xs text-muted-foreground wrap-anywhere", "{text}" }
                    }
                }
                if let Some(Status::Active { command, .. }) = current {
                    p { class: "font-mono text-xs wrap-anywhere select-text", "{command}" }
                    div { class: "flex flex-wrap gap-2",
                        CopyButton { key: "{command}", text: command, small: true }
                        Button {
                            variant: ButtonVariant::Ghost,
                            size: ButtonSize::IconSm,
                            aria_label: "Check the firewall again",
                            title: "Check again",
                            onclick: move |_| status.restart(),
                            Icon { icon: IconType::RefreshCw, class: "size-4" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ConnectionCard(state: State) -> Element {
    let running = state.running.read();
    let Some(server) = running.as_ref() else {
        return rsx! {
            Empty { class: "min-h-54 shrink-0 bg-card",
                EmptyHeader {
                    EmptyMedia { variant: EmptyMediaVariant::Icon,
                        Icon { icon: IconType::FolderOpen }
                    }
                    EmptyTitle { "The server is stopped" }
                    EmptyDescription {
                        "Start it to get the address and the QR code that open this folder on other devices."
                    }
                }
            }
        };
    };
    let addresses = state.addresses.read();
    let Some((main, others)) = addresses.split_first() else {
        return rsx! {
            Alert { variant: AlertVariant::Destructive, class: "shrink-0",
                AlertTitle { "No active local network was found on this computer" }
                AlertDescription { "Connect to a network, then stop and start the server again." }
            }
        };
    };

    rsx! {
        Card { class: "shrink-0 py-5",
            CardContent { class: "flex flex-wrap items-center gap-5 px-5",
                QrCode { text: main.url.clone() }
                div { class: "flex min-w-0 flex-1 basis-80 flex-col gap-3",
                    div { class: "flex flex-col gap-1",
                        CardTitle { class: "text-[15px]", "How to connect" }
                        CardDescription { class: "text-[13px]",
                            "Scan the code with a phone, or open this address in a browser on the same network."
                        }
                    }
                    div { class: "flex items-center justify-between gap-2 rounded-lg border bg-muted py-1.5 pr-1.5 pl-3.5",
                        span { class: "truncate font-mono text-sm font-semibold select-text", "{main.url}" }
                        CopyButton { text: main.url.clone() }
                    }
                    p { class: "truncate text-[13px] text-muted-foreground", title: display_root(&server.root),
                        "Network: {main.iface}. Folder: {display_root(&server.root)}"
                    }
                }
            }
            CardContent { class: "flex flex-col gap-3 px-5",
                if !others.is_empty() {
                    Collapsible {
                        CollapsibleTrigger { class: "group flex items-center gap-1.5 text-[13px] font-medium",
                            Icon {
                                icon: IconType::ChevronDown,
                                class: "size-3.5 transition-transform group-data-[state=open]:rotate-180",
                            }
                            "Other addresses of this computer ({others.len()})"
                        }
                        CollapsibleContent { class: "min-w-0",
                            ul { class: "flex flex-col gap-1 pt-2",
                                for address in others {
                                    li { key: "{address.url}", class: "flex items-center gap-3 text-[13px]",
                                        span { class: "font-mono select-text", "{address.url}" }
                                        span { class: "min-w-0 flex-1 truncate text-muted-foreground", "{address.iface}" }
                                        CopyButton { text: address.url.clone(), small: true }
                                    }
                                }
                            }
                        }
                    }
                }
                p { class: "text-xs text-muted-foreground",
                    "Not loading on the other device? Make sure the port is allowed in the firewall and that both devices are on the same network. An active VPN can also block access."
                }
            }
        }
    }
}

#[component]
fn CopyButton(text: String, #[props(default)] small: bool) -> Element {
    let mut copied = use_signal(|| false);
    let (icon, label) = if copied() { (IconType::Check, "Copied") } else { (IconType::Copy, "Copy") };
    let (variant, size) = if small {
        (ButtonVariant::Ghost, ButtonSize::Sm)
    } else {
        (ButtonVariant::Default, ButtonSize::Sm)
    };
    rsx! {
        Button {
            variant,
            size,
            onclick: move |_| {
                copied.set(copy_text(&text));
            },
            onmouseleave: move |_| copied.set(false),
            Icon { icon, class: "size-4" }
            "{label}"
        }
    }
}

#[cfg(windows)]
fn copy_text(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

/// On Linux the program that copied has to keep the text available. GTK does that while the
/// window is open, on both X11 and Wayland.
#[cfg(not(windows))]
fn copy_text(text: &str) -> bool {
    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(text);
    true
}

#[component]
fn RequestsCard(state: State) -> Element {
    let log = state.log.read();
    rsx! {
        Card { class: "min-h-60 flex-1 gap-2 overflow-hidden pt-4 pb-0",
            CardHeader { class: "flex flex-row items-center justify-between px-5 sm:flex",
                CardTitle { class: "text-[15px]", "Recent requests" }
                Button {
                    variant: ButtonVariant::Ghost,
                    size: ButtonSize::Sm,
                    disabled: log.is_empty(),
                    onclick: move |_| {
                        state.shared.peek().log.lock().unwrap().clear();
                        state.log.clone().set(Vec::new());
                    },
                    "Clear"
                }
            }
            if log.is_empty() {
                p { class: "px-5 pb-5 text-sm text-muted-foreground", "No requests yet." }
            } else {
                TableWrapper { class: "max-h-none min-h-0 flex-1 rounded-none border-0 px-5 pb-3",
                    Table { class: "table-fixed text-xs",
                        TableHeader {
                            TableRow {
                                TableHead { class: "h-8 w-20", "Time" }
                                TableHead { class: "h-8 w-32", "Device" }
                                TableHead { class: "h-8 w-16", "Status" }
                                TableHead { class: "h-8", "Path" }
                            }
                        }
                        TableBody { class: "font-mono select-text",
                            for entry in log.iter() {
                                TableRow {
                                    TableCell { class: "px-2 py-2 text-muted-foreground", "{entry.when}" }
                                    TableCell { class: "truncate px-2 py-2", "{entry.client}" }
                                    TableCell { class: if entry.status < 400 { "px-2 py-2 text-success-dark" } else { "px-2 py-2 text-destructive" },
                                        "{entry.status}"
                                    }
                                    TableCell { class: "truncate px-2 py-2", "{entry.path}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// QR code for the given text. Always dark on white, which every camera reads.
#[component]
fn QrCode(text: String) -> Element {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return rsx! {} };
    let n = code.width();
    let path: String = code
        .to_colors()
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == qrcode::Color::Dark)
        .map(|(i, _)| format!("M{} {}h1v1h-1z", i % n, i / n))
        .collect();
    rsx! {
        div { class: "shrink-0 rounded-lg border bg-white p-3",
            svg {
                class: "size-34",
                view_box: "0 0 {n} {n}",
                shape_rendering: "crispEdges",
                role: "img",
                "aria-label": "QR code for {text}",
                path { d: path, fill: "#000" }
            }
        }
    }
}

fn display_root(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}
