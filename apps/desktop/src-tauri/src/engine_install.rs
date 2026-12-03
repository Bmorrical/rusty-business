//! The engine's install: one click brings llama.cpp's `llama-server` onto this
//! computer, for a copy of the app that carries none.
//!
//! Brad, 2026-11-28: "ensure user gets a 1 click install options in the app
//! too for the default support".
//!
//! The Windows installer carries the engine (`scripts/windows-app.sh`), so
//! most copies never need this. It is for the copy that carries none: one run
//! from source, or one whose engine folder is gone. A Mac and Linux carry
//! theirs, so nothing is offered there.
//!
//! Seven rules live here:
//! - it is downloaded only where Windows can find the Microsoft C++ runtime
//!   it needs, which the installer carries beside it and this download does
//!   not; elsewhere the person is told what to install, and nothing is
//!   downloaded;
//! - it is downloaded only when the person asks, through the WAN gate, from
//!   llama.cpp's own releases on GitHub, at the one release pinned here: the
//!   same file the installer carries. A redirect is followed only to GitHub's
//!   own file hosts, and no proxy, account, token, or cookie is used;
//! - its size and SHA-256 are checked as it arrives, and a mismatch throws
//!   the whole download away;
//! - only plain files with plain names leave the archive, up to a size, so
//!   nothing is written outside the engine's folder;
//! - it is put together in the app's own downloads folder and moves into the
//!   app's own data folder whole, only where nothing is there yet;
//! - one download at a time: it takes the turn a model's download takes, and
//!   the same Cancel stops it, as does turning the gate off, at any point up
//!   to the move into the app's own folder;
//! - Uninstall moves its folder to the Recycle Bin. Nothing is deleted.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;
use tokio::sync::watch;

use crate::downloads::{self, Chunks, DownloadReport, Downloads, Progress};
use crate::gate::Gate;
use crate::starter::Starter;
use crate::{uninstall, update};

/// What the page calls it.
const NAME: &str = "llama.cpp";

/// Where llama.cpp's releases keep their files.
const SOURCE: &str = "https://github.com/ggml-org/llama.cpp/releases/download";

/// The release the app was tried with, and its file for 64-bit Windows: the
/// Vulkan build, which also runs on the processor alone where a computer has
/// no Vulkan. `scripts/windows-app.sh` pins the same file for the installer.
pub const RELEASE: &str = "b12590";
const ARCHIVE_BYTES: u64 = 38_853_424;
const ARCHIVE_SHA256: &str = "4f11b151fb05e7e0b068893094e8db2406f9a258b3018020d2167c21322803b4";

/// The engine's program inside the archive.
const PROGRAM: &str = "llama-server.exe";

/// The libraries of Microsoft's C++ runtime the engine needs. The archive
/// carries none of them; `scripts/windows-app.sh` puts the same three beside
/// the engine the installer carries.
const RUNTIME: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// The most files the archive may hold, and the most they may come to
/// unpacked. The pinned archive holds 53 files that come to 111 MB.
const MOST_FILES: usize = 200;
const MOST_UNPACKED: u64 = 400_000_000;

/// How long the app waits to reach GitHub, and for the download's next bytes.
const CONNECT_WAIT: Duration = Duration::from_secs(15);
const READ_WAIT: Duration = Duration::from_secs(60);

/// How often the page is told how far the download has come.
const EVERY: Duration = Duration::from_millis(250);

/// What Install says while the WAN gate is off.
const GATE_OFF: &str = "The WAN gate is off. Turn it on to install the engine.";

/// What it says when the gate is turned off part way.
const GATE_TURNED_OFF: &str = "The WAN gate was turned off, so the engine was not installed.";

const NOT_HERE: &str = "This copy of the app does not install an engine itself.";

const NO_RUNTIME: &str = "The engine needs Microsoft's Visual C++ runtime, which this computer does not have, so nothing was downloaded. Install Microsoft's Visual C++ Redistributable for x64, then press Install again.";

const BUSY: &str = "Another download is running. Wait for it to finish, or cancel it.";

const COULD_NOT_REACH: &str = "The app could not reach GitHub.";

const SENT_ELSEWHERE: &str = "GitHub sent the download somewhere else, so the app stopped.";

const NOT_AS_PINNED: &str = "The engine's download did not match the size and checksum the app expects, so it was thrown away.";

const NOT_AS_EXPECTED: &str =
    "The engine's download was not laid out as the app expects, so it was thrown away.";

const PART_THERE: &str =
    "The app's folder already holds part of an engine, and the app does not change what is there.";

// ---------------------------------------------------------------------------
// Where it lives
// ---------------------------------------------------------------------------

/// The folder the engine installed from the app is in, under the app's own
/// data folder, `data`: one folder for each release, so a later release never
/// writes over this one.
pub fn folder_in(data: &Path) -> PathBuf {
    data.join("engine").join(format!("llama-{RELEASE}"))
}

/// The app's own engine folder, and whether this system's app installs one.
pub struct EngineInstall {
    folder: PathBuf,
    supported: bool,
    /// Where Windows looks for the engine's C++ runtime, past the engine's
    /// own folder.
    runtime: Vec<PathBuf>,
}

impl EngineInstall {
    /// For this system, with the app's own data folder.
    pub fn new(data: &Path) -> Self {
        Self {
            runtime: runtime_folders(std::env::var_os("SystemRoot"), std::env::var_os("PATH")),
            ..Self::on(std::env::consts::OS, data)
        }
    }

    /// For `os`, one of Rust's names for a system. Taking the system lets the
    /// Mac's tests check what Windows gets.
    fn on(os: &str, data: &Path) -> Self {
        Self {
            folder: folder_in(data),
            supported: os == "windows",
            runtime: Vec::new(),
        }
    }

    /// True when the engine installed from the app is whole on the disk.
    fn installed(&self) -> bool {
        fs::symlink_metadata(self.folder.join(PROGRAM)).is_ok_and(|meta| meta.is_file())
    }
}

/// Where Windows looks for a program's libraries once it has looked beside
/// the program: its own System32 folder, its own folder, and then each folder
/// on `PATH`. `system_root` is Windows' own folder, as `SystemRoot` names it.
fn runtime_folders(system_root: Option<OsString>, path: Option<OsString>) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(windows) = system_root.map(PathBuf::from) {
        folders.push(windows.join("System32"));
        folders.push(windows);
    }
    if let Some(path) = path {
        folders.extend(std::env::split_paths(&path));
    }
    folders
}

/// True when every one of the runtime's libraries is in one of `folders`.
fn has_runtime(folders: &[PathBuf]) -> bool {
    RUNTIME
        .iter()
        .all(|library| folders.iter().any(|folder| folder.join(library).is_file()))
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// What the page calls the engine.
    pub name: &'static str,
    /// llama.cpp's release the app installs.
    pub release: &'static str,
    /// True where the app can install an engine itself: Windows, for now.
    pub supported: bool,
    /// True when the app came with its engine, so there is nothing to install.
    pub carried: bool,
    /// True when the engine installed from the app is on this computer.
    pub installed: bool,
    /// The download, in bytes.
    pub bytes: u64,
}

fn status_of(install: &EngineInstall, carried: bool) -> Status {
    Status {
        name: NAME,
        release: RELEASE,
        supported: install.supported,
        carried,
        installed: install.installed(),
        bytes: ARCHIVE_BYTES,
    }
}

#[tauri::command]
pub fn engine_install_status(install: tauri::State<'_, EngineInstall>) -> Status {
    status_of(&install, crate::starter::carries_engine())
}

// ---------------------------------------------------------------------------
// GitHub's own file hosts, and nowhere else
// ---------------------------------------------------------------------------

/// The archive's address on llama.cpp's releases.
fn archive_url() -> String {
    format!("{SOURCE}/{RELEASE}/llama-{RELEASE}-bin-win-vulkan-x64.zip")
}

/// The one client the install uses, through the WAN gate. It sends no
/// account, token, or cookie, and follows a redirect only to GitHub's own
/// file hosts.
fn client(gate: &Gate) -> Result<reqwest::Client, String> {
    gate.client(GATE_OFF, |builder| {
        builder
            .no_proxy()
            .https_only(true)
            .redirect(update::file_redirects())
            .referer(false)
            .user_agent(concat!("rusty-business/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT_WAIT)
            .read_timeout(READ_WAIT)
    })
}

/// The archive, as it arrives from GitHub.
async fn open(client: reqwest::Client, url: String) -> Result<Chunks, String> {
    let response = client.get(&url).send().await.map_err(|error| {
        if error.is_redirect() {
            SENT_ELSEWHERE.to_string()
        } else {
            COULD_NOT_REACH.to_string()
        }
    })?;
    // The redirect rule already holds to this. Checked once more here.
    if !update::from_github(response.url()) {
        return Err(SENT_ELSEWHERE.to_string());
    }
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}.", response.status().as_u16()));
    }
    let chunks = response.bytes_stream().map(|chunk| {
        chunk
            .map(|bytes| bytes.to_vec())
            .map_err(|_| COULD_NOT_REACH.to_string())
    });
    Ok(Box::pin(chunks) as Chunks)
}

// ---------------------------------------------------------------------------
// Downloading, checked as it arrives, and unpacking
// ---------------------------------------------------------------------------

/// The archive's size and checksum.
#[derive(Clone, Copy)]
struct Pin<'a> {
    bytes: u64,
    sha256: &'a str,
}

const PIN: Pin<'static> = Pin {
    bytes: ARCHIVE_BYTES,
    sha256: ARCHIVE_SHA256,
};

/// Reads the archive into memory, never past its pinned size, and gives it
/// back only when its size and SHA-256 are the pinned ones. `None` when
/// Cancel was pressed.
async fn read_pinned(
    mut chunks: Chunks,
    pin: Pin<'_>,
    cancel: &mut watch::Receiver<bool>,
    report: &mut impl FnMut(Progress),
) -> Result<Option<Vec<u8>>, String> {
    let mut archive: Vec<u8> = Vec::new();
    let mut hash = Sha256::new();
    let mut told = Instant::now();
    report(Progress {
        done: 0,
        total: pin.bytes,
    });
    loop {
        let next = tokio::select! {
            biased;
            () = downloads::cancelled(cancel) => return Ok(None),
            next = chunks.next() => next,
        };
        let Some(chunk) = next else {
            break;
        };
        let chunk = chunk?;
        if archive.len() as u64 + chunk.len() as u64 > pin.bytes {
            return Err(NOT_AS_PINNED.to_string());
        }
        hash.update(&chunk);
        archive.extend_from_slice(&chunk);
        if told.elapsed() >= EVERY {
            told = Instant::now();
            report(Progress {
                done: archive.len() as u64,
                total: pin.bytes,
            });
        }
    }
    if archive.len() as u64 != pin.bytes || downloads::hex(hash.finalize().as_slice()) != pin.sha256
    {
        return Err(NOT_AS_PINNED.to_string());
    }
    report(Progress {
        done: pin.bytes,
        total: pin.bytes,
    });
    Ok(Some(archive))
}

/// True for a name the archive may give a file: letters, digits, dots,
/// hyphens, and underscores, starting with a letter or a digit. So no folder,
/// no drive, and no step out of the engine's folder.
fn plain(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|part| part.is_ascii_alphanumeric() || matches!(part, '.' | '-' | '_'))
}

/// Whether a step ran to its end, or stopped part way because Cancel was
/// pressed or the WAN gate went off.
#[derive(Debug, PartialEq)]
enum Ran {
    Whole,
    Stopped,
}

/// Unpacks the archive into `folder`, which must not be there yet. Every
/// entry must be a plain file with a plain name, and the engine's program
/// must be among them. A file is never written over. `stopped` is asked
/// before each file.
fn unpack(archive: &[u8], folder: &Path, stopped: &dyn Fn() -> bool) -> Result<Ran, String> {
    let cannot = |error: io::Error| format!("The app could not write the engine: {error}.");
    let unexpected = || NOT_AS_EXPECTED.to_string();
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|_| unexpected())?;
    if zip.len() > MOST_FILES {
        return Err(unexpected());
    }
    if let Some(home) = folder.parent() {
        fs::create_dir_all(home).map_err(cannot)?;
    }
    fs::create_dir(folder).map_err(cannot)?;
    let mut room = MOST_UNPACKED;
    for index in 0..zip.len() {
        if stopped() {
            return Ok(Ran::Stopped);
        }
        let entry = zip.by_index(index).map_err(|_| unexpected())?;
        let name = entry.name().map_err(|_| unexpected())?.to_string();
        if !entry.is_file() || !plain(&name) {
            return Err(unexpected());
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(&name))
            .map_err(cannot)?;
        // One byte more than the room left shows an archive that is too big.
        let written = io::copy(&mut entry.take(room + 1), &mut out).map_err(cannot)?;
        if written > room {
            return Err(unexpected());
        }
        room -= written;
    }
    if !fs::symlink_metadata(folder.join(PROGRAM)).is_ok_and(|meta| meta.is_file()) {
        return Err(unexpected());
    }
    Ok(Ran::Whole)
}

/// Moves the unpacked engine into place in one step, and only where nothing
/// is there yet.
fn move_in(staged: &Path, folder: &Path) -> Result<(), String> {
    let cannot =
        |error: io::Error| format!("The app could not move the engine into its folder: {error}.");
    if let Some(home) = folder.parent() {
        fs::create_dir_all(home).map_err(cannot)?;
    }
    if fs::symlink_metadata(folder).is_ok() {
        return Err(PART_THERE.to_string());
    }
    fs::rename(staged, folder).map_err(cannot)
}

/// Unpacks the archive and moves it into place, unless Cancel is pressed or
/// the gate goes off first: `stopped` is asked before each file, and once
/// more before the move.
fn put_in(
    archive: &[u8],
    staged: &Path,
    folder: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<Ran, String> {
    if unpack(archive, staged, stopped)? == Ran::Stopped || stopped() {
        return Ok(Ran::Stopped);
    }
    move_in(staged, folder).map(|()| Ran::Whole)
}

/// The archive, read while the WAN gate stays on. `None` when Cancel was
/// pressed or the gate went off. The gate is watched here, not only through
/// the Cancel it presses: it may go off after the check in `install_from` and
/// before this download took its turn, when there was nothing to press.
async fn fetch(
    gate: &Gate,
    cancel: &mut watch::Receiver<bool>,
    pin: Pin<'_>,
    opened: impl Future<Output = Result<Chunks, String>>,
    report: &mut impl FnMut(Progress),
) -> Result<Option<Vec<u8>>, String> {
    let reading = async {
        let chunks = tokio::select! {
            biased;
            () = downloads::cancelled(cancel) => return Ok(None),
            chunks = opened => chunks?,
        };
        read_pinned(chunks, pin, cancel, report).await
    };
    tokio::select! {
        biased;
        () = gate.closed() => Ok(None),
        fetched = reading => fetched,
    }
}

/// Downloads, checks, unpacks, and moves in, in that order. `opened` is the
/// archive as it arrives; the tests hand it a stand-in for GitHub.
async fn install_from(
    install: &EngineInstall,
    downloads: &Downloads,
    gate: &Gate,
    pin: Pin<'_>,
    opened: impl Future<Output = Result<Chunks, String>>,
    mut report: impl FnMut(Progress),
) -> Result<DownloadReport, String> {
    let whole = DownloadReport {
        whole: true,
        stopped: false,
    };
    if !install.supported {
        return Err(NOT_HERE.to_string());
    }
    if !gate.is_open() {
        return Err(GATE_OFF.to_string());
    }
    if install.installed() {
        return Ok(whole);
    }
    if fs::symlink_metadata(&install.folder).is_ok() {
        return Err(PART_THERE.to_string());
    }
    // An engine Windows could not start is not downloaded.
    if !has_runtime(&install.runtime) {
        return Err(NO_RUNTIME.to_string());
    }
    let mut turn = downloads.turn("engine")?.ok_or_else(|| BUSY.to_string())?;
    let ran = match fetch(gate, &mut turn.cancel, pin, opened, &mut report).await {
        Ok(Some(archive)) => {
            let staged = turn.staged.clone();
            let folder = install.folder.clone();
            // Cancel and the gate are asked between files, and before the move.
            let cancel = turn.cancel.clone();
            let watching = gate.clone();
            let stopped = move || *cancel.borrow() || !watching.is_open();
            tauri::async_runtime::spawn_blocking(move || {
                put_in(&archive, &staged, &folder, &stopped)
            })
            .await
            .map_err(|_| "The app could not write the engine.".to_string())
            .and_then(|done| done)
        }
        Ok(None) => Ok(Ran::Stopped),
        Err(error) => Err(error),
    };
    // The turn is given back only once its folder is cleared, so the clearing
    // never reaches the folder of a download that takes the next turn.
    turn.clear();
    drop(turn);
    match ran {
        Ok(Ran::Whole) => Ok(whole),
        // Turning the gate off presses Cancel, and says so.
        Ok(Ran::Stopped) if !gate.is_open() => Err(GATE_TURNED_OFF.to_string()),
        Ok(Ran::Stopped) => Ok(DownloadReport {
            whole: false,
            stopped: true,
        }),
        Err(error) => Err(error),
    }
}

/// One click: downloads llama.cpp's engine through the WAN gate, checks it,
/// and unpacks it into the app's own folder. Cancel is the same Cancel as a
/// model's download.
#[tauri::command]
pub async fn install_engine(
    install: tauri::State<'_, EngineInstall>,
    downloads: tauri::State<'_, Downloads>,
    gate: tauri::State<'_, Gate>,
    on_progress: Channel<Progress>,
) -> Result<DownloadReport, String> {
    let client = client(&gate);
    let opened = async move { open(client?, archive_url()).await };
    let report = move |progress: Progress| {
        let _ = on_progress.send(progress);
    };
    install_from(&install, &downloads, &gate, PIN, opened, report).await
}

// ---------------------------------------------------------------------------
// Uninstall
// ---------------------------------------------------------------------------

/// Moves `folder` with `to_trash` when it is there.
fn uninstall_from(
    folder: &Path,
    to_trash: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if fs::symlink_metadata(folder).is_err() {
        return Err("The engine is not installed from the app.".to_string());
    }
    to_trash(folder).map_err(|error| {
        format!(
            "The engine could not be moved to {}: {}.",
            uninstall::TRASH,
            error.trim_end_matches('.')
        )
    })
}

/// One click: moves the engine installed from the app to the Recycle Bin,
/// where the person can take it back. Windows moves no file a running program
/// holds, so an engine this window started is stopped first, as when the app
/// quits. An engine the app carries, or one already on the computer, is
/// never moved. Refused while a download is running.
#[tauri::command]
pub async fn uninstall_engine(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    if app.state::<Downloads>().running() {
        return Err(
            "A download is running. Uninstall once it is done, or cancel it first.".to_string(),
        );
    }
    let folder = app.state::<EngineInstall>().folder.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if fs::symlink_metadata(&folder).is_ok() {
            app.state::<Starter>().stop();
        }
        uninstall_from(&folder, uninstall::to_trash)
    })
    .await
    .map_err(|_| format!("The engine could not be moved to {}.", uninstall::TRASH))?
}

#[cfg(test)]
mod tests {
    // Brad, 2026-11-28: "ensure user gets a 1 click install options in the
    // app too for the default support", and "1 click anything". The archive
    // these unpack is made here, and GitHub is a stand-in: no test reaches
    // the network.

    use super::*;
    use std::cell::Cell;
    use std::io::Write;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri::async_runtime::block_on;

    fn scratch() -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("rusty-engine-install-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A .zip of `files`, each a name and what it holds.
    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            for (name, body) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    /// A stand-in for llama.cpp's archive: the program and two libraries.
    fn engine_archive() -> Vec<u8> {
        archive(&[
            (PROGRAM, b"the program"),
            ("llama-server-impl.dll", b"a library"),
            ("LICENSE-LLVM-OpenMP", b"a license"),
        ])
    }

    /// The pin of `bytes`, as the app would hold it.
    fn pin_of(bytes: &[u8]) -> (u64, String) {
        (
            bytes.len() as u64,
            downloads::hex(Sha256::digest(bytes).as_slice()),
        )
    }

    /// The archive arriving in pieces of `size` bytes.
    fn arriving(bytes: &[u8], size: usize) -> Chunks {
        let pieces: Vec<Result<Vec<u8>, String>> =
            bytes.chunks(size).map(|piece| Ok(piece.to_vec())).collect();
        Box::pin(futures_util::stream::iter(pieces))
    }

    /// Pending once, then ready, as a slow network is: whatever waits beside
    /// it is looked at in between.
    async fn pause() {
        let mut paused = false;
        std::future::poll_fn(|context| {
            if paused {
                return std::task::Poll::Ready(());
            }
            paused = true;
            context.waker().wake_by_ref();
            std::task::Poll::Pending
        })
        .await;
    }

    /// Everything one install needs, in a folder of its own.
    struct Bench {
        root: PathBuf,
        install: EngineInstall,
        downloads: Downloads,
        gate: Gate,
    }

    fn bench(os: &str, open: bool) -> Bench {
        let root = scratch();
        // A Windows with Microsoft's C++ runtime, as most have.
        let system = root.join("System32");
        fs::create_dir_all(&system).unwrap();
        for library in RUNTIME {
            fs::write(system.join(library), b"a library").unwrap();
        }
        Bench {
            install: EngineInstall {
                runtime: vec![system],
                ..EngineInstall::on(os, &root.join("data"))
            },
            downloads: Downloads::new(root.join("data").join("downloads")),
            gate: Gate::at(open),
            root,
        }
    }

    impl Bench {
        fn run(
            &self,
            bytes: &[u8],
            pinned: &[u8],
            told: &mut Vec<Progress>,
        ) -> Result<DownloadReport, String> {
            let (size, sum) = pin_of(pinned);
            let pin = Pin {
                bytes: size,
                sha256: &sum,
            };
            let chunks = arriving(bytes, 7);
            block_on(install_from(
                &self.install,
                &self.downloads,
                &self.gate,
                pin,
                async move { Ok(chunks) },
                |progress| told.push(progress),
            ))
        }

        /// Nothing is left where the download was put together.
        fn nothing_staged(&self) -> bool {
            fs::read_dir(self.root.join("data").join("downloads"))
                .map(|entries| entries.count() == 0)
                .unwrap_or(true)
        }
    }

    const WHOLE: DownloadReport = DownloadReport {
        whole: true,
        stopped: false,
    };

    #[test]
    fn one_click_puts_the_engine_in_the_apps_own_folder() {
        let bench = bench("windows", true);
        let bytes = engine_archive();
        let mut told = Vec::new();
        assert_eq!(bench.run(&bytes, &bytes, &mut told), Ok(WHOLE));

        let folder = folder_in(&bench.root.join("data"));
        assert_eq!(
            folder,
            bench
                .root
                .join("data")
                .join("engine")
                .join(format!("llama-{RELEASE}"))
        );
        assert_eq!(fs::read(folder.join(PROGRAM)).unwrap(), b"the program");
        assert_eq!(
            fs::read(folder.join("llama-server-impl.dll")).unwrap(),
            b"a library"
        );
        assert!(bench.install.installed());
        assert!(bench.nothing_staged(), "the download left something behind");
        assert!(!bench.downloads.running(), "the turn was not given back");

        // The page is told from nothing to the whole of it.
        let total = bytes.len() as u64;
        assert_eq!(told.first(), Some(&Progress { done: 0, total }));
        assert_eq!(told.last(), Some(&Progress { done: total, total }));

        // Asked again, it downloads nothing: the stand-in would not match.
        assert_eq!(bench.run(b"not asked for", &bytes, &mut told), Ok(WHOLE));
    }

    #[test]
    fn the_page_is_told_under_the_names_it_reads() {
        let bench = bench("windows", true);
        assert_eq!(
            serde_json::to_value(status_of(&bench.install, false)).unwrap(),
            serde_json::json!({
                "name": "llama.cpp",
                "release": RELEASE,
                "supported": true,
                "carried": false,
                "installed": false,
                "bytes": ARCHIVE_BYTES,
            })
        );
        let bytes = engine_archive();
        bench.run(&bytes, &bytes, &mut Vec::new()).unwrap();
        let status = status_of(&bench.install, true);
        assert!(status.installed && status.carried);
    }

    #[test]
    fn only_windows_is_offered_an_install() {
        // A Mac and Linux carry their engine, so the app installs none there.
        for os in ["macos", "linux", "freebsd"] {
            let bench = bench(os, true);
            assert!(!status_of(&bench.install, false).supported, "{os}");
            let bytes = engine_archive();
            assert_eq!(
                bench.run(&bytes, &bytes, &mut Vec::new()),
                Err(NOT_HERE.to_string()),
                "{os}"
            );
            assert!(!bench.install.installed(), "{os}");
        }
        assert!(EngineInstall::on("windows", Path::new("data")).supported);
        assert_eq!(
            EngineInstall::new(Path::new("data")).supported,
            cfg!(target_os = "windows")
        );
    }

    #[test]
    fn with_the_gate_off_no_engine_is_downloaded() {
        let bench = bench("windows", false);
        let bytes = engine_archive();
        let mut told = Vec::new();
        assert_eq!(
            bench.run(&bytes, &bytes, &mut told),
            Err(GATE_OFF.to_string())
        );
        assert!(told.is_empty(), "the download was begun");
        assert!(!bench.install.installed());
        // The client itself is refused too, before any address is asked.
        assert_eq!(client(&bench.gate).unwrap_err(), GATE_OFF);
    }

    #[test]
    fn turning_the_gate_off_stops_the_install_and_keeps_nothing() {
        let bench = bench("windows", true);
        let bytes = engine_archive();
        let (size, sum) = pin_of(&bytes);
        // The gate goes off, which presses Cancel, before the first bytes come.
        let gate = bench.gate.clone();
        let downloads = &bench.downloads;
        let opened = async move {
            gate.set(false).ok();
            downloads.stop_local();
            Ok(arriving(&bytes, 7))
        };
        let done = block_on(install_from(
            &bench.install,
            &bench.downloads,
            &bench.gate,
            Pin {
                bytes: size,
                sha256: &sum,
            },
            opened,
            |_| {},
        ));
        assert_eq!(done, Err(GATE_TURNED_OFF.to_string()));
        assert!(!bench.install.installed());
        assert!(bench.nothing_staged());
        assert!(!bench.downloads.running());
    }

    #[test]
    fn cancel_stops_the_install_and_keeps_nothing() {
        let bench = bench("windows", true);
        let bytes = engine_archive();
        let (size, sum) = pin_of(&bytes);
        let downloads = &bench.downloads;
        let opened = async move {
            downloads.stop();
            Ok(arriving(&bytes, 7))
        };
        let done = block_on(install_from(
            &bench.install,
            &bench.downloads,
            &bench.gate,
            Pin {
                bytes: size,
                sha256: &sum,
            },
            opened,
            |_| {},
        ));
        assert_eq!(
            done,
            Ok(DownloadReport {
                whole: false,
                stopped: true
            })
        );
        assert!(!bench.install.installed());
        assert!(bench.nothing_staged());
    }

    #[test]
    fn the_gate_going_off_stops_the_install_with_no_cancel_pressed() {
        // The gate may go off before the install took its turn, when there
        // was no Cancel to press. Here it goes off as GitHub answers, and the
        // whole archive arrives at once: it is never unpacked.
        let bench = bench("windows", true);
        let bytes = engine_archive();
        let (size, sum) = pin_of(&bytes);
        let pin = Pin {
            bytes: size,
            sha256: &sum,
        };
        let gate = bench.gate.clone();
        let chunks = arriving(&bytes, 7);
        let opened = async move {
            gate.set(false).ok();
            Ok(chunks)
        };
        let done = block_on(install_from(
            &bench.install,
            &bench.downloads,
            &bench.gate,
            pin,
            opened,
            |_| {},
        ));
        assert_eq!(done, Err(GATE_TURNED_OFF.to_string()));
        assert!(!bench.install.installed());
        assert!(bench.nothing_staged());
        assert!(!bench.downloads.running());

        // Here it goes off half way, and the rest is never read.
        let half_way = self::bench("windows", true);
        let read_on = Arc::new(AtomicBool::new(false));
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        let pieces = [first.to_vec(), rest.to_vec()];
        let (gate, reading) = (half_way.gate.clone(), read_on.clone());
        let chunks: Chunks = Box::pin(futures_util::stream::iter(pieces).enumerate().then(
            move |(at, piece)| {
                let (gate, reading) = (gate.clone(), reading.clone());
                async move {
                    if at == 1 {
                        gate.set(false).ok();
                        pause().await;
                        reading.store(true, Ordering::SeqCst);
                    }
                    Ok::<_, String>(piece)
                }
            },
        ));
        let done = block_on(install_from(
            &half_way.install,
            &half_way.downloads,
            &half_way.gate,
            pin,
            async move { Ok(chunks) },
            |_| {},
        ));
        assert_eq!(done, Err(GATE_TURNED_OFF.to_string()));
        assert!(
            !read_on.load(Ordering::SeqCst),
            "the download read on with the gate off"
        );
        assert!(!half_way.install.installed());
        assert!(half_way.nothing_staged());
        assert!(!half_way.downloads.running());
    }

    #[test]
    fn a_gate_off_when_the_turn_is_taken_sends_no_request() {
        // The gate went off after the check in `install_from`, before the
        // turn: GitHub is never asked.
        let gate = Gate::at(false);
        let asked = AtomicBool::new(false);
        let opened = async {
            asked.store(true, Ordering::SeqCst);
            Ok(arriving(b"never sent", 4))
        };
        let (_sender, mut cancel) = watch::channel(false);
        let fetched = block_on(fetch(&gate, &mut cancel, PIN, opened, &mut |_| {}));
        assert_eq!(fetched, Ok(None));
        assert!(
            !asked.load(Ordering::SeqCst),
            "GitHub was asked with the gate off"
        );
    }

    #[test]
    fn cancel_while_unpacking_stops_before_the_move_and_keeps_nothing() {
        // The archive holds three files: Cancel is asked before each, and
        // once more before the move. Whichever ask finds it pressed, the
        // engine never moves in.
        let bytes = engine_archive();
        for pressed_at in 1..=4 {
            let root = scratch();
            let (staged, folder) = (root.join("staged"), root.join("engine"));
            let asked = Cell::new(0);
            let stopped = || {
                asked.set(asked.get() + 1);
                asked.get() >= pressed_at
            };
            assert_eq!(
                put_in(&bytes, &staged, &folder, &stopped),
                Ok(Ran::Stopped),
                "{pressed_at}"
            );
            assert_eq!(asked.get(), pressed_at);
            assert!(
                fs::symlink_metadata(&folder).is_err(),
                "the engine moved in after Cancel ({pressed_at})"
            );
        }
        // Never pressed, it moves in whole.
        let root = scratch();
        let (staged, folder) = (root.join("staged"), root.join("engine"));
        assert_eq!(put_in(&bytes, &staged, &folder, &|| false), Ok(Ran::Whole));
        assert!(folder.join(PROGRAM).is_file());
        assert!(fs::symlink_metadata(&staged).is_err());
    }

    #[test]
    fn the_turn_is_given_back_only_once_its_folder_is_cleared() {
        // Given back first, the turn could go to another download, whose own
        // folder the clearing would then reach. The worker is waited on
        // before either, so nothing is still being written as it goes.
        let code = include_str!("engine_install.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        let install = &code[code.find("async fn install_from(").unwrap()..];
        let install = &install[..install.find("\n}\n").unwrap()];
        let waited = install
            .find(
                "put_in(&archive, &staged, &folder, &stopped)\n            })\n            .await",
            )
            .expect("the worker is waited on");
        let cleared = install
            .find("turn.clear();")
            .expect("the folder is cleared");
        let given_back = install.find("drop(turn);").expect("the turn is given back");
        assert!(waited < cleared && cleared < given_back);
        assert!(install.contains("let stopped = move || *cancel.borrow() || !watching.is_open();"));
    }

    #[test]
    fn without_microsofts_runtime_no_engine_is_downloaded() {
        // Copilot on #81: the installer carries the C++ runtime beside the
        // engine, and the download does not, so an engine installed without
        // it would never start. The person is told what to install, and
        // GitHub is never asked.
        let mut bench = bench("windows", true);
        let elsewhere = bench.root.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("vcruntime140.dll"), b"a library").unwrap();
        for runtime in [Vec::new(), vec![elsewhere.clone()]] {
            bench.install.runtime = runtime;
            let asked = AtomicBool::new(false);
            let refused = block_on(install_from(
                &bench.install,
                &bench.downloads,
                &bench.gate,
                PIN,
                async {
                    asked.store(true, Ordering::SeqCst);
                    Ok(arriving(b"never sent", 4))
                },
                |_| {},
            ));
            assert_eq!(refused, Err(NO_RUNTIME.to_string()));
            assert!(!asked.load(Ordering::SeqCst), "GitHub was asked");
            assert!(!bench.install.installed());
            assert!(!bench.downloads.running());
            assert!(bench.nothing_staged());
        }

        // Windows looks in each folder, so the three may be in different ones.
        let system = bench.root.join("the rest");
        fs::create_dir_all(&system).unwrap();
        for library in ["msvcp140.dll", "vcruntime140_1.dll"] {
            fs::write(system.join(library), b"a library").unwrap();
        }
        bench.install.runtime = vec![system, elsewhere];
        let bytes = engine_archive();
        assert_eq!(bench.run(&bytes, &bytes, &mut Vec::new()), Ok(WHOLE));
        assert!(bench.install.installed());
    }

    #[test]
    fn windows_looks_in_its_own_folders_then_on_path() {
        let windows = PathBuf::from("Windows");
        let path = std::env::join_paths([Path::new("tools"), Path::new("more tools")]).unwrap();
        assert_eq!(
            runtime_folders(Some(windows.clone().into_os_string()), Some(path.clone())),
            vec![
                windows.join("System32"),
                windows,
                PathBuf::from("tools"),
                PathBuf::from("more tools"),
            ]
        );
        assert_eq!(
            runtime_folders(None, Some(path)),
            vec![PathBuf::from("tools"), PathBuf::from("more tools")]
        );
        assert!(runtime_folders(None, None).is_empty());
    }

    #[test]
    fn a_download_that_is_not_the_pinned_file_is_thrown_away() {
        let bytes = engine_archive();
        // Another file of the same size, a longer one, and a shorter one.
        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        let mut longer = bytes.clone();
        longer.push(0);
        let shorter = &bytes[..bytes.len() - 1];
        for arrived in [&changed[..], &longer[..], shorter] {
            let bench = bench("windows", true);
            assert_eq!(
                bench.run(arrived, &bytes, &mut Vec::new()),
                Err(NOT_AS_PINNED.to_string())
            );
            assert!(!bench.install.installed());
            assert!(
                fs::symlink_metadata(&bench.install.folder).is_err(),
                "something was put in the engine's folder"
            );
            assert!(bench.nothing_staged());
            assert!(!bench.downloads.running());
        }
    }

    #[test]
    fn a_connection_that_drops_says_so_and_keeps_nothing() {
        let bench = bench("windows", true);
        let bytes = engine_archive();
        let (size, sum) = pin_of(&bytes);
        let pieces: Vec<Result<Vec<u8>, String>> =
            vec![Ok(bytes[..9].to_vec()), Err(COULD_NOT_REACH.to_string())];
        let chunks: Chunks = Box::pin(futures_util::stream::iter(pieces));
        let done = block_on(install_from(
            &bench.install,
            &bench.downloads,
            &bench.gate,
            Pin {
                bytes: size,
                sha256: &sum,
            },
            async move { Ok(chunks) },
            |_| {},
        ));
        assert_eq!(done, Err(COULD_NOT_REACH.to_string()));
        assert!(!bench.install.installed());
        assert!(bench.nothing_staged());

        // So does a download GitHub never opened.
        let refused = block_on(install_from(
            &bench.install,
            &bench.downloads,
            &bench.gate,
            PIN,
            async { Err(SENT_ELSEWHERE.to_string()) },
            |_| {},
        ));
        assert_eq!(refused, Err(SENT_ELSEWHERE.to_string()));
        assert!(!bench.downloads.running());
    }

    #[test]
    fn only_plain_files_with_plain_names_leave_the_archive() {
        for name in [
            PROGRAM,
            "ggml-cpu-x64.dll",
            "LICENSE-LLVM-OpenMP",
            "vcruntime140_1.dll",
        ] {
            assert!(plain(name), "{name}");
        }
        for name in [
            "",
            ".",
            "..",
            ".hidden",
            "../llama-server.exe",
            "..\\llama-server.exe",
            "bin/llama-server.exe",
            "bin\\llama-server.exe",
            "/llama-server.exe",
            "C:llama-server.exe",
            "llama server.exe",
            "-rf",
            "llama\u{0}.exe",
        ] {
            assert!(!plain(name), "{name:?}");
        }

        // An archive with one such name is refused whole, and the folder it
        // was being unpacked into never becomes the engine's.
        for stray in ["../outside.dll", "bin/inside.dll", "C:drive.dll"] {
            let bench = bench("windows", true);
            let bytes = archive(&[(PROGRAM, b"the program"), (stray, b"stray")]);
            assert_eq!(
                bench.run(&bytes, &bytes, &mut Vec::new()),
                Err(NOT_AS_EXPECTED.to_string()),
                "{stray}"
            );
            assert!(!bench.install.installed(), "{stray}");
            assert!(
                fs::symlink_metadata(&bench.install.folder).is_err(),
                "{stray}"
            );
            assert!(
                !bench.root.join("data").join("outside.dll").exists(),
                "a file stepped out of the folder"
            );
            assert!(bench.nothing_staged(), "{stray}");
        }
    }

    #[test]
    fn an_archive_without_the_program_or_that_is_no_archive_is_refused() {
        for bytes in [
            archive(&[("llama.dll", b"a library")]),
            b"this is not a zip".to_vec(),
            Vec::new(),
        ] {
            let bench = bench("windows", true);
            let done = bench.run(&bytes, &bytes, &mut Vec::new());
            assert!(done.is_err(), "{done:?}");
            assert!(!bench.install.installed());
            assert!(fs::symlink_metadata(&bench.install.folder).is_err());
            assert!(bench.nothing_staged());
        }
    }

    #[test]
    fn an_archive_that_unpacks_too_big_is_refused() {
        let folder = scratch().join("engine");
        // Each file may only use the room the ones before it left.
        let bytes = archive(&[(PROGRAM, b"the program")]);
        assert_eq!(unpack(&bytes, &folder, &|| false), Ok(Ran::Whole));
        // The pinned archive's 53 files, 110,540,573 bytes unpacked, must fit.
        const { assert!(MOST_UNPACKED >= 110_540_573 && MOST_FILES >= 53) };
        let many: Vec<(String, &[u8])> = (0..=MOST_FILES)
            .map(|index| (format!("file-{index}.dll"), &b"x"[..]))
            .collect();
        let many: Vec<(&str, &[u8])> = many.iter().map(|(name, body)| (&name[..], *body)).collect();
        assert_eq!(
            unpack(&archive(&many), &scratch().join("engine"), &|| false),
            Err(NOT_AS_EXPECTED.to_string())
        );
    }

    #[test]
    fn nothing_already_in_the_engines_folder_is_written_over() {
        // A folder there without the program is someone's, or a part of an
        // engine: either way the app leaves it as it is.
        let bench = bench("windows", true);
        fs::create_dir_all(&bench.install.folder).unwrap();
        fs::write(bench.install.folder.join("notes.txt"), "mine").unwrap();
        let bytes = engine_archive();
        let mut told = Vec::new();
        assert_eq!(
            bench.run(&bytes, &bytes, &mut told),
            Err(PART_THERE.to_string())
        );
        assert!(told.is_empty(), "the download was begun");
        assert_eq!(
            fs::read_to_string(bench.install.folder.join("notes.txt")).unwrap(),
            "mine"
        );
        // And one that appears while the download runs is left too.
        let staged = scratch().join("staged");
        assert_eq!(unpack(&bytes, &staged, &|| false), Ok(Ran::Whole));
        let taken = scratch().join("engine").join("llama");
        fs::create_dir_all(&taken).unwrap();
        assert_eq!(move_in(&staged, &taken), Err(PART_THERE.to_string()));
        assert!(staged.join(PROGRAM).exists(), "the staged engine was lost");
    }

    #[test]
    fn one_download_at_a_time() {
        let bench = bench("windows", true);
        let held = bench
            .downloads
            .turn("a-model")
            .unwrap()
            .expect("the first turn");
        let bytes = engine_archive();
        assert_eq!(
            bench.run(&bytes, &bytes, &mut Vec::new()),
            Err(BUSY.to_string())
        );
        drop(held);
        assert_eq!(bench.run(&bytes, &bytes, &mut Vec::new()), Ok(WHOLE));
    }

    #[test]
    fn the_engine_comes_only_from_llama_cpps_releases_on_github() {
        let url = reqwest::Url::parse(&archive_url()).unwrap();
        assert_eq!(
            url.as_str(),
            format!(
                "https://github.com/ggml-org/llama.cpp/releases/download/{RELEASE}/llama-{RELEASE}-bin-win-vulkan-x64.zip"
            )
        );
        assert!(update::from_github(&url));
        assert!(url.query().is_none() && url.fragment().is_none());
        // The pin is one release, a size, and a SHA-256.
        assert!(RELEASE.starts_with('b') && RELEASE[1..].chars().all(|c| c.is_ascii_digit()));
        assert_eq!(ARCHIVE_SHA256.len(), 64);
        assert!(
            ARCHIVE_SHA256
                .chars()
                .all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        );
        const { assert!(ARCHIVE_BYTES > 1_000_000) };

        // Through the gate, over https, with no proxy, and a redirect only
        // to GitHub's own file hosts.
        let code = include_str!("engine_install.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        for rule in [
            "gate.client(GATE_OFF, |builder| {",
            ".no_proxy()",
            ".https_only(true)",
            ".redirect(update::file_redirects())",
            ".referer(false)",
            "if !update::from_github(response.url()) {",
        ] {
            assert!(code.contains(rule), "the install lost {rule}");
        }
        // Nothing is added to the request: no account, token, or cookie. The
        // comments say so, so only the lines that are code are read.
        let lines: String = code
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        for sent in [
            "bearer",
            "authorization",
            "cookie",
            ".header(",
            "basic_auth",
        ] {
            assert!(!lines.contains(sent), "the install sends {sent}");
        }
    }

    #[test]
    fn uninstall_moves_the_folder_and_deletes_nothing() {
        let bench = bench("windows", true);
        let bytes = engine_archive();
        bench.run(&bytes, &bytes, &mut Vec::new()).unwrap();
        let folder = bench.install.folder.clone();
        let trash = bench.root.join("trash");
        let to_trash = |place: &Path| fs::rename(place, &trash).map_err(|error| error.to_string());
        assert_eq!(uninstall_from(&folder, to_trash), Ok(()));
        assert!(!bench.install.installed());
        assert_eq!(fs::read(trash.join(PROGRAM)).unwrap(), b"the program");

        // With nothing installed, it says so and moves nothing.
        assert_eq!(
            uninstall_from(&folder, |_| panic!("nothing to move")),
            Err("The engine is not installed from the app.".to_string())
        );
        // A move the Recycle Bin refuses leaves the engine where it was.
        bench.run(&bytes, &bytes, &mut Vec::new()).unwrap();
        let refused = uninstall_from(&folder, |_| Err("The disk is read only.".to_string()));
        assert_eq!(
            refused,
            Err(format!(
                "The engine could not be moved to {}: The disk is read only.",
                uninstall::TRASH
            ))
        );
        assert!(bench.install.installed());

        // The page's command stops the app's own engine first, refuses during
        // a download, and never names a path.
        let code = include_str!("engine_install.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap();
        assert!(code.contains(
            "pub async fn uninstall_engine(app: tauri::AppHandle) -> Result<(), String> {"
        ));
        assert!(code.contains("if app.state::<Downloads>().running() {"));
        assert!(code.contains("app.state::<Starter>().stop();\n        }\n        uninstall_from(&folder, uninstall::to_trash)"));
    }

    #[test]
    fn every_sentence_is_plain() {
        for said in [
            GATE_OFF,
            GATE_TURNED_OFF,
            NOT_HERE,
            BUSY,
            COULD_NOT_REACH,
            SENT_ELSEWHERE,
            NOT_AS_PINNED,
            NOT_AS_EXPECTED,
            PART_THERE,
        ] {
            assert!(said.ends_with('.') && !said.contains('\n'), "{said:?}");
            assert!(said.starts_with(char::is_uppercase), "{said:?}");
        }
    }

    /// Needs llama.cpp's pinned archive on this computer, named by
    /// `RUSTY_ENGINE_ARCHIVE`: `cargo test -- --ignored`. It reads the file
    /// as a download would arrive, checks it against the app's own pin, and
    /// unpacks it into a folder of its own. Nothing is asked of the network.
    #[test]
    #[ignore]
    fn live_the_pinned_archive_is_what_the_app_expects() {
        let file = std::env::var("RUSTY_ENGINE_ARCHIVE")
            .expect("RUSTY_ENGINE_ARCHIVE names llama.cpp's pinned archive");
        let bytes = fs::read(&file).expect("the archive can be read");
        let mut told = Vec::new();
        let (_sender, mut cancel) = watch::channel(false);
        let arrived = block_on(read_pinned(
            arriving(&bytes, 1 << 20),
            PIN,
            &mut cancel,
            &mut |progress| told.push(progress),
        ))
        .expect("the archive is the size and checksum pinned")
        .expect("nothing pressed Cancel");
        assert_eq!(arrived.len() as u64, ARCHIVE_BYTES);

        let folder = scratch().join("engine");
        assert_eq!(
            unpack(&arrived, &folder, &|| false),
            Ok(Ran::Whole),
            "the archive unpacks as the app expects"
        );
        for name in [
            PROGRAM,
            "llama-server-impl.dll",
            "ggml-base.dll",
            "ggml-cpu-x64.dll",
            "ggml-vulkan.dll",
        ] {
            assert!(folder.join(name).is_file(), "the engine has no {name}");
        }
        let files = fs::read_dir(&folder).unwrap().count();
        println!("Unpacked {files} files into {}", folder.display());
        assert!(files <= MOST_FILES);
    }

    /// Needs the network: `cargo test -- --ignored`. It downloads the pinned
    /// archive from GitHub the way Install does, through the gate's own
    /// client and its redirect rule, and checks it against the app's pin. It
    /// writes nothing to the disk.
    #[test]
    #[ignore]
    fn live_github_sends_the_pinned_archive() {
        let gate = Gate::at(true);
        let arrived = block_on(async {
            let chunks = open(client(&gate)?, archive_url()).await?;
            let (_sender, mut cancel) = watch::channel(false);
            read_pinned(chunks, PIN, &mut cancel, &mut |_| {}).await
        })
        .expect("GitHub sent the archive the app pins")
        .expect("nothing pressed Cancel");
        assert_eq!(arrived.len() as u64, ARCHIVE_BYTES);
    }

    #[test]
    fn the_page_can_ask_for_the_engine_to_be_installed() {
        let put_together = include_str!("lib.rs");
        let commands = put_together
            .split_once("generate_handler![")
            .and_then(|(_, rest)| rest.split_once(']'))
            .expect("the list of commands")
            .0;
        for name in [
            "engine_install_status",
            "install_engine",
            "uninstall_engine",
        ] {
            assert!(
                commands.contains(&format!("engine_install::{name}")),
                "{name} is not a command"
            );
        }
        assert!(put_together.contains("app.manage(engine_install::EngineInstall::new(&data));"));
        // The app looks in the engine's folder when it looks for a program.
        assert!(
            put_together
                .contains("starter::use_installed_folder(Some(engine_install::folder_in(&data)));")
        );
    }
}
