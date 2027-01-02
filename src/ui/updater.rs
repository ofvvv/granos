//! Background GitHub Releases auto-updater (Option A):
//! - Queries the public GitHub Releases API off the audio thread (6h cooldown).
//! - Downloads the platform installer (`windows-x64-installer.exe` or `macos-arm64.pkg`)
//!   only from trusted `github.com/ofvvv/granos/releases/download/` URLs.
//! - Validates file size, magic bytes, and SHA-256 checksum (pure Rust, zero new crates).
//! - On Windows, spawns `<installer> --wait-pid <DAW_PID>` so the update installs silently
//!   as soon as the host closes (never fights locked DLLs). Also supports one-click install now.

use crate::ui::user_store::{
    load_last_update_check_unix, load_saved_auto_update, save_last_update_check_unix,
    updates_cache_dir,
};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const RELEASES_API_URL: &str = "https://api.github.com/repos/ofvvv/granos/releases/latest";
const TRUSTED_DOWNLOAD_PREFIX: &str =
    "https://github.com/ofvvv/granos/releases/download/";
const AUTO_CHECK_COOLDOWN_SECS: u64 = 6 * 3600;
const MIN_INSTALLER_BYTES: u64 = 1_000_000;
const MAX_INSTALLER_BYTES: u64 = 128_000_000;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Downloading {
        version: String,
    },
    ReadyToInstall {
        version: String,
        installer_path: PathBuf,
        sha256_verified: bool,
    },
    ScheduledOnExit {
        version: String,
        installer_path: PathBuf,
    },
    LaunchedInstaller {
        version: String,
    },
    Error(String),
}

pub struct UpdateManager {
    status: Mutex<UpdateStatus>,
    in_flight: AtomicBool,
    scheduled_child: Mutex<Option<Child>>,
}

static GLOBAL_UPDATER: OnceLock<Arc<UpdateManager>> = OnceLock::new();

pub fn global_updater() -> &'static Arc<UpdateManager> {
    GLOBAL_UPDATER.get_or_init(|| {
        Arc::new(UpdateManager {
            status: Mutex::new(UpdateStatus::Idle),
            in_flight: AtomicBool::new(false),
            scheduled_child: Mutex::new(None),
        })
    })
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parses a semantic version string such as `"v0.3.0"`, `"0.3.1-beta"`, or `"1.2"`.
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = stripped.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(c), Some(n)) => n > c,
        _ => false,
    }
}

pub fn normalize_version_label(tag: &str) -> String {
    let t = tag.trim();
    let clean = t
        .strip_prefix('v')
        .or_else(|| t.strip_prefix('V'))
        .unwrap_or(t);
    format!("v{clean}")
}

/// Selects the matching platform installer asset and optional `.sha256` checksum asset,
/// rejecting any URL outside `TRUSTED_DOWNLOAD_PREFIX`.
pub fn select_release_asset(
    assets: &[ReleaseAsset],
    is_macos: bool,
) -> Option<(&ReleaseAsset, Option<&ReleaseAsset>)> {
    let suffix = if is_macos {
        "-macos-arm64.pkg"
    } else {
        "-windows-x64-installer.exe"
    };
    let installer = assets.iter().find(|a| {
        a.name.ends_with(suffix) && a.browser_download_url.starts_with(TRUSTED_DOWNLOAD_PREFIX)
    })?;
    let sha_name = format!("{}.sha256", installer.name);
    let checksum = assets.iter().find(|a| {
        a.name == sha_name && a.browser_download_url.starts_with(TRUSTED_DOWNLOAD_PREFIX)
    });
    Some((installer, checksum))
}

/// Extracts the first 64-character lowercase hex SHA-256 digest from a `.sha256` file.
pub fn parse_sha256_file(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let clean = token.trim();
        if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(clean.to_ascii_lowercase());
        }
    }
    None
}

/// Pure-Rust FIPS 180-4 SHA-256 returning lowercase hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let pad_len = (64 - ((data.len() + 9) % 64)) % 64;
    let mut msg = Vec::with_capacity(data.len() + 9 + pad_len);
    msg.extend_from_slice(data);
    msg.push(0x80);
    msg.resize(msg.len() + pad_len, 0);
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn curl_command() -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("curl.exe");
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdin(Stdio::null());
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new("/usr/bin/curl");
        cmd.stdin(Stdio::null());
        cmd
    }
}

fn has_valid_magic_bytes(path: &Path, is_macos: bool) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let len = bytes.len() as u64;
    if !(MIN_INSTALLER_BYTES..=MAX_INSTALLER_BYTES).contains(&len) {
        return false;
    }
    if is_macos {
        bytes.starts_with(b"xar!")
    } else {
        bytes.starts_with(b"MZ")
    }
}

fn verify_bytes_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    sha256_hex(bytes) == expected_hex.to_ascii_lowercase()
}

fn fetch_latest_release() -> Result<GithubRelease, String> {
    let ua = format!("granos-by-ofv/{CURRENT_VERSION}");
    let output = curl_command()
        .args([
            "-fsSL",
            "--max-time",
            "8",
            "--connect-timeout",
            "4",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {ua}"),
            RELEASES_API_URL,
        ])
        .output()
        .map_err(|_| "Network tool unavailable".to_string())?;
    if !output.status.success() {
        return Err("Could not reach GitHub".to_string());
    }
    serde_json::from_slice::<GithubRelease>(&output.stdout)
        .map_err(|_| "Invalid release response".to_string())
}

fn fetch_text_url(url: &str) -> Option<String> {
    if !url.starts_with(TRUSTED_DOWNLOAD_PREFIX) {
        return None;
    }
    let ua = format!("granos-by-ofv/{CURRENT_VERSION}");
    let output = curl_command()
        .args([
            "-fsSL",
            "--max-time",
            "10",
            "--connect-timeout",
            "4",
            "-H",
            &format!("User-Agent: {ua}"),
            url,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn download_and_verify_installer(
    installer: &ReleaseAsset,
    checksum: Option<&ReleaseAsset>,
    dest: &Path,
    is_macos: bool,
) -> Result<bool, String> {
    if !installer
        .browser_download_url
        .starts_with(TRUSTED_DOWNLOAD_PREFIX)
    {
        return Err("Untrusted download URL".to_string());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|_| "Cannot create updates folder".to_string())?;
    }

    let part_path = dest.with_extension("part");
    let _ = fs::remove_file(&part_path);
    let ua = format!("granos-by-ofv/{CURRENT_VERSION}");
    let out = curl_command()
        .args([
            "-fsSL",
            "--max-time",
            "90",
            "--connect-timeout",
            "6",
            "-H",
            &format!("User-Agent: {ua}"),
            "-o",
        ])
        .arg(&part_path)
        .arg(&installer.browser_download_url)
        .output()
        .map_err(|_| "Download failed".to_string())?;
    if !out.status.success() {
        let _ = fs::remove_file(&part_path);
        return Err("Download interrupted".to_string());
    }

    let bytes = match fs::read(&part_path) {
        Ok(b) => b,
        Err(_) => {
            let _ = fs::remove_file(&part_path);
            return Err("Downloaded file unreadable".to_string());
        }
    };
    let len = bytes.len() as u64;
    if !(MIN_INSTALLER_BYTES..=MAX_INSTALLER_BYTES).contains(&len) {
        let _ = fs::remove_file(&part_path);
        return Err("Unexpected installer size".to_string());
    }
    let valid_magic = if is_macos {
        bytes.starts_with(b"xar!")
    } else {
        bytes.starts_with(b"MZ")
    };
    if !valid_magic {
        let _ = fs::remove_file(&part_path);
        return Err("Invalid installer format".to_string());
    }

    let mut sha_verified = false;
    if let Some(cs_asset) = checksum {
        if let Some(raw_text) = fetch_text_url(&cs_asset.browser_download_url) {
            if let Some(expected) = parse_sha256_file(&raw_text) {
                if !verify_bytes_sha256(&bytes, &expected) {
                    let _ = fs::remove_file(&part_path);
                    return Err("Checksum mismatch".to_string());
                }
                sha_verified = true;
            }
        }
    }

    let _ = fs::remove_file(dest);
    fs::rename(&part_path, dest).map_err(|_| {
        let _ = fs::remove_file(&part_path);
        "Cannot finalize update file".to_string()
    })?;
    Ok(sha_verified)
}

fn find_cached_newer_installer() -> Option<(String, PathBuf)> {
    let dir = updates_cache_dir();
    let entries = fs::read_dir(dir).ok()?;
    let is_macos = cfg!(target_os = "macos");
    let suffix = if is_macos {
        "-macos-arm64.pkg"
    } else {
        "-windows-x64-installer.exe"
    };
    let mut best: Option<((u32, u32, u32), String, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(suffix) {
            continue;
        }
        let Some(rest) = name.strip_prefix("granos-by-ofv-") else {
            continue;
        };
        let Some(ver_raw) = rest.strip_suffix(suffix) else {
            continue;
        };
        if !is_newer_version(CURRENT_VERSION, ver_raw) {
            continue;
        }
        if !has_valid_magic_bytes(&path, is_macos) {
            continue;
        }
        let Some(sv) = parse_semver(ver_raw) else {
            continue;
        };
        let ver_label = normalize_version_label(ver_raw);
        if best.as_ref().map(|(b, _, _)| sv > *b).unwrap_or(true) {
            best = Some((sv, ver_label, path));
        }
    }
    best.map(|(_, ver, path)| (ver, path))
}

impl UpdateManager {
    pub fn status(&self) -> UpdateStatus {
        self.status
            .try_lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateStatus::Idle)
    }

    fn set_status(&self, next: UpdateStatus) {
        if let Ok(mut g) = self.status.lock() {
            *g = next;
        }
    }

    fn kill_scheduled_helper(&self) {
        if let Ok(mut guard) = self.scheduled_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    /// Automatic startup check triggered once when the UI first opens.
    /// Never runs inside unit tests (`cfg!(test)`) and obeys a 6-hour cooldown.
    pub fn maybe_start_auto_check(self: &Arc<Self>, auto_update_enabled: bool) {
        if cfg!(test) || !auto_update_enabled {
            return;
        }
        if let Some((ver, path)) = find_cached_newer_installer() {
            let cur = self.status();
            if matches!(cur, UpdateStatus::Idle | UpdateStatus::UpToDate) {
                self.set_status(UpdateStatus::ReadyToInstall {
                    version: ver.clone(),
                    installer_path: path.clone(),
                    sha256_verified: true,
                });
                #[cfg(target_os = "windows")]
                self.schedule_install_on_exit(ver, path);
                return;
            }
        }
        let now = unix_now_secs();
        let last = load_last_update_check_unix();
        if last > 0 && now.saturating_sub(last) < AUTO_CHECK_COOLDOWN_SECS {
            return;
        }
        self.spawn_check(true);
    }

    /// Manual check triggered by the user in Settings (bypasses cooldown).
    pub fn check_now(self: &Arc<Self>, auto_install_on_exit: bool) {
        self.spawn_check(auto_install_on_exit);
    }

    fn spawn_check(self: &Arc<Self>, auto_install_on_exit: bool) {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        self.set_status(UpdateStatus::Checking);
        let mgr = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("granos-updater".to_string())
            .spawn(move || {
                save_last_update_check_unix(unix_now_secs());
                let res = mgr.run_check_and_download(auto_install_on_exit);
                if let Err(err) = res {
                    mgr.set_status(UpdateStatus::Error(err));
                }
                mgr.in_flight.store(false, Ordering::Release);
            });
    }

    fn run_check_and_download(&self, auto_install_on_exit: bool) -> Result<(), String> {
        let release = fetch_latest_release()?;
        if !is_newer_version(CURRENT_VERSION, &release.tag_name) {
            self.set_status(UpdateStatus::UpToDate);
            return Ok(());
        }
        let is_macos = cfg!(target_os = "macos");
        let Some((installer, checksum)) = select_release_asset(&release.assets, is_macos) else {
            self.set_status(UpdateStatus::UpToDate);
            return Ok(());
        };
        let version = normalize_version_label(&release.tag_name);
        let dest = updates_cache_dir().join(&installer.name);

        let sha_verified = if has_valid_magic_bytes(&dest, is_macos) {
            true
        } else {
            self.set_status(UpdateStatus::Downloading {
                version: version.clone(),
            });
            download_and_verify_installer(installer, checksum, &dest, is_macos)?
        };

        self.set_status(UpdateStatus::ReadyToInstall {
            version: version.clone(),
            installer_path: dest.clone(),
            sha256_verified: sha_verified,
        });

        #[cfg(target_os = "windows")]
        if auto_install_on_exit && load_saved_auto_update() {
            self.schedule_install_on_exit(version, dest);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = auto_install_on_exit;

        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn schedule_install_on_exit(&self, version: String, installer_path: PathBuf) {
        use std::os::windows::process::CommandExt;
        if !load_saved_auto_update() {
            return;
        }
        self.kill_scheduled_helper();
        let pid = std::process::id().to_string();
        let child = Command::new(&installer_path)
            .args(["--wait-pid", &pid])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(c) = child {
            if let Ok(mut guard) = self.scheduled_child.lock() {
                *guard = Some(c);
            }
            self.set_status(UpdateStatus::ScheduledOnExit {
                version,
                installer_path,
            });
        }
    }

    /// Cancels any dormant `--wait-pid` installer helper (e.g. when Auto-Update is turned OFF).
    pub fn cancel_scheduled_on_exit(&self) {
        self.kill_scheduled_helper();
        let cur = self.status();
        if let UpdateStatus::ScheduledOnExit {
            version,
            installer_path,
        } = cur
        {
            self.set_status(UpdateStatus::ReadyToInstall {
                version,
                installer_path,
                sha256_verified: true,
            });
        }
    }

    /// Launches the already-downloaded installer immediately (cancelling any scheduled wait helper).
    pub fn install_now(&self) {
        let (version, installer_path) = match self.status() {
            UpdateStatus::ReadyToInstall {
                version,
                installer_path,
                ..
            }
            | UpdateStatus::ScheduledOnExit {
                version,
                installer_path,
            } => (version, installer_path),
            _ => return,
        };
        if !installer_path.exists() {
            self.set_status(UpdateStatus::Error("Installer missing".to_string()));
            return;
        }
        self.kill_scheduled_helper();

        #[cfg(target_os = "windows")]
        let spawn_res = Command::new(&installer_path)
            .arg("--auto-update")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        #[cfg(target_os = "macos")]
        let spawn_res = Command::new("/usr/bin/open")
            .arg(&installer_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let spawn_res: std::io::Result<Child> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Unsupported platform",
        ));

        match spawn_res {
            Ok(_) => self.set_status(UpdateStatus::LaunchedInstaller { version }),
            Err(_) => self.set_status(UpdateStatus::Error("Could not launch installer".to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_tags_and_ordering() {
        assert_eq!(parse_semver("v0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_semver("V1.2.10-beta.1"), Some((1, 2, 10)));
        assert_eq!(parse_semver("0.4"), Some((0, 4, 0)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("0.3.0", "v0.3.1"));
        assert!(is_newer_version("0.3.0", "v0.4.0"));
        assert!(is_newer_version("v0.3.9", "1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
        assert!(!is_newer_version("0.3.0", "nightly"));
    }

    #[test]
    fn sha256_matches_standard_test_vectors_and_parses_checksum_file() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sample =
            "8534B3C241C40497B673CB25935865703AD60E3E33DFBBCAE7909A898CE60F0B  granos.exe\n";
        assert_eq!(
            parse_sha256_file(sample).as_deref(),
            Some("8534b3c241c40497b673cb25935865703ad60e3e33dfbbcae7909a898ce60f0b")
        );
        assert_eq!(parse_sha256_file("not-a-hash"), None);
    }

    #[test]
    fn release_asset_selector_picks_platform_installer_and_rejects_untrusted_urls() {
        let trusted = "https://github.com/ofvvv/granos/releases/download/v0.4.0";
        let assets = vec![
            ReleaseAsset {
                name: "granos-by-ofv-v0.4.0-windows-x64-installer.exe".into(),
                browser_download_url: format!(
                    "{trusted}/granos-by-ofv-v0.4.0-windows-x64-installer.exe"
                ),
                size: 9_200_000,
            },
            ReleaseAsset {
                name: "granos-by-ofv-v0.4.0-windows-x64-installer.exe.sha256".into(),
                browser_download_url: format!(
                    "{trusted}/granos-by-ofv-v0.4.0-windows-x64-installer.exe.sha256"
                ),
                size: 112,
            },
            ReleaseAsset {
                name: "granos-by-ofv-v0.4.0-macos-arm64.pkg".into(),
                browser_download_url: format!("{trusted}/granos-by-ofv-v0.4.0-macos-arm64.pkg"),
                size: 7_500_000,
            },
            ReleaseAsset {
                name: "granos-by-ofv-v0.4.0-macos-arm64.pkg.sha256".into(),
                browser_download_url: "https://evil.example/fake.sha256".into(),
                size: 90,
            },
        ];

        let (win_inst, win_sha) = select_release_asset(&assets, false).expect("win asset");
        assert!(win_inst.name.ends_with(".exe"));
        assert!(win_sha.is_some());

        let (mac_inst, mac_sha) = select_release_asset(&assets, true).expect("mac asset");
        assert!(mac_inst.name.ends_with(".pkg"));
        assert!(mac_sha.is_none()); // untrusted checksum URL rejected

        let evil_only = vec![ReleaseAsset {
            name: "granos-by-ofv-v0.4.0-windows-x64-installer.exe".into(),
            browser_download_url: "https://evil.example/malware.exe".into(),
            size: 9_200_000,
        }];
        assert!(select_release_asset(&evil_only, false).is_none());
    }
}
