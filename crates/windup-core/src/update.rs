//! Updating an installed Windup on Windows: the parts that can be decided and
//! tested without a network. (On Linux the packages add the Spillebulle
//! archive, so the system's own updates bring new versions.)
//!
//! The house rules, as in Umber, Muster and Heft:
//!
//! - No request until the user has said yes once ([`UpdateConfig::check`]).
//! - At most one automatic check per [`BETWEEN_CHECKS`]: GitHub allows sixty
//!   an hour from one address, shared by everything on the network.
//! - Only a copy the installer made is replaced, by running the newer setup
//!   file. A portable one is pointed at the release page.
//! - A download is used only over HTTPS and at the exact length GitHub gave.
//!   Releases are not signed, so nothing may claim more than that.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;

/// The release list. Not `/releases/latest`: that is newest by date, and the
/// repository also has releases that are not Windup (`ffmpeg-…`).
pub const API: &str = "https://api.github.com/repos/Spillebulle/Windup/releases?per_page=20";

/// Seconds between automatic checks.
pub const BETWEEN_CHECKS: u64 = 6 * 60 * 60;

/// Started by an update: `--update <pid>` makes the setup file wait for that
/// Windup to be gone and then install without being asked again.
pub const UPDATE_FLAG: &str = "--update";

/// `major.minor.patch`. The field order is the comparison order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// This build's.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self {
            major: 0,
            minor: 0,
            patch: 0,
        })
    }

    /// Exactly three all-digit parts.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            // `u32::from_str` would accept a leading `+`.
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse().ok())
                .flatten()
        });
        let version = Self {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
        };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}

/// A release, cut down to what an update needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    /// Its page, with the notes.
    pub page: String,
    /// The setup file for this machine, if the release has one.
    pub setup: Option<Asset>,
}

/// What config.json keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// Whether to look for updates. `None` until the user has answered.
    pub check: Option<bool>,
    /// When the last check went out, in seconds since the epoch.
    pub last_check: u64,
    /// The newest release found, so it is still offered after a restart.
    pub found: Option<Release>,
    /// The version the tray has told about, so it tells once.
    pub told: Option<Version>,
}

impl UpdateConfig {
    /// Seconds until the next automatic check, `None` when there is to be
    /// none. A clock moved back must not lock the check out, so a last check
    /// in the future counts as long ago.
    pub fn due_in(&self, now: u64) -> Option<u64> {
        if self.check != Some(true) {
            return None;
        }
        Some(match now.checked_sub(self.last_check) {
            Some(since) => BETWEEN_CHECKS.saturating_sub(since),
            None => 0,
        })
    }

    /// The release found earlier, if it is still newer than `current`.
    pub fn offer(&self, current: Version) -> Option<&Release> {
        self.found.as_ref().filter(|r| r.version > current)
    }
}

/// The setup file's name in a release, as `packaging/windows/package.sh`
/// writes it. `None` on an architecture no release is built for.
pub fn setup_name(version: Version, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("windup-setup-{version}-{arch}.exe"))
}

/// The newest release in GitHub's reply, for a machine of `arch`
/// (`std::env::consts::ARCH`). Drafts, pre-releases and tags that are not
/// `v1.2.3` are passed over.
pub fn newest(json: &str, arch: &str) -> Result<Option<Release>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Raw {
        tag_name: String,
        html_url: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    let raw: Vec<Raw> = serde_json::from_str(json)?;
    Ok(raw
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease && r.html_url.starts_with("https://"))
        .filter_map(|r| {
            let version = Version::parse(r.tag_name.strip_prefix('v')?)?;
            // The whole name, not a suffix: it becomes a file name here.
            let wanted = setup_name(version, arch);
            let setup = r.assets.into_iter().find(|a| {
                Some(&a.name) == wanted.as_ref() && a.size > 0 && a.url.starts_with("https://")
            });
            Some(Release {
                version,
                page: r.html_url,
                setup,
            })
        })
        .max_by_key(|r| r.version))
}

/// Whether `exe` is the copy the installer put in place, which is the only
/// one the setup file would replace.
pub fn is_installed_copy(exe: &Path, installed: Option<&Path>) -> bool {
    installed.is_some_and(|i| {
        i.to_string_lossy()
            .eq_ignore_ascii_case(&exe.to_string_lossy())
    })
}

/// The process to wait for, if this setup was started by an update.
pub fn updating_pid<I: IntoIterator<Item = String>>(args: I) -> Option<u32> {
    let mut args = args.into_iter().skip_while(|a| a != UPDATE_FLAG);
    args.next()?;
    args.next()?.parse().ok()
}

/// Why GitHub did not give the release list, for the settings to say.
pub fn refused(status: u16, quota_left: Option<u64>) -> String {
    match status {
        403 | 429 if quota_left == Some(0) => {
            "GitHub allows a limited number of checks an hour from one network, and they are used up. Try again later."
                .to_string()
        }
        other => format!("GitHub answered {other} instead of the list of releases. Try again later."),
    }
}

/// Where looking for and fetching an update stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading {
        release: Release,
        received: u64,
    },
    /// Downloaded, and waiting for a capture or recording to be over.
    Ready(Release),
    /// The setup file is starting and Windup is about to close.
    Installing(Release),
    /// `release` is what can be tried again; `None` when the check failed.
    Failed {
        why: String,
        release: Option<Release>,
    },
}

impl UpdateState {
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Ready(_) | Self::Installing(_)
        )
    }

    /// The release this is about.
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Available(r) | Self::Ready(r) | Self::Installing(r) => Some(r),
            Self::Downloading { release, .. } => Some(release),
            Self::Failed { release, .. } => release.as_ref(),
            Self::Idle | Self::Checking | Self::UpToDate => None,
        }
    }

    /// One line for the settings.
    pub fn line(&self) -> Option<String> {
        Some(match self {
            Self::Idle => return None,
            Self::Checking => "Looking for a newer version...".to_string(),
            Self::UpToDate => "This is the newest version.".to_string(),
            Self::Available(r) => format!("Windup {} is available.", r.version),
            Self::Downloading { release, received } => {
                let percent = release
                    .setup
                    .as_ref()
                    .map_or(0, |a| received.saturating_mul(100) / a.size.max(1));
                format!("Downloading Windup {}: {percent}%", release.version)
            }
            Self::Ready(r) => format!(
                "Windup {} is downloaded and installs when you are done capturing.",
                r.version
            ),
            Self::Installing(r) => format!("Closing to install Windup {}...", r.version),
            Self::Failed { why, .. } => why.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).expect(text)
    }

    fn release(version: &str) -> Release {
        Release {
            version: v(version),
            page: "https://example.com".into(),
            setup: Some(Asset {
                name: "x".into(),
                size: 200,
                url: "https://example.com/x".into(),
            }),
        }
    }

    const LIST: &str = r#"[
      {"tag_name":"ffmpeg-autobuild-2026","html_url":"https://g/f","assets":[]},
      {"tag_name":"v0.4.9","html_url":"https://g/9","assets":[]},
      {"tag_name":"v0.4.10","html_url":"https://g/10","body":"- notes","assets":[
        {"name":"windup-0.4.10-x64.msi","size":1,"browser_download_url":"https://g/msi"},
        {"name":"windup-setup-0.4.10-x64.exe","size":2,"browser_download_url":"https://g/x64"},
        {"name":"windup-setup-0.4.10-arm64.exe","size":3,"browser_download_url":"http://g/arm"}]},
      {"tag_name":"v0.5.0","draft":true,"html_url":"https://g/d","assets":[]},
      {"tag_name":"v0.6.0","prerelease":true,"html_url":"https://g/p","assets":[]}
    ]"#;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(v("0.4.10") > v("0.4.9"));
        for bad in [
            "1.2",
            "1.2.3.4",
            "1..3",
            "1.+2.3",
            "v1.2.3",
            "1.2.3-rc1",
            "",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_newest_published_version_is_found_with_this_machines_setup_file() {
        let r = newest(LIST, "x86_64").unwrap().unwrap();
        assert_eq!(r.version, v("0.4.10"));
        assert_eq!(r.page, "https://g/10");
        assert_eq!(r.setup.unwrap().url, "https://g/x64");
    }

    #[test]
    fn a_file_over_plain_http_or_for_another_machine_is_not_offered() {
        assert_eq!(newest(LIST, "aarch64").unwrap().unwrap().setup, None);
        assert_eq!(newest(LIST, "riscv64").unwrap().unwrap().setup, None);
        assert_eq!(newest("[]", "x86_64").unwrap(), None);
        assert!(newest("{}", "x86_64").is_err());
    }

    #[test]
    fn nothing_is_asked_of_github_before_the_user_said_yes() {
        let mut c = UpdateConfig::default();
        assert_eq!(c.due_in(1_000_000), None);
        c.check = Some(false);
        assert_eq!(c.due_in(1_000_000), None);
        c.check = Some(true);
        assert_eq!(c.due_in(1_000_000), Some(0));
    }

    #[test]
    fn checks_keep_their_distance_and_survive_a_clock_set_back() {
        let c = UpdateConfig {
            check: Some(true),
            last_check: 1_000_000,
            ..Default::default()
        };
        assert_eq!(c.due_in(1_000_000), Some(BETWEEN_CHECKS));
        assert_eq!(c.due_in(1_000_000 + BETWEEN_CHECKS), Some(0));
        assert_eq!(c.due_in(5), Some(0));
    }

    #[test]
    fn a_found_release_is_offered_until_it_is_installed() {
        let c = UpdateConfig {
            found: Some(release("0.4.10")),
            ..Default::default()
        };
        assert!(c.offer(v("0.4.9")).is_some());
        assert!(c.offer(v("0.4.10")).is_none());
    }

    #[test]
    fn only_the_installers_copy_is_replaced() {
        let installed = Path::new(r"C:\Program Files\Windup\windup.exe");
        let same = Path::new(r"c:\program files\windup\Windup.exe");
        let portable = Path::new(r"D:\Tools\windup.exe");
        assert!(is_installed_copy(same, Some(installed)));
        assert!(!is_installed_copy(portable, Some(installed)));
        assert!(!is_installed_copy(portable, None));
    }

    #[test]
    fn an_update_names_the_process_to_wait_for() {
        let args = |list: &[&str]| updating_pid(list.iter().map(|s| s.to_string()));
        assert_eq!(args(&["setup.exe", UPDATE_FLAG, "42"]), Some(42));
        assert_eq!(args(&["setup.exe", UPDATE_FLAG]), None);
        assert_eq!(args(&["setup.exe", UPDATE_FLAG, "x"]), None);
        assert_eq!(args(&["setup.exe"]), None);
    }

    #[test]
    fn a_download_says_how_far_it_is() {
        let state = UpdateState::Downloading {
            release: release("0.4.10"),
            received: 50,
        };
        assert_eq!(
            state.line().as_deref(),
            Some("Downloading Windup 0.4.10: 25%")
        );
        assert!(state.busy());
    }

    #[test]
    fn a_spent_quota_is_named() {
        assert!(refused(403, Some(0)).contains("used up"));
        assert!(refused(500, None).contains("500"));
    }
}
