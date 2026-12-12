//! Quiet, user-controlled checks for published AetherFlow releases.
//!
//! This first slice only opens the official release page. It does not download,
//! install, verify or restart the application.

use std::{
    cmp::Ordering,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

#[cfg(afs_sparkle)]
mod sparkle_build_config {
    include!(concat!(env!("OUT_DIR"), "/sparkle_build_config.rs"));
}

#[cfg(test)]
#[path = "../../../native/updater/config.rs"]
mod sparkle_config_tests;

pub fn should_start_manual_checker(native_started: bool) -> bool {
    !native_started
}

/// Starts the configured native Sparkle checker on the main thread. `false`
/// means the truthful manual release-page checker should be used instead.
pub fn start_native_updater() -> bool {
    #[cfg(all(target_os = "macos", afs_sparkle))]
    {
        let Some(feed) = sparkle_build_config::FEED_URL else {
            return false;
        };
        let Some(key) = sparkle_build_config::PUBLIC_KEY else {
            return false;
        };
        let (Ok(feed), Ok(key)) = (std::ffi::CString::new(feed), std::ffi::CString::new(key))
        else {
            return false;
        };
        unsafe { afs_sparkle_start(feed.as_ptr(), key.as_ptr()) != 0 }
    }
    #[cfg(not(all(target_os = "macos", afs_sparkle)))]
    {
        false
    }
}

#[cfg(all(target_os = "macos", afs_sparkle))]
extern "C" {
    fn afs_sparkle_start(
        expected_feed: *const std::ffi::c_char,
        expected_key: *const std::ffi::c_char,
    ) -> i32;
}

const RELEASES_API: &str =
    "https://api.github.com/repos/danrac/AetherFlow-Standalone/releases/latest";
const RELEASE_PAGE_PREFIX: &str = "https://github.com/danrac/AetherFlow-Standalone/releases/tag/";
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;
const MAX_BUNDLE_VERSION_BYTES: u64 = 128;
const PLIST_BUDDY_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page_url: String,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<String>,
}

impl Version {
    fn parse(raw: &str) -> Option<Self> {
        let value = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let (without_build, build) = value
            .split_once('+')
            .map_or((value, None), |(main, build)| (main, Some(build)));
        if build.is_some_and(|build| {
            build.is_empty()
                || !build
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        }) {
            return None;
        }
        let (main, prerelease) = without_build
            .split_once('-')
            .map_or((without_build, None), |(main, pre)| (main, Some(pre)));
        let mut parts = main.split('.');
        let major = parts.next()?;
        let minor = parts.next()?;
        let patch = parts.next();
        let number = |part: &str| {
            if part.bytes().all(|byte| byte.is_ascii_digit()) {
                part.parse().ok()
            } else {
                None
            }
        };
        let version = Self {
            major: number(major)?,
            // The app's existing packaged version is `1.02.22`; accept leading
            // zeroes here so it can still be compared numerically.
            minor: number(minor)?,
            patch: patch.map_or(Some(0), number)?,
            prerelease: prerelease.map(str::to_owned),
        };
        if parts.next().is_some()
            || version.prerelease.as_deref().is_some_and(|pre| {
                pre.split('.').any(|identifier| {
                    identifier.is_empty()
                        || !identifier
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            })
        {
            return None;
        }
        Some(version)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left), Some(right)) => compare_prerelease(left, right),
            })
    }
}

fn compare_prerelease(left: &str, right: &str) -> Ordering {
    for (left, right) in left.split('.').zip(right.split('.')) {
        let left_number = left.parse::<u64>();
        let right_number = right.parse::<u64>();
        let ordering = match (left_number, right_number) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.split('.').count().cmp(&right.split('.').count())
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub trait ReleaseTransport: Send + Sync {
    fn fetch_latest(&self) -> Result<Vec<u8>, String>;
}

fn filter_skipped(release: Option<Release>, skipped: Option<&str>) -> Option<Release> {
    release.filter(|release| skipped != Some(release.version.as_str()))
}

/// Uses the system curl executable so this slice adds no HTTP dependency.
/// The child is killed if it writes beyond the response cap.
pub struct CurlTransport;

fn read_bounded_child(child: &mut Child, limit: u64) -> Result<Vec<u8>, String> {
    let body = (|| {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "child stdout unavailable".to_owned())?;
        let mut body = Vec::new();
        let mut capped = stdout.take(limit + 1);
        capped
            .read_to_end(&mut body)
            .map_err(|error| error.to_string())?;
        if body.len() as u64 > limit {
            return Err("child output exceeded limit".to_owned());
        }
        Ok(body)
    })();
    let body = match body {
        Ok(body) => body,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let status = match child.wait() {
        Ok(status) => status,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.to_string());
        }
    };
    if !status.success() {
        return Err("child process failed".into());
    }
    Ok(body)
}

fn app_bundle_info_plist(executable: &Path) -> Option<PathBuf> {
    let app_bundle = executable
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))?;
    Some(app_bundle.join("Contents/Info.plist"))
}

fn bundle_version_from_output(output: &[u8]) -> Option<String> {
    if output.len() as u64 > MAX_BUNDLE_VERSION_BYTES {
        return None;
    }
    let version = String::from_utf8(output.to_vec()).ok()?.trim().to_owned();
    Version::parse(&version)?;
    Some(version)
}

fn read_plist_version(info_plist: &Path) -> Option<Vec<u8>> {
    let mut child = Command::new("/usr/libexec/PlistBuddy")
        .arg("-c")
        .arg("Print :CFBundleShortVersionString")
        .arg(info_plist)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + PLIST_BUDDY_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let stdout = child.stdout.take()?;
                let mut output = Vec::new();
                stdout
                    .take(MAX_BUNDLE_VERSION_BYTES + 1)
                    .read_to_end(&mut output)
                    .ok()?;
                return Some(output);
            }
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub fn packaged_app_version() -> Option<String> {
    let executable = std::env::current_exe().ok()?;
    let info_plist = app_bundle_info_plist(&executable)?;
    let output = read_plist_version(&info_plist)?;
    bundle_version_from_output(&output)
}

impl ReleaseTransport for CurlTransport {
    fn fetch_latest(&self) -> Result<Vec<u8>, String> {
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--max-redirs",
                "0",
                "--connect-timeout",
                "2",
                "--max-time",
                "5",
                "--max-filesize",
                "65536",
                "--user-agent",
                "AetherFlow-UpdateCheck/1",
                "--header",
                "Accept: application/vnd.github+json",
                RELEASES_API,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        read_bounded_child(&mut child, MAX_RESPONSE_BYTES)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeChoice {
    ViewRelease,
    Later,
    SkipVersion,
}

/// Record only the user's explicit notice choice. Opening a release page and
/// choosing Later are session-local; Skip returns a preference value to Studio.
fn record_notice_choice(
    state: &mut State,
    release: &Release,
    choice: NoticeChoice,
) -> Option<String> {
    state.dismiss();
    match choice {
        NoticeChoice::ViewRelease | NoticeChoice::Later => None,
        NoticeChoice::SkipVersion => Some(release.version.clone()),
    }
}

pub fn persist_skip_choice(
    preferences: &mut super::super::ux::Preferences,
    selected_version: Option<String>,
) -> bool {
    let Some(version) = selected_version else {
        return false;
    };
    preferences.skipped_update_version = Some(version);
    true
}

fn parse_release(body: &[u8], current_version: &str) -> Option<Release> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    if value.get("draft")?.as_bool()? || value.get("prerelease")?.as_bool()? {
        return None;
    }
    let tag = value.get("tag_name")?.as_str()?;
    let candidate = Version::parse(tag)?;
    if candidate.prerelease.is_some() {
        return None;
    }
    let installed = Version::parse(current_version)?;
    if candidate <= installed {
        return None;
    }

    let page_url = value.get("html_url")?.as_str()?;
    let expected_page = format!("{RELEASE_PAGE_PREFIX}{tag}");
    if page_url != expected_page {
        return None;
    }
    let assets = value.get("assets")?.as_array()?;
    if !assets.iter().any(|asset| {
        asset
            .get("browser_download_url")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|url| {
                url.starts_with(
                    "https://github.com/danrac/AetherFlow-Standalone/releases/download/",
                ) && !url.contains(['\r', '\n', '"', '<', '>'])
            })
    }) {
        return None;
    }
    let notes = value.get("body")?.as_str()?.to_owned();
    Some(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_owned(),
        page_url: page_url.to_owned(),
        notes,
    })
}

pub fn check_with(transport: &dyn ReleaseTransport, current_version: &str) -> Option<Release> {
    let body = transport.fetch_latest().ok()?;
    parse_release(&body, current_version)
}

pub struct State {
    result: mpsc::Receiver<Option<Release>>,
    packaged_version: mpsc::Receiver<Option<String>>,
    pub release: Option<Release>,
    pub dismissed: bool,
    complete: bool,
}

impl State {
    pub fn start(
        ctx: eframe::egui::Context,
        current_version: String,
        skipped_version: Option<String>,
    ) -> Self {
        Self::start_with_transport(
            ctx,
            current_version,
            skipped_version,
            Arc::new(CurlTransport),
            true,
        )
    }

    fn start_with_transport(
        ctx: eframe::egui::Context,
        current_version: String,
        skipped_version: Option<String>,
        transport: Arc<dyn ReleaseTransport>,
        read_bundle_version: bool,
    ) -> Self {
        let (send, result) = mpsc::channel();
        let (version_send, packaged_version) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("aetherflow-release-check".into())
            .spawn(move || {
                let installed_version = read_bundle_version.then(packaged_app_version).flatten();
                let _ = version_send.send(installed_version.clone());
                ctx.request_repaint();
                let installed_version = installed_version.unwrap_or(current_version);
                let release = check_with(transport.as_ref(), &installed_version);
                let release = filter_skipped(release, skipped_version.as_deref());
                let _ = send.send(release);
                ctx.request_repaint();
            });
        Self {
            result,
            packaged_version,
            release: None,
            dismissed: false,
            complete: false,
        }
    }

    pub fn poll(&mut self) {
        if !self.complete {
            match self.result.try_recv() {
                Ok(release) => {
                    self.release = release;
                    self.complete = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.complete = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    pub fn take_packaged_version(&mut self) -> Option<String> {
        self.packaged_version.try_recv().ok().flatten()
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }
}

pub fn notice(ctx: &eframe::egui::Context, state: &mut State) -> Option<String> {
    use eframe::egui;

    state.poll();
    if state.dismissed {
        return None;
    }
    let release = state.release.clone()?;
    let mut choice = None;
    egui::Window::new("AetherFlow update available")
        .id(egui::Id::new("aetherflow-release-update"))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            choice = draw_notice_contents(ui, &release);
        });
    match choice {
        Some(NoticeChoice::ViewRelease) => {
            ctx.open_url(egui::OpenUrl::new_tab(&release.page_url));
            record_notice_choice(state, &release, NoticeChoice::ViewRelease)
        }
        Some(choice) => record_notice_choice(state, &release, choice),
        None => None,
    }
}

fn draw_notice_contents(ui: &mut eframe::egui::Ui, release: &Release) -> Option<NoticeChoice> {
    ui.label(format!("Version {} is available.", release.version));
    ui.label("Check the system requirements on the official release page before downloading.");
    ui.label("Download and install the update manually from that page.");
    if !release.notes.trim().is_empty() {
        ui.collapsing("Release notes", |ui| {
            ui.label(&release.notes);
        });
    }
    let mut choice = None;
    ui.horizontal(|ui| {
        if ui.button("View release").clicked() {
            choice = Some(NoticeChoice::ViewRelease);
        }
        if ui.button("Later").clicked() {
            choice = Some(NoticeChoice::Later);
        }
        if ui.button("Skip this version").clicked() {
            choice = Some(NoticeChoice::SkipVersion);
        }
    });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn exactly_one_update_checker_backend_is_selected() {
        assert!(!should_start_manual_checker(true));
        assert!(should_start_manual_checker(false));
    }

    struct FixedResponse(Result<Vec<u8>, String>);
    impl ReleaseTransport for FixedResponse {
        fn fetch_latest(&self) -> Result<Vec<u8>, String> {
            self.0.clone()
        }
    }

    struct WaitingResponse(Mutex<mpsc::Receiver<Result<Vec<u8>, String>>>);
    impl ReleaseTransport for WaitingResponse {
        fn fetch_latest(&self) -> Result<Vec<u8>, String> {
            self.0.lock().unwrap().recv().unwrap()
        }
    }

    fn empty_state() -> State {
        let (_result_send, result) = mpsc::channel();
        let (_version_send, packaged_version) = mpsc::channel();
        State {
            result,
            packaged_version,
            release: None,
            dismissed: false,
            // This fixture has no producer; mark it settled so poll() does not
            // treat the intentionally dropped test sender as an empty result.
            complete: true,
        }
    }

    fn response(tag: &str) -> Vec<u8> {
        serde_json::json!({
            "draft": false,
            "prerelease": false,
            "tag_name": tag,
            "html_url": format!("{RELEASE_PAGE_PREFIX}{tag}"),
            "body": "Release notes",
            "assets": [{
                "browser_download_url": format!("https://github.com/danrac/AetherFlow-Standalone/releases/download/{tag}/AetherFlow.zip")
            }]
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn only_newer_stable_release_with_a_download_asset_is_reported() {
        let transport = FixedResponse(Ok(response("v1.2.23")));
        let found = check_with(&transport, "1.02.22").unwrap();
        assert_eq!(found.version, "1.2.23");
        assert!(check_with(&transport, "1.2.23").is_none());
        assert!(check_with(&FixedResponse(Ok(response("v1.2.22"))), "1.02.22").is_none());
        assert!(check_with(&FixedResponse(Ok(response("v0.21.0"))), "1.02.22").is_none());
        assert!(check_with(&FixedResponse(Ok(response("v1.3.0-beta.1"))), "1.02.22").is_none());
    }

    #[test]
    fn malformed_offline_incompatible_and_unofficial_responses_are_quiet() {
        assert!(check_with(&FixedResponse(Err("offline".into())), "1.0.0").is_none());
        assert!(check_with(&FixedResponse(Ok(b"not json".to_vec())), "1.0.0").is_none());
        let mut release = response("v2.0.0");
        let mut value: serde_json::Value = serde_json::from_slice(&release).unwrap();
        value["html_url"] = "https://example.com/release".into();
        release = serde_json::to_vec(&value).unwrap();
        assert!(check_with(&FixedResponse(Ok(release)), "1.0.0").is_none());
        let no_assets = FixedResponse(Ok(serde_json::json!({
            "draft": false, "prerelease": false, "tag_name": "v2.0.0",
            "html_url": format!("{RELEASE_PAGE_PREFIX}v2.0.0"), "body": "Release notes", "assets": []
        }).to_string().into_bytes()));
        assert!(check_with(&no_assets, "1.0.0").is_none());
    }

    #[test]
    fn semantic_comparison_handles_prereleases_and_packaged_zero_padding() {
        assert_eq!(Version::parse("1.02.22"), Version::parse("1.2.22"));
        assert!(Version::parse("1.2.3-beta.2").unwrap() < Version::parse("1.2.3").unwrap());
        assert!(Version::parse("1.2.3-beta.2").unwrap() < Version::parse("1.2.3-beta.11").unwrap());
        assert_eq!(
            Version::parse("1.2.3+build.5"),
            Version::parse("1.2.3+build.8")
        );
    }

    #[test]
    fn packaged_version_uses_bundle_info_and_rejects_missing_or_invalid_metadata() {
        let executable = Path::new("/Applications/AetherFlow.app/Contents/MacOS/aetherflow-studio");
        assert_eq!(
            app_bundle_info_plist(executable),
            Some(PathBuf::from(
                "/Applications/AetherFlow.app/Contents/Info.plist"
            ))
        );
        assert_eq!(
            bundle_version_from_output(b"1.02.23\n").as_deref(),
            Some("1.02.23")
        );
        assert!(bundle_version_from_output(b"").is_none());
        assert!(bundle_version_from_output(b"1.02.invalid").is_none());
        assert!(bundle_version_from_output(&[b'1'; 129]).is_none());
    }

    #[test]
    fn skip_suppresses_only_the_selected_release_version() {
        let release = check_with(&FixedResponse(Ok(response("v1.2.23"))), "1.02.22").unwrap();
        assert!(filter_skipped(Some(release.clone()), Some("1.2.23")).is_none());
        assert_eq!(
            filter_skipped(Some(release.clone()), Some("1.2.22")),
            Some(release)
        );
    }

    #[test]
    fn startup_check_is_async_and_offline_completion_is_silent() {
        let (response_send, response_receive) = mpsc::channel();
        let transport = Arc::new(WaitingResponse(Mutex::new(response_receive)));
        let (started_send, started_receive) = mpsc::channel();
        thread::spawn(move || {
            let state = State::start_with_transport(
                eframe::egui::Context::default(),
                "1.02.22".into(),
                None,
                transport,
                false,
            );
            let _ = started_send.send(state);
        });
        let mut state = started_receive
            .recv_timeout(Duration::from_secs(5))
            .expect("startup state must return while the injected network request is blocked");
        state.poll();
        assert!(
            !state.complete,
            "the blocked network response must not block startup"
        );
        response_send.send(Err("offline".into())).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while !state.complete && Instant::now() < deadline {
            state.poll();
            thread::sleep(Duration::from_millis(2));
        }
        assert!(state.complete, "offline check should finish promptly");
        assert!(state.release.is_none());
        assert!(!state.dismissed);
    }

    #[test]
    fn later_is_ephemeral_while_skip_returns_a_persistable_version_only() {
        let release = check_with(&FixedResponse(Ok(response("v1.2.23"))), "1.02.22").unwrap();
        let mut later_state = empty_state();
        later_state.release = Some(release.clone());
        assert_eq!(
            record_notice_choice(&mut later_state, &release, NoticeChoice::Later),
            None
        );
        assert!(later_state.dismissed);
        assert_eq!(later_state.release, Some(release.clone()));

        let mut later_preferences = super::super::super::ux::Preferences::default();
        let reopened_later = serde_json::from_slice::<super::super::super::ux::Preferences>(
            &serde_json::to_vec(&later_preferences).unwrap(),
        )
        .unwrap();
        assert!(reopened_later.skipped_update_version.is_none());

        let mut skip_state = empty_state();
        skip_state.release = Some(release.clone());
        let version = record_notice_choice(&mut skip_state, &release, NoticeChoice::SkipVersion);
        assert_eq!(version.as_deref(), Some("1.2.23"));
        later_preferences.skipped_update_version = version;
        let reopened_skip = serde_json::from_slice::<super::super::super::ux::Preferences>(
            &serde_json::to_vec(&later_preferences).unwrap(),
        )
        .unwrap();
        assert_eq!(
            reopened_skip.skipped_update_version.as_deref(),
            Some("1.2.23")
        );
    }

    #[test]
    fn actual_notice_buttons_keep_later_ephemeral_and_persist_skip_choice() {
        fn draw(
            ctx: &eframe::egui::Context,
            state: &mut State,
            events: Vec<eframe::egui::Event>,
        ) -> (Option<NoticeChoice>, Vec<(String, eframe::egui::Pos2)>) {
            let mut choice = None;
            let mut output = ctx.run_ui(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(800.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    eframe::egui::CentralPanel::default().show(ui, |ui| {
                        choice = draw_notice_contents(ui, state.release.as_ref().unwrap());
                    });
                },
            );
            let positions = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    eframe::egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.pos + eframe::egui::vec2(4.0, 5.0),
                    )),
                    _ => None,
                })
                .collect();
            output.textures_delta.clear();
            (choice, positions)
        }

        fn click_notice_button(
            ctx: &eframe::egui::Context,
            state: &mut State,
            label: &str,
        ) -> Option<NoticeChoice> {
            let (_, positions) = draw(ctx, state, Vec::new());
            let position = positions
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("missing notice button {label:?}: {positions:?}"))
                .1;
            let mut action = None;
            for pressed in [true, false] {
                let events = vec![
                    eframe::egui::Event::PointerMoved(position),
                    eframe::egui::Event::PointerButton {
                        pos: position,
                        button: eframe::egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ];
                if let Some(selected) = draw(ctx, state, events).0 {
                    action = Some(selected);
                }
            }
            action
        }

        let release = check_with(&FixedResponse(Ok(response("v1.2.23"))), "1.02.22").unwrap();
        let ctx = eframe::egui::Context::default();
        let mut later_state = empty_state();
        later_state.release = Some(release.clone());
        let mut preferences = super::super::super::ux::Preferences::default();
        let before_later = serde_json::to_vec(&preferences).unwrap();
        let later_action = click_notice_button(&ctx, &mut later_state, "Later");
        assert_eq!(later_action, Some(NoticeChoice::Later));
        let later_version = record_notice_choice(&mut later_state, &release, later_action.unwrap());
        assert!(later_state.dismissed);
        assert!(!persist_skip_choice(&mut preferences, later_version));
        assert_eq!(serde_json::to_vec(&preferences).unwrap(), before_later);

        let ctx = eframe::egui::Context::default();
        let mut skip_state = empty_state();
        skip_state.release = Some(release.clone());
        let skip_action = click_notice_button(&ctx, &mut skip_state, "Skip this version");
        let skip_version = record_notice_choice(&mut skip_state, &release, skip_action.unwrap());
        assert!(skip_state.dismissed);
        assert!(persist_skip_choice(&mut preferences, skip_version));
        let reopened = serde_json::from_slice::<super::super::super::ux::Preferences>(
            &serde_json::to_vec(&preferences).unwrap(),
        )
        .unwrap();
        assert_eq!(reopened.skipped_update_version.as_deref(), Some("1.2.23"));
    }
}
