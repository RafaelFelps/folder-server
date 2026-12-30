//! Finds out whether a Linux firewall may be blocking the port.
//!
//! Only reads what a normal user can: the rules of ufw need root, so with ufw the answer is
//! just that it is active.

use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Neither ufw nor firewalld is running.
    Inactive,
    Allowed,
    /// Running, and the port is blocked or its state is unknown. `command` allows the port.
    Active { name: &'static str, command: String },
}

pub fn check(port: u16) -> Status {
    let ufw = std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default();
    if ufw_enabled(&ufw) {
        return Status::Active { name: "ufw", command: format!("sudo ufw allow {port}/tcp") };
    }
    firewalld(port)
}

fn ufw_enabled(conf: &str) -> bool {
    conf.lines()
        .filter_map(|l| l.trim().strip_prefix("ENABLED="))
        .next_back()
        .is_some_and(|v| v.trim_matches(['"', '\'', ' ']).eq_ignore_ascii_case("yes"))
}

fn firewalld(port: u16) -> Status {
    let query = Command::new("firewall-cmd")
        .arg(format!("--query-port={port}/tcp"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    const NOT_RUNNING: i32 = 252;
    match query.map(|s| s.code()) {
        Err(_) | Ok(Some(NOT_RUNNING)) => Status::Inactive,
        Ok(Some(0)) => Status::Allowed,
        // Without --permanent the port closes again when the firewall or the computer restarts.
        Ok(_) => Status::Active { name: "firewalld", command: format!("sudo firewall-cmd --add-port={port}/tcp") },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ufw_conf() {
        assert!(ufw_enabled("# comment\nENABLED=yes\nLOGLEVEL=low\n"));
        assert!(!ufw_enabled("# ENABLED=yes\nENABLED=no\n"));
        assert!(!ufw_enabled(""));
    }
}
