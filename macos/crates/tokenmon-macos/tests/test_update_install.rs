#![allow(clippy::unwrap_used)]
//! The macOS update installer against temp directories and fakes: every
//! refusal leaves the installed app untouched, and a good release replaces it
//! and schedules the relaunch.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use tokenmon_core::BoxFuture;
use tokenmon_core::update::feed::ReleaseFeedFetcher;
use tokenmon_core::update::{
    AppVersion, AssetKind, InstallError, InstallOutcome, InstallRequest, ReleaseAsset,
    UpdateChecker, UpdateError, UpdateInstaller, UpdateSettings, UrlOpener, sha256_hex,
};
use tokenmon_macos::update::{
    AppVerifier, BundleInfo, MacInstallerParts, MacUpdateInstaller, Relauncher, bundle_of,
    can_replace_app, is_translocated, locate_app, macos_release_source, update_from_panel,
};
use tokenmon_platform::install::download::{DownloadedFile, Downloader};
use zip::write::SimpleFileOptions;

const ID: &str = "com.modelmonitor.app";

/// Serves fixed bytes for any URL.
struct FakeDownloader(Vec<u8>);

impl Downloader for FakeDownloader {
    fn download<'a>(
        &'a self,
        _url: &'a str,
        dest: &'a Path,
        _max_bytes: u64,
    ) -> BoxFuture<'a, Result<DownloadedFile, InstallError>> {
        Box::pin(async move {
            fs::write(dest, &self.0).unwrap();
            Ok(DownloadedFile {
                path: dest.to_path_buf(),
                size: self.0.len() as u64,
                sha256: sha256_hex(&self.0),
            })
        })
    }
}

/// Reads the identity from a `Contents/id` and `Contents/version` file and
/// records every path it was asked to verify.
#[derive(Default)]
struct FakeVerifier {
    seen: Mutex<Vec<(PathBuf, Option<String>)>>,
    reject: bool,
}

impl AppVerifier for FakeVerifier {
    fn verify(
        &self,
        app: &Path,
        _identifier: &str,
        team: Option<&str>,
    ) -> Result<BundleInfo, InstallError> {
        self.seen
            .lock()
            .unwrap()
            .push((app.to_path_buf(), team.map(str::to_owned)));
        if self.reject {
            return Err(InstallError::Verification("unsigned".into()));
        }
        let read = |name: &str| fs::read_to_string(app.join("Contents").join(name)).unwrap();
        Ok(BundleInfo {
            identifier: read("id"),
            version: AppVersion::parse(&read("version")).unwrap(),
        })
    }
}

#[derive(Default)]
struct FakeRelauncher {
    calls: Mutex<Vec<(PathBuf, u32)>>,
    fail: bool,
}

impl Relauncher for FakeRelauncher {
    fn relaunch(&self, app: &Path, pid: u32) -> std::io::Result<()> {
        if self.fail {
            return Err(std::io::Error::other("no shell"));
        }
        self.calls.lock().unwrap().push((app.to_path_buf(), pid));
        Ok(())
    }
}

/// A zip holding `TokenMon.app` with the given identity and an executable.
fn release_zip(top: &str, id: &str, version: &str) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let file = SimpleFileOptions::default();
    for (name, body, mode) in [
        (format!("{top}/Contents/id"), id.as_bytes(), 0o644),
        (format!("{top}/Contents/version"), version.as_bytes(), 0o644),
        (
            format!("{top}/Contents/MacOS/tokenmon-macos"),
            b"#!/bin/sh\n".as_slice(),
            0o755,
        ),
    ] {
        w.start_file(name, file.unix_permissions(mode)).unwrap();
        w.write_all(body).unwrap();
    }
    w.finish().unwrap().into_inner()
}

struct Setup {
    _root: TempDir,
    installed: PathBuf,
    work: PathBuf,
}

fn setup() -> Setup {
    let root = TempDir::new().unwrap();
    let installed = root.path().join("Applications/TokenMon.app");
    fs::create_dir_all(installed.join("Contents/MacOS")).unwrap();
    fs::write(installed.join("Contents/version"), "1.0.0").unwrap();
    let work = root.path().join("work");
    fs::create_dir_all(&work).unwrap();
    Setup {
        _root: root,
        installed,
        work,
    }
}

struct Run {
    installer: MacUpdateInstaller,
    verifier: Arc<FakeVerifier>,
    relauncher: Arc<FakeRelauncher>,
}

fn installer(s: &Setup, zip: Vec<u8>, verifier: FakeVerifier, relauncher: FakeRelauncher) -> Run {
    let verifier = Arc::new(verifier);
    let relauncher = Arc::new(relauncher);
    let installer = MacUpdateInstaller::new(MacInstallerParts {
        bundle: Some(s.installed.clone()),
        identifier: ID.to_owned(),
        team: Some("TEAM123456".to_owned()),
        process_id: 4242,
        work_root: s.work.clone(),
        downloader: Arc::new(FakeDownloader(zip)),
        verifier: verifier.clone(),
        relauncher: relauncher.clone(),
    });
    Run {
        installer,
        verifier,
        relauncher,
    }
}

fn request(zip: &[u8], target: &str) -> InstallRequest {
    InstallRequest {
        asset: ReleaseAsset {
            name: format!("TokenMon-{target}.zip"),
            url: "https://github.com/tokenmonitor/token_monitor/releases/download/v2/TokenMon.zip"
                .into(),
            sha256: Some(sha256_hex(zip)),
        },
        kind: AssetKind::Zip,
        expected_sha256: sha256_hex(zip),
        current: AppVersion::parse("1.0.0").unwrap(),
        target: AppVersion::parse(target).unwrap(),
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

fn installed_version(s: &Setup) -> String {
    fs::read_to_string(s.installed.join("Contents/version")).unwrap()
}

fn leftovers(s: &Setup) -> Vec<String> {
    fs::read_dir(s.installed.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "TokenMon.app")
        .collect()
}

/// A good release replaces the app, keeps the executable bit, verifies both
/// the unpacked and the staged copy, and schedules the relaunch.
#[test]
fn a_good_release_is_installed_and_relaunched() {
    let s = setup();
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let run = installer(
        &s,
        zip.clone(),
        FakeVerifier::default(),
        FakeRelauncher::default(),
    );
    let outcome = block_on(run.installer.install(request(&zip, "2.0.0"))).unwrap();
    assert_eq!(outcome, InstallOutcome::Relaunching);
    assert_eq!(installed_version(&s), "2.0.0");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let exe = s.installed.join("Contents/MacOS/tokenmon-macos");
        assert_eq!(
            fs::metadata(exe).unwrap().permissions().mode() & 0o111,
            0o111
        );
    }
    let seen = run.verifier.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(
        seen.iter()
            .all(|(_, team)| team.as_deref() == Some("TEAM123456"))
    );
    assert_eq!(
        *run.relauncher.calls.lock().unwrap(),
        vec![(s.installed.clone(), 4242)]
    );
    assert!(leftovers(&s).is_empty(), "{:?}", leftovers(&s));
}

/// A failed relaunch still installs and asks for a manual restart.
#[test]
fn a_failed_relaunch_asks_for_a_restart() {
    let s = setup();
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let relauncher = FakeRelauncher {
        fail: true,
        ..FakeRelauncher::default()
    };
    let run = installer(&s, zip.clone(), FakeVerifier::default(), relauncher);
    let outcome = block_on(run.installer.install(request(&zip, "2.0.0"))).unwrap();
    assert_eq!(outcome, InstallOutcome::InstalledNeedsManualRestart);
    assert_eq!(installed_version(&s), "2.0.0");
}

fn refused(zip: Vec<u8>, req: InstallRequest, verifier: FakeVerifier) -> (Setup, InstallError) {
    let s = setup();
    let run = installer(&s, zip, verifier, FakeRelauncher::default());
    let e = block_on(run.installer.install(req)).unwrap_err();
    assert_eq!(installed_version(&s), "1.0.0");
    assert!(leftovers(&s).is_empty(), "{:?}", leftovers(&s));
    assert!(run.relauncher.calls.lock().unwrap().is_empty());
    (s, e)
}

/// A download that does not match the release checksum is refused.
#[test]
fn a_checksum_mismatch_is_refused() {
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let mut req = request(&zip, "2.0.0");
    req.expected_sha256 = "0".repeat(64);
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Verification(m) if m.contains("checksum")));
}

/// Another app's identifier is refused.
#[test]
fn another_identifier_is_refused() {
    let zip = release_zip("TokenMon.app", "com.example.other", "2.0.0");
    let req = request(&zip, "2.0.0");
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Verification(m) if m.contains("not TokenMon")));
}

/// A version that is not newer is refused.
#[test]
fn an_older_version_is_refused() {
    let zip = release_zip("TokenMon.app", ID, "1.0.0");
    let mut req = request(&zip, "1.0.0");
    req.target = AppVersion::parse("2.0.0").unwrap();
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Verification(m) if m.contains("not newer")));
}

/// A version other than the announced one is refused.
#[test]
fn an_unannounced_version_is_refused() {
    let zip = release_zip("TokenMon.app", ID, "3.0.0");
    let req = request(&zip, "2.0.0");
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Verification(m) if m.contains("announced")));
}

/// A bad signature is refused.
#[test]
fn a_bad_signature_is_refused() {
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let req = request(&zip, "2.0.0");
    let verifier = FakeVerifier {
        reject: true,
        ..FakeVerifier::default()
    };
    let (_, e) = refused(zip, req, verifier);
    assert!(matches!(e, InstallError::Verification(_)));
}

/// A zip without `TokenMon.app` at its top level is refused.
#[test]
fn a_zip_without_the_app_is_refused() {
    let zip = release_zip("Other.app", ID, "2.0.0");
    let req = request(&zip, "2.0.0");
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Archive(m) if m.contains("TokenMon.app")));
}

/// An MSI request is refused on macOS.
#[test]
fn an_msi_is_refused() {
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let mut req = request(&zip, "2.0.0");
    req.kind = AssetKind::Msi;
    let (_, e) = refused(zip, req, FakeVerifier::default());
    assert!(matches!(e, InstallError::Archive(_)));
}

/// Without a replaceable bundle nothing is downloaded.
#[test]
fn a_missing_bundle_is_not_writable() {
    let s = setup();
    let zip = release_zip("TokenMon.app", ID, "2.0.0");
    let installer = MacUpdateInstaller::new(MacInstallerParts {
        bundle: None,
        identifier: ID.to_owned(),
        team: None,
        process_id: 1,
        work_root: s.work.clone(),
        downloader: Arc::new(FakeDownloader(zip.clone())),
        verifier: Arc::new(FakeVerifier::default()),
        relauncher: Arc::new(FakeRelauncher::default()),
    });
    assert!(!installer.can_replace_running_app());
    let e = block_on(installer.install(request(&zip, "2.0.0"))).unwrap_err();
    assert!(matches!(e, InstallError::NotWritable));
}

/// Bundle and folder checks.
#[test]
fn bundle_checks() {
    let s = setup();
    assert!(can_replace_app(&s.installed));
    assert!(!can_replace_app(&s.installed.with_file_name("Missing.app")));
    assert!(!can_replace_app(Path::new("/")));
    assert!(is_translocated(Path::new(
        "/private/var/folders/x/AppTranslocation/y/d/TokenMon.app"
    )));
    assert_eq!(
        bundle_of(&s.installed.join("Contents/MacOS/tokenmon-macos")),
        Some(s.installed.clone())
    );
    assert!(locate_app(s.installed.parent().unwrap()).is_ok());
    assert!(locate_app(&s.work).is_err());
    let source = macos_release_source();
    assert_eq!(
        source.releases_page_url(),
        "https://tokenmon.xyz/download.html?platform=mac"
    );
    assert_eq!(
        (source.tag_prefix.as_str(), source.asset_prefix.as_str()),
        ("v", "TokenMon-")
    );
}

/// The real verifier refuses an unsigned bundle (macOS only).
#[cfg(target_os = "macos")]
#[test]
fn codesign_refuses_an_unsigned_bundle() {
    use tokenmon_macos::update::CodesignVerifier;
    let s = setup();
    let e = CodesignVerifier.verify(&s.installed, ID, None).unwrap_err();
    assert!(matches!(e, InstallError::Verification(_)));
    assert_eq!(tokenmon_macos::update::signing_team(&s.installed), None);
}

/// Live: installs a real release zip (`TOKENMON_RELEASE_ZIP`, built by
/// `make -C macos zip`) over a temp install with the real `codesign`
/// verifier. Skipped unless the variable is set.
#[cfg(target_os = "macos")]
#[test]
fn live_install_of_a_built_zip() {
    use tokenmon_macos::update::CodesignVerifier;
    let Ok(path) = std::env::var("TOKENMON_RELEASE_ZIP") else {
        return;
    };
    let zip = fs::read(path).unwrap();
    let s = setup();
    let relauncher = Arc::new(FakeRelauncher::default());
    let installer = MacUpdateInstaller::new(MacInstallerParts {
        bundle: Some(s.installed.clone()),
        identifier: ID.to_owned(),
        team: None,
        process_id: 1,
        work_root: s.work.clone(),
        downloader: Arc::new(FakeDownloader(zip.clone())),
        verifier: Arc::new(CodesignVerifier),
        relauncher: relauncher.clone(),
    });
    let version = std::env::var("TOKENMON_RELEASE_VERSION").unwrap();
    let outcome = block_on(installer.install(request(&zip, &version))).unwrap();
    assert_eq!(outcome, InstallOutcome::Relaunching);
    let info = CodesignVerifier.verify(&s.installed, ID, None).unwrap();
    assert_eq!(info.version.to_string(), version);
    assert!(leftovers(&s).is_empty(), "{:?}", leftovers(&s));
}

/// One newer `v` release with a verifiable app zip.
struct PanelFeed;
impl ReleaseFeedFetcher for PanelFeed {
    fn fetch(&self) -> BoxFuture<'_, Result<Vec<u8>, UpdateError>> {
        let body = format!(
            r#"{{"tag_name":"v2.0.0","html_url":"https://github.com/tokenmonitor/token_monitor/releases/tag/v2.0.0","assets":[{{"name":"TokenMon-2.0.0.zip","browser_download_url":"https://github.com/tokenmonitor/token_monitor/releases/download/v2.0.0/TokenMon-2.0.0.zip","digest":"sha256:{}"}}]}}"#,
            "c".repeat(64)
        );
        Box::pin(async move { Ok(body.into_bytes()) })
    }
}

struct AutoChecks;
impl UpdateSettings for AutoChecks {
    fn checks_for_updates(&self) -> bool {
        true
    }
}

#[derive(Default)]
struct Pages(Mutex<Vec<String>>);
impl UrlOpener for Pages {
    fn open(&self, url: &str) {
        self.0.lock().unwrap().push(url.to_owned());
    }
}

/// Counts installs and answers each the same way.
struct PanelInstaller {
    succeeds: bool,
    installs: Mutex<usize>,
}
impl UpdateInstaller for PanelInstaller {
    fn can_replace_running_app(&self) -> bool {
        true
    }
    fn install(
        &self,
        _request: InstallRequest,
    ) -> BoxFuture<'_, Result<InstallOutcome, InstallError>> {
        *self.installs.lock().unwrap() += 1;
        let result = if self.succeeds {
            Ok(InstallOutcome::Relaunching)
        } else {
            Err(InstallError::NotWritable)
        };
        Box::pin(async move { result })
    }
}

/// Presses the panel's update button with a newer release available; returns
/// whether to quit, the installs run and the pages opened.
fn press_update(succeeds: bool) -> (bool, usize, Vec<String>) {
    let pages = Arc::new(Pages::default());
    let checker = UpdateChecker::new(
        macos_release_source(),
        AppVersion::parse("1.0.0"),
        Arc::new(AutoChecks),
        Arc::new(PanelFeed),
        pages.clone(),
    );
    let installer = PanelInstaller {
        succeeds,
        installs: Mutex::default(),
    };
    let quit = block_on(async {
        checker.check_now().await;
        update_from_panel(&checker, &installer).await
    });
    let installs = *installer.installs.lock().unwrap();
    let opened = pages.0.lock().unwrap().clone();
    (quit, installs, opened)
}

/// The panel's button installs in place, without opening a page.
#[test]
fn the_panel_button_installs_in_place() {
    assert_eq!(press_update(true), (true, 1, Vec::new()));
}

/// A failed install leaves the app running and opens the download page.
#[test]
fn a_failed_panel_install_opens_the_download_page() {
    let page = "https://tokenmon.xyz/download.html?platform=mac".to_owned();
    assert_eq!(press_update(false), (false, 1, vec![page]));
}
