use eframe::egui::{self, Color32, RichText};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

const REPO: &str = "BallisticOK/PioneerRetro";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Debug)]
struct Release {
    version: String,
    notes: String,
    size: u64,
    digest: String,
    name: String,
    installed: bool,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<ApiAsset>,
}
#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    size: u64,
    digest: Option<String>,
}

pub(crate) fn version(value: &str) -> Option<[u32; 3]> {
    let parts: Vec<_> = value.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some([
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ])
}

fn installed(target: &Path) -> bool {
    target
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("pioneer-retro.exe"))
        && target
            .parent()
            .is_some_and(|dir| dir.join("unins000.exe").is_file())
}

fn parse_release(api: ApiRelease, is_installed: bool) -> Result<Option<Release>, String> {
    let tag = api
        .tag_name
        .strip_prefix('v')
        .ok_or("Unexpected release tag")?;
    let remote = version(tag).ok_or("Invalid release version")?;
    if api.draft || api.prerelease || remote <= version(VERSION).expect("valid package version") {
        return Ok(None);
    }
    let name = if is_installed {
        format!("PioneerRetro-Setup-{tag}-x64.exe")
    } else {
        format!("PioneerRetro-{tag}-x64.exe")
    };
    let asset = api
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or("Matching Windows package is missing")?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Release package has no valid SHA-256 digest")?;
    if asset.size == 0 || asset.size > 512 * 1024 * 1024 {
        return Err("Unexpected package size".into());
    }
    Ok(Some(Release {
        version: tag.into(),
        notes: api.body.unwrap_or_default(),
        size: asset.size,
        digest: digest.to_ascii_lowercase(),
        name,
        installed: is_installed,
    }))
}

fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(NO_WINDOW);
    cmd
}

fn curl() -> Command {
    let mut cmd = command(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join("curl.exe"),
    );
    cmd.args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
    ]);
    cmd
}

fn check() -> Result<Option<Release>, String> {
    let output = curl()
        .args([
            "--max-time",
            "40",
            "--max-filesize",
            "2097152",
            "--header",
            "Accept: application/vnd.github+json",
            "--user-agent",
            "PioneerRetro-UpdateCenter",
            &format!("https://api.github.com/repos/{REPO}/releases/latest"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Release server: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let api = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let target = std::env::current_exe().map_err(|e| e.to_string())?;
    parse_release(api, installed(&target))
}

fn hash(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

enum Event {
    Checked(Option<Release>),
    Progress(u64),
    Verifying,
    Ready(PathBuf),
    Error(String),
}

fn download(release: &Release, events: &Sender<Event>) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!(
        "PioneerRetro-update-{:016x}",
        rand::random::<u64>()
    ));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&release.name);
    let result = (|| {
        let url = format!(
            "https://github.com/{REPO}/releases/download/v{}/{}",
            release.version, release.name
        );
        let mut child = curl()
            .args([
                "--max-time",
                "900",
                "--max-filesize",
                &release.size.to_string(),
                "--output",
            ])
            .arg(&path)
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        loop {
            if let Ok(meta) = fs::metadata(&path) {
                let _ = events.send(Event::Progress(meta.len()));
            }
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err(format!("Package download failed ({status})"));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        let _ = events.send(Event::Verifying);
        if fs::metadata(&path).map_err(|e| e.to_string())?.len() != release.size
            || hash(&path).map_err(|e| e.to_string())? != release.digest
        {
            return Err("Package integrity check failed".into());
        }
        Ok(path.clone())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

#[derive(PartialEq, Eq)]
enum Stage {
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Verifying,
    Ready,
    Failed,
}

pub struct Updater {
    stage: Stage,
    release: Option<Release>,
    receiver: Option<Receiver<Event>>,
    bytes: u64,
    started: Instant,
    last_check: Option<Instant>,
    package: Option<PathBuf>,
    error: String,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            release: None,
            receiver: None,
            bytes: 0,
            started: Instant::now(),
            last_check: None,
            package: None,
            error: String::new(),
        }
    }
}

impl Updater {
    fn start_check(&mut self) {
        self.stage = Stage::Checking;
        self.last_check = Some(Instant::now());
        self.release = None;
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        std::thread::spawn(move || {
            let event = match check() {
                Ok(r) => Event::Checked(r),
                Err(e) => Event::Error(e),
            };
            let _ = tx.send(event);
        });
    }

    fn start_download(&mut self) {
        let Some(release) = self.release.clone() else {
            return;
        };
        self.stage = Stage::Downloading;
        self.started = Instant::now();
        self.bytes = 0;
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        std::thread::spawn(move || {
            let event = match download(&release, &tx) {
                Ok(p) => Event::Ready(p),
                Err(e) => Event::Error(e),
            };
            let _ = tx.send(event);
        });
    }

    pub fn tick(&mut self, automatic: bool) -> bool {
        let mut notify = false;
        if let Some(rx) = &self.receiver {
            for event in rx.try_iter() {
                match event {
                    Event::Checked(Some(release)) => {
                        self.release = Some(release);
                        self.stage = Stage::Available;
                        notify = true;
                    }
                    Event::Checked(None) => self.stage = Stage::Current,
                    Event::Progress(n) => self.bytes = n,
                    Event::Verifying => self.stage = Stage::Verifying,
                    Event::Ready(path) => {
                        self.package = Some(path);
                        self.stage = Stage::Ready;
                    }
                    Event::Error(e) => {
                        self.error = e;
                        self.stage = Stage::Failed;
                    }
                }
            }
        }
        if !matches!(
            self.stage,
            Stage::Checking | Stage::Downloading | Stage::Verifying
        ) {
            self.receiver = None;
        }
        if automatic
            && matches!(self.stage, Stage::Idle | Stage::Current | Stage::Failed)
            && self.last_check.is_none_or(|t| t.elapsed() >= INTERVAL)
        {
            self.start_check();
        }
        notify
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, automatic: &mut bool) -> bool {
        let cyan = Color32::from_rgb(50, 207, 255);
        let green = Color32::from_rgb(92, 230, 158);
        let mut restart = false;
        egui::Frame::new()
            .fill(Color32::from_rgb(5, 15, 23))
            .stroke(egui::Stroke::new(1_f32, Color32::from_rgb(32, 78, 99)))
            .corner_radius(8.)
            .inner_margin(14.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("RETRO  /  SOFTWARE UPDATE")
                            .monospace()
                            .strong()
                            .color(cyan),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("STABLE CHANNEL")
                                .monospace()
                                .small()
                                .color(green),
                        );
                    });
                });
                ui.separator();
                let (label, detail) = match self.stage {
                    Stage::Idle => ("Update center", "Check for the latest receiver software."),
                    Stage::Checking => ("Scanning update channel", "Contacting GitHub Releases..."),
                    Stage::Current => (
                        "System up to date",
                        "You are running the latest stable software.",
                    ),
                    Stage::Available => (
                        "New software available",
                        "Download the verified package while listening.",
                    ),
                    Stage::Downloading => (
                        "Downloading software",
                        "Your receiver remains available during download.",
                    ),
                    Stage::Verifying => (
                        "Verifying package",
                        "Validating SHA-256 integrity and file size.",
                    ),
                    Stage::Ready => (
                        "Ready to install",
                        "Your receiver will restart to apply the update.",
                    ),
                    Stage::Failed => ("Update interrupted", self.error.as_str()),
                };
                ui.label(RichText::new(label).size(25.).strong().color(cyan));
                ui.label(detail);
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("INSTALLED  v{VERSION}")).monospace());
                    if let Some(r) = &self.release {
                        ui.label(
                            RichText::new(format!("  >  AVAILABLE  v{}", r.version))
                                .monospace()
                                .color(green),
                        );
                    }
                });
                if let Some(r) = &self.release {
                    ui.label(format!(
                        "{} package  /  {:.1} MiB",
                        if r.installed { "Setup" } else { "Portable" },
                        r.size as f64 / 1048576.
                    ));
                    let progress = match self.stage {
                        Stage::Ready | Stage::Verifying => 1.,
                        _ => (self.bytes as f64 / r.size as f64).clamp(0., 1.) as f32,
                    };
                    if matches!(
                        self.stage,
                        Stage::Downloading | Stage::Verifying | Stage::Ready
                    ) {
                        ui.add(
                            egui::ProgressBar::new(progress)
                                .fill(cyan)
                                .show_percentage()
                                .animate(self.stage != Stage::Ready),
                        );
                        if self.stage == Stage::Downloading {
                            let speed = self.bytes as f64
                                / self.started.elapsed().as_secs_f64().max(0.1)
                                / 1048576.;
                            ui.label(format!(
                                "{:.1} / {:.1} MiB   |   {:.1} MiB/s",
                                self.bytes as f64 / 1048576.,
                                r.size as f64 / 1048576.,
                                speed
                            ));
                        }
                    }
                    if self.stage == Stage::Ready {
                        ui.colored_label(green, "SHA-256 VERIFIED  /  READY");
                    }
                    if !r.notes.trim().is_empty() {
                        ui.add_space(6.);
                        ui.label(RichText::new("RELEASE NOTES").monospace().color(cyan));
                        egui::ScrollArea::vertical()
                            .id_salt("update-notes")
                            .max_height(108.)
                            .show(ui, |ui| {
                                ui.label(&r.notes);
                            });
                    }
                }
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    match self.stage {
                        Stage::Idle | Stage::Current | Stage::Failed => {
                            if ui.button("CHECK FOR UPDATES").clicked() {
                                self.start_check();
                            }
                            if self.stage == Stage::Failed
                                && self.release.is_some()
                                && ui.button("RETRY DOWNLOAD").clicked()
                            {
                                self.start_download();
                            }
                        }
                        Stage::Available => {
                            if ui.button("DOWNLOAD UPDATE").clicked() {
                                self.start_download();
                            }
                        }
                        Stage::Ready => {
                            if ui
                                .button(RichText::new("INSTALL & RESTART").color(green).strong())
                                .clicked()
                            {
                                match self.launch() {
                                    Ok(()) => restart = true,
                                    Err(e) => {
                                        self.error = e;
                                        self.stage = Stage::Failed;
                                    }
                                }
                            }
                        }
                        _ => {
                            ui.spinner();
                        }
                    }
                    ui.hyperlink_to(
                        "Release history",
                        format!("https://github.com/{REPO}/releases"),
                    );
                });
                ui.checkbox(automatic, "Automatically check for updates");
                ui.label(
                    RichText::new("Your library, presets and preferences are retained.")
                        .small()
                        .weak(),
                );
            });
        restart
    }

    fn launch(&self) -> Result<(), String> {
        let release = self.release.as_ref().ok_or("No release selected")?;
        let package = self.package.as_ref().ok_or("No verified package")?;
        let target = std::env::current_exe().map_err(|e| e.to_string())?;
        let helper = package.with_file_name("update-helper.exe");
        fs::copy(&target, &helper).map_err(|e| e.to_string())?;
        command(&helper)
            .arg("--apply-update")
            .arg(&target)
            .arg(package)
            .arg(&release.digest)
            .arg(std::process::id().to_string())
            .arg(if release.installed {
                "setup"
            } else {
                "portable"
            })
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn wait_for_exit(pid: u32) -> Result<(), String> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
    if let Ok(handle) = handle {
        let result = unsafe { WaitForSingleObject(handle, 60000) };
        let _ = unsafe { CloseHandle(handle) };
        if result.0 != 0 {
            return Err("Receiver did not exit in time".into());
        }
    }
    Ok(())
}

fn apply(target: &Path, package: &Path, digest: &str, pid: u32, mode: &str) -> Result<(), String> {
    if hash(package).map_err(|e| e.to_string())? != digest {
        return Err("Package verification failed".into());
    }
    wait_for_exit(pid)?;
    if mode == "setup" && installed(target) {
        let dir = target.parent().ok_or("Invalid installation directory")?;
        let status = command(package)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
                "/NORESTARTAPPLICATIONS",
            ])
            .arg(format!("/DIR={}", dir.display()))
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("Installer exited with {status}"));
        }
    } else if mode == "portable" {
        let suffix = format!("{:016x}", rand::random::<u64>());
        let staged = target.with_extension(format!("update-{suffix}"));
        let backup = target.with_extension(format!("backup-{suffix}"));
        fs::copy(package, &staged).map_err(|e| e.to_string())?;
        if let Err(e) = fs::rename(target, &backup) {
            let _ = fs::remove_file(&staged);
            return Err(e.to_string());
        }
        if let Err(e) = fs::rename(&staged, target) {
            let rollback = fs::rename(&backup, target);
            let _ = fs::remove_file(&staged);
            return Err(format!("Replacement failed: {e}. Restore: {rollback:?}"));
        }
        if let Err(e) = command(target).env("PIONEER_RETRO_UPDATED_FROM", VERSION).spawn() {
            let _ = fs::remove_file(target);
            let restored = fs::rename(&backup, target);
            return Err(format!(
                "Updated receiver failed to launch: {e}. Restore: {restored:?}"
            ));
        }
        let _ = fs::remove_file(backup);
        return Ok(());
    } else {
        return Err("Invalid installation type".into());
    }
    command(target).env("PIONEER_RETRO_UPDATED_FROM", VERSION).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn handle_helper() -> bool {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_none_or(|v| v != "--apply-update") {
        return false;
    }
    if args.len() != 7 {
        return true;
    }
    let target = PathBuf::from(&args[2]);
    let package = PathBuf::from(&args[3]);
    let digest = args[4].to_string_lossy();
    let Some(pid) = args[5].to_str().and_then(|p| p.parse().ok()) else {
        return true;
    };
    if let Err(e) = apply(&target, &package, &digest, pid, &args[6].to_string_lossy()) {
        let _ = fs::write(package.with_file_name("update-error.txt"), &e);
        let _ = rfd::MessageDialog::new()
            .set_title("Pioneer Retro update")
            .set_description(&e)
            .show();
        let _ = command(&target).spawn();
    } else {
        let _ = fs::remove_file(package);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_compare_numerically() {
        assert!(version("0.2.10") > version("0.2.9"));
        assert_eq!(version("1.2.3-beta"), None);
    }
    #[test]
    fn selects_correct_package_and_rejects_missing_digest() {
        let asset = |name: &str, digest| ApiAsset {
            name: name.into(),
            size: 10,
            digest,
        };
        let valid = Some(format!("sha256:{}", "a".repeat(64)));
        let api = ApiRelease {
            tag_name: "v99.0.0".into(),
            body: None,
            draft: false,
            prerelease: false,
            assets: vec![
                asset("PioneerRetro-99.0.0-x64.exe", valid.clone()),
                asset("PioneerRetro-Setup-99.0.0-x64.exe", valid),
            ],
        };
        assert_eq!(
            parse_release(api, true).unwrap().unwrap().name,
            "PioneerRetro-Setup-99.0.0-x64.exe"
        );
        let api = ApiRelease {
            tag_name: "v99.0.0".into(),
            body: None,
            draft: false,
            prerelease: false,
            assets: vec![asset("PioneerRetro-99.0.0-x64.exe", None)],
        };
        assert!(parse_release(api, false).is_err());
    }
}
