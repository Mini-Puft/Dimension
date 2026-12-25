//! Closing Dimension before its files are changed. Windows' own service for that waits half a minute for the programs
//! without a window, such as the one an AI assistant talks to, and then gives up.

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};
use windows_sys::core::BOOL;

/// How long a window has to close. When it asks whether to save, that is not enough, and the person is told.
const POLITE: Duration = Duration::from_secs(3);

/// A program that is running from the folder.
struct Running {
    number: u32,
    handle: HANDLE,
}

impl Running {
    fn open(number: u32) -> Option<Running> {
        // SAFETY: takes any number; the handle is given back in `drop`.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, number) };
        (!handle.is_null()).then_some(Running { number, handle })
    }

    fn file(&self) -> Option<PathBuf> {
        let mut name = [0_u16; 1024];
        let mut length = name.len() as u32;
        // SAFETY: `length` says how much room `name` has.
        let known = unsafe { QueryFullProcessImageNameW(self.handle, 0, name.as_mut_ptr(), &mut length) } != 0;
        known.then(|| PathBuf::from(String::from_utf16_lossy(&name[..length as usize])))
    }

    fn ends_within(&self, time: Duration) -> bool {
        // SAFETY: the handle is held by `self`.
        unsafe { WaitForSingleObject(self.handle, time.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    /// Its windows a person can see.
    fn windows(&self) -> Vec<HWND> {
        struct Search {
            number: u32,
            found: Vec<HWND>,
        }
        unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
            // SAFETY: `search` is the local of `windows` below, which outlives the call of EnumWindows.
            let search = unsafe { &mut *(search as *mut Search) };
            let mut owner = 0;
            // SAFETY: Windows gives a window; the number is written to a local.
            unsafe {
                GetWindowThreadProcessId(window, &mut owner);
                if owner == search.number && IsWindowVisible(window) != 0 {
                    search.found.push(window);
                }
            }
            1
        }
        let mut search = Search { number: self.number, found: Vec::new() };
        // SAFETY: `look` has the form Windows asks for and gets the local above.
        unsafe { EnumWindows(Some(look), &raw mut search as LPARAM) };
        search.found
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, given back once.
        unsafe { CloseHandle(self.handle) };
    }
}

fn running_from(folder: &Path) -> Vec<Running> {
    let Ok(folder) = std::fs::canonicalize(folder) else { return Vec::new() };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: `entry` says its own size; the list is given back at the end.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            let name = name.trim_end_matches('\0');
            if ["Dimension.exe", "Dimension-mcp.exe"].iter().any(|ours| ours.eq_ignore_ascii_case(name)) {
                let ours = |one: &Running| one.file().and_then(|file| std::fs::canonicalize(file).ok()).is_some_and(|file| file.parent() == Some(&folder));
                found.extend(Running::open(entry.th32ProcessID).filter(ours));
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    found
}

/// Closes what runs from this folder: windows are asked to close, so that a drawing can still be saved, and only what has
/// no window is ended. False when a window stays open.
pub fn close(folder: &Path) -> bool {
    let (seen, unseen): (Vec<Running>, Vec<Running>) = running_from(folder).into_iter().partition(|one| !one.windows().is_empty());
    for window in seen.iter().flat_map(Running::windows) {
        // SAFETY: posts a message; a window that has just gone is no fault.
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    let until = Instant::now() + POLITE;
    if !seen.iter().all(|one| one.ends_within(until.saturating_duration_since(Instant::now()))) {
        return false;
    }
    for one in &unseen {
        // SAFETY: the handle was opened with the right to end it.
        unsafe { TerminateProcess(one.handle, 0) };
        one.ends_within(POLITE);
    }
    sleep(Duration::from_millis(100)); // Windows lets go of the file a moment later
    true
}
