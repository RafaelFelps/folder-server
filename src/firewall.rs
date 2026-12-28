//! Reads and changes the Windows Firewall rules for this program.
//!
//! Reading the rules does not need administrator rights. Creating or removing rules does:
//! for that an elevated PowerShell is started and Windows shows the UAC prompt.

use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine;

const GROUP: &str = "Folder Server";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ERROR_CANCELLED: i32 = 1223;

/// An enabled inbound rule that applies to this program.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub allow: bool,
    /// `None` means any port.
    pub ports: Option<Vec<(u16, u16)>>,
    /// Created by this program.
    pub ours: bool,
}

impl Rule {
    fn covers(&self, port: u16) -> bool {
        match &self.ports {
            None => true,
            Some(ranges) => ranges.iter().any(|&(a, b)| (a..=b).contains(&port)),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub rules: Vec<Rule>,
}

pub enum PortStatus {
    /// A block rule exists (someone clicked "Cancel" on the Windows firewall prompt).
    Blocked,
    Allowed { ours: bool },
    NotAllowed,
}

impl Report {
    pub fn status(&self, port: u16) -> PortStatus {
        let rules = || self.rules.iter().filter(|r| r.covers(port));
        // In Windows Firewall a block rule always wins over an allow rule.
        if rules().any(|r| !r.allow) {
            PortStatus::Blocked
        } else if let Some(r) = rules().find(|r| r.allow && r.ours).or_else(|| rules().find(|r| r.allow)) {
            PortStatus::Allowed { ours: r.ours }
        } else {
            PortStatus::NotAllowed
        }
    }

    pub fn has_ours(&self) -> bool {
        self.rules.iter().any(|r| r.ours)
    }

    pub fn our_ports(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .rules
            .iter()
            .filter(|r| r.ours)
            .flat_map(|r| match &r.ports {
                None => vec!["any".to_string()],
                Some(p) => p.iter().map(|&(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect(),
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

pub fn exe_path() -> PathBuf {
    let p = std::env::current_exe().unwrap_or_default();
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or(p)
}

/// Reads the enabled inbound rules that apply to this program (no administrator rights needed).
pub fn check(exe: &Path) -> Result<Report, String> {
    let script = format!(
        r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
$rules = Get-NetFirewallApplicationFilter -Program {exe} -ErrorAction SilentlyContinue |
    Get-NetFirewallRule |
    Where-Object {{ $_.Direction -eq 'Inbound' -and $_.Enabled -eq 'True' }}
foreach ($r in $rules) {{
    $pf = $r | Get-NetFirewallPortFilter
    if ($pf.Protocol -ne 'TCP' -and $pf.Protocol -ne 'Any') {{ continue }}
    Write-Output ("RULE|{{0}}|{{1}}|{{2}}" -f $r.Action, ($pf.LocalPort -join ','), $r.Group)
}}
Write-Output "DONE"
"#,
        exe = ps_quote(&exe.display().to_string())
    );
    let out = powershell(&script).output().map_err(|e| format!("Could not start PowerShell: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !stdout.contains("DONE") {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(first_line(&err).unwrap_or("PowerShell did not respond").to_string());
    }

    let rules = stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("RULE|"))
        .filter_map(|l| {
            let mut f = l.splitn(3, '|');
            let action = f.next()?;
            let ports = f.next()?;
            let group = f.next().unwrap_or("");
            Some(Rule { allow: action.eq_ignore_ascii_case("Allow"), ports: parse_ports(ports), ours: group == GROUP })
        })
        .collect();
    Ok(Report { rules })
}

/// Allows the port for this program, only for devices on the local subnet, on any network profile.
/// Also deletes block rules that Windows may have created for this program.
pub fn allow(exe: &Path, port: u16) -> Result<(), String> {
    let script = format!(
        r#"
$exe = {exe}
$group = {group}
Get-NetFirewallApplicationFilter -Program $exe -ErrorAction SilentlyContinue |
    Get-NetFirewallRule |
    Where-Object {{ $_.Direction -eq 'Inbound' -and $_.Action -eq 'Block' }} |
    Remove-NetFirewallRule
Get-NetFirewallRule -Group $group -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule -DisplayName "Folder Server (port {port})" -Group $group `
    -Description 'Created by Folder Server. Allows access to the shared files from devices on the local network only.' `
    -Direction Inbound -Action Allow -Protocol TCP -LocalPort {port} `
    -Program $exe -RemoteAddress LocalSubnet -Profile Any | Out-Null
"#,
        exe = ps_quote(&exe.display().to_string()),
        group = ps_quote(GROUP),
    );
    run_elevated(&script)
}

/// Removes the rules created by this program.
pub fn remove() -> Result<(), String> {
    let script =
        format!("Get-NetFirewallRule -Group {} -ErrorAction SilentlyContinue | Remove-NetFirewallRule", ps_quote(GROUP));
    run_elevated(&script)
}

fn run_elevated(script: &str) -> Result<(), String> {
    let err_file = std::env::temp_dir().join(format!("folder-server-firewall-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&err_file);

    let inner = format!(
        "$ErrorActionPreference = 'Stop'\ntry {{\n{script}\nexit 0\n}} catch {{\n\
         Set-Content -LiteralPath {} -Value $_.Exception.Message -Encoding UTF8\nexit 1\n}}",
        ps_quote(&err_file.display().to_string())
    );
    // The outer (unprivileged) PowerShell requests elevation and waits for the inner one to finish.
    let outer = format!(
        "try {{ $p = Start-Process -FilePath powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
         -ArgumentList '-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}'; \
         exit $p.ExitCode }} catch {{ exit {ERROR_CANCELLED} }}",
        encode(&inner)
    );

    let status = powershell(&outer).status().map_err(|e| format!("Could not start PowerShell: {e}"))?;
    let detail = std::fs::read_to_string(&err_file).ok();
    let _ = std::fs::remove_file(&err_file);

    match status.code() {
        Some(0) => Ok(()),
        Some(ERROR_CANCELLED) => Err("The administrator request was cancelled. Nothing was changed.".into()),
        code => {
            let detail = detail
                .as_deref()
                .map(|d| d.trim_start_matches('\u{feff}').trim().to_string())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| format!("exit code {}", code.unwrap_or(-1)));
            Err(format!("Windows refused the change: {detail}"))
        }
    }
}

fn powershell(script: &str) -> Command {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(encode(script));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW);
    cmd
}

/// `-EncodedCommand` expects the script as base64 of UTF-16LE.
fn encode(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

/// "Any" -> None; "80,8000-8010" -> [(80, 80), (8000, 8010)].
fn parse_ports(s: &str) -> Option<Vec<(u16, u16)>> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("Any") {
        return None;
    }
    Some(
        s.split(',')
            .filter_map(|p| {
                let p = p.trim();
                match p.split_once('-') {
                    Some((a, b)) => Some((a.trim().parse().ok()?, b.trim().parse().ok()?)),
                    None => p.parse().ok().map(|n| (n, n)),
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports() {
        assert!(parse_ports("Any").is_none());
        assert_eq!(parse_ports("80,8000-8010").unwrap(), vec![(80, 80), (8000, 8010)]);
        let rule = |allow, ports: &str, ours| Rule { allow, ports: parse_ports(ports), ours };
        let r = Report { rules: vec![rule(true, "8000", true), rule(false, "Any", false)] };
        assert!(matches!(r.status(8000), PortStatus::Blocked));
        let r = Report { rules: vec![rule(true, "8000", true)] };
        assert!(matches!(r.status(8000), PortStatus::Allowed { ours: true }));
        assert!(matches!(r.status(8080), PortStatus::NotAllowed));
    }

    #[test]
    #[cfg(windows)]
    fn check_runs_without_admin() {
        check(&exe_path()).expect("check");
        // A path that does not exist has no rules.
        let none = check(Path::new(r"C:\does\not\exist\program.exe")).expect("check");
        assert!(none.rules.is_empty());
    }
}
