# Folder Server

A small app for Windows and Linux that shares a folder on your local network. Pick a folder, press
**Start server**, and any phone, laptop or tablet on the same network can browse and
download its files from a web browser. Uploads can be turned on too.

<p align="center"><img src="assets/icon-256.png" width="96" alt="Folder Server icon"></p>

## Features

- Choose any folder and port (default 8000); the last ones used are remembered.
- Shows the address to open on other devices, with a copy button and a QR code for phones.
- Web page with folders, file sizes, dates, a filter and download buttons that works on desktop
  and mobile.
- Optional uploads: upload button, drag and drop, and per-file progress.
- One-click Windows Firewall rule, limited to devices on the local subnet. On Linux, shows the
  command that allows the port in ufw or firewalld.
- Live log of recent requests (time, client IP, status, path).
- The window and the web page follow the light or dark theme of each device.
- Single executable. The only runtime dependency on Windows is
  [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which is part of
  Windows 11 and of most Windows 10 installations. On Linux it is WebKitGTK 4.1.

## Download

Get the latest version from the
[releases page](https://github.com/RafaelFelps/folder-server/releases/latest).

### Windows

Both files are for 64-bit Windows 10 or 11 and need no administrator rights:

- **`folder-server-x.y.z-setup.exe`**: installs the app for the current user, with shortcuts and
  an uninstaller. Run a newer one to update.
- **`folder-server-x.y.z-portable.zip`**: extract it anywhere, such as a USB drive, and run
  `folder-server.exe`. Settings stay in the `data` folder next to it.

The files are not digitally signed, so Windows SmartScreen may show a warning the first time.
Choose **More info > Run anyway** to continue.

### Linux

Both files are for 64-bit (x86_64) systems with glibc 2.35 or later, such as Ubuntu 22.04,
Debian 12 or anything newer:

- **`folder-server-x.y.z-linux-amd64.deb`**: for Debian, Ubuntu, Mint and similar. Installs the
  app, its menu entry and the libraries it needs. Install a newer one to update.

  ```sh
  sudo apt install ./folder-server-x.y.z-linux-amd64.deb
  ```

- **`folder-server-x.y.z-linux-portable.tar.gz`**: for any distribution. Extract it anywhere and
  run `folder-server`. Settings stay in the `data` folder next to it. It needs WebKitGTK 4.1;
  `portable.txt` has the command that installs it on each distribution.

## Install from source

On Linux, build the package with `./package.sh` (see [Releases](#releases)) and install the `.deb`
it leaves in `dist/`. On Windows:

Requirements: Windows 10 or 11 and the [Rust toolchain](https://rustup.rs) (MSVC).

```powershell
git clone https://github.com/RafaelFelps/folder-server.git
cd folder-server
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The script builds the release executable if needed and installs it for the current user,
without administrator rights:

- `%LOCALAPPDATA%\Programs\Folder Server\folder-server.exe`
- Start Menu and Desktop shortcuts (use `-NoDesktopShortcut` to skip the latter)
- An entry in **Settings > Apps > Installed apps**

Run `install.ps1` again after pulling changes to update.

## Uninstall

On Linux, run `sudo apt remove folder-server` and delete the `folder-server` folders
inside `~/.config`, `~/.local/share` and `~/.cache`, or just delete the folder of the portable version.

On Windows, use **Settings > Apps > Installed apps > Folder Server > Uninstall**. For the portable version,
use **Remove rule** in the app if you allowed a port, then delete its folder. A copy installed
from source can also be removed with:

```powershell
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\Folder Server\uninstall.ps1"
```

This also removes the firewall rule created by the app (asking for administrator permission
only if that rule exists), the shortcuts and the saved settings.

## Firewall

Other devices can only connect if Windows Firewall lets them. The **Windows Firewall** section
of the app shows whether the selected port is allowed and offers an **Allow port** button.
It asks for administrator permission once and creates an inbound rule that:

- applies only to this executable and the selected TCP port;
- accepts connections only from the local subnet (`RemoteAddress LocalSubnet`);
- works on any network profile, including networks Windows classifies as Public;
- replaces block rules Windows created if its own prompt was cancelled.

**Remove rule** deletes it again. All rules live in the firewall group `Folder Server`.

On Linux the app changes nothing. If ufw or firewalld is active, it shows the command that allows
the port, for you to run in a terminal:

```sh
sudo ufw allow 8000/tcp                   # ufw; undo with: sudo ufw delete allow 8000/tcp
sudo firewall-cmd --add-port=8000/tcp     # firewalld, until it restarts
```

## Security

There is no password: while the server is running, anyone on the same network can open the
page. Keep that in mind on shared or public networks.

- Hidden files and folders (names starting with `.` or with the Windows hidden/system
  attribute) are not listed or served unless **Show hidden files and folders** is on.
- Requests cannot leave the shared folder: `..`, drive letters, backslashes and links that
  point outside are rejected.
- Uploads are off by default. When on, files are never overwritten (`name (1).ext` is used
  instead), names are cleaned for Windows (no reserved names, no forbidden characters, no
  leading dots), and a file only appears once it has been received completely.

## Development

On Debian and Ubuntu, building needs `sudo apt install build-essential libwebkit2gtk-4.1-dev`.

```powershell
cargo run            # debug build
cargo test --release # server, upload and firewall tests
cargo build --release
```

The interface uses [Dioxus](https://dioxuslabs.com) with components from
[Rust/UI](https://rust-ui.com), copied into `src/ui/`. The web page is rendered by the server
with those same components. Both share one Tailwind CSS stylesheet, `assets/style.css`, which is
committed so that Node.js is not needed to build the app. Rebuild it after changing any class in
the Rust code or the theme in `style/tailwind.css`:

```powershell
npm install
npm run css
```

### Releases

`package.ps1` builds the Windows installer and portable zip into `dist\`. It needs
[Inno Setup](https://jrsoftware.org/isinfo.php). `package.sh` builds the Linux package and
portable version into `dist/`, on Debian or Ubuntu.

GitHub Actions builds and tests all of them on every pull request. When the `version` in
`Cargo.toml` has no release yet, the push to `main` also publishes them as release `vX.Y.Z`. To
publish a new version, change that number and run `cargo check` to update `Cargo.lock`.

| Path | Contents |
| --- | --- |
| `src/main.rs` | Window setup |
| `src/app.rs` | The window: settings, firewall section, address, QR code, recent requests |
| `src/page.rs`, `src/page.js` | Web page: directory listing, filter, uploads |
| `src/ui/` | Rust/UI components (MIT license) |
| `src/server.rs` | HTTP server, uploads, tests |
| `src/firewall.rs` | Reading and changing Windows Firewall rules through PowerShell |
| `src/firewall_linux.rs` | Detecting ufw and firewalld |
| `src/network.rs`, `src/config.rs` | Network addresses of the computer, saved settings |
| `style/tailwind.css` | Theme and source of `assets/style.css` |
| `build.rs` | Embeds the icon and version information into the executable |
| `assets/` | Icon files, generated by `scripts/make_icon.py`, and the compiled stylesheet |
| `install.ps1`, `uninstall.ps1` | Install from source and uninstall, for the current user |
| `installer/`, `package.ps1` | Setup program, portable version and the script that builds them |
| `linux/`, `package.sh` | Linux package, portable version and the script that builds them |
| `scripts/test_package.ps1`, `scripts/test_package.sh` | Tests of the release files, run by GitHub Actions |
| `vendor/libxdo/` | Stand-in that avoids a native library the app does not use |
