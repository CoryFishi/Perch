//! Opens links from a conversation. An agent wrote them, so a file is only ever
//! shown in File Explorer, never launched.
use crate::markdown::Link;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
use windows_sys::core::{PCWSTR, w};

/// Shell extensions may require a single-threaded apartment.
pub(super) fn in_sta(
    action: impl FnOnce() -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    struct Sta;
    impl Drop for Sta {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok()
        .map_err(|_| "Couldn’t initialize the Windows launcher.")?;
    let _sta = Sta;
    action()
}

/// `uri` must be a null-terminated string that outlives the call.
pub(super) fn execute(uri: PCWSTR) -> bool {
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("open"),
            uri,
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

/// Blocks while Windows handles the request, so call it off the UI thread.
/// Relative paths start at `root`, the folder of the thread.
pub fn open(link: &Link, root: &str) -> Result<(), &'static str> {
    match link {
        Link::Web(url) => {
            let wide: Vec<u16> = url.encode_utf16().chain([0]).collect();
            in_sta(|| {
                execute(wide.as_ptr())
                    .then_some(())
                    .ok_or("Windows couldn’t open that link.")
            })
        }
        Link::File(path) => reveal(&locate(path, root)?),
    }
}

fn locate(path: &str, root: &str) -> Result<PathBuf, &'static str> {
    let path = path.replace('/', "\\");
    // Merely looking up a network path can send Windows credentials to it.
    if path.starts_with(r"\\") {
        return Err("Perch doesn’t open network paths from a chat.");
    }
    let path = Path::new(&path);
    if !path.is_absolute() && root.is_empty() {
        return Err("This thread has no folder to look in.");
    }
    std::path::absolute(Path::new(root).join(path))
        .ok()
        .filter(|p| p.exists())
        .ok_or("That file isn’t on this PC.")
}

fn reveal(path: &Path) -> Result<(), &'static str> {
    let windows = std::env::var_os("SystemRoot").ok_or("Windows folder not found.")?;
    let select = if path.is_dir() { "" } else { "/select," };
    // Explorer parses its own command line. Paths cannot contain quotes.
    std::process::Command::new(Path::new(&windows).join("explorer.exe"))
        .raw_arg(format!("{select}\"{}\"", path.display()))
        .spawn()
        .map(drop)
        .map_err(|_| "Couldn’t open File Explorer.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_paths_resolve_in_the_thread_folder_and_never_reach_the_network() {
        let root = env!("CARGO_MANIFEST_DIR");
        let file = locate("src/lib.rs", root).unwrap();
        assert_eq!(file, Path::new(root).join("src").join("lib.rs"));
        assert_eq!(locate(file.to_str().unwrap(), "").unwrap(), file);
        assert!(locate("src/lib.rs", "").is_err());
        assert!(locate("src/missing.rs", root).is_err());
        assert!(locate("//server/share/a.txt", root).is_err());
        assert!(locate(r"\\server\share\a.txt", root).is_err());
    }
}
