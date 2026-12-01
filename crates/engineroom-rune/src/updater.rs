//! Release checks and staged downloads for the distributed desktop packages.
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use reqwest::blocking::Client;
use semver::Version;
use serde::Deserialize;
use tempfile::NamedTempFile;

const REPO: &str = "https://github.com/PedrFelip/EngineRoom/releases/download/";
const LATEST: &str = "https://api.github.com/repos/PedrFelip/EngineRoom/releases/latest";
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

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
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Package {
    pub version: Version,
    url: String,
    size: u64,
    digest: [u8; 32],
}

#[derive(Default)]
pub(crate) enum Status {
    #[default]
    Idle,
    Unsupported,
    Checking,
    Current,
    Available(Package),
    Downloading(Package, u8),
    Ready(Package, NamedTempFile),
    Installing,
    Error,
}

enum Event {
    Checked(Option<Package>),
    Progress(u8),
    Ready(NamedTempFile),
    Installed,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Updater {
    pub status: Status,
    wake: Option<rune::Waker>,
    events: Option<mpsc::Receiver<Event>>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Updater {
    pub fn show_demo(&mut self, downloading: bool) {
        let package = Package {
            version: Version::new(3, 1, 0),
            url: String::new(),
            size: 0,
            digest: [0; 32],
        };
        self.status = if downloading {
            Status::Downloading(package, 54)
        } else {
            Status::Available(package)
        };
    }

    pub fn available(&self) -> bool {
        matches!(
            self.status,
            Status::Available(_) | Status::Downloading(..) | Status::Ready(..)
        )
    }

    pub fn setup(&mut self, wake: rune::Waker) {
        self.wake = Some(wake);
        self.check();
    }

    fn run(&mut self, work: impl FnOnce(&dyn Fn(Event)) -> Result<(), String> + Send + 'static) {
        let Some(wake) = self.wake.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        std::thread::spawn(move || {
            let publish = |event| {
                if tx.send(event).is_ok() {
                    wake();
                }
            };
            if let Err(error) = work(&publish) {
                publish(Event::Failed(error));
            }
        });
    }

    pub fn check(&mut self) {
        if self.wake.is_none() || self.events.is_some() {
            return;
        }
        if package_suffix().is_none() {
            self.status = Status::Unsupported;
            return;
        }
        self.status = Status::Checking;
        self.run(|publish| {
            publish(Event::Checked(check()?));
            Ok(())
        });
    }

    pub fn download(&mut self) {
        if self.wake.is_none() {
            return;
        }
        let Status::Available(package) = &self.status else {
            return;
        };
        let package = package.clone();
        self.status = Status::Downloading(package.clone(), 0);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&cancel));
        self.run(move |publish| {
            publish(Event::Ready(download(&package, &cancel, publish)?));
            Ok(())
        });
    }

    pub fn cancel(&mut self) {
        if let Status::Downloading(package, _) = &self.status {
            if let Some(cancel) = self.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.events = None;
            self.status = Status::Available(package.clone());
        }
    }

    pub fn install(&mut self) {
        if !matches!(self.status, Status::Ready(..)) {
            return;
        }
        let Status::Ready(package, file) = std::mem::replace(&mut self.status, Status::Installing)
        else {
            unreachable!()
        };
        self.run(move |publish| {
            install(file, package.version)?;
            publish(Event::Installed);
            Ok(())
        });
    }

    pub fn poll(&mut self, tx: &mut rune::Tx) -> bool {
        let mut changed = false;
        while let Some(event) = self
            .events
            .as_ref()
            .and_then(|events| events.try_recv().ok())
        {
            changed = true;
            match event {
                Event::Progress(percent) => {
                    if let Status::Downloading(_, value) = &mut self.status {
                        *value = percent;
                    }
                    continue;
                }
                Event::Checked(Some(package)) => self.status = Status::Available(package),
                Event::Checked(None) => self.status = Status::Current,
                Event::Ready(file) => {
                    if let Status::Downloading(package, _) = &self.status {
                        self.status = Status::Ready(package.clone(), file);
                    }
                }
                Event::Installed => tx.quit(),
                Event::Failed(error) => {
                    eprintln!("update: {error}");
                    self.status = Status::Error;
                }
            }
            self.events = None;
            self.cancel = None;
        }
        changed
    }
}

fn client(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .user_agent(concat!("EngineRoom/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(timeout)
        .build()
        .map_err(|error| error.to_string())
}

fn package_suffix() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && std::env::var_os("APPIMAGE").is_some()
    {
        Some(".AppImage")
    } else if cfg!(all(windows, target_arch = "x86_64")) && !cfg!(debug_assertions) {
        Some(".exe")
    } else {
        None
    }
}

fn check() -> Result<Option<Package>, String> {
    let Some(suffix) = package_suffix() else {
        return Ok(None);
    };
    let response = client(Duration::from_secs(20))?
        .get(LATEST)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let release: Release =
        serde_json::from_reader(response.take(1024 * 1024)).map_err(|error| error.to_string())?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|error| error.to_string())?;
    select_package(release, &current, suffix)
}

fn select_package(
    release: Release,
    current: &Version,
    suffix: &str,
) -> Result<Option<Package>, String> {
    let version = Version::parse(release.tag_name.trim_start_matches('v'))
        .map_err(|error| error.to_string())?;
    if release.draft || release.prerelease || !version.pre.is_empty() || version <= *current {
        return Ok(None);
    }
    let mut packages = release
        .assets
        .into_iter()
        .filter(|asset| asset.name.ends_with(suffix));
    let asset = packages.next().ok_or("Pacote da plataforma indisponível")?;
    let prefix = format!("{REPO}{}/", release.tag_name);
    if packages.next().is_some()
        || !asset.browser_download_url.starts_with(&prefix)
        || asset.size == 0
        || asset.size > MAX_PACKAGE
    {
        return Err("Pacote de atualização inválido".into());
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .ok_or("Pacote sem SHA-256")?;
    let mut hash = [0; 32];
    hex::decode_to_slice(digest, &mut hash).map_err(|error| error.to_string())?;
    Ok(Some(Package {
        version,
        url: asset.browser_download_url,
        size: asset.size,
        digest: hash,
    }))
}

fn download(
    package: &Package,
    cancel: &AtomicBool,
    publish: &dyn Fn(Event),
) -> Result<NamedTempFile, String> {
    let mut file = staging_file().map_err(|error| error.to_string())?;
    let mut response = client(Duration::from_secs(300))?
        .get(&package.url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| error.to_string())?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut total = 0;
    let mut progress = 0;
    let mut bytes = [0; 32 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Download cancelado".into());
        }
        let length = response
            .read(&mut bytes)
            .map_err(|error| error.to_string())?;
        if length == 0 {
            break;
        }
        total += length as u64;
        if total > package.size {
            return Err("Tamanho do pacote inválido".into());
        }
        hash.update(&bytes[..length]);
        file.write_all(&bytes[..length])
            .map_err(|error| error.to_string())?;
        let percent = (total * 100 / package.size) as u8;
        if percent != progress {
            progress = percent;
            publish(Event::Progress(percent));
        }
    }
    if total != package.size || hash.finish().as_ref() != package.digest {
        return Err("Falha na verificação SHA-256 do pacote".into());
    }
    file.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    Ok(file)
}

fn staging_file() -> std::io::Result<NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".engineroom-update-");
    if let Some(path) = appimage() {
        builder.tempfile_in(
            path.parent()
                .ok_or_else(|| std::io::Error::other("AppImage sem diretório"))?,
        )
    } else {
        builder.suffix(".exe").tempfile()
    }
}

fn appimage() -> Option<PathBuf> {
    cfg!(target_os = "linux")
        .then(|| std::env::var_os("APPIMAGE"))
        .flatten()
        .map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn install(file: NamedTempFile, version: Version) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let path = appimage()
        .filter(|path| path.is_absolute())
        .ok_or("AppImage indisponível")?;
    let old = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
    if !old.is_file() {
        return Err("O AppImage precisa ser um arquivo regular".into());
    }
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(
            old.permissions().mode() & 0o777,
        ))
        .map_err(|error| error.to_string())?;
    let mut backup =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("AppImage sem diretório")?)
            .map_err(|error| error.to_string())?;
    let mut original = std::fs::File::open(&path).map_err(|error| error.to_string())?;
    std::io::copy(&mut original, &mut backup).map_err(|error| error.to_string())?;
    backup
        .as_file()
        .set_permissions(old.permissions())
        .map_err(|error| error.to_string())?;
    file.persist(&path).map_err(|error| error.to_string())?;
    *APPIMAGE_RELAUNCH
        .lock()
        .map_err(|error| error.to_string())? = Some((path, backup, version));
    Ok(())
}

#[cfg(target_os = "linux")]
static APPIMAGE_RELAUNCH: std::sync::Mutex<Option<(PathBuf, NamedTempFile, Version)>> =
    std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
pub(crate) fn launch_appimage() -> Result<(), String> {
    let Some((path, backup, version)) = APPIMAGE_RELAUNCH
        .lock()
        .map_err(|error| error.to_string())?
        .take()
    else {
        return Ok(());
    };
    let mut command = std::process::Command::new(&path);
    command.env_remove("APPIMAGE").env_remove("APPDIR");
    let mut probe = std::process::Command::new(&path);
    probe.env_remove("APPIMAGE").env_remove("APPDIR");
    let result = verify_version(probe, &version).and_then(|()| {
        command.spawn().map_err(|error| error.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        backup
            .persist(&path)
            .map_err(|restore| format!("{error}; restauração: {restore}"))?;
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn install(file: NamedTempFile, version: Version) -> Result<(), String> {
    *WINDOWS_INSTALLER
        .lock()
        .map_err(|error| error.to_string())? = Some((file, version));
    Ok(())
}

#[cfg(windows)]
static WINDOWS_INSTALLER: std::sync::Mutex<Option<(NamedTempFile, Version)>> =
    std::sync::Mutex::new(None);

#[cfg(windows)]
pub(crate) fn finish_windows_update() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let Some((file, version)) = WINDOWS_INSTALLER
        .lock()
        .map_err(|error| error.to_string())?
        .take()
    else {
        return Ok(());
    };
    let app = std::env::current_exe().map_err(|error| error.to_string())?;
    let destination = app.parent().ok_or("Diretório do EngineRoom indisponível")?;
    let (handle, installer) = file.keep().map_err(|error| error.to_string())?;
    drop(handle);

    // Windows keeps the running executable locked until the process exits.
    // The helper waits for that process, then owns the staged installer's cleanup.
    let result = std::process::Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", WINDOWS_UPDATE])
        .env("ENGINEROOM_UPDATE_PID", std::process::id().to_string())
        .env("ENGINEROOM_UPDATE_INSTALLER", &installer)
        .env("ENGINEROOM_UPDATE_APP", &app)
        .env("ENGINEROOM_UPDATE_DESTINATION", destination)
        .env("ENGINEROOM_UPDATE_VERSION", version.to_string())
        .spawn();
    if let Err(error) = result {
        let _ = std::fs::remove_file(installer);
        return Err(error.to_string());
    }
    Ok(())
}

#[cfg(windows)]
const WINDOWS_UPDATE: &str = r#"
$ErrorActionPreference = 'Stop'
$installer = $env:ENGINEROOM_UPDATE_INSTALLER
$app = $env:ENGINEROOM_UPDATE_APP
$version = $env:ENGINEROOM_UPDATE_VERSION
try {
    $parent = Get-Process -Id ([int]$env:ENGINEROOM_UPDATE_PID) -ErrorAction SilentlyContinue
    if ($null -ne $parent) { $parent.WaitForExit() }

    # NSIS expects /D= to be last, with an unquoted destination even when it has spaces.
    $setup = New-Object System.Diagnostics.ProcessStartInfo
    $setup.FileName = $installer
    $setup.Arguments = '/S /D=' + $env:ENGINEROOM_UPDATE_DESTINATION
    $setup.UseShellExecute = $false
    $setup.CreateNoWindow = $true
    $install = [System.Diagnostics.Process]::Start($setup)
    $install.WaitForExit()
    if ($install.ExitCode -ne 0) { throw "NSIS exited with code $($install.ExitCode)" }

    $launch = New-Object System.Diagnostics.ProcessStartInfo
    $launch.FileName = $app
    $launch.UseShellExecute = $false
    $launch.CreateNoWindow = $true
    $launch.Arguments = '--verify-update-version ' + $version
    $probe = [System.Diagnostics.Process]::Start($launch)
    if (!$probe.WaitForExit(15000)) {
        $probe.Kill()
        throw 'Timed out verifying the installed version'
    }
    if ($probe.ExitCode -ne 0) { throw 'Installed version differs from the release' }
    $launch.Arguments = ''
    [void][System.Diagnostics.Process]::Start($launch)
} finally {
    Remove-Item -LiteralPath $installer -ErrorAction SilentlyContinue
}
"#;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(any(target_os = "linux", windows))]
const VERIFY_VERSION_ARG: &str = "--verify-update-version";

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn verify_version_request() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new(VERIFY_VERSION_ARG)) {
        let matches =
            args.next().as_deref() == Some(std::ffi::OsStr::new(env!("CARGO_PKG_VERSION")));
        std::process::exit(i32::from(!matches));
    }
}

#[cfg(target_os = "linux")]
fn verify_version(mut command: std::process::Command, version: &Version) -> Result<(), String> {
    let mut child = command
        .arg(VERIFY_VERSION_ARG)
        .arg(version.to_string())
        .spawn()
        .map_err(|error| error.to_string())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("A versão instalada não corresponde à atualização".into()),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Não foi possível confirmar a versão instalada".into());
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn install(_file: NamedTempFile, _version: Version) -> Result<(), String> {
    Err("Instalação automática indisponível nesta plataforma".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: "engineroom-rune_x86_64.AppImage".into(),
                browser_download_url: format!("{REPO}{tag}/engineroom-rune_x86_64.AppImage"),
                size: 1234,
                digest: Some(format!("sha256:{}", "01".repeat(32))),
            }],
        }
    }

    #[test]
    fn selects_only_newer_stable_releases() {
        let current = Version::new(3, 9, 0);
        for tag in ["v3.8.9", "v3.9.0", "v4.0.0-rc.1"] {
            assert!(
                select_package(release(tag), &current, ".AppImage")
                    .unwrap()
                    .is_none()
            );
        }
        let package = select_package(release("v3.10.0"), &current, ".AppImage")
            .unwrap()
            .unwrap();
        assert_eq!(package.version, Version::new(3, 10, 0));
        assert_eq!(package.digest, [1; 32]);
    }

    #[test]
    fn rejects_missing_checksums_and_external_assets() {
        let current = Version::new(3, 0, 0);
        let mut candidate = release("v4.0.0");
        candidate.assets[0].digest = None;
        assert!(select_package(candidate, &current, ".AppImage").is_err());
        let mut candidate = release("v4.0.0");
        candidate.assets[0].browser_download_url = "https://example.com/file.AppImage".into();
        assert!(select_package(candidate, &current, ".AppImage").is_err());
    }
}
