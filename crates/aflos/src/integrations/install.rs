//! Installing an integration (PLAN-integrations Task 11, spec T1): from a
//! GitHub repository or release link, or from a zip. Nothing runs until the
//! person has said yes to what it is ([`Prepared`] waits for that).

use super::Entry;
use aflos_integration::manifest::{self, Manifest};
use aflos_integration::signing;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most a download or a zip's contents may be.
const MAX_BYTES: u64 = 300 * 1024 * 1024;

/// An integration fetched and checked, waiting for the person's yes.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    pub manifest: Manifest,
    /// The manifest file's exact text, and its signature if it has one
    /// (kept as they came, so the signature still checks once installed).
    pub manifest_text: String,
    pub signature: Option<String>,
    /// Signed with Aflos's key (spec T6).
    pub official: bool,
    pub from: Source,
    /// This platform's zip.
    pub zip: Arc<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Source {
    /// A GitHub release: owner, repository, tag.
    GitHub {
        owner: String,
        repo: String,
        tag: String,
    },
    /// A zip chosen on this computer.
    Zip(PathBuf),
}

impl Source {
    /// Where it came from, for the consent screen.
    pub fn describe(&self) -> String {
        match self {
            Source::GitHub { owner, repo, tag } => {
                format!("github.com/{owner}/{repo}, release {tag}")
            }
            Source::Zip(path) => format!("the file {}", path.display()),
        }
    }
}

/// `https://github.com/<owner>/<repo>[/releases[/tag/<tag>]]` (or without
/// `https://`): owner, repository, and a tag if one is named.
pub(crate) fn parse_github(link: &str) -> Option<(String, String, Option<String>)> {
    let rest = link.trim().trim_end_matches('/');
    let rest = rest
        .strip_prefix("https://")
        .or_else(|| rest.strip_prefix("http://"))
        .unwrap_or(rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let mut parts = rest.strip_prefix("github.com/")?.split('/');
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let (owner, repo) = (parts.next()?, parts.next()?.trim_end_matches(".git"));
    if !ok(owner) || !ok(repo) {
        return None;
    }
    let tag = match (parts.next(), parts.next(), parts.next()) {
        (None, ..) | (Some("releases"), None, _) | (Some("releases"), Some("latest"), None) => None,
        (Some("releases"), Some("tag"), Some(tag)) if parts.next().is_none() => {
            Some(tag.to_owned())
        }
        _ => return None,
    };
    Some((owner.to_owned(), repo.to_owned(), tag))
}

#[derive(serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    assets: Vec<GhAsset>,
}

#[derive(serde::Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("aflos/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

async fn get(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("couldn't reach GitHub: {e}"))?;
    let response =
        response
            .error_for_status()
            .map_err(|e| match e.status().map(|s| s.as_u16()) {
                Some(404) => "GitHub has no such release (check the link)".to_string(),
                Some(403 | 429) => "GitHub asked to slow down; try again in a while".to_string(),
                _ => e.to_string(),
            })?;
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("the download is too big".into());
    }
    Ok(bytes.to_vec())
}

/// Fetches a GitHub release's manifest and this platform's zip, and checks
/// the zip against its checksum.
pub(crate) async fn from_github(link: String) -> Result<Prepared, String> {
    let (owner, repo, tag) = parse_github(&link)
        .ok_or("that isn't a GitHub repository or release link (github.com/owner/repo)")?;
    let client = client()?;
    let api = match &tag {
        Some(tag) => format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}"),
        None => format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"),
    };
    let release: GhRelease =
        serde_json::from_slice(&get(&client, &api).await?).map_err(|e| e.to_string())?;
    let asset = |name: &str| release.assets.iter().find(|a| a.name == name);
    let file = asset(manifest::FILE).ok_or_else(|| {
        format!(
            "that release has no {}, so it isn't an Aflos integration",
            manifest::FILE
        )
    })?;
    let text = String::from_utf8(get(&client, &file.browser_download_url).await?)
        .map_err(|_| "its manifest isn't text")?;
    let manifest = Manifest::parse(&text)?;
    let signature = match asset(signing::FILE) {
        Some(sig) => Some(
            String::from_utf8_lossy(&get(&client, &sig.browser_download_url).await?).into_owned(),
        ),
        None => None,
    };
    let official = official(&text, signature.as_deref())?;
    let here = manifest.for_here()?.clone();
    let zip = asset(&here.asset).ok_or_else(|| {
        format!(
            "the release is missing {}, which its manifest names",
            here.asset
        )
    })?;
    if zip.size > MAX_BYTES {
        return Err("the download is too big".into());
    }
    let bytes = get(&client, &zip.browser_download_url).await?;
    verify(&bytes, &here.sha256)?;
    Ok(Prepared {
        manifest,
        manifest_text: text,
        signature,
        official,
        from: Source::GitHub {
            owner,
            repo,
            tag: release.tag_name,
        },
        zip: Arc::new(bytes),
    })
}

/// Reads a zip chosen on this computer: its manifest from inside it. (No
/// checksum to check: the person picked the file.)
pub(crate) fn from_zip(path: PathBuf) -> Result<Prepared, String> {
    let meta = std::fs::metadata(&path).map_err(|e| format!("couldn't read it: {e}"))?;
    if meta.len() > MAX_BYTES {
        return Err("that file is too big".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("couldn't read it: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|_| "that isn't a zip")?;
    let mut text = String::new();
    archive
        .by_name(manifest::FILE)
        .map_err(|_| {
            format!(
                "that zip has no {} at its top, so it isn't an Aflos integration",
                manifest::FILE
            )
        })?
        .take(64 * 1024)
        .read_to_string(&mut text)
        .map_err(|_| "its manifest isn't text")?;
    let manifest = Manifest::parse(&text)?;
    let here = manifest.for_here()?;
    if archive.by_name(&here.program).is_err() {
        return Err(format!(
            "the zip doesn't have its program ({})",
            here.program
        ));
    }
    let mut signature = None;
    if let Ok(sig) = archive.by_name(signing::FILE) {
        let mut s = String::new();
        sig.take(1024)
            .read_to_string(&mut s)
            .map_err(|_| "its signature isn't text")?;
        signature = Some(s);
    }
    let official = official(&text, signature.as_deref())?;
    Ok(Prepared {
        manifest,
        manifest_text: text,
        signature,
        official,
        from: Source::Zip(path),
        zip: Arc::new(bytes),
    })
}

/// Aflos's public key for official integrations (spec T6). The private
/// half stays offline with the maintainer.
pub(crate) const OFFICIAL_KEY: &str =
    "7490158b465337a4d49c64dcae5f85cb804ec0bfb909cc85e11d907e39863203";

/// Official integrations Aflos lists in Settings → Integrations: name and
/// GitHub link. None yet (hidden while empty).
pub(crate) const OFFICIAL: &[(&str, &str)] = &[];

/// Whether a manifest is official: no signature, no; Aflos's, yes; any
/// other signature, refused (it was tampered with, or isn't Aflos's).
pub(crate) fn official(manifest_text: &str, signature: Option<&str>) -> Result<bool, String> {
    official_with(OFFICIAL_KEY, manifest_text, signature)
}

fn official_with(key: &str, manifest_text: &str, signature: Option<&str>) -> Result<bool, String> {
    match signature {
        None => Ok(false),
        Some(sig) if signing::verify(manifest_text, sig, key) => Ok(true),
        Some(_) => Err(
            "it says it's an official Aflos integration, but its signature doesn't match; refused"
                .into(),
        ),
    }
}

/// Whether an installed integration is official (its files, as installed).
pub(crate) fn installed_official(dir: &Path) -> bool {
    let text = std::fs::read_to_string(dir.join(manifest::FILE)).unwrap_or_default();
    let sig = std::fs::read_to_string(dir.join(signing::FILE)).ok();
    official(&text, sig.as_deref()).unwrap_or(false)
}

/// The file beside an installed integration naming its GitHub repository.
pub(crate) const SOURCE: &str = "source";

/// The GitHub repository an installed integration came from, as a link.
pub(crate) fn source_of(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(SOURCE)).ok()?;
    let (owner, repo) = text.trim().split_once('/')?;
    parse_github(&format!("github.com/{owner}/{repo}"))?;
    Some(format!("https://github.com/{owner}/{repo}"))
}

/// The manifest of a repository's latest release (to compare versions).
pub(crate) async fn latest(link: String) -> Result<Manifest, String> {
    let (owner, repo, _) = parse_github(&link).ok_or("not a GitHub link")?;
    let client = client()?;
    let api = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
    let release: GhRelease =
        serde_json::from_slice(&get(&client, &api).await?).map_err(|e| e.to_string())?;
    let file = release
        .assets
        .iter()
        .find(|a| a.name == manifest::FILE)
        .ok_or_else(|| format!("its latest release has no {}", manifest::FILE))?;
    let text = String::from_utf8(get(&client, &file.browser_download_url).await?)
        .map_err(|_| "its manifest isn't text")?;
    Manifest::parse(&text)
}

/// Whether version `b` is newer than `a` (dotted numbers; a leading `v`
/// and anything after `-` or `+` are ignored).
pub(crate) fn is_newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        let core = v.trim().trim_start_matches('v');
        let core = core.split(['-', '+']).next().unwrap_or_default();
        core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return y > x;
        }
    }
    false
}

/// Whether an update asks for something the installed copy wasn't granted
/// (spec T4: then the person is asked again).
pub(crate) fn asks_more(installed: &Manifest, update: &Manifest) -> bool {
    update
        .permissions
        .iter()
        .any(|p| !installed.permissions.contains(p))
}

/// The download is what its manifest says it is.
pub(crate) fn verify(bytes: &[u8], sha256: &str) -> Result<(), String> {
    if sha256_hex(bytes) == sha256.to_ascii_lowercase() {
        Ok(())
    } else {
        Err("the download didn't match its checksum; nothing was installed".into())
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Puts it in place under `root` (`<root>/<id>/program/`, its manifest
/// beside it), replacing an older copy's program but keeping its data, and
/// returns its entry.
pub(crate) fn install(prepared: &Prepared, root: &Path) -> Result<Entry, String> {
    let m = &prepared.manifest;
    let here = m.for_here()?;
    let dir = root.join(&m.id);
    let program_dir = dir.join("program");
    let staging = dir.join("program.new");
    let _ = std::fs::remove_dir_all(&staging);
    unzip(&prepared.zip, &staging)?;
    let program = staging.join(&here.program);
    if !program.is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!(
            "the zip doesn't have its program ({})",
            here.program
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755));
    }
    let _ = std::fs::remove_dir_all(&program_dir);
    std::fs::rename(&staging, &program_dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(manifest::FILE), &prepared.manifest_text).map_err(|e| e.to_string())?;
    match &prepared.signature {
        Some(sig) => std::fs::write(dir.join(signing::FILE), sig).map_err(|e| e.to_string())?,
        None => drop(std::fs::remove_file(dir.join(signing::FILE))),
    }
    // Where it came from, to check for its updates; a zip has nowhere.
    match &prepared.from {
        Source::GitHub { owner, repo, .. } => {
            std::fs::write(dir.join(SOURCE), format!("{owner}/{repo}"))
                .map_err(|e| e.to_string())?;
        }
        Source::Zip(_) => drop(std::fs::remove_file(dir.join(SOURCE))),
    }
    Ok(Entry {
        id: m.id.clone(),
        program: program_dir.join(&here.program),
        args: Vec::new(),
        off: false,
    })
}

/// Unzips into `dest`, refusing anything that would land outside it and
/// stopping past [`MAX_BYTES`].
fn unzip(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "that isn't a zip")?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = file.enclosed_name() else {
            let name = file.name().map(|n| n.into_owned()).unwrap_or_default();
            return Err(format!(
                "the zip has a file that would land outside its folder ({name})"
            ));
        };
        let out = dest.join(name);
        if file.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut data = Vec::new();
        (&mut file)
            .take(MAX_BYTES - total + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if total > MAX_BYTES {
            return Err("the zip unpacks to more than it should".into());
        }
        std::fs::write(&out, data).map_err(|e| e.to_string())?;
        // Programs keep their runnable bit from the zip (and nothing more:
        // no setuid, no world-writable).
        #[cfg(unix)]
        if file.unix_mode().is_some_and(|m| m & 0o111 != 0) {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            out.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(data).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    fn manifest_for_here(sha: &str) -> String {
        let here = manifest::platform();
        format!(
            "id = \"org.example.echo\"\nname = \"Echo\"\nversion = \"1.0.0\"\nprotocol = 1\n\n[platforms.{here}]\nasset = \"echo.zip\"\nsha256 = \"{sha}\"\nprogram = \"bin/echo\"\n"
        )
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aflos-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The guide's Python template (docs/integrations), zipped as its
    /// build_zip.py does, installs and comes out runnable.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn the_python_template_installs() {
        use std::os::unix::fs::PermissionsExt;
        let root =
            env!("CARGO_MANIFEST_DIR").to_string() + "/../../docs/integrations/template/python/";
        let read = |f: &str| std::fs::read(root.clone() + f).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        out.start_file(manifest::FILE, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&read(manifest::FILE)).unwrap();
        out.start_file(
            "echo.py",
            zip::write::SimpleFileOptions::default().unix_permissions(0o755),
        )
        .unwrap();
        out.write_all(&read("echo.py")).unwrap();
        let dir = temp("template");
        let path = dir.join("echo-linux-x86_64.zip");
        std::fs::write(&path, out.finish().unwrap().into_inner()).unwrap();
        let prepared = from_zip(path).unwrap();
        assert!(!prepared.official);
        let entry = install(&prepared, &dir.join("integrations")).unwrap();
        assert!(entry.program.ends_with("echo.py"));
        let mode = std::fs::metadata(&entry.program)
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "runnable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_links() {
        let own = |o: &str, r: &str, t: Option<&str>| {
            Some((o.to_string(), r.to_string(), t.map(str::to_string)))
        };
        assert_eq!(
            parse_github("https://github.com/ann/echo"),
            own("ann", "echo", None)
        );
        assert_eq!(
            parse_github("github.com/ann/echo.git/"),
            own("ann", "echo", None)
        );
        assert_eq!(
            parse_github("https://github.com/ann/echo/releases"),
            own("ann", "echo", None)
        );
        assert_eq!(
            parse_github("https://github.com/ann/echo/releases/latest"),
            own("ann", "echo", None)
        );
        assert_eq!(
            parse_github("https://github.com/ann/echo/releases/tag/v1.2"),
            own("ann", "echo", Some("v1.2"))
        );
        assert_eq!(parse_github("https://gitlab.com/ann/echo"), None);
        assert_eq!(parse_github("https://github.com/ann"), None);
        assert_eq!(
            parse_github("https://github.com/ann/echo/blob/main/x"),
            None
        );
        assert_eq!(parse_github("https://github.com/a?b/echo"), None);
    }

    #[test]
    fn a_zip_installs_and_keeps_its_data_across_an_update() {
        let dir = temp("zip");
        let zip = zip_of(&[
            (
                manifest::FILE,
                manifest_for_here(&"a".repeat(64)).as_bytes(),
            ),
            ("bin/echo", b"#!/bin/sh\n"),
        ]);
        let path = dir.join("echo.zip");
        std::fs::write(&path, &zip).unwrap();
        let prepared = from_zip(path.clone()).unwrap();
        assert_eq!(prepared.manifest.name, "Echo");
        let root = dir.join("integrations");
        let entry = install(&prepared, &root).unwrap();
        assert_eq!(entry.id, "org.example.echo");
        assert_eq!(
            entry.program,
            root.join("org.example.echo/program/bin/echo")
        );
        assert!(entry.program.is_file());
        assert!(root.join("org.example.echo").join(manifest::FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&entry.program)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o111,
                0o111
            );
        }
        // Its data survives installing again (an update).
        std::fs::create_dir_all(root.join("org.example.echo/data")).unwrap();
        std::fs::write(root.join("org.example.echo/data/kept"), b"1").unwrap();
        install(&prepared, &root).unwrap();
        assert!(root.join("org.example.echo/data/kept").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_zips_are_refused_with_a_reason() {
        let dir = temp("bad");
        let write = |name: &str, bytes: Vec<u8>| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let err = |p| from_zip(p).unwrap_err();
        assert!(err(write("a.zip", b"not a zip".to_vec())).contains("isn't a zip"));
        assert!(
            err(write("b.zip", zip_of(&[("readme.txt", b"hi")])))
                .contains("isn't an Aflos integration")
        );
        let no_program = zip_of(&[(
            manifest::FILE,
            manifest_for_here(&"a".repeat(64)).as_bytes(),
        )]);
        assert!(err(write("c.zip", no_program)).contains("doesn't have its program"));
        let other = manifest_for_here(&"a".repeat(64)).replace(&manifest::platform(), "plan9-mips");
        let elsewhere = zip_of(&[(manifest::FILE, other.as_bytes()), ("bin/echo", b"x")]);
        assert!(err(write("d.zip", elsewhere)).contains("no version for this computer"));
        let newer = manifest_for_here(&"a".repeat(64)).replace("protocol = 1", "protocol = 9");
        let future = zip_of(&[(manifest::FILE, newer.as_bytes()), ("bin/echo", b"x")]);
        assert!(err(write("e.zip", future)).contains("needs a newer Aflos"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_lands_outside_its_folder() {
        let dir = temp("slip");
        let evil = zip_of(&[("../../escaped", b"x")]);
        let err = unzip(&evil, &dir.join("out")).unwrap_err();
        assert!(err.contains("outside its folder"), "{err}");
        assert!(!dir.join("escaped").exists() && !dir.parent().unwrap().join("escaped").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("1.2.0", "1.10.0"));
        assert!(is_newer("v1.2", "1.2.1"));
        assert!(!is_newer("1.2.0", "1.2"));
        assert!(!is_newer("2.0.0", "1.9.9"));
        assert!(is_newer("1.0.0-beta", "1.0.1"));
        assert!(!is_newer("1.0.0", "1.0.0+build"));
    }

    #[test]
    fn an_update_asking_for_more_asks_again() {
        use aflos_integration::Permission::*;
        let text = manifest_for_here(&"a".repeat(64));
        let mut old = Manifest::parse(&text).unwrap();
        old.permissions = vec![Microphone];
        let mut new = old.clone();
        assert!(!asks_more(&old, &new), "the same: no question");
        new.permissions = vec![];
        assert!(!asks_more(&old, &new), "less: no question");
        new.permissions = vec![Microphone, Camera];
        assert!(asks_more(&old, &new), "the camera too: ask");
    }

    #[test]
    fn it_remembers_where_it_came_from() {
        let dir = temp("source");
        let zip = zip_of(&[
            (
                manifest::FILE,
                manifest_for_here(&"a".repeat(64)).as_bytes(),
            ),
            ("bin/echo", b"x"),
        ]);
        let text = manifest_for_here(&"a".repeat(64));
        let mut prepared = Prepared {
            manifest: Manifest::parse(&text).unwrap(),
            manifest_text: text,
            signature: None,
            official: false,
            from: Source::GitHub {
                owner: "ann".into(),
                repo: "echo".into(),
                tag: "v1".into(),
            },
            zip: Arc::new(zip),
        };
        let root = dir.join("integrations");
        install(&prepared, &root).unwrap();
        let installed = root.join("org.example.echo");
        assert_eq!(
            source_of(&installed).as_deref(),
            Some("https://github.com/ann/echo")
        );
        // Installed again from a zip: no longer tied to the repository.
        prepared.from = Source::Zip(dir.join("echo.zip"));
        install(&prepared, &root).unwrap();
        assert_eq!(source_of(&installed), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn official_means_signed_by_aflos_and_a_bad_signature_is_refused() {
        let secret = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
        let key = signing::public_of(secret).unwrap();
        let text = manifest_for_here(&"a".repeat(64));
        let sig = signing::sign(&text, secret).unwrap();
        assert_eq!(
            official_with(&key, &text, None),
            Ok(false),
            "unsigned: a community one"
        );
        assert_eq!(official_with(&key, &text, Some(&sig)), Ok(true));
        let tampered = text.replace("Echo", "Evil");
        let err = official_with(&key, &tampered, Some(&sig)).unwrap_err();
        assert!(err.contains("signature doesn't match"), "{err}");
        // Someone else's signature is refused too, not taken as unsigned.
        assert!(official_with(OFFICIAL_KEY, &text, Some(&sig)).is_err());
        // A zip carrying a bad signature is refused before anything installs.
        let dir = temp("signed");
        let zip = zip_of(&[
            (manifest::FILE, tampered.as_bytes()),
            (signing::FILE, sig.as_bytes()),
            ("bin/echo", b"x"),
        ]);
        let path = dir.join("evil.zip");
        std::fs::write(&path, zip).unwrap();
        assert!(
            from_zip(path)
                .unwrap_err()
                .contains("signature doesn't match")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn runnable_files_stay_runnable_and_nothing_more() {
        use std::os::unix::fs::PermissionsExt;
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let run = zip::write::SimpleFileOptions::default().unix_permissions(0o4777);
        out.start_file("bin/helper", run).unwrap();
        out.write_all(b"x").unwrap();
        let plain = zip::write::SimpleFileOptions::default().unix_permissions(0o644);
        out.start_file("data.txt", plain).unwrap();
        out.write_all(b"x").unwrap();
        let bytes = out.finish().unwrap().into_inner();
        let dir = temp("modes");
        unzip(&bytes, &dir).unwrap();
        let mode = |p: &str| std::fs::metadata(dir.join(p)).unwrap().permissions().mode() & 0o7777;
        assert_eq!(
            mode("bin/helper"),
            0o755,
            "runnable, but not setuid or world-writable"
        );
        assert_eq!(mode("data.txt") & 0o111, 0, "not made runnable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksums() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_hex(b"abc"), abc);
        assert_eq!(verify(b"abc", &abc.to_uppercase()), Ok(()));
        let err = verify(b"abd", abc).unwrap_err();
        assert!(err.contains("didn't match its checksum"), "{err}");
    }
}
