use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use windows_sys::Win32::System::{
    SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
};

#[cfg(windows)]
const PACKAGE: &str = "MemeSoundboard-Setup-x64.exe";
#[cfg(windows)]
const MANIFEST: &str = "meme-soundboard-update.json";
#[cfg(target_os = "linux")]
const PACKAGE: &str = "meme-soundboard-linux-x64.tar.gz";
#[cfg(target_os = "linux")]
const MANIFEST: &str = "meme-soundboard-linux-update.json";
const MANIFEST_LIMIT: u64 = 16 * 1024;
const PACKAGE_LIMIT: u64 = 128 * 1024 * 1024;
pub const REPOSITORY: &str = env!("MEME_SOUNDBOARD_GITHUB_REPOSITORY");
pub const INSTALLED_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct UpdateManifest {
    version: String,
    size: u64,
    sha256: String,
}

#[derive(Clone)]
pub struct AvailableUpdate {
    pub version: Version,
    size: u64,
    sha256: String,
}

pub fn check(repository: &str) -> Result<Option<AvailableUpdate>> {
    check_for_version(repository, &Version::parse(INSTALLED_VERSION)?)
}

fn check_for_version(repository: &str, installed: &Version) -> Result<Option<AvailableUpdate>> {
    let url = format!("https://github.com/{repository}/releases/latest/download/{MANIFEST}");
    let response = download(&url, Stdio::piped(), MANIFEST_LIMIT)?;
    update_from_manifest(&response, installed)
}

fn update_from_manifest(bytes: &[u8], installed: &Version) -> Result<Option<AvailableUpdate>> {
    let manifest: UpdateManifest =
        serde_json::from_slice(bytes).context("Can't read the release update information.")?;
    let version = Version::parse(&manifest.version).context("The update version is invalid.")?;
    if !version.pre.is_empty() || !version.cmp_precedence(installed).is_gt() {
        return Ok(None);
    }
    ensure!(
        (1..=PACKAGE_LIMIT).contains(&manifest.size),
        "The package size in the update information is invalid."
    );
    ensure!(
        manifest.sha256.len() == 64 && manifest.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "The package SHA-256 in the update information is invalid."
    );
    Ok(Some(AvailableUpdate {
        version,
        size: manifest.size,
        sha256: manifest.sha256,
    }))
}

#[cfg(windows)]
pub fn download_and_install(repository: &str, update: &AvailableUpdate, data: &Path) -> Result<()> {
    let install_dir = data
        .parent()
        .context("Can't locate the installation folder.")?;
    let installer = download_package(repository, update, data)?;

    // Inno Setup accepts a quoted /DIR value. This also covers custom install locations.
    let mut directory_arg = OsString::from("/DIR=\"");
    directory_arg.push(install_dir);
    directory_arg.push("\"");
    Command::new(installer)
        .raw_arg(directory_arg)
        .current_dir(install_dir)
        .spawn()
        .context("Can't open the update installer.")?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn download_and_install(repository: &str, update: &AvailableUpdate, data: &Path) -> Result<()> {
    let package = download_package(repository, update, data)?;
    replace_linux_binary(&package, installed_executable()?)
}

#[cfg(target_os = "linux")]
pub fn installed_executable() -> Result<&'static Path> {
    use std::sync::OnceLock;
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    if let Some(exe) = EXE.get() {
        return Ok(exe);
    }
    let exe = std::env::current_exe().context("Can't locate the installed executable.")?;
    // Keep the original path after an update unlinks the still-running inode.
    Ok(EXE.get_or_init(|| exe))
}

#[cfg(target_os = "linux")]
fn replace_linux_binary(package: &Path, executable: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let parent = executable
        .parent()
        .context("Can't locate the installation folder.")?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(File::open(package)?));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() != Path::new("meme-soundboard") {
            continue;
        }
        ensure!(
            entry.header().entry_type().is_file(),
            "The Linux update executable is invalid."
        );
        ensure!(
            (4..=PACKAGE_LIMIT).contains(&entry.size()),
            "The Linux update executable is invalid."
        );
        let mut magic = [0; 4];
        entry.read_exact(&mut magic)?;
        ensure!(
            &magic == b"\x7fELF",
            "The Linux update executable is invalid."
        );
        let mut staged = tempfile::NamedTempFile::new_in(parent)
            .context("Can't write to the installation folder.")?;
        io::copy(&mut magic.as_slice().chain(entry), &mut staged)?;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
        staged.as_file().sync_all()?;
        staged
            .persist(executable)
            .context("Can't replace the installed executable.")?;
        return Ok(());
    }
    bail!("The Linux update is missing the application executable.")
}

fn package_url(repository: &str, version: &Version) -> String {
    format!("https://github.com/{repository}/releases/download/v{version}/{PACKAGE}")
}

fn download_package(repository: &str, update: &AvailableUpdate, data: &Path) -> Result<PathBuf> {
    let directory = data.join("updates").join(update.version.to_string());
    fs::create_dir_all(&directory).context("Can't create the updates folder.")?;
    let package = directory.join(PACKAGE);
    if !package_matches(&package, update) {
        let url = package_url(repository, &update.version);
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let staging = directory.join(format!("download-{nonce}.part"));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)
            .context("Can't create the package download file.")?;
        let downloaded = (|| {
            download(&url, Stdio::from(file), update.size)?;
            ensure!(
                package_matches(&staging, update),
                "The package did not match the size and SHA-256 in the update information."
            );
            fs::rename(&staging, &package).context("Can't save the verified package.")
        })();
        if downloaded.is_err() {
            let _ = fs::remove_file(&staging);
        }
        downloaded?;
    }

    Ok(package)
}

fn package_matches(path: &Path, update: &AvailableUpdate) -> bool {
    let verify = || -> Result<bool> {
        let file = File::open(path)?;
        if file.metadata()?.len() != update.size {
            return Ok(false);
        }
        let (length, digest) = sha256(file)?;
        Ok(length == update.size && digest.eq_ignore_ascii_case(&update.sha256))
    };
    verify().unwrap_or(false)
}

fn sha256(mut source: impl Read) -> Result<(u64, String)> {
    let mut hash = Sha256::new();
    let length = io::copy(&mut source, &mut hash)?;
    Ok((length, format!("{:x}", hash.finalize())))
}

fn download(url: &str, output: Stdio, limit: u64) -> Result<Vec<u8>> {
    #[cfg(windows)]
    let curl = system_curl().context("Can't locate Windows' GitHub download helper.")?;
    #[cfg(target_os = "linux")]
    let curl = "curl";
    let mut download = Command::new(curl);
    #[cfg(windows)]
    download.creation_flags(CREATE_NO_WINDOW);
    let response = download
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "--user-agent",
            concat!("Meme-Soundboard/", env!("CARGO_PKG_VERSION")),
            "--write-out",
            "%{stderr}%{http_code}\n",
        ])
        .arg("--max-filesize")
        .arg(limit.to_string())
        .arg(url)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(Stdio::piped())
        .output()
        .context("Can't download the GitHub release file.")?;
    let errors = String::from_utf8_lossy(&response.stderr);
    let code = errors
        .lines()
        .find_map(|line| line.trim().parse::<u16>().ok());
    match code {
        Some(200) if response.status.success() => Ok(response.stdout),
        Some(429) => {
            bail!(
                "GitHub is temporarily limiting file downloads. Try again later or open Releases in your browser."
            )
        }
        Some(404) => {
            bail!("The public release file is missing. Open Releases in your browser.")
        }
        _ => bail!(
            "Can't reach the GitHub release. Check your connection or open Releases in your browser."
        ),
    }
}

#[cfg(windows)]
fn system_curl() -> Option<PathBuf> {
    let mut buffer = [0; 260];
    // The Windows 11 inbox curl executable lives in the system directory.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..length])).join("curl.exe");
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str, size: u64, digest: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": version,
            "size": size,
            "sha256": digest,
        }))
        .unwrap()
    }

    #[test]
    fn sha256_matches_the_release_digest_format() {
        let (length, digest) = sha256(&b"abc"[..]).unwrap();
        assert_eq!(length, 3);
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn the_manifest_pins_the_installer_to_a_newer_stable_release() {
        let digest = "ab".repeat(32);
        let installed = Version::new(0, 4, 9);
        let check = |version| update_from_manifest(&manifest(version, 42, &digest), &installed);
        assert!(check("0.4.8").unwrap().is_none());
        assert!(check("0.4.9").unwrap().is_none());
        assert!(check("0.4.10-beta.1").unwrap().is_none());
        let update = check("0.4.10").unwrap().unwrap();
        assert_eq!(update.size, 42);
        assert_eq!(update.sha256, digest);
        assert_eq!(
            package_url("a-nahvi/meme-soundboard", &update.version),
            format!(
                "https://github.com/a-nahvi/meme-soundboard/releases/download/v0.4.10/{PACKAGE}"
            ),
        );
    }

    #[test]
    fn rejects_invalid_update_information() {
        let installed = Version::new(0, 4, 9);
        let digest = "ab".repeat(32);
        for bytes in [
            b"<html>Not found</html>".to_vec(),
            br#"{"version":"0.4.10"}"#.to_vec(),
            manifest("latest/other-file", 42, &digest),
            manifest("0.4.10", 0, &digest),
            manifest("0.4.10", 42, &"gg".repeat(32)),
        ] {
            assert!(update_from_manifest(&bytes, &installed).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_update_replaces_only_the_executable() -> Result<()> {
        use flate2::{Compression, write::GzEncoder};
        use std::os::unix::fs::PermissionsExt;

        let install = tempfile::tempdir()?;
        let executable = install.path().join("meme-soundboard");
        let package = install.path().join(PACKAGE);
        let clips = install.path().join("data");
        fs::write(&executable, b"old executable")?;
        fs::create_dir(&clips)?;
        fs::write(clips.join("settings.json"), b"custom settings")?;

        let archive = |binary: &[u8]| -> Result<()> {
            let encoder = GzEncoder::new(File::create(&package)?, Compression::fast());
            let mut tar = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_size(binary.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, "meme-soundboard", binary)?;
            tar.into_inner()?.finish()?;
            Ok(())
        };
        archive(b"invalid executable")?;
        assert!(replace_linux_binary(&package, &executable).is_err());
        assert_eq!(fs::read(&executable)?, b"old executable");
        archive(b"\x7fELF test fixture")?;
        replace_linux_binary(&package, &executable)?;
        assert_eq!(fs::read(&executable)?, b"\x7fELF test fixture");
        assert_eq!(
            fs::metadata(&executable)?.permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read(clips.join("settings.json"))?, b"custom settings");
        Ok(())
    }
}
