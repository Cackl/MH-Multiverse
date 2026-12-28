//! Deleting to the Recycle Bin.

use std::path::Path;

use windows::core::{implement, Ref, Result as WinResult, HRESULT, PCWSTR};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    SHCreateItemFromParsingName, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NO_UI,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

/// Moves a file or folder to the Recycle Bin. Errors, and deletes nothing, when it can't go there
/// (a network drive, the bin turned off). Blocks, so call it off the main thread.
pub(crate) fn recycle(path: &Path) -> Result<(), String> {
    // Tests delete temp files, which would pile up in the real bin.
    if cfg!(test) {
        return if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }.map_err(|e| e.to_string());
    }
    to_bin(path)
}

fn to_bin(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    // The shell only takes backslashes.
    let name: Vec<u16> =
        path.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).chain([0]).collect();
    let moved = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let moved = delete(PCWSTR(name.as_ptr()));
        if com.is_ok() {
            CoUninitialize();
        }
        moved
    };
    match moved {
        Ok(()) if !path.exists() => Ok(()),
        Err(e) if e.code() != E_ABORT => Err(format!("it couldn't be moved to the Recycle Bin. {}", e.message())),
        _ => Err("it couldn't be moved to the Recycle Bin, so nothing was deleted".into()),
    }
}

unsafe fn delete(name: PCWSTR) -> WinResult<()> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
    let item: IShellItem = SHCreateItemFromParsingName(name, None)?;
    let sink: IFileOperationProgressSink = OnlyRecycle.into();
    op.DeleteItem(&item, &sink)?;
    op.PerformOperations()?;
    if op.GetAnyOperationsAborted()?.as_bool() { Err(E_ABORT.into()) } else { Ok(()) }
}

/// Cancels a delete that would skip the bin. The flags alone don't: Windows then deletes for good
/// without asking, FOF_WANTNUKEWARNING included (seen on a subst drive).
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle;

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<'_, IShellItem>) -> WinResult<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { Err(E_ABORT.into()) } else { Ok(()) }
    }

    fn StartOperations(&self) -> WinResult<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> WinResult<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> WinResult<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> WinResult<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> WinResult<()> { Ok(()) }
    fn PostDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>, _: HRESULT, _: Ref<'_, IShellItem>) -> WinResult<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<'_, IShellItem>) -> WinResult<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> { Ok(()) }
    fn ResetTimer(&self) -> WinResult<()> { Ok(()) }
    fn PauseTimer(&self) -> WinResult<()> { Ok(()) }
    fn ResumeTimer(&self) -> WinResult<()> { Ok(()) }
}

#[cfg(test)]
#[path = "../../tests/rust/test_recycle.rs"]
mod tests;
