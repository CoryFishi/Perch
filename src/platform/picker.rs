//! The Windows file picker.
use super::shell::in_sta;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::w;

/// Blocks until the user closes the picker, so call it on its own thread.
/// `owner` is the window that waits behind it.
pub fn files(owner: usize) -> Result<Vec<PathBuf>, &'static str> {
    let mut chosen = Vec::new();
    in_sta(|| {
        choose(owner, &mut chosen).or_else(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                Ok(())
            } else {
                Err("Windows couldn’t open the file picker.")
            }
        })
    })?;
    Ok(chosen)
}

fn choose(owner: usize, chosen: &mut Vec<PathBuf>) -> windows::core::Result<()> {
    // SAFETY: every interface is created, used and released on this STA
    // thread. Windows allocates each path and it is freed after the copy.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM,
        )?;
        dialog.SetTitle(w!("Attach files"))?;
        dialog.SetOkButtonLabel(w!("Attach"))?;
        dialog.Show((owner != 0).then_some(HWND(owner as _)))?;
        let items = dialog.GetResults()?;
        for i in 0..items.GetCount()? {
            let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            chosen.push(String::from_utf16_lossy(name.as_wide()).into());
            CoTaskMemFree(Some(name.0 as _));
        }
    }
    Ok(())
}
