//! Windows: looking for a newer Windup, fetching its setup file and handing
//! over to it. What to look for and when is decided in `windup_core::update`.
//!
//! The setup file is the installer people download by hand. Started with
//! `--update <our pid>` it waits for this Windup to be gone, installs without
//! being asked again (Windows still asks for permission) and starts the new
//! version; see `setup.rs`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use eframe::egui;
use windup_core::install::installed_path;
use windup_core::update::{self, Asset, Release, UpdateConfig, UpdateState, Version};

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// The setup file carries FFmpeg, so it is large on a slow line.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// GitHub's reply is tens of kilobytes.
const MAX_REPLY: u64 = 4 * 1024 * 1024;

enum News {
    Checked(Result<Option<Release>, String>),
    Received(u64),
    /// The setup file is here; `None` when the download was cancelled.
    Fetched(Result<Option<PathBuf>, String>),
}

pub struct Updater {
    pub state: UpdateState,
    /// Whether the setup file can replace this copy (not a portable one).
    pub installed: bool,
    news: Option<Receiver<News>>,
    cancel: Arc<AtomicBool>,
    /// The setup file, downloaded and not started yet.
    ready: Option<PathBuf>,
}

/// What `poll` wants done.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The tray should tell about this version.
    Tell(Version),
    /// The setup file runs and waits for this process to end.
    Quit,
}

impl Updater {
    pub fn new(config: &UpdateConfig) -> Self {
        // What an earlier update left behind. Not while it may still be
        // running: a file in use cannot be deleted, and is tried again later.
        let _ = std::fs::remove_dir_all(download_dir());
        let program_files = std::env::var("ProgramFiles").ok();
        Self {
            state: config
                .offer(Version::current())
                .map_or(UpdateState::Idle, |r| UpdateState::Available(r.clone())),
            installed: std::env::current_exe().is_ok_and(|exe| {
                update::is_installed_copy(&exe, installed_path(program_files.as_deref()).as_deref())
            }),
            news: None,
            cancel: Arc::default(),
            ready: None,
        }
    }

    /// Every frame: the automatic check when it is due, and a worker's news.
    /// `in_use` while a capture or recording is under way, which an update
    /// must not end.
    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        config: &mut UpdateConfig,
        in_use: bool,
    ) -> Option<Event> {
        if !in_use && let Some(setup) = self.ready.take() {
            return match start_setup(&setup) {
                Ok(()) => {
                    if let Some(r) = self.state.release().cloned() {
                        self.state = UpdateState::Installing(r);
                    }
                    Some(Event::Quit)
                }
                Err(e) => {
                    self.fail(format!("The installer could not be started: {e}"));
                    None
                }
            };
        }
        if let Some(wait) = config.due_in(now()) {
            if wait == 0 && !self.state.busy() {
                self.check(ctx, config);
            }
            // Windup sits in the tray for days without a frame of its own.
            // Never longer than an hour, because a sleeping PC's clock jumps.
            ctx.request_repaint_after(Duration::from_secs(wait.clamp(60, 3600)));
        }

        loop {
            let news = match self.news.as_ref()?.try_recv() {
                Ok(news) => news,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.news = None;
                    if self.state.busy() {
                        self.fail("The update stopped unexpectedly.".to_string());
                    }
                    return None;
                }
            };
            match news {
                News::Checked(Ok(found)) => {
                    self.news = None;
                    config.found = found.filter(|r| r.version > Version::current());
                    let Some(release) = config.found.clone() else {
                        self.state = UpdateState::UpToDate;
                        return None;
                    };
                    let version = release.version;
                    self.state = UpdateState::Available(release);
                    if config.told == Some(version) {
                        return None;
                    }
                    config.told = Some(version);
                    return Some(Event::Tell(version));
                }
                News::Checked(Err(why)) => {
                    self.news = None;
                    // A release found earlier is still there to be installed.
                    self.state = UpdateState::Failed {
                        why,
                        release: config.offer(Version::current()).cloned(),
                    };
                    return None;
                }
                News::Received(bytes) => {
                    if let UpdateState::Downloading { received, .. } = &mut self.state {
                        *received = bytes;
                    }
                }
                News::Fetched(Ok(Some(setup))) => {
                    self.news = None;
                    if let Some(r) = self.state.release().cloned() {
                        self.state = UpdateState::Ready(r);
                    }
                    self.ready = Some(setup);
                    ctx.request_repaint();
                    return None;
                }
                News::Fetched(Ok(None)) => {
                    self.news = None;
                    if let Some(r) = self.state.release().cloned() {
                        self.state = UpdateState::Available(r);
                    }
                    return None;
                }
                News::Fetched(Err(why)) => {
                    self.news = None;
                    self.fail(why);
                    return None;
                }
            }
        }
    }

    pub fn check(&mut self, ctx: &egui::Context, config: &mut UpdateConfig) {
        if self.state.busy() {
            return;
        }
        // When it goes out, not when it is answered: failures must not turn
        // into a run of retries.
        config.last_check = now();
        self.state = UpdateState::Checking;
        self.spawn(ctx, |tell, _| {
            tell(News::Checked(latest()));
        });
    }

    /// Downloads the offered release's setup file and runs it.
    pub fn install(&mut self, ctx: &egui::Context) {
        if self.state.busy() || !self.installed {
            return;
        }
        let Some(release) = self.state.release().cloned() else {
            return;
        };
        let Some(asset) = release.setup.clone() else {
            return;
        };
        self.state = UpdateState::Downloading {
            release,
            received: 0,
        };
        self.spawn(ctx, move |tell, cancel| {
            let fetched = fetch(&asset, &download_dir(), cancel, &|n| {
                tell(News::Received(n));
            });
            tell(News::Fetched(fetched));
        });
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn fail(&mut self, why: String) {
        log::warn!("update: {why}");
        self.state = UpdateState::Failed {
            why,
            release: self.state.release().cloned(),
        };
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce(&dyn Fn(News), &AtomicBool) + Send + 'static,
    ) {
        let (tx, rx): (Sender<News>, _) = channel();
        self.news = Some(rx);
        self.cancel = Arc::default();
        let cancel = Arc::clone(&self.cancel);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("windup-update".into())
            .spawn(move || {
                let tell = |news| {
                    let _ = tx.send(news);
                    ctx.request_repaint();
                };
                job(&tell, &cancel);
            });
        if let Err(e) = spawned {
            self.news = None;
            self.fail(format!("The update could not be started: {e}"));
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn download_dir() -> PathBuf {
    std::env::temp_dir().join("windup-update")
}

/// HTTPS only, across redirects too, through Windows' own TLS and
/// certificates (nothing to compile, and a company's proxy works).
fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        // GitHub refuses a request without one.
        .user_agent(format!("windup/{}", Version::current()))
        .build()
        .into()
}

fn latest() -> Result<Option<Release>, String> {
    let mut reply = agent(CHECK_TIMEOUT)
        .get(update::API)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    let status = reply.status().as_u16();
    if status != 200 {
        let left = reply
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok()?.parse().ok());
        return Err(update::refused(status, left));
    }
    let body = reply
        .body_mut()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_string()
        .map_err(|e| format!("GitHub's answer could not be read: {e}"))?;
    update::newest(&body, std::env::consts::ARCH)
        .map_err(|e| format!("GitHub's answer could not be understood: {e}"))
}

/// The setup file in `dir`, whole and at the length GitHub gave. `None` when
/// cancelled.
fn fetch(
    asset: &Asset,
    dir: &Path,
    cancel: &AtomicBool,
    received: &dyn Fn(u64),
) -> Result<Option<PathBuf>, String> {
    let mut reply = agent(DOWNLOAD_TIMEOUT)
        .get(&asset.url)
        .call()
        .map_err(|e| format!("The update could not be downloaded: {e}"))?;
    let status = reply.status().as_u16();
    if status != 200 {
        return Err(format!("GitHub answered {status} for {}.", asset.name));
    }
    let reader = reply
        .body_mut()
        .with_config()
        // One byte too many is already wrong.
        .limit(asset.size + 1)
        .reader();
    save(reader, asset, dir, cancel, received)
}

fn save(
    mut from: impl Read,
    asset: &Asset,
    dir: &Path,
    cancel: &AtomicBool,
    received: &dyn Fn(u64),
) -> Result<Option<PathBuf>, String> {
    let unwritable = |e: std::io::Error| format!("The update could not be saved: {e}");
    // A folder of its own with nothing else in it: a program loads libraries
    // from beside itself.
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(unwritable)?;
    let path = dir.join(&asset.name);
    let mut file = std::fs::File::create(&path).map_err(unwritable)?;
    let mut chunk = vec![0u8; 64 * 1024];
    let (mut total, mut percent) = (0u64, 0);
    let outcome = loop {
        if cancel.load(Ordering::Relaxed) {
            break Ok(None);
        }
        let n = match from.read(&mut chunk) {
            Ok(n) => n,
            Err(e) => break Err(format!("The download stopped: {e}")),
        };
        if n == 0 {
            break if total == asset.size {
                file.sync_all().map_err(unwritable).map(|()| Some(()))
            } else {
                Err(format!(
                    "The download was {total} bytes instead of {}, so it was thrown away.",
                    asset.size
                ))
            };
        }
        if let Err(e) = file.write_all(&chunk[..n]) {
            break Err(unwritable(e));
        }
        total += n as u64;
        // One frame a percent, not one a chunk.
        if total * 100 / asset.size.max(1) != percent {
            percent = total * 100 / asset.size.max(1);
            received(total);
        }
    };
    // Closed before it is run or deleted.
    drop(file);
    if !matches!(outcome, Ok(Some(()))) {
        let _ = std::fs::remove_file(&path);
    }
    outcome.map(|done| done.map(|()| path))
}

fn start_setup(setup: &Path) -> std::io::Result<()> {
    std::process::Command::new(setup)
        .arg(update::UPDATE_FLAG)
        .arg(std::process::id().to_string())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(size: u64) -> Asset {
        Asset {
            name: "setup.exe".into(),
            size,
            url: "https://example.com".into(),
        }
    }

    fn dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("windup-update-test-{name}-{}", std::process::id()))
    }

    #[test]
    fn a_whole_download_is_kept() {
        let dir = dir("whole");
        let data = vec![7u8; 100_000];
        let last = std::cell::Cell::new(0);
        let got = save(
            &data[..],
            &asset(data.len() as u64),
            &dir,
            &AtomicBool::new(false),
            &|n| last.set(n),
        );
        let path = got.unwrap().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        assert_eq!(last.get(), data.len() as u64);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_download_of_the_wrong_length_or_cancelled_leaves_no_file() {
        let dir = dir("short");
        let data = [7u8; 10];
        for size in [9, 11] {
            let got = save(
                &data[..],
                &asset(size),
                &dir,
                &AtomicBool::new(false),
                &|_| {},
            );
            assert!(got.is_err());
        }
        let got = save(&data[..], &asset(10), &dir, &AtomicBool::new(true), &|_| {});
        assert_eq!(got, Ok(None));
        assert!(!dir.join("setup.exe").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
