//! `aflos-integration.toml`: what an integration is, who made it, what it
//! asks for, and its program for each platform (SPEC-integrations T1, I3).
//!
//! ```toml
//! id = "org.example.chat"
//! name = "Example Chat"
//! version = "1.2.0"
//! publisher = "Example Ltd"
//! protocol = 1
//! permissions = ["microphone", "notifications"]
//!
//! [platforms.linux-x86_64]
//! asset = "example-chat-linux-x86_64.zip"
//! sha256 = "…"
//! program = "example-chat"
//!
//! [platforms.windows-x86_64]
//! asset = "example-chat-windows-x86_64.zip"
//! sha256 = "…"
//! program = "example-chat.exe"
//! ```
//!
//! A release carries this file and each platform's zip. The zip holds the
//! program (at `program`, relative to the zip's root) and anything it needs;
//! a zip installed by hand also carries the manifest at its root.

use crate::{Permission, check_version};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The file's name, in a release and in a zip.
pub const FILE: &str = "aflos-integration.toml";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Reverse-DNS, unique: `org.example.chat`.
    pub id: String,
    pub name: String,
    pub version: String,
    /// Who made it, as they say; shown with the GitHub owner it came from.
    #[serde(default)]
    pub publisher: String,
    /// The protocol version it speaks.
    pub protocol: u32,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// By platform name ([`platform`]).
    #[serde(default)]
    pub platforms: BTreeMap<String, Platform>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Platform {
    /// The release asset (a zip) with the program.
    pub asset: String,
    /// That asset's SHA-256, lower-case hex.
    pub sha256: String,
    /// The program inside the zip, relative to its root.
    pub program: String,
}

/// This computer's platform name: `linux-x86_64`, `windows-x86_64`, …
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

impl Manifest {
    /// Parses and checks a manifest: a sensible id, a program path that stays
    /// inside its folder, a protocol this Aflos speaks.
    pub fn parse(text: &str) -> Result<Self, String> {
        let m: Manifest =
            toml::from_str(text).map_err(|e| format!("its {FILE} can't be read: {e}"))?;
        let id_ok = !m.id.is_empty()
            && m.id.len() <= 100
            && m.id.contains('.')
            && m.id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            && !m.id.starts_with('.')
            && !m.id.contains("..");
        if !id_ok {
            return Err(format!(
                "its id {:?} isn't a reverse-DNS name like org.example.chat",
                m.id
            ));
        }
        if m.name.trim().is_empty() {
            return Err("it has no name".into());
        }
        for (name, p) in &m.platforms {
            if !safe_relative(&p.program) {
                return Err(format!(
                    "its {name} program path {:?} leaves its folder",
                    p.program
                ));
            }
            if p.sha256.len() != 64 || !p.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("its {name} checksum isn't a SHA-256"));
            }
        }
        check_version(m.protocol).map_err(|e| format!("{} {}", m.name, e))?;
        Ok(m)
    }

    /// Its entry for this computer, or why there's none.
    pub fn for_here(&self) -> Result<&Platform, String> {
        let here = platform();
        self.platforms.get(&here).ok_or_else(|| {
            let has: Vec<&str> = self.platforms.keys().map(String::as_str).collect();
            format!(
                "{} has no version for this computer ({here}); it's made for {}",
                self.name,
                has.join(", ")
            )
        })
    }
}

/// A relative path with no `..`, no root, no drive.
pub fn safe_relative(path: &str) -> bool {
    let p = std::path::Path::new(path);
    !path.is_empty()
        && !path.contains('\\')
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(extra: &str) -> String {
        format!(
            r#"
id = "org.example.chat"
name = "Example Chat"
version = "1.2.0"
publisher = "Example Ltd"
protocol = 1
permissions = ["microphone", "notifications"]
{extra}
[platforms.linux-x86_64]
asset = "chat-linux.zip"
sha256 = "{}"
program = "bin/chat"
"#,
            "a".repeat(64)
        )
    }

    #[test]
    fn a_good_one_parses() {
        let m = Manifest::parse(&manifest("")).unwrap();
        assert_eq!(
            m.permissions,
            [Permission::Microphone, Permission::Notifications]
        );
        assert_eq!(m.platforms["linux-x86_64"].program, "bin/chat");
    }

    #[test]
    fn bad_ones_say_why() {
        let bad = |text: String, why: &str| {
            let err = Manifest::parse(&text).unwrap_err();
            assert!(err.contains(why), "{err}");
        };
        bad(
            manifest("").replace("protocol = 1", "protocol = 99"),
            "needs a newer Aflos",
        );
        bad(
            manifest("").replace("org.example.chat", "../evil"),
            "isn't a reverse-DNS name",
        );
        bad(
            manifest("").replace("bin/chat", "../../.bashrc"),
            "leaves its folder",
        );
        bad(
            manifest("").replace("bin/chat", "/usr/bin/sh"),
            "leaves its folder",
        );
        bad(
            manifest("").replace(&"a".repeat(64), "nope"),
            "isn't a SHA-256",
        );
        bad("not = [toml".into(), "can't be read");
    }

    #[test]
    fn a_missing_platform_names_what_it_has() {
        let mut m = Manifest::parse(&manifest("")).unwrap();
        m.platforms = BTreeMap::from([(
            "plan9-mips".to_string(),
            m.platforms["linux-x86_64"].clone(),
        )]);
        let err = m.for_here().unwrap_err();
        assert!(
            err.contains("no version for this computer") && err.contains("plan9-mips"),
            "{err}"
        );
    }
}
