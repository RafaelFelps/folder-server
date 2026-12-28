//! Remembers the last folder and port used.

use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_NAME).join("config.txt"))
}

pub fn load() -> (Option<PathBuf>, u16) {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let mut lines = text.lines();
    let folder = lines.next().filter(|s| !s.is_empty()).map(PathBuf::from).filter(|p| p.is_dir());
    let port = lines.next().and_then(|s| s.parse().ok()).unwrap_or(8000);
    (folder, port)
}

pub fn save(folder: Option<&Path>, port: u16) {
    let Some(f) = file() else { return };
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let folder = folder.map(|p| p.display().to_string()).unwrap_or_default();
    let _ = std::fs::write(f, format!("{folder}\n{port}\n"));
}
