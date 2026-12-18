//! Small HTTP server that serves the files of one folder and, when allowed, accepts uploads.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

const MAX_LOG: usize = 300;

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

#[derive(Clone)]
pub struct LogEntry {
    pub when: String,
    pub client: String,
    pub path: String,
    pub status: u16,
}

pub type Log = Arc<Mutex<VecDeque<LogEntry>>>;

/// State shared between the window and the server.
pub struct Shared {
    pub show_hidden: AtomicBool,
    pub allow_upload: AtomicBool,
    pub log: Log,
    pub on_event: Box<dyn Fn() + Send + Sync>,
}

pub struct RunningServer {
    server: Arc<Server>,
    accept_thread: Option<JoinHandle<()>>,
    pub port: u16,
    pub root: PathBuf,
    host: Ipv4Addr,
}

impl RunningServer {
    /// `host` 0.0.0.0 accepts connections from the whole network.
    pub fn start(host: Ipv4Addr, root: &Path, port: u16, shared: Arc<Shared>) -> Result<Self, String> {
        let root = fs::canonicalize(root).map_err(|e| format!("Could not open the folder: {e}"))?;
        if !root.is_dir() {
            return Err("The selected path is not a folder.".into());
        }

        let server = Server::http((host, port)).map_err(|e| {
            let msg = e.to_string();
            if msg.contains("10048") || msg.to_lowercase().contains("in use") {
                format!("Port {port} is already in use by another program. Choose another one.")
            } else if msg.contains("10013") {
                format!("Windows did not allow using port {port}. Try another one (e.g. 8080).")
            } else {
                format!("Could not start the server: {msg}")
            }
        })?;
        let server = Arc::new(server);

        let srv = Arc::clone(&server);
        let root_t = root.clone();
        let accept_thread = thread::spawn(move || {
            for req in srv.incoming_requests() {
                let root = root_t.clone();
                let shared = Arc::clone(&shared);
                thread::spawn(move || handle(req, &root, &shared));
            }
        });

        Ok(Self { server, accept_thread: Some(accept_thread), port, root, host })
    }

    pub fn stop(self) {
        let RunningServer { server, accept_thread, port, host, .. } = self;
        server.unblock();
        if let Some(t) = accept_thread {
            let _ = t.join();
        }
        // When dropped, tiny_http wakes its own accept thread by connecting to 0.0.0.0,
        // which does not work on Windows, so the port would stay taken. Connect through
        // 127.0.0.1 instead and wait until the port is free again.
        drop(server);
        let local = SocketAddr::from(([127, 0, 0, 1], port));
        for _ in 0..40 {
            if TcpListener::bind((host, port)).is_ok() {
                return;
            }
            if let Ok(s) = TcpStream::connect_timeout(&local, Duration::from_millis(200)) {
                let _ = s.shutdown(Shutdown::Both);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

#[derive(Clone, Copy)]
struct Opts {
    show_hidden: bool,
    allow_upload: bool,
}

fn handle(req: Request, root: &Path, shared: &Shared) {
    let client = req.remote_addr().map(|a| a.ip().to_string()).unwrap_or_else(|| "?".into());
    let url = req.url().split('#').next().unwrap_or("/").to_string();
    let (raw_path, query) = url.split_once('?').unwrap_or((&url, ""));
    let decoded = percent_decode_str(raw_path).decode_utf8_lossy().into_owned();
    let opts = Opts {
        show_hidden: shared.show_hidden.load(Ordering::Relaxed),
        allow_upload: shared.allow_upload.load(Ordering::Relaxed),
    };
    let upload_name = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("upload="))
        .map(|v| percent_decode_str(v).decode_utf8_lossy().into_owned());

    let (status, log_path) = match (req.method(), upload_name) {
        (Method::Get | Method::Head, _) => (serve(req, root, raw_path, &decoded, opts), decoded.clone()),
        (Method::Post, Some(name)) => {
            let (status, saved) = upload(req, root, &decoded, &name, opts);
            let shown = saved.unwrap_or(name);
            (status, format!("upload: {}{shown}", ensure_slash(&decoded)))
        }
        _ => (respond(req, text(405, "Method not allowed")), decoded.clone()),
    };

    if decoded != "/favicon.ico" {
        let mut log = shared.log.lock().unwrap();
        log.push_front(LogEntry {
            when: chrono::Local::now().format("%H:%M:%S").to_string(),
            client,
            path: log_path,
            status,
        });
        log.truncate(MAX_LOG);
        drop(log);
        (shared.on_event)();
    }
}

fn ensure_slash(s: &str) -> String {
    if s.ends_with('/') { s.to_string() } else { format!("{s}/") }
}

static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(0);

/// Stores the request body as a new file in the folder `dir_url`.
/// Returns the HTTP status and, on success, the name the file was saved under.
fn upload(mut req: Request, root: &Path, dir_url: &str, name: &str, opts: Opts) -> (u16, Option<String>) {
    if !opts.allow_upload {
        return (respond(req, text(403, "Uploads are disabled on this server.")), None);
    }
    let Some(dir) = resolve(root, dir_url, opts.show_hidden).filter(|d| d.is_dir()) else {
        return (respond(req, text(404, "Folder not found.")), None);
    };
    let Some(clean) = sanitize_name(name) else {
        return (respond(req, text(400, "Invalid file name.")), None);
    };

    // Write to a hidden temporary file and only give it its final name once complete,
    // so a half-written file never shows up.
    let seq = UPLOAD_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".uploading-{}-{seq}.part", std::process::id()));
    let expected = req.body_length();
    let written = (|| -> io::Result<u64> {
        let mut out = BufWriter::with_capacity(1 << 20, File::create_new(&tmp)?);
        let n = io::copy(req.as_reader(), &mut out)?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(n)
    })();

    let result = match written {
        Err(e) => Err((500, format!("Could not write the file: {e}"))),
        Ok(n) if expected.is_some_and(|len| len as u64 != n) => {
            Err((400, "The upload was interrupted before it finished.".to_string()))
        }
        Ok(_) => place(&tmp, &dir, &clean).map_err(|e| (500, format!("Could not save the file: {e}"))),
    };
    match result {
        Ok(saved) => {
            let resp = Response::from_string(saved.clone())
                .with_status_code(StatusCode(201))
                .with_header(header("Content-Type", "text/plain; charset=utf-8"));
            (respond(req, resp.boxed()), Some(saved))
        }
        Err((code, msg)) => {
            let _ = fs::remove_file(&tmp);
            (respond(req, text(code, &msg)), None)
        }
    }
}

/// Moves `tmp` to `dir/name` without ever overwriting: if the name exists, uses "name (1).ext" and so on.
fn place(tmp: &Path, dir: &Path, name: &str) -> io::Result<String> {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for i in 0..10_000 {
        let candidate = if i == 0 { name.to_string() } else { format!("{stem} ({i}){ext}") };
        let path = dir.join(&candidate);
        // Reserve the name atomically (fails if it exists), then replace it with the content.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(reserved) => {
                drop(reserved);
                if let Err(e) = fs::rename(tmp, &path) {
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many files with this name already exist"))
}

/// Makes a file name safe for Windows: no folders, no forbidden characters,
/// no reserved device names and no hidden files (starting with ".").
fn sanitize_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let replaced: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let mut s = replaced.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).trim().to_string();
    if s.is_empty() {
        return None;
    }
    if s.chars().count() > 200 {
        let ext: String = match s.rfind('.') {
            Some(i) if s.len() - i <= 12 => s[i..].to_string(),
            _ => String::new(),
        };
        let keep = 200 - ext.chars().count();
        s = s.chars().take(keep).collect::<String>() + &ext;
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.insert(0, '_');
    }
    Some(s)
}

fn serve(req: Request, root: &Path, raw_path: &str, decoded: &str, opts: Opts) -> u16 {
    let Some(target) = resolve(root, decoded, opts.show_hidden) else {
        return respond(req, text(404, "Not found"));
    };

    if target.is_dir() {
        if !raw_path.ends_with('/') {
            let location = format!("{raw_path}/");
            let resp = Response::empty(301).with_header(header("Location", &location));
            return respond(req, resp.boxed());
        }
        let html = listing(&target, decoded, opts.show_hidden, opts.allow_upload);
        let resp = Response::from_string(html).with_header(header("Content-Type", "text/html; charset=utf-8"));
        return respond(req, resp.boxed());
    }

    match File::open(&target) {
        Ok(file) => {
            let mime = mime_guess::from_path(&target).first_or_octet_stream();
            let mut ctype = mime.essence_str().to_string();
            if ctype.starts_with("text/") {
                ctype.push_str("; charset=utf-8");
            }
            let resp = Response::from_file(file).with_header(header("Content-Type", &ctype));
            respond(req, resp.boxed())
        }
        Err(_) => respond(req, text(403, "Not allowed to read this file")),
    }
}

/// Maps a URL path to a path inside `root`, or `None` if it is not allowed.
fn resolve(root: &Path, decoded: &str, show_hidden: bool) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for part in decoded.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        // Block going up and Windows path tricks (drive letters, backslashes, ":" streams).
        if part == ".." || part.contains(['\\', ':', '\0']) {
            return None;
        }
        path.push(part);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !show_hidden && is_hidden(part, &meta) {
            return None;
        }
    }
    // Even after following links and junctions, the result must stay inside the folder.
    let real = fs::canonicalize(&path).ok()?;
    real.starts_with(root).then_some(real)
}

fn is_hidden(name: &str, _meta: &fs::Metadata) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        const SYSTEM: u32 = 0x4;
        if _meta.file_attributes() & (HIDDEN | SYSTEM) != 0 {
            return true;
        }
    }
    false
}

const FOLDER_ICON: &str = r##"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><path fill="#d9a520" d="M2 6a2 2 0 0 1 2-2h5l2 2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"/></svg>"##;
const FILE_ICON: &str = r#"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" d="M6 2.8h8l4 4v14.4H6z M14 2.8v4h4"/></svg>"#;

fn listing(dir: &Path, url_path: &str, show_hidden: bool, allow_upload: bool) -> String {
    let mut entries: Vec<(String, bool, u64)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata().ok()?;
            if !show_hidden && is_hidden(&name, &meta) {
                return None;
            }
            Some((name, meta.is_dir(), meta.len()))
        })
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));

    let mut rows = String::new();
    if url_path.trim_matches('/') != "" {
        rows.push_str(r#"<tr><td><a class="dir" href="../">.. (parent folder)</a></td><td></td><td></td></tr>"#);
    }
    for (name, is_dir, size) in &entries {
        let href = utf8_percent_encode(name, SEGMENT).to_string();
        let shown = escape(name);
        if *is_dir {
            rows.push_str(&format!(
                r#"<tr><td><a class="dir" href="{href}/">{FOLDER_ICON}{shown}</a></td><td></td><td></td></tr>"#
            ));
        } else {
            rows.push_str(&format!(
                r#"<tr><td><a href="{href}">{FILE_ICON}{shown}</a></td><td class="size">{}</td><td><a class="dl" href="{href}" download>Download</a></td></tr>"#,
                human_size(*size)
            ));
        }
    }
    if entries.is_empty() {
        rows.push_str(r#"<tr><td colspan="3" class="empty">Empty folder</td></tr>"#);
    }

    let title = escape(if url_path.is_empty() { "/" } else { url_path });
    let upload = if allow_upload { UPLOAD_UI } else { "" };
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ font-family: system-ui, sans-serif; max-width: 900px; margin: 0 auto; padding: 16px; }}
  h1 {{ font-size: 1.1rem; font-weight: 600; word-break: break-all; }}
  table {{ width: 100%; border-collapse: collapse; }}
  td {{ padding: 8px 6px; border-bottom: 1px solid rgba(128,128,128,.25); }}
  td:first-child {{ word-break: break-all; }}
  a {{ text-decoration: none; color: inherit; }}
  a:hover {{ text-decoration: underline; }}
  a.dir {{ font-weight: 600; }}
  .ic {{ width: 18px; height: 18px; vertical-align: -3px; margin-right: 8px; opacity: .85; }}
  .size {{ text-align: right; white-space: nowrap; opacity: .7; font-variant-numeric: tabular-nums; }}
  .dl {{ font-size: .85rem; padding: 2px 8px; border: 1px solid rgba(128,128,128,.4); border-radius: 5px; white-space: nowrap; }}
  .empty {{ opacity: .6; text-align: center; }}
</style></head>
<body><h1>{title}</h1>{upload}<table>{rows}</table></body></html>"#
    )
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

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn text(code: u16, msg: &str) -> tiny_http::ResponseBox {
    Response::from_string(msg)
        .with_status_code(StatusCode(code))
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
        .boxed()
}

fn respond(req: Request, resp: tiny_http::ResponseBox) -> u16 {
    let code = resp.status_code().0;
    let _ = req.respond(resp);
    code
}

/// Upload area of the page: button, drag and drop, and per-file progress.
const UPLOAD_UI: &str = r#"
<style>
  .up { border: 2px dashed rgba(128,128,128,.45); border-radius: 10px; padding: 14px; margin: 8px 0 16px;
        display: flex; flex-wrap: wrap; gap: 10px; align-items: center; }
  .up.over { border-color: #2ea043; background: rgba(46,160,67,.08); }
  .btn { background: #2ea043; color: #fff; border-radius: 6px; padding: 8px 14px; cursor: pointer; font-weight: 600; }
  .hint { opacity: .7; }
  #queue { width: 100%; }
  .item { display: grid; grid-template-columns: 1fr 140px auto; gap: 10px; align-items: center; padding: 4px 0; font-size: .9rem; }
  .item .n { word-break: break-all; }
  .item progress { width: 140px; }
  .item.err .s { color: #d03b3b; }
  .item.ok .s { color: #2ea043; }
</style>
<div class="up" id="up">
  <label class="btn">Upload files<input type="file" id="files" multiple hidden></label>
  <span class="hint">or drag files here. They go into this folder.</span>
  <div id="queue"></div>
</div>
<script>
(() => {
  const up = document.getElementById('up'), queue = document.getElementById('queue');
  let busy = false, failed = false, waiting = [];
  function add(files) {
    for (const f of files) waiting.push(f);
    if (!busy) next();
  }
  function next() {
    const f = waiting.shift();
    if (!f) { busy = false; if (!failed) setTimeout(() => location.reload(), 700); return; }
    busy = true;
    const row = document.createElement('div');
    row.className = 'item';
    row.innerHTML = '<span class="n"></span><progress max="100" value="0"></progress><span class="s">0%</span>';
    row.querySelector('.n').textContent = f.name;
    queue.appendChild(row);
    const bar = row.querySelector('progress'), st = row.querySelector('.s');
    const x = new XMLHttpRequest();
    x.open('POST', location.pathname + '?upload=' + encodeURIComponent(f.name));
    x.upload.onprogress = e => { if (e.lengthComputable) { const p = Math.floor(e.loaded / e.total * 100); bar.value = p; st.textContent = p + '%'; } };
    x.onload = () => {
      if (x.status === 201) {
        bar.value = 100; row.classList.add('ok');
        st.textContent = x.responseText === f.name ? 'Done' : 'Saved as ' + x.responseText;
      } else { failed = true; row.classList.add('err'); st.textContent = 'Failed: ' + (x.responseText || ('error ' + x.status)); }
      next();
    };
    x.onerror = () => { failed = true; row.classList.add('err'); st.textContent = 'Failed: connection lost'; next(); };
    x.send(f);
  }
  document.getElementById('files').addEventListener('change', e => { add(e.target.files); e.target.value = ''; });
  ['dragenter', 'dragover'].forEach(t => document.addEventListener(t, e => { e.preventDefault(); up.classList.add('over'); }));
  ['dragleave', 'drop'].forEach(t => document.addEventListener(t, e => { e.preventDefault(); if (t === 'drop' || !e.relatedTarget) up.classList.remove('over'); }));
  document.addEventListener('drop', e => { if (e.dataTransfer && e.dataTransfer.files.length) add(e.dataTransfer.files); });
  window.addEventListener('beforeunload', e => { if (busy) { e.preventDefault(); e.returnValue = ''; } });
})();
</script>
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn get(port: u16, raw_path: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {raw_path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf).into_owned();
        let code = text[9..12].parse().unwrap();
        (code, text)
    }

    fn post(port: u16, raw_path: &str, body: &[u8]) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST {raw_path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len())
            .unwrap();
        s.write_all(body).unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf).into_owned();
        let code = text[9..12].parse().unwrap();
        let body = text.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
        (code, body)
    }

    fn shared() -> Arc<Shared> {
        Arc::new(Shared {
            show_hidden: AtomicBool::new(false),
            allow_upload: AtomicBool::new(false),
            log: Default::default(),
            on_event: Box::new(|| {}),
        })
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name("photo.jpg").as_deref(), Some("photo.jpg"));
        assert_eq!(sanitize_name("../../evil.txt").as_deref(), Some("evil.txt"));
        assert_eq!(sanitize_name(r"C:\Windows\win.ini").as_deref(), Some("win.ini"));
        assert_eq!(sanitize_name(".env").as_deref(), Some("env"));
        assert_eq!(sanitize_name("a<b>:c?.txt").as_deref(), Some("a_b__c_.txt"));
        assert_eq!(sanitize_name("CON.txt").as_deref(), Some("_CON.txt"));
        assert_eq!(sanitize_name("com1").as_deref(), Some("_com1"));
        assert_eq!(sanitize_name("computer.txt").as_deref(), Some("computer.txt"));
        assert_eq!(sanitize_name("name. . ").as_deref(), Some("name"));
        assert_eq!(sanitize_name("..."), None);
        assert_eq!(sanitize_name(""), None);
        let long = format!("{}.pdf", "x".repeat(300));
        let cut = sanitize_name(&long).unwrap();
        assert_eq!(cut.chars().count(), 200);
        assert!(cut.ends_with(".pdf"));
    }

    #[test]
    fn uploads() {
        let base = std::env::temp_dir().join(format!("folder-server-up-{}", std::process::id()));
        let root = base.join("shared");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        let shared = shared();
        let port = 18766;
        let srv = RunningServer::start(Ipv4Addr::LOCALHOST, &root, port, Arc::clone(&shared)).unwrap();

        // Disabled: rejected, and the page has no upload area.
        assert_eq!(post(port, "/?upload=a.txt", b"hi").0, 403);
        assert!(!root.join("a.txt").exists());
        assert!(!get(port, "/").1.contains("Upload files"));

        shared.allow_upload.store(true, Ordering::Relaxed);
        assert!(get(port, "/").1.contains("Upload files"));

        let (c, name) = post(port, "/?upload=r%C3%A9sum%C3%A9.txt", "contents".as_bytes());
        assert_eq!((c, name.as_str()), (201, "résumé.txt"));
        assert_eq!(fs::read_to_string(root.join("résumé.txt")).unwrap(), "contents");

        // Never overwrites.
        let (c, name) = post(port, "/?upload=r%C3%A9sum%C3%A9.txt", b"second");
        assert_eq!((c, name.as_str()), (201, "résumé (1).txt"));
        assert_eq!(fs::read_to_string(root.join("résumé.txt")).unwrap(), "contents");
        assert_eq!(fs::read_to_string(root.join("résumé (1).txt")).unwrap(), "second");

        // Subfolder, empty file and a large binary file.
        assert_eq!(post(port, "/sub/?upload=empty.bin", b"").0, 201);
        assert_eq!(fs::read(root.join("sub").join("empty.bin")).unwrap().len(), 0);
        let big: Vec<u8> = (0..5_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        assert_eq!(post(port, "/sub/?upload=big.bin", &big).0, 201);
        assert_eq!(fs::read(root.join("sub").join("big.bin")).unwrap(), big);

        // Attempts to escape the folder or write somewhere hidden.
        let (c, name) = post(port, "/?upload=..%2F..%2Foutside.txt", b"x");
        assert_eq!((c, name.as_str()), (201, "outside.txt"));
        assert!(!base.join("outside.txt").exists());
        assert_eq!(post(port, "/../?upload=x.txt", b"x").0, 404);
        assert_eq!(post(port, "/.hidden/?upload=x.txt", b"x").0, 404);
        assert_eq!(post(port, "/missing/?upload=x.txt", b"x").0, 404);
        assert_eq!(post(port, "/?upload=...", b"x").0, 400);
        assert_eq!(post(port, "/", b"x").0, 405);
        let (c, name) = post(port, "/?upload=.env", b"x");
        assert_eq!((c, name.as_str()), (201, "env"));

        // No temporary files left behind.
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(leftovers.is_empty());

        // Interrupted upload: neither the file nor the temporary file remains.
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "POST /?upload=cut.bin HTTP/1.1\r\nHost: x\r\nContent-Length: 1000000\r\n\r\n").unwrap();
            s.write_all(&[1u8; 1000]).unwrap();
        }
        thread::sleep(Duration::from_millis(500));
        let names: Vec<String> =
            fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!names.iter().any(|n| n.contains("cut") || n.ends_with(".part")), "{names:?}");

        assert!(shared.log.lock().unwrap().iter().any(|e| e.path == "upload: /résumé (1).txt" && e.status == 201));
        srv.stop();
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn serves_and_protects() {
        let base = std::env::temp_dir().join(format!("folder-server-{}", std::process::id()));
        let root = base.join("shared");
        fs::create_dir_all(root.join("sub folder")).unwrap();
        fs::create_dir_all(root.join(".ssh")).unwrap();
        fs::write(root.join("my résumé.txt"), "contents").unwrap();
        fs::write(root.join("sub folder").join("a.txt"), "aaa").unwrap();
        fs::write(root.join(".env"), "PASSWORD=1").unwrap();
        fs::write(root.join(".ssh").join("id_rsa"), "PRIVATEKEY").unwrap();
        fs::write(base.join("outside.txt"), "OUTSIDE").unwrap();

        let shared = shared();
        let port = 18765;
        let srv = RunningServer::start(Ipv4Addr::LOCALHOST, &root, port, Arc::clone(&shared)).unwrap();

        let (c, body) = get(port, "/");
        assert_eq!(c, 200);
        assert!(body.contains("my%20r%C3%A9sum%C3%A9.txt"), "{body}");
        assert!(body.contains("sub%20folder/"));
        assert!(!body.contains(".env") && !body.contains(".ssh"), "hidden entries listed");

        let (c, body) = get(port, "/my%20r%C3%A9sum%C3%A9.txt");
        assert_eq!(c, 200);
        assert!(body.ends_with("contents"));
        assert_eq!(get(port, "/sub%20folder").0, 301);
        assert_eq!(get(port, "/sub%20folder/a.txt").0, 200);

        for bad in [
            "/.env",
            "/.ssh/id_rsa",
            "/%2essh/id_rsa",
            "/../outside.txt",
            "/%2e%2e/outside.txt",
            "/sub%20folder/../../outside.txt",
            "/..%5coutside.txt",
            "/C:%5cWindows%5cwin.ini",
            "/C:/Windows/win.ini",
        ] {
            let (c, body) = get(port, bad);
            assert!(c >= 400, "{bad} returned {c}");
            assert!(
                !body.contains("OUTSIDE") && !body.contains("PRIVATEKEY") && !body.contains("PASSWORD"),
                "{bad} leaked"
            );
        }

        shared.show_hidden.store(true, Ordering::Relaxed);
        assert_eq!(get(port, "/.env").0, 200);
        assert_eq!(get(port, "/../outside.txt").0, 404);

        assert!(!shared.log.lock().unwrap().is_empty());
        srv.stop();
        // The port must be free again so the server can restart.
        let srv = RunningServer::start(Ipv4Addr::LOCALHOST, &root, port, Arc::clone(&shared)).unwrap();
        srv.stop();
        let _ = fs::remove_dir_all(&base);
    }
}
