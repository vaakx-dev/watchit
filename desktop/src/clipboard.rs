use std::ffi::c_void;
use std::ptr;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::w;

const CF_UNICODETEXT: u32 = 13;
const AUTO_CLEAR_SECS: u64 = 30;
const MAX_SENSITIVE_TEXT_BYTES: usize = 64 * 1024;
const OPEN_CLIPBOARD_RETRIES: usize = 5;
const OPEN_CLIPBOARD_RETRY_DELAY: Duration = Duration::from_millis(10);

#[tauri::command]
pub fn copy_sensitive_text(text: String) -> Result<(), String> {
    if text.len() > MAX_SENSITIVE_TEXT_BYTES {
        return Err("clipboard text exceeds maximum allowed length".to_string());
    }
    let seq = write_sensitive_clipboard(&text)?;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(AUTO_CLEAR_SECS)).await;
        clear_if_unchanged(seq);
    });
    Ok(())
}

unsafe fn open_clipboard_with_retry() -> Result<(), String> {
    for attempt in 0..OPEN_CLIPBOARD_RETRIES {
        match unsafe { OpenClipboard(None) } {
            Ok(()) => return Ok(()),
            Err(error) if attempt + 1 == OPEN_CLIPBOARD_RETRIES => return Err(error.to_string()),
            Err(_) => thread::sleep(OPEN_CLIPBOARD_RETRY_DELAY),
        }
    }
    Err("cannot open clipboard".to_string())
}

fn write_sensitive_clipboard(text: &str) -> Result<u32, String> {
    unsafe {
        open_clipboard_with_retry()?;
        let result = (|| -> Result<u32, String> {
            EmptyClipboard().map_err(|error| error.to_string())?;
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = wide.len() * size_of::<u16>();
            set_bytes(CF_UNICODETEXT, wide.as_ptr().cast(), byte_len)?;

            let zero: u32 = 0;
            for format_name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadClipboardContentToCloud"),
            ] {
                let format = RegisterClipboardFormatW(format_name);
                if format != 0 {
                    let _ = set_bytes(format, (&raw const zero).cast(), size_of::<u32>());
                }
            }
            Ok(GetClipboardSequenceNumber())
        })();
        let _ = CloseClipboard();
        result
    }
}

unsafe fn set_bytes(format: u32, src: *const c_void, len: usize) -> Result<(), String> {
    let mem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, len) }.map_err(|error| error.to_string())?;
    let locked = unsafe { GlobalLock(mem) };
    if locked.is_null() {
        let _ = unsafe { GlobalFree(Some(mem)) };
        return Err("cannot lock clipboard memory".to_string());
    }
    unsafe {
        ptr::copy_nonoverlapping(src.cast::<u8>(), locked.cast::<u8>(), len);
        let _ = GlobalUnlock(mem);
    }
    if unsafe { SetClipboardData(format, Some(HANDLE(mem.0))) }.is_err() {
        let _ = unsafe { GlobalFree(Some(mem)) };
        return Err("cannot set clipboard data".to_string());
    }
    Ok(())
}

fn clear_if_unchanged(expected_seq: u32) {
    unsafe {
        if GetClipboardSequenceNumber() != expected_seq {
            return;
        }
        if open_clipboard_with_retry().is_ok() {
            if GetClipboardSequenceNumber() == expected_seq {
                let _ = EmptyClipboard();
            }
            let _ = CloseClipboard();
        }
    }
}
