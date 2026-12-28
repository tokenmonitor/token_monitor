//! In-app updates: download the release zip, verify it, swap the app bundle.
//!
//! The zip must match the
//! SHA-256 GitHub reports, the app inside must be `TokenMon.app` at the top
//! level, carry a valid signature for this bundle identifier (and this Team
//! ID when the running copy has one), and be the announced, newer version. The
//! verified copy is staged next to the installed app and swapped in; a failure
//! at any step leaves the installed app untouched and running.
//!
//! Everything here runs against temp directories and fakes, so it is tested on
//! every host; [`CodesignVerifier`] and [`OpenRelauncher`] are the production
//! collaborators.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::{Builder, TempDir};
use tokenmon_core::BoxFuture;
use tokenmon_core::update::{
    AppVersion, AssetKind, InstallError, InstallOutcome, InstallRequest, MAX_DOWNLOAD_BYTES,
    MAX_EXTRACTED_BYTES, ReleaseSource, UpdateChecker, UpdateInstaller,
};
use tokenmon_platform::install::archive::extract_zip;
use tokenmon_platform::install::download::{Downloader, HttpDownloader, TrustPolicy};

/// Tag prefix of the macOS release channel (`vX.Y.Z`, shared with the Swift app).
pub const MACOS_TAG_PREFIX: &str = "v";
/// Asset-name prefix of the macOS app zip (`TokenMon-X.Y.Z.zip`).
pub const MACOS_ASSET_PREFIX: &str = "TokenMon-";
/// The app bundle at the top level of the release zip.
pub const APP_BUNDLE_NAME: &str = "TokenMon.app";

/// The release channel the macOS app follows: `v*` releases and their
/// `TokenMon-*.zip` (the dSYM zip is skipped by the feed).
///
/// ```
/// let source = tokenmon_macos::update::macos_release_source();
/// assert_eq!(source.tag_prefix, "v");
/// assert_eq!(source.asset_prefix, "TokenMon-");
/// ```
pub fn macos_release_source() -> ReleaseSource {
    ReleaseSource::new(MACOS_TAG_PREFIX, MACOS_ASSET_PREFIX)
        .with_download_page("https://tokenmon.xyz/download.html?platform=mac")
}

/// The panel's "Update available" button: installs the release in place, and
/// opens the download page if the install fails. Returns `true` when the app
/// should quit to finish a relaunch.
pub async fn update_from_panel(checker: &UpdateChecker, installer: &dyn UpdateInstaller) -> bool {
    checker.install_available_update(installer).await
}

fn archive_err(msg: &str) -> InstallError {
    InstallError::Archive(msg.to_owned())
}

fn install_err(e: impl std::fmt::Display) -> InstallError {
    InstallError::Install(e.to_string())
}

/// The `.app` bundle that contains `exe` (`<bundle>/Contents/MacOS/<exe>`).
///
/// ```
/// use std::path::Path;
/// use tokenmon_macos::update::bundle_of;
/// let exe = Path::new("/Applications/TokenMon.app/Contents/MacOS/tokenmon-macos");
/// assert_eq!(bundle_of(exe), Some(Path::new("/Applications/TokenMon.app").to_path_buf()));
/// assert_eq!(bundle_of(Path::new("/usr/local/bin/tokenmon-macos")), None);
/// ```
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let shaped = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    shaped.then(|| bundle.to_path_buf())
}

/// App Translocation runs a downloaded app from a read-only copy; replacing
/// that copy leaves the file the user opens unchanged.
pub fn is_translocated(bundle: &Path) -> bool {
    bundle.to_string_lossy().contains("/AppTranslocation/")
}

/// True when `bundle` is a `.app` directory outside App Translocation whose
/// folder accepts new entries.
pub fn can_replace_app(bundle: &Path) -> bool {
    let Some(parent) = bundle.parent() else {
        return false;
    };
    bundle.extension().is_some_and(|e| e == "app")
        && !is_translocated(bundle)
        && fs::symlink_metadata(bundle).is_ok_and(|m| m.is_dir())
        && Builder::new()
            .prefix(".tokenmon-write-probe-")
            .tempfile_in(parent)
            .is_ok()
}

/// The `TokenMon.app` directory at the top level of an extracted zip.
///
/// # Errors
/// [`InstallError::Archive`] when it is missing, a link or not a directory.
pub fn locate_app(unpacked: &Path) -> Result<PathBuf, InstallError> {
    let app = unpacked.join(APP_BUNDLE_NAME);
    let missing = || {
        archive_err(&tokenmon_core::tr!(
            "The release zip does not contain {} at its top level.",
            "TokenMon.app"
        ))
    };
    let meta = fs::symlink_metadata(&app).map_err(|_| missing())?;
    if meta.file_type().is_symlink() {
        return Err(archive_err(&tokenmon_core::tr!(
            "The release zip contains a symbolic link."
        )));
    }
    if !meta.is_dir() {
        return Err(missing());
    }
    Ok(app)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "not a plain file",
            ));
        }
    }
    Ok(())
}

/// A copy of the new app beside the installed one; removed on drop unless
/// [`swap_app`] moved it into place.
#[derive(Debug)]
pub struct StagedApp {
    path: PathBuf,
    keep: bool,
}

impl StagedApp {
    /// Where the staged copy lives.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for StagedApp {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{:x}{:x}", std::process::id(), nanos)
}

/// Copies `app` to a hidden sibling of `installed` (same volume, so the swap
/// is two renames).
///
/// # Errors
/// [`InstallError::Install`] when the copy fails; nothing is left behind.
pub fn stage_app_next_to(app: &Path, installed: &Path) -> Result<StagedApp, InstallError> {
    let parent = installed
        .parent()
        .ok_or_else(|| install_err(tokenmon_core::tr!("The app has no folder.")))?;
    let staged = StagedApp {
        path: parent.join(format!(".TokenMon-update-{}.app", unique_suffix())),
        keep: false,
    };
    copy_tree(app, &staged.path).map_err(install_err)?;
    Ok(staged)
}

/// Moves `installed` aside, moves `staged` into its place and removes the old
/// copy. If the second move fails the first is undone.
///
/// # Errors
/// [`InstallError::Install`]; `installed` is then back in place.
pub fn swap_app(mut staged: StagedApp, installed: &Path) -> Result<(), InstallError> {
    let aside = installed.with_file_name(format!(".TokenMon-old-{}.app", unique_suffix()));
    fs::rename(installed, &aside).map_err(install_err)?;
    if let Err(e) = fs::rename(&staged.path, installed) {
        let _ = fs::rename(&aside, installed);
        return Err(install_err(e));
    }
    staged.keep = true;
    let _ = fs::remove_dir_all(&aside);
    Ok(())
}

/// What a verified bundle declares about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleInfo {
    /// `CFBundleIdentifier`.
    pub identifier: String,
    /// `CFBundleShortVersionString`, parsed.
    pub version: AppVersion,
}

/// Checks a bundle's code signature and reads its identity.
pub trait AppVerifier: Send + Sync {
    /// Verifies `app`'s signature for `identifier` (and `team` when given)
    /// and returns what its `Info.plist` declares.
    ///
    /// # Errors
    /// [`InstallError::Verification`] for a bad or missing signature or plist.
    fn verify(
        &self,
        app: &Path,
        identifier: &str,
        team: Option<&str>,
    ) -> Result<BundleInfo, InstallError>;
}

/// Opens the installed app once this process has exited.
pub trait Relauncher: Send + Sync {
    /// Schedules the relaunch of `app` after process `pid` exits.
    ///
    /// # Errors
    /// The helper process could not start.
    fn relaunch(&self, app: &Path, pid: u32) -> io::Result<()>;
}

/// Replaces the running `.app` bundle from the release zip.
pub struct MacUpdateInstaller {
    bundle: Option<PathBuf>,
    identifier: String,
    team: Option<String>,
    process_id: u32,
    work_root: PathBuf,
    downloader: Arc<dyn Downloader>,
    verifier: Arc<dyn AppVerifier>,
    relauncher: Arc<dyn Relauncher>,
}

/// The collaborators and identity of a [`MacUpdateInstaller`].
pub struct MacInstallerParts {
    /// The running app bundle; `None` when not running from a bundle.
    pub bundle: Option<PathBuf>,
    /// The bundle identifier the download must carry.
    pub identifier: String,
    /// The Team ID the download must be signed with; `None` for ad-hoc builds.
    pub team: Option<String>,
    /// The running process id.
    pub process_id: u32,
    /// Where per-update work directories are created.
    pub work_root: PathBuf,
    /// Fetches the zip.
    pub downloader: Arc<dyn Downloader>,
    /// Checks signatures.
    pub verifier: Arc<dyn AppVerifier>,
    /// Reopens the app.
    pub relauncher: Arc<dyn Relauncher>,
}

impl MacUpdateInstaller {
    /// Wires the installer.
    pub fn new(parts: MacInstallerParts) -> Self {
        Self {
            bundle: parts.bundle,
            identifier: parts.identifier,
            team: parts.team,
            process_id: parts.process_id,
            work_root: parts.work_root,
            downloader: parts.downloader,
            verifier: parts.verifier,
            relauncher: parts.relauncher,
        }
    }

    /// The release channel and the production installer for the app running
    /// from `exe`, signed as `identifier`.
    ///
    /// # Errors
    /// The HTTP stack could not start.
    pub fn production_parts(
        exe: &Path,
        identifier: &str,
        version: &str,
    ) -> Result<(ReleaseSource, Arc<dyn UpdateInstaller>), String> {
        let source = macos_release_source();
        let user_agent = tokenmon_core::util::user_agent(Some(version));
        let downloader = HttpDownloader::new(TrustPolicy::Repository(source.clone()), &user_agent)
            .map_err(|e| e.to_string())?;
        let bundle = bundle_of(exe);
        let team = bundle.as_deref().and_then(signing_team);
        let installer = Self::new(MacInstallerParts {
            bundle,
            identifier: identifier.to_owned(),
            team,
            process_id: std::process::id(),
            work_root: std::env::temp_dir(),
            downloader: Arc::new(downloader),
            verifier: Arc::new(CodesignVerifier),
            relauncher: Arc::new(OpenRelauncher),
        });
        Ok((source, Arc::new(installer)))
    }

    fn check(&self, req: &InstallRequest, info: &BundleInfo) -> Result<(), InstallError> {
        if info.identifier != self.identifier {
            return Err(InstallError::Verification(tokenmon_core::tr!(
                "The download is not TokenMon."
            )));
        }
        if info.version <= req.current {
            return Err(InstallError::Verification(tokenmon_core::tr!(
                "The download is not newer than this version."
            )));
        }
        if info.version != req.target {
            return Err(InstallError::Verification(tokenmon_core::tr!(
                "The download is not the version the release announced."
            )));
        }
        Ok(())
    }

    async fn run(&self, req: InstallRequest) -> Result<InstallOutcome, InstallError> {
        let installed = self
            .bundle
            .clone()
            .filter(|b| can_replace_app(b))
            .ok_or(InstallError::NotWritable)?;
        if req.kind != AssetKind::Zip {
            return Err(archive_err(&tokenmon_core::tr!(
                "The release has no app zip."
            )));
        }
        let work: TempDir = Builder::new()
            .prefix("tokenmon-update-")
            .tempdir_in(&self.work_root)
            .map_err(install_err)?;
        let zip = work.path().join("TokenMon.zip");
        let got = self
            .downloader
            .download(&req.asset.url, &zip, MAX_DOWNLOAD_BYTES)
            .await?;
        if got.sha256 != req.expected_sha256.to_ascii_lowercase() {
            return Err(InstallError::Verification(tokenmon_core::tr!(
                "The download does not match the release checksum."
            )));
        }
        let unpacked = work.path().join("unpacked");
        extract_zip(&zip, &unpacked, MAX_EXTRACTED_BYTES)?;
        let app = locate_app(&unpacked)?;
        let team = self.team.as_deref();
        self.check(&req, &self.verifier.verify(&app, &self.identifier, team)?)?;
        let staged = stage_app_next_to(&app, &installed)?;
        // What gets installed is the staged copy, so check that one too.
        self.check(
            &req,
            &self
                .verifier
                .verify(staged.path(), &self.identifier, team)?,
        )?;
        swap_app(staged, &installed)?;
        Ok(
            match self.relauncher.relaunch(&installed, self.process_id) {
                Ok(()) => InstallOutcome::Relaunching,
                Err(e) => {
                    tracing::warn!(error = %e, "relaunch failed");
                    InstallOutcome::InstalledNeedsManualRestart
                }
            },
        )
    }
}

impl UpdateInstaller for MacUpdateInstaller {
    fn can_replace_running_app(&self) -> bool {
        self.bundle.as_deref().is_some_and(can_replace_app)
    }

    fn install(
        &self,
        request: InstallRequest,
    ) -> BoxFuture<'_, Result<InstallOutcome, InstallError>> {
        Box::pin(self.run(request))
    }
}

/// The code requirement a download must satisfy: this identifier, and when the
/// running app has a Team ID, an Apple-issued certificate for that team.
///
/// ```
/// use tokenmon_macos::update::requirement;
/// assert_eq!(requirement("com.x", None), "identifier \"com.x\"");
/// assert_eq!(
///     requirement("com.x", Some("ABCDE12345")),
///     "identifier \"com.x\" and anchor apple generic and certificate leaf[subject.OU] = \"ABCDE12345\""
/// );
/// ```
pub fn requirement(identifier: &str, team: Option<&str>) -> String {
    let base = format!("identifier \"{identifier}\"");
    match team {
        Some(team) => {
            format!("{base} and anchor apple generic and certificate leaf[subject.OU] = \"{team}\"")
        }
        None => base,
    }
}

/// The `TeamIdentifier=` value of `codesign -dv` output, if set.
///
/// ```
/// use tokenmon_macos::update::team_from_codesign_output;
/// assert_eq!(team_from_codesign_output("Identifier=x\nTeamIdentifier=ABCDE12345\n"), Some("ABCDE12345".into()));
/// assert_eq!(team_from_codesign_output("TeamIdentifier=not set\n"), None);
/// ```
pub fn team_from_codesign_output(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(str::to_owned)
}

/// The Team ID `bundle` is signed with; `None` for ad-hoc and unsigned builds.
pub fn signing_team(bundle: &Path) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=2"])
        .arg(bundle)
        .output()
        .ok()?;
    // codesign writes the details to stderr.
    team_from_codesign_output(&String::from_utf8_lossy(&out.stderr))
}

/// Verifies with `/usr/bin/codesign` and reads the plist with `/usr/bin/plutil`.
pub struct CodesignVerifier;

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.trim().to_owned())
}

impl AppVerifier for CodesignVerifier {
    fn verify(
        &self,
        app: &Path,
        identifier: &str,
        team: Option<&str>,
    ) -> Result<BundleInfo, InstallError> {
        let verified = std::process::Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(format!("-R={}", requirement(identifier, team)))
            .arg(app)
            .output()
            .map_err(|_| {
                InstallError::Verification(tokenmon_core::tr!(
                    "The signature could not be checked."
                ))
            })?;
        if !verified.status.success() {
            return Err(InstallError::Verification(tokenmon_core::tr!(
                "The download is not a TokenMon app signed by the same developer."
            )));
        }
        let unreadable = || {
            InstallError::Verification(tokenmon_core::tr!(
                "The download has no readable Info.plist."
            ))
        };
        let identifier = plist_value(app, "CFBundleIdentifier").ok_or_else(unreadable)?;
        let version = plist_value(app, "CFBundleShortVersionString")
            .and_then(|v| AppVersion::parse(&v))
            .ok_or_else(unreadable)?;
        Ok(BundleInfo {
            identifier,
            version,
        })
    }
}

/// Waits for this process to exit, then `open`s the app.
pub struct OpenRelauncher;

impl Relauncher for OpenRelauncher {
    fn relaunch(&self, app: &Path, pid: u32) -> io::Result<()> {
        std::process::Command::new("/bin/sh")
            .args([
                "-c",
                r#"while /bin/kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; done; /usr/bin/open "$2""#,
                "tokenmon-relaunch",
            ])
            .arg(pid.to_string())
            .arg(app)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
    }
}
