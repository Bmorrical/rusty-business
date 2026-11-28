//! The system's own picker for files, a folder, or a picture, on Windows.
//!
//! Brad, 2026-11-28, of the Windows side: "1 click anything". A Mac asks
//! AppleScript for its picker, in `attachments.rs`, `workspace.rs`, and
//! `picture.rs`. Windows has no AppleScript, so this shows the dialog every
//! Windows program shows, Windows' own `IFileOpenDialog`, from inside the
//! app, in front of the app's window.
//!
//! Four rules live here:
//! - the picker only names what was chosen. It opens no file, reads none, and
//!   writes none: the command that asked does that, as it does for a file
//!   dropped on the window;
//! - only a real file or folder comes back, by its full path;
//! - Cancel is an empty answer, never an error;
//! - where no picker can be shown, the answer is `None`, and the command
//!   that asked says what to do instead.

/// What the person is asked to choose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// One file or several, to go with a message.
    Files,
    /// One folder, for a project.
    Folder,
    /// One picture, for the picture check.
    Picture,
}

/// Whether the app can show the system's own picker on this system: a Mac
/// or Windows.
pub const HERE: bool = cfg!(any(target_os = "macos", windows));

#[cfg(any(windows, test))]
impl Ask {
    /// The words at the top of the picker: the ones a Mac's picker shows.
    fn title(self) -> &'static str {
        match self {
            Ask::Files => "Attach files",
            Ask::Folder => "Choose the project's folder",
            Ask::Picture => "Pick a picture to check",
        }
    }

    /// The kinds of file the picker shows, as their name and their pattern.
    /// `None` shows every kind.
    fn kinds(self) -> Option<(&'static str, &'static str)> {
        match self {
            Ask::Picture => Some(("JPEG, PNG, and WebP pictures", "*.jpg;*.jpeg;*.png;*.webp")),
            Ask::Files | Ask::Folder => None,
        }
    }

    /// True when more than one may be chosen.
    fn many(self) -> bool {
        self == Ask::Files
    }

    /// True when a folder is chosen, not a file.
    fn folder(self) -> bool {
        self == Ask::Folder
    }
}

/// Text as Windows reads it: UTF-16, with a zero at the end.
#[cfg(any(windows, test))]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The window a picker opens in front of, as Windows names it. Only Windows
/// has one to give.
pub fn owner(window: &tauri::WebviewWindow) -> Option<isize> {
    #[cfg(windows)]
    {
        window.hwnd().ok().map(|handle| handle.0 as isize)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// The full paths chosen in the system's own picker: none when the person
/// cancels. `None` when no picker could be shown, which is always so off
/// Windows: a Mac's picker is AppleScript's, asked where it is used.
pub fn pick(ask: Ask, owner: Option<isize>) -> Option<Vec<String>> {
    #[cfg(windows)]
    {
        system::pick(ask, owner)
    }
    #[cfg(not(windows))]
    {
        let _ = (ask, owner);
        None
    }
}

/// The one thing chosen, or nothing when the person cancelled.
pub fn one(picked: Vec<String>) -> Option<String> {
    picked.into_iter().next()
}

#[cfg(windows)]
mod system {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog,
        IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, PCWSTR};

    use super::{Ask, wide};

    /// What the dialog answers when the person cancels or closes it.
    const CANCELLED: HRESULT = HRESULT::from_win32(ERROR_CANCELLED.0);

    /// Shows the picker and waits for the answer. The dialog has a thread to
    /// itself, started for it and ended with it, so nothing it sets up is
    /// left on a thread the app uses for other work.
    pub fn pick(ask: Ask, owner: Option<isize>) -> Option<Vec<String>> {
        std::thread::spawn(move || {
            // SAFETY: this thread is new, and what is set up here is taken
            // down below, after `show` has let go of everything it made.
            let ready =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            if ready.is_err() {
                return None;
            }
            let picked = show(ask, owner);
            // SAFETY: pairs with the set-up above, on the same thread.
            unsafe { CoUninitialize() };
            picked
        })
        .join()
        .ok()
        .flatten()
    }

    /// Windows' own dialog, in front of the app's window. It names paths and
    /// touches no file.
    fn show(ask: Ask, owner: Option<isize>) -> Option<Vec<String>> {
        let title = wide(ask.title());
        let kinds = ask
            .kinds()
            .map(|(name, pattern)| (wide(name), wide(pattern)));
        // SAFETY: the thread is set up for the dialog by `pick`. The title
        // and the kinds outlive the dialog, which is dropped first. Each name
        // the dialog hands back is read once, then freed as Windows asks.
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            // Only a real file or folder, by its path.
            let mut options = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
            if ask.folder() {
                options |= FOS_PICKFOLDERS;
            }
            if ask.many() {
                options |= FOS_ALLOWMULTISELECT;
            }
            dialog.SetOptions(options).ok()?;
            dialog.SetTitle(PCWSTR(title.as_ptr())).ok()?;
            if let Some((name, pattern)) = &kinds {
                dialog
                    .SetFileTypes(&[COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name.as_ptr()),
                        pszSpec: PCWSTR(pattern.as_ptr()),
                    }])
                    .ok()?;
            }
            let owner = owner.map(|handle| HWND(handle as *mut core::ffi::c_void));
            if let Err(error) = dialog.Show(owner) {
                // Cancel is an empty answer. Anything else is no picker.
                return (error.code() == CANCELLED).then(Vec::new);
            }
            let chosen = dialog.GetResults().ok()?;
            let mut picked = Vec::new();
            for index in 0..chosen.GetCount().ok()? {
                let name = chosen
                    .GetItemAt(index)
                    .ok()?
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .ok()?;
                picked.push(String::from_utf16_lossy(name.as_wide()));
                CoTaskMemFree(Some(name.as_ptr() as *const core::ffi::c_void));
            }
            Some(picked)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Brad, 2026-11-28: "1 click anything". The paperclip, a project's
    // Choose..., and the picture check's Choose a picture each open the
    // system's own picker on Windows, as they do on a Mac.

    /// The source of everything but the tests.
    fn code() -> &'static str {
        include_str!("picker.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap()
    }

    #[test]
    fn the_picker_says_what_a_macs_picker_says() {
        // One set of words for both systems: each title is the prompt in the
        // AppleScript beside the command that asks.
        for (ask, mac) in [
            (Ask::Files, include_str!("attachments.rs")),
            (Ask::Folder, include_str!("workspace.rs")),
            (Ask::Picture, include_str!("picture.rs")),
        ] {
            let prompt = format!("with prompt \\\"{}\\\"", ask.title());
            assert!(mac.contains(&prompt), "{ask:?}: {prompt}");
        }
    }

    #[test]
    fn the_picture_picker_shows_only_what_the_check_reads() {
        let (name, pattern) = Ask::Picture.kinds().unwrap();
        assert_eq!(pattern, "*.jpg;*.jpeg;*.png;*.webp");
        // The same three kinds the picture check says it reads.
        assert_eq!(name, "JPEG, PNG, and WebP pictures");
        assert!(include_str!("picture.rs").contains("It reads JPEG, PNG, and WebP."));
        // Any file can go with a message, and a folder has no kind.
        assert_eq!(Ask::Files.kinds(), None);
        assert_eq!(Ask::Folder.kinds(), None);
    }

    #[test]
    fn only_files_may_be_many_and_only_the_folder_is_a_folder() {
        assert!(Ask::Files.many());
        assert!(!Ask::Folder.many());
        assert!(!Ask::Picture.many());
        assert!(Ask::Folder.folder());
        assert!(!Ask::Files.folder());
        assert!(!Ask::Picture.folder());
    }

    #[test]
    fn text_reaches_windows_as_utf16_with_a_zero_at_the_end() {
        assert_eq!(wide(""), [0]);
        assert_eq!(wide("Ab"), [0x41, 0x62, 0]);
        // A letter past ASCII, and one past the first 65,536.
        assert_eq!(wide("é😀"), [0xE9, 0xD83D, 0xDE00, 0]);
        for ask in [Ask::Files, Ask::Folder, Ask::Picture] {
            assert_eq!(wide(ask.title()).last(), Some(&0));
        }
    }

    #[test]
    fn one_gives_the_first_chosen_and_nothing_after_cancel() {
        assert_eq!(one(Vec::new()), None);
        assert_eq!(
            one(vec![r"C:\made up\site".to_string()]),
            Some(r"C:\made up\site".to_string())
        );
    }

    #[test]
    fn a_mac_and_windows_have_a_picker_and_linux_has_none() {
        assert_eq!(HERE, cfg!(any(target_os = "macos", windows)));
        assert!(
            code().contains("pub const HERE: bool = cfg!(any(target_os = \"macos\", windows));")
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_no_picker_is_shown_from_here() {
        for ask in [Ask::Files, Ask::Folder, Ask::Picture] {
            assert_eq!(pick(ask, None), None);
        }
    }

    #[test]
    fn on_windows_cancel_is_an_empty_answer_and_only_real_paths_come_back() {
        // These run on Windows only, so the Mac's tests read them.
        let code = code();
        // Cancel, or the dialog's own close button, is not an error.
        assert!(
            code.contains("const CANCELLED: HRESULT = HRESULT::from_win32(ERROR_CANCELLED.0);")
        );
        assert!(code.contains("return (error.code() == CANCELLED).then(Vec::new);"));
        // Only a file or folder with a path, and the path in full.
        assert!(code.contains("dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM;"));
        assert!(code.contains(".GetDisplayName(SIGDN_FILESYSPATH)"));
        // The folder and the many are asked for only where they are meant.
        assert!(code.contains(
            "if ask.folder() {\n                options |= FOS_PICKFOLDERS;\n            }"
        ));
        assert!(code.contains(
            "if ask.many() {\n                options |= FOS_ALLOWMULTISELECT;\n            }"
        ));
        // It opens in front of the app's window.
        assert!(code.contains("dialog.Show(owner)"));
        assert!(code.contains("window.hwnd().ok().map(|handle| handle.0 as isize)"));
    }

    #[test]
    fn the_picker_touches_no_file_and_runs_no_program() {
        let code = code();
        for word in [
            "std::fs",
            "fs::",
            "File::",
            "Command",
            "reqwest",
            "println!",
            "eprintln!",
            "dbg!",
        ] {
            assert!(!code.contains(word), "picker.rs holds {word}");
        }
    }

    #[test]
    fn what_the_dialog_sets_up_is_taken_down_on_its_own_thread() {
        let code = code();
        assert!(code.contains("std::thread::spawn(move || {"));
        assert_eq!(code.matches("CoInitializeEx(None,").count(), 1);
        assert_eq!(code.matches("unsafe { CoUninitialize() };").count(), 1);
        // Each name the dialog hands back is freed.
        assert_eq!(code.matches("CoTaskMemFree(Some(").count(), 1);
    }

    /// Opens the real picker, for a person to answer. Run it on Windows with
    /// RB_PICKER set to files, folder, or picture:
    /// cargo test --locked the_real_picker -- --ignored --nocapture
    #[cfg(windows)]
    #[test]
    #[ignore = "opens a real picker, which a person has to answer"]
    fn the_real_picker_gives_back_what_a_person_chooses() {
        let ask = match std::env::var("RB_PICKER").as_deref() {
            Ok("folder") => Ask::Folder,
            Ok("picture") => Ask::Picture,
            _ => Ask::Files,
        };
        match pick(ask, None) {
            None => println!("picker: could not be shown"),
            Some(picked) => {
                println!("picker: {} chosen", picked.len());
                for path in picked {
                    println!("picker: {path}");
                }
            }
        }
    }
}
