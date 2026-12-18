#![windows_subsystem = "windows"] // no console window

mod firewall;
mod server;

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};
use firewall::PortStatus;
use server::{RunningServer, Shared};

const APP_NAME: &str = "Folder Server";
const GREEN: Color32 = Color32::from_rgb(0x2e, 0xa0, 0x43);
const RED: Color32 = Color32::from_rgb(0xd0, 0x3b, 0x3b);
const YELLOW: Color32 = Color32::from_rgb(0xd9, 0x8e, 0x04);

fn main() -> eframe::Result {
    let icon = egui::IconData {
        rgba: include_bytes!("../assets/icon-64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(icon)
            .with_inner_size([540.0, 720.0])
            .with_min_inner_size([420.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

struct Address {
    iface: String,
    url: String,
}

struct App {
    folder: Option<PathBuf>,
    port: u16,
    shared: Arc<Shared>,
    show_hidden: bool,
    allow_upload: bool,
    running: Option<RunningServer>,
    addresses: Vec<Address>,
    error: Option<String>,
    ctx: egui::Context,
    exe: PathBuf,
    fw: Arc<Mutex<FwState>>,
}

#[derive(Default)]
struct FwState {
    /// Text of the operation in progress, if any.
    busy: Option<&'static str>,
    report: Option<Result<firewall::Report, String>>,
    /// Result of the last action: (success, message).
    message: Option<(bool, String)>,
}

enum FwAction {
    Check,
    Allow(u16),
    Remove,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let repaint_ctx = ctx.clone();
        let shared = Arc::new(Shared {
            show_hidden: AtomicBool::new(false),
            allow_upload: AtomicBool::new(false),
            log: Arc::new(Mutex::new(Default::default())),
            on_event: Box::new(move || repaint_ctx.request_repaint()),
        });
        let (folder, port) = config::load();
        let app = Self {
            folder,
            port,
            shared,
            show_hidden: false,
            allow_upload: false,
            running: None,
            addresses: Vec::new(),
            error: None,
            ctx: ctx.clone(),
            exe: firewall::exe_path(),
            fw: Default::default(),
        };
        app.firewall(FwAction::Check);
        app
    }

    /// Runs a firewall operation in the background, then reads the rules again.
    fn firewall(&self, action: FwAction) {
        let state = Arc::clone(&self.fw);
        let ctx = self.ctx.clone();
        let exe = self.exe.clone();
        {
            let mut s = state.lock().unwrap();
            if s.busy.is_some() {
                return;
            }
            s.busy = Some(match action {
                FwAction::Check => "Checking the firewall...",
                _ => "Waiting for administrator permission...",
            });
            if !matches!(action, FwAction::Check) {
                s.message = None;
            }
        }
        std::thread::spawn(move || {
            let result = match action {
                FwAction::Check => None,
                FwAction::Allow(port) => {
                    Some(firewall::allow(&exe, port).map(|_| format!("Port {port} is now allowed in the firewall.")))
                }
                FwAction::Remove => Some(firewall::remove().map(|_| "Firewall rule removed.".to_string())),
            };
            state.lock().unwrap().busy = Some("Checking the firewall...");
            ctx.request_repaint();
            let report = firewall::check(&exe);
            let mut s = state.lock().unwrap();
            s.busy = None;
            s.report = Some(report);
            if let Some(r) = result {
                s.message = Some(match r {
                    Ok(m) => (true, m),
                    Err(e) => (false, e),
                });
            }
            drop(s);
            ctx.request_repaint();
        });
    }

    fn firewall_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Windows Firewall").strong());
        let (busy, report, message) = {
            let s = self.fw.lock().unwrap();
            (s.busy, s.report.clone(), s.message.clone())
        };

        let mut action = None;
        if let Some(text) = busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text);
            });
        } else {
            match &report {
                None => {}
                Some(Err(e)) => {
                    ui.colored_label(YELLOW, format!("Could not check the firewall: {e}"));
                }
                Some(Ok(r)) => match r.status(self.port) {
                    PortStatus::Allowed { ours: true } => {
                        ui.colored_label(GREEN, format!("Port {} is allowed for devices on the local network.", self.port));
                    }
                    PortStatus::Allowed { ours: false } => {
                        ui.colored_label(GREEN, format!("Port {} is allowed (by an existing Windows rule).", self.port));
                    }
                    PortStatus::Blocked => {
                        ui.colored_label(
                            RED,
                            "Windows is blocking this program. Someone probably clicked \"Cancel\" on the \
                             firewall prompt.",
                        );
                    }
                    PortStatus::NotAllowed => {
                        ui.colored_label(
                            YELLOW,
                            format!("Port {} is not allowed: other devices may not be able to connect.", self.port),
                        );
                    }
                },
            }

            let status = report.as_ref().and_then(|r| r.as_ref().ok());
            let needs_allow = !matches!(status.map(|r| r.status(self.port)), Some(PortStatus::Allowed { .. }));
            ui.horizontal_wrapped(|ui| {
                if needs_allow || status.is_none() {
                    if ui
                        .button(format!("Allow port {} in the firewall", self.port))
                        .on_hover_text(
                            "Creates a Windows Firewall rule for this program, limited to devices on your \
                             local network, and removes old block rules for it.\nWindows will ask for \
                             administrator permission.",
                        )
                        .clicked()
                    {
                        action = Some(FwAction::Allow(self.port));
                    }
                }
                if let Some(r) = status.filter(|r| r.has_ours()) {
                    let ports = r.our_ports().join(", ");
                    if ui
                        .button("Remove rule")
                        .on_hover_text(format!(
                            "Deletes the rule created by this program (port {ports}).\nWindows will ask for \
                             administrator permission."
                        ))
                        .clicked()
                    {
                        action = Some(FwAction::Remove);
                    }
                }
                if ui.small_button("Refresh").on_hover_text("Check again").clicked() {
                    action = Some(FwAction::Check);
                }
            });
        }

        if let Some((ok, msg)) = &message {
            ui.colored_label(if *ok { GREEN } else { RED }, msg);
        }
        if let Some(a) = action {
            self.firewall(a);
        }
    }

    fn start(&mut self) {
        self.error = None;
        let Some(folder) = self.folder.clone() else {
            self.error = Some("Choose a folder first.".into());
            return;
        };
        match RunningServer::start(Ipv4Addr::UNSPECIFIED, &folder, self.port, Arc::clone(&self.shared)) {
            Ok(srv) => {
                self.addresses = lan_addresses(srv.port);
                self.running = Some(srv);
                config::save(self.folder.as_deref(), self.port);
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn stop(&mut self) {
        if let Some(srv) = self.running.take() {
            srv.stop();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.body(ui);
            });
        });
    }
}

impl App {
    fn body(&mut self, ui: &mut egui::Ui) {
        let running = self.running.is_some();

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(APP_NAME);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running {
                    ui.label(RichText::new("Running").color(GREEN).strong());
                    status_dot(ui, GREEN);
                } else {
                    ui.label(RichText::new("Stopped").weak());
                    status_dot(ui, Color32::GRAY);
                }
            });
        });
        ui.add_space(8.0);

        // --- Settings -------------------------------------------------------
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Shared folder").strong());
            ui.horizontal(|ui| {
                let shown = self
                    .folder
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "No folder selected".into());
                ui.add_enabled_ui(!running, |ui| {
                    if ui.button("Choose...").clicked() {
                        let mut dlg = rfd::FileDialog::new().set_title("Choose the folder to share");
                        if let Some(f) = &self.folder {
                            dlg = dlg.set_directory(f);
                        }
                        if let Some(f) = dlg.pick_folder() {
                            self.folder = Some(f);
                            self.error = None;
                        }
                    }
                });
                ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Port:");
                ui.add_enabled(!running, egui::DragValue::new(&mut self.port).range(1024..=65535));
            });

            ui.add_space(2.0);
            if ui
                .checkbox(&mut self.show_hidden, "Show hidden files and folders")
                .on_hover_text(
                    "Files whose name starts with \".\" or that are marked hidden/system in Windows.\n\
                     Keep this off to avoid exposing settings and credentials.",
                )
                .changed()
            {
                self.shared.show_hidden.store(self.show_hidden, Ordering::Relaxed);
            }

            if ui
                .checkbox(&mut self.allow_upload, "Allow uploads to the folder")
                .on_hover_text(
                    "Adds an upload button to the page (drag and drop also works).\n\
                     Nothing is overwritten: if the name already exists, the file is saved as \"name (1)\".\n\
                     Warning: anyone on the network can upload files while this is on.",
                )
                .changed()
            {
                self.shared.allow_upload.store(self.allow_upload, Ordering::Relaxed);
            }
            if self.allow_upload {
                ui.label(
                    RichText::new("    Anyone on the network can put files in this folder.")
                        .color(YELLOW)
                        .small(),
                );
            }

            ui.add_space(6.0);
            ui.separator();
            self.firewall_ui(ui);
        });

        ui.add_space(10.0);

        // --- Main button ----------------------------------------------------
        let (label, color) = if running { ("Stop server", RED) } else { ("Start server", GREEN) };
        let button = egui::Button::new(RichText::new(label).size(18.0).color(Color32::WHITE))
            .fill(color)
            .min_size(egui::vec2(ui.available_width(), 44.0));
        if ui.add(button).clicked() {
            if running {
                self.stop()
            } else {
                self.start()
            }
        }

        if let Some(err) = &self.error {
            ui.add_space(6.0);
            ui.colored_label(RED, err);
        }

        // --- Connection info ------------------------------------------------
        if let Some(srv) = &self.running {
            ui.add_space(12.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("How to connect").strong());
                ui.label(if self.allow_upload {
                    "On another device on the same network, open this address in a browser to download or upload files:"
                } else {
                    "On another device on the same network, open this address in a browser:"
                });
                ui.add_space(4.0);

                if self.addresses.is_empty() {
                    ui.colored_label(RED, "No active local network was found on this computer.");
                } else {
                    let main = &self.addresses[0];
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&main.url).size(20.0).strong().monospace());
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(main.url.clone());
                        }
                    });
                    ui.label(RichText::new(format!("Network: {}", main.iface)).weak().small());

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        qr_code(ui, &main.url, 170.0);
                        ui.vertical(|ui| {
                            ui.label("Scan with a phone camera\nto open it directly.");
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("Port: {}", srv.port)).monospace());
                            ui.label(RichText::new(format!("Folder: {}", display_root(&srv.root))).monospace().small());
                        });
                    });

                    if self.addresses.len() > 1 {
                        ui.add_space(6.0);
                        egui::CollapsingHeader::new("Other addresses of this computer")
                            .default_open(false)
                            .show(ui, |ui| {
                                for a in &self.addresses[1..] {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&a.url).monospace());
                                        ui.label(RichText::new(&a.iface).weak().small());
                                        if ui.small_button("Copy").clicked() {
                                            ui.ctx().copy_text(a.url.clone());
                                        }
                                    });
                                }
                            });
                    }
                }

                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Not loading on the other device? Make sure the port is allowed in the firewall \
                         (section above) and that both devices are on the same network. An active VPN can \
                         also block local network access.",
                    )
                    .weak()
                    .small(),
                );
            });
        }

        // --- Access log -----------------------------------------------------
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Recent requests").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear").clicked() {
                    self.shared.log.lock().unwrap().clear();
                }
            });
        });
        let log = self.shared.log.lock().unwrap().clone();
        if log.is_empty() {
            ui.label(RichText::new("No requests yet.").weak());
        } else {
            egui::Grid::new("log").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for e in log.iter().take(100) {
                    ui.label(RichText::new(&e.when).monospace().small());
                    ui.label(RichText::new(&e.client).monospace().small());
                    let color = if e.status < 400 { GREEN } else { RED };
                    ui.label(RichText::new(e.status.to_string()).monospace().small().color(color));
                    ui.add(egui::Label::new(RichText::new(&e.path).small()).truncate());
                    ui.end_row();
                }
            });
        }
    }
}

fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

fn display_root(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

/// Draws a QR code for the given text.
fn qr_code(ui: &mut egui::Ui, text: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return };
    let n = code.width();
    let colors = code.to_colors();
    let quiet = 2;
    let cell = size / (n + quiet * 2) as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                let min = rect.min + egui::vec2((x + quiet) as f32 * cell, (y + quiet) as f32 * cell);
                painter.rect_filled(egui::Rect::from_min_size(min, egui::vec2(cell + 0.5, cell + 0.5)), 0.0, Color32::BLACK);
            }
        }
    }
}

/// Lists this computer's local network IPv4 addresses, most likely one first.
fn lan_addresses(port: u16) -> Vec<Address> {
    let mut list: Vec<(i32, String, Ipv4Addr)> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, ip)| match ip {
            IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified() => {
                Some((score(&name, v4), name, v4))
            }
            _ => None,
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.dedup_by(|a, b| a.2 == b.2);
    list.into_iter()
        .map(|(_, iface, ip)| Address { iface, url: format!("http://{ip}:{port}") })
        .collect()
}

/// Ranks an interface: private LAN ranges first, virtual adapters and VPNs last.
fn score(name: &str, ip: Ipv4Addr) -> i32 {
    let mut s = match ip.octets() {
        [192, 168, ..] => 30,
        [10, ..] => 20,
        [172, b, ..] if (16..=31).contains(&b) => 10,
        _ => 0,
    };
    let n = name.to_lowercase();
    const VIRTUAL: [&str; 11] = [
        "vethernet", "wsl", "hyper-v", "virtual", "vmware", "vbox", "nord", "vpn", "tailscale", "zerotier", "docker",
    ];
    if VIRTUAL.iter().any(|v| n.contains(v)) {
        s -= 100;
    }
    if n.contains("wi-fi") || n.contains("wifi") || n.contains("wlan") || n.contains("ethernet") {
        s += 5;
    }
    s
}

/// Remembers the last folder and port used.
mod config {
    use std::path::PathBuf;

    fn file() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(base).join(super::APP_NAME).join("config.txt"))
    }

    pub fn load() -> (Option<PathBuf>, u16) {
        let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut lines = text.lines();
        let folder = lines.next().filter(|s| !s.is_empty()).map(PathBuf::from).filter(|p| p.is_dir());
        let port = lines.next().and_then(|s| s.parse().ok()).unwrap_or(8000);
        (folder, port)
    }

    pub fn save(folder: Option<&std::path::Path>, port: u16) {
        let Some(f) = file() else { return };
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let folder = folder.map(|p| p.display().to_string()).unwrap_or_default();
        let _ = std::fs::write(f, format!("{folder}\n{port}\n"));
    }
}
