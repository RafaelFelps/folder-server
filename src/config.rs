//! Remembers the last folder and port used, and decides where the app keeps its data.

use std::path::{Path, PathBuf};

/// The portable version has this file next to the executable (see `installer/portable.txt`).
const PORTABLE_MARKER: &str = "portable.txt";

/// Where the portable version keeps everything. `None` for an installed copy.
pub fn portable_dir() -> Option<PathBuf> {
    portable_dir_in(std::env::current_exe().ok()?.parent()?)
}

fn portable_dir_in(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir.join(PORTABLE_MARKER).is_file().then(|| exe_dir.join("data"))
}

/// Folder for the data of the embedded browser. On Windows, `uninstall.ps1` removes the one of an
/// installed copy.
pub fn webview_dir() -> Option<PathBuf> {
    if let Some(dir) = portable_dir() {
        return Some(dir.join("webview"));
    }
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(crate::APP_NAME));
    #[cfg(not(windows))]
    return xdg_dir("XDG_DATA_HOME", ".local/share");
}

fn file() -> Option<PathBuf> {
    if let Some(dir) = portable_dir() {
        return Some(dir.join("config.txt"));
    }
    #[cfg(windows)]
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(crate::APP_NAME);
    #[cfg(not(windows))]
    let dir = xdg_dir("XDG_CONFIG_HOME", ".config")?;
    Some(dir.join("config.txt"))
}

/// This app's folder in one of the XDG base directories, where Linux apps keep their data.
#[cfg(not(windows))]
fn xdg_dir(var: &str, default: &str) -> Option<PathBuf> {
    // The specification says to ignore relative paths.
    let base = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = base.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(default)))?;
    Some(base.join(env!("CARGO_PKG_NAME")))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_only_with_marker() {
        let dir = std::env::temp_dir().join(format!("folder-server-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(portable_dir_in(&dir), None);
        std::fs::write(dir.join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_dir_in(&dir), Some(dir.join("data")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
