//! `westmarch update`: replace this program by a newer release from GitHub.
//!
//! The operator starts it in the terminal, never Discord: a service should not
//! be able to change its own program. The running bot only mentions new
//! versions, if that is switched on (`discord/updates.rs`).
//!
//! NOTE: The checksum protects against damaged downloads. It comes from the
//! same release, so everything depends on the GitHub account of the project,
//! just as when somebody downloads the package by hand.
use crate::{
    cli::UpdateArgs,
    credentials, data_cli,
    download::{fetch, is_https_host},
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use flate2::read::DeflateDecoder;
use reqwest::Url;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env::consts::{ARCH, EXE_SUFFIX, OS},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use westmarch_core::{config::Paths, ORIGINAL, VERSION};

const RELEASES: &str =
    "https://api.github.com/repos/Shining-Moon-54/DnD-Westmarch-Like-Bot/releases?per_page=20";
const HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_LIST_BYTES: usize = 4 * 1024 * 1024;
const MAX_PACKAGE_BYTES: usize = 100 * 1024 * 1024;
const MAX_PROGRAM_BYTES: usize = 300 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

pub async fn run(paths: &Paths, args: UpdateArgs) -> Result<()> {
    let program = std::env::current_exe()?.canonicalize()?;
    if args.undo {
        return undo(&program);
    }
    let Some(version) = newer_version().await? else {
        println!("Up to date / Aktuell: {VERSION}");
        return Ok(());
    };
    println!("Installed / Installiert: {VERSION}\nAvailable / Verfügbar: {version}");
    println!("{}", notes(&version));
    if args.check || !(args.yes || is_confirmed()?) {
        return Ok(());
    }
    let package = download(&version).await?;
    let paths = paths.clone();
    // Asks for the passphrase if the data is on a server.
    tokio::task::spawn_blocking(move || {
        // NOTE: A newer version may change the data so that this one can no
        // longer read it.
        data_cli::back_up(&paths)?;
        install(&program, &unpack(&package)?, &version)
    })
    .await??;
    println!("Updated. Start the bot again; 'westmarch update --undo' goes back. / Aktualisiert. Den Bot wieder starten; „westmarch update --undo“ macht es rückgängig.");
    Ok(())
}

fn is_confirmed() -> Result<bool> {
    let answer = credentials::prompt("Install now? / Jetzt installieren? [y/j/N]: ")?;
    Ok(matches!(
        answer.trim().to_lowercase().as_str(),
        "y" | "yes" | "j" | "ja"
    ))
}

/// Page with the changes of a version.
pub fn notes(version: &Version) -> String {
    format!("{ORIGINAL}/releases/tag/v{version}")
}

/// The newest release with a package for this computer, if it is newer.
pub async fn newer_version() -> Result<Option<Version>> {
    let is_list = |url: &Url| is_https_host(url, &["api.github.com"]);
    let list = fetch(Url::parse(RELEASES)?, is_list, MAX_LIST_BYTES).await?;
    let releases: Vec<Release> =
        serde_json::from_slice(&list).map_err(|_| anyhow!("Unexpected answer from GitHub"))?;
    Ok(choose(&releases, &Version::parse(VERSION)?, &platform()))
}

fn platform() -> String {
    format!("{OS}-{ARCH}")
}

fn package_name(version: &Version, platform: &str) -> String {
    format!("westmarch-{version}-{platform}.zip")
}

/// NOTE: Test versions are offered only to those who already use one.
fn choose(releases: &[Release], current: &Version, platform: &str) -> Option<Version> {
    let version = |release: &Release| {
        let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
        let is_test = release.prerelease || !version.pre.is_empty();
        let package = package_name(&version, platform);
        let has_package = release.assets.iter().any(|asset| asset.name == package);
        let is_offered = !release.draft && (!is_test || !current.pre.is_empty());
        (is_offered && has_package).then_some(version)
    };
    let newest = releases.iter().filter_map(version).max()?;
    (newest > *current).then_some(newest)
}

/// The package, after comparing its checksum.
async fn download(version: &Version) -> Result<Vec<u8>> {
    let is_github = |url: &Url| is_https_host(url, &HOSTS);
    let name = package_name(version, &platform());
    let address = format!("{ORIGINAL}/releases/download/v{version}/{name}");
    let checksum = fetch(Url::parse(&format!("{address}.sha256"))?, is_github, 1000).await?;
    let package = fetch(Url::parse(&address)?, is_github, MAX_PACKAGE_BYTES).await?;
    verify(&package, &checksum)?;
    Ok(package)
}

/// `checksum` is the content of the `.sha256` file.
fn verify(package: &[u8], checksum: &[u8]) -> Result<()> {
    let checksum = String::from_utf8_lossy(checksum);
    let expected = checksum.split_whitespace().next().unwrap_or_default();
    let actual = hex::encode(Sha256::digest(package));
    ensure!(
        actual.eq_ignore_ascii_case(expected),
        "The download is damaged (wrong checksum) / Der Download ist beschädigt (falsche Prüfsumme)"
    );
    Ok(())
}

/// The program in a package made by `scripts/package.py`.
///
/// NOTE: Only what such a ZIP file needs; no other file is read, and names in
/// it never become paths.
fn unpack(package: &[u8]) -> Result<Vec<u8>> {
    find_program(package).context("The package cannot be read")
}

fn find_program(package: &[u8]) -> Option<Vec<u8>> {
    let short = |place: usize| {
        let bytes = package.get(place..place + 2)?;
        Some(usize::from(u16::from_le_bytes(bytes.try_into().ok()?)))
    };
    let long = |place: usize| {
        let bytes = package.get(place..place + 4)?;
        usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
    };
    // The list of files is at the end, and behind it where it starts.
    let end = package
        .windows(4)
        .rposition(|bytes| bytes == b"PK\x05\x06")?;
    let mut entry = long(end + 16)?;
    let wanted = format!("westmarch{EXE_SUFFIX}");
    for _ in 0..short(end + 10)? {
        if package.get(entry..entry + 4)? != b"PK\x01\x02" {
            return None;
        }
        let name = package.get(entry + 46..entry + 46 + short(entry + 28)?)?;
        if name == wanted.as_bytes() {
            let (method, packed, size) = (short(entry + 10)?, long(entry + 20)?, long(entry + 24)?);
            let file = long(entry + 42)?;
            let start = file + 30 + short(file + 26)? + short(file + 28)?;
            let content = package.get(start..start + packed)?;
            return inflate(method, content, size);
        }
        entry += 46 + short(entry + 28)? + short(entry + 30)? + short(entry + 32)?;
    }
    None
}

fn inflate(method: usize, content: &[u8], size: usize) -> Option<Vec<u8>> {
    if size > MAX_PROGRAM_BYTES {
        return None;
    }
    let mut program = Vec::with_capacity(size);
    match method {
        0 => program.extend_from_slice(content),
        8 => {
            let mut reader = DeflateDecoder::new(content).take(size as u64 + 1);
            reader.read_to_end(&mut program).ok()?;
        }
        _ => return None,
    }
    (program.len() == size).then_some(program)
}

/// `westmarch` becomes `westmarch-previous`, on Windows with `.exe`.
fn beside(program: &Path, addition: &str) -> PathBuf {
    program.with_file_name(format!("westmarch-{addition}{EXE_SUFFIX}"))
}

/// Replace the program and keep the old one. Nothing changes if the new one
/// does not start on this computer.
fn install(program: &Path, content: &[u8], version: &Version) -> Result<()> {
    let new = beside(program, "new");
    let result = write_program(&new, content)
        .context("Cannot write next to the program; use the account it belongs to (maybe with sudo) / Neben dem Programm lässt sich nichts speichern; bitte das Konto benutzen, dem es gehört (vielleicht mit sudo)")
        .and_then(|()| check(&new, version))
        .and_then(|()| {
            fs::copy(program, beside(program, "previous"))?;
            swap(program, &new)
        });
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

fn write_program(file: &Path, content: &[u8]) -> Result<()> {
    let mut output = fs::File::create(file)?;
    output.write_all(content)?;
    output.sync_all()?;
    #[cfg(unix)]
    fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

/// Start the new program once. It fails, for example, if the system is too old.
fn check(program: &Path, version: &Version) -> Result<()> {
    let output = Command::new(program).arg("--version").output();
    let answer = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    let expected = format!("westmarch {version}");
    if answer.is_ok_and(|answer| answer.trim() == expected) {
        return Ok(());
    }
    bail!("The new version does not run on this computer; nothing was changed / Die neue Version läuft auf diesem Computer nicht; nichts wurde geändert")
}

/// Put `new` in the place of the program.
fn swap(program: &Path, new: &Path) -> Result<()> {
    // Windows does not replace a running program, but allows renaming it.
    if cfg!(windows) {
        let running = beside(program, "replaced");
        let _ = fs::remove_file(&running);
        fs::rename(program, &running)?;
        if let Err(error) = fs::rename(new, program) {
            fs::rename(&running, program)?;
            return Err(error.into());
        }
        return Ok(());
    }
    fs::rename(new, program).context("Cannot replace the program")
}

/// Back to the version before the last update.
fn undo(program: &Path) -> Result<()> {
    let previous = beside(program, "previous");
    ensure!(
        previous.exists(),
        "There is no earlier version / Es gibt keine frühere Version"
    );
    swap(program, &previous)?;
    println!("The earlier version is back. If it cannot read the data, use 'westmarch data restore'. / Die frühere Version ist zurück. Kann sie die Daten nicht lesen, hilft „westmarch data restore“.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, platforms: &[&str]) -> Release {
        let version = tag.trim_start_matches('v');
        let asset = |platform: &&str| Asset {
            name: format!("westmarch-{version}-{platform}.zip"),
        };
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            assets: platforms.iter().map(asset).collect(),
        }
    }

    #[test]
    fn only_newer_versions_for_this_computer_are_offered() {
        let pi = "linux-aarch64";
        let mut releases = vec![
            release("Alpha_01", true, &[pi]),
            release("v0.1.0-alpha.9", true, &[pi]),
            release("v0.1.0-alpha.10", true, &[pi]),
            release("v0.1.0-alpha.11", true, &["linux-x86_64"]),
        ];
        let offered = |releases: &[Release], current: &str| {
            let version = choose(releases, &Version::parse(current).unwrap(), pi);
            version.map(|version| version.to_string())
        };
        let newest = Some("0.1.0-alpha.10".to_owned());
        assert_eq!(offered(&releases, "0.1.0-alpha.3"), newest);
        assert_eq!(offered(&releases, "0.1.0-alpha.10"), None);
        assert_eq!(offered(&releases, "0.1.0"), None);
        // Whoever uses a finished version never gets a test version.
        releases.push(release("v0.2.0-alpha.1", true, &[pi]));
        assert_eq!(offered(&releases, "0.1.0"), None);
        releases.push(release("v0.1.1", false, &[pi]));
        assert_eq!(offered(&releases, "0.1.0"), Some("0.1.1".into()));
        releases.last_mut().unwrap().draft = true;
        assert_eq!(offered(&releases, "0.1.0"), None);
    }

    #[test]
    fn damaged_downloads_are_refused() {
        let sum = hex::encode(Sha256::digest(b"package"));
        let line = format!("{sum}  westmarch.zip\n");
        verify(b"package", line.as_bytes()).unwrap();
        assert!(verify(b"packagE", line.as_bytes()).is_err());
        assert!(verify(b"package", b"").is_err());
    }

    /// A ZIP file with two entries, the second one compressed.
    fn package(program: &[u8]) -> Vec<u8> {
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
        packed.write_all(program).unwrap();
        let packed = packed.finish().unwrap();
        let name = format!("westmarch{EXE_SUFFIX}");
        let (mut files, mut list) = (Vec::new(), Vec::new());
        for (name, method, content, size) in [
            ("LICENSE", 0_u16, &b"text"[..], 4),
            (&name, 8, &packed, program.len()),
        ] {
            let start = files.len() as u32;
            let mut facts = method.to_le_bytes().to_vec();
            facts.extend([0; 8]);
            facts.extend((content.len() as u32).to_le_bytes());
            facts.extend((size as u32).to_le_bytes());
            facts.extend((name.len() as u16).to_le_bytes());
            facts.extend([0; 2]);
            files.extend(b"PK\x03\x04\0\0\0\0");
            files.extend(&facts);
            files.extend(name.as_bytes());
            files.extend(content);
            list.extend(b"PK\x01\x02\0\0\0\0\0\0");
            list.extend(&facts);
            list.extend([0; 10]);
            list.extend(start.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let start = files.len() as u32;
        files.extend(&list);
        files.extend(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
        files.extend((list.len() as u32).to_le_bytes());
        files.extend(start.to_le_bytes());
        files.extend([0; 2]);
        files
    }

    #[test]
    fn the_program_is_found_in_the_package() {
        let program = b"program ".repeat(1000);
        let package = package(&program);
        assert!(unpack(&package).unwrap() == program);
        // Whatever is missing leads to an error, never to a panic.
        // Only the length of a comment at the very end does not matter.
        for end in 0..package.len() - 2 {
            assert!(unpack(&package[..end]).is_err(), "{end}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_replaced_only_by_one_that_runs() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("westmarch");
        write_program(&program, b"old").unwrap();
        let version = Version::parse("0.2.0").unwrap();
        let script = |text: &str| format!("#!/bin/sh\necho {text}\n").into_bytes();
        let content = || fs::read(&program).unwrap();
        assert!(install(&program, &script("westmarch 0.1.0"), &version).is_err());
        assert!(install(&program, b"\x7fELF", &version).is_err());
        assert!(content() == b"old" && fs::read_dir(dir.path()).unwrap().count() == 1);

        let new = script("westmarch 0.2.0");
        install(&program, &new, &version).unwrap();
        assert!(content() == new);
        undo(&program).unwrap();
        assert!(content() == b"old");
        assert!(undo(&program).is_err());
    }
}
