//! Thin, safe wrappers around the Win32 calls the launcher needs.

use crate::util::{log, wide};
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

/// Copies with their own data folder also get their own locks.
fn lock_name(name: &str) -> Vec<u16> {
    if crate::util::is_portable() {
        let home = crate::util::home().to_string_lossy().to_lowercase();
        wide(&format!("{name}-{}", &crate::util::md5_hex(home.as_bytes())[..12]))
    } else {
        wide(name)
    }
}

/// A session-wide lock shared by all Firstlight processes.
pub struct NamedMutex {
    handle: HANDLE,
    owned: bool,
}

unsafe impl Send for NamedMutex {}

impl NamedMutex {
    pub fn acquire(name: &str, wait_ms: u32) -> Option<Self> {
        unsafe {
            let handle = CreateMutexW(None, false, PCWSTR(lock_name(name).as_ptr())).ok()?;
            let r = WaitForSingleObject(handle, wait_ms);
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                Some(Self { handle, owned: true })
            } else {
                let _ = CloseHandle(handle);
                None
            }
        }
    }
}

/// Does a process with this lock exist? Only looks, so it can never get in anyone's way.
pub fn mutex_taken(name: &str) -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(lock_name(name).as_ptr())) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

impl Drop for NamedMutex {
    fn drop(&mut self) {
        unsafe {
            if self.owned {
                let _ = ReleaseMutex(self.handle);
            }
            let _ = CloseHandle(self.handle);
        }
    }
}

pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

pub fn free_space(path: &Path) -> Option<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide(&path.to_string_lossy()).as_ptr()), Some(&mut free), None, None).ok()? };
    Some(free)
}

pub fn has_webview2() -> bool {
    const ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let ok = |k: windows_registry::Result<windows_registry::Key>| {
        k.and_then(|k| k.get_string("pv")).is_ok_and(|v| !v.is_empty() && v != "0.0.0.0")
    };
    ok(LOCAL_MACHINE.open(format!("SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{ID}")))
        || ok(LOCAL_MACHINE.open(format!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{ID}")))
        || ok(CURRENT_USER.open(format!("Software\\Microsoft\\EdgeUpdate\\Clients\\{ID}")))
}

pub fn install_webview2(root: &Path) {
    let setup = root.join("WebView2RuntimeInstaller").join("MicrosoftEdgeWebview2Setup.exe");
    if setup.is_file() {
        log("installing the WebView2 runtime");
        let _ = std::process::Command::new(setup).args(["/silent", "/install"]).status();
    }
}

/// (pid, parent pid, executable name) of every running process. Opens no handle to any of them.
pub fn processes() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn pids_of(name: &str) -> Vec<u32> {
    processes().into_iter().filter(|p| p.2.eq_ignore_ascii_case(name)).map(|p| p.0).collect()
}

/// The visible main window of a process, if it has one yet.
pub fn main_window(pid: u32) -> Option<HWND> {
    struct Find {
        pid: u32,
        hit: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> BOOL {
        let f = &mut *(l.0 as *mut Find);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == f.pid && IsWindowVisible(hwnd).as_bool() {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            // A minimised window is tiny but still the right one.
            if IsIconic(hwnd).as_bool() || (r.right - r.left > 200 && r.bottom - r.top > 150) {
                f.hit = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut f = Find { pid, hit: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut _ as isize));
    }
    f.hit
}

/// Is a program running from this file? Windows refuses write access to running executables,
/// so this needs no handle to the process itself.
pub fn in_use(exe: &Path) -> bool {
    match std::fs::OpenOptions::new().write(true).open(exe) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32),
    }
}

/// Give a game window the Firstlight icon. Only documented window properties are used:
/// the icon message for the title bar and Alt+Tab, the taskbar properties for the taskbar.
pub fn brand(hwnd: HWND, exe: &Path) -> Result<()> {
    unsafe {
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let n = GetSystemMetrics(metric);
            if let Ok(icon) = LoadImageW(Some(inst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, n, n, LR_SHARED) {
                set_icon(hwnd, kind, icon.0 as isize);
            }
        }
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd)?;
        let path = exe.display();
        store.SetValue(&PKEY_AppUserModel_RelaunchCommand, &text_value(&format!("\"{path}\" --launch player"))?)?;
        store.SetValue(&PKEY_AppUserModel_RelaunchDisplayNameResource, &text_value("Roblox")?)?;
        store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &text_value(&format!("{path},0"))?)?;
        // The id comes last: it makes the taskbar read the values above.
        store.SetValue(&PKEY_AppUserModel_ID, &text_value("Firstlight.Roblox")?)?;
        store.Commit()?;
    }
    Ok(())
}

/// The icon handle dies with this process, so take it back before leaving a running game.
pub fn unbrand(hwnd: HWND) {
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            set_icon(hwnd, ICON_BIG, 0);
            set_icon(hwnd, ICON_SMALL, 0);
        }
    }
}

unsafe fn set_icon(hwnd: HWND, kind: u32, icon: isize) {
    SendMessageTimeoutW(hwnd, WM_SETICON, WPARAM(kind as usize), LPARAM(icon), SMTO_ABORTIFHUNG, 500, None);
}

unsafe fn text_value(s: &str) -> Result<PROPVARIANT> {
    let copy = SHStrDupW(PCWSTR(wide(s).as_ptr()))?;
    let mut v = PROPVARIANT::default();
    let inner = &mut *v.Anonymous.Anonymous;
    inner.vt = VT_LPWSTR;
    inner.Anonymous.pwszVal = copy;
    Ok(v)
}

/// Start a program and forget about it. All handles are closed right away: Roblox's
/// anti-tamper does not like other processes holding on to it.
pub fn spawn(exe: &Path, args: &str, dir: &Path, flags: PROCESS_CREATION_FLAGS) -> Result<u32> {
    let app = wide(&exe.to_string_lossy());
    let mut cmd = wide(format!("\"{}\" {args}", exe.display()).trim_end());
    let cwd = wide(&dir.to_string_lossy());
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(PCWSTR(app.as_ptr()), Some(PWSTR(cmd.as_mut_ptr())), None, None, false, flags, None, PCWSTR(cwd.as_ptr()), &si, &mut pi)
            .map_err(|e| anyhow!("{}: {}", exe.display(), e.message()))?;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    Ok(pi.dwProcessId)
}

/// Milliseconds since this process was created.
pub fn process_age_ms() -> u32 {
    unsafe {
        let (mut c, mut e, mut k, mut u) = Default::default();
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).is_err() {
            return 0;
        }
        let now = windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime();
        let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        (v(now).saturating_sub(v(c)) / 10_000) as u32
    }
}

pub fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn refresh_rate() -> u32 {
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe {
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut m).as_bool() && m.dmDisplayFrequency > 1 {
            m.dmDisplayFrequency
        } else {
            60
        }
    }
}

pub fn local_hour() -> f32 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as f32 + t.wMinute as f32 / 60.0
}

/// Days since 1970 in local time, and the weekday (0 = Monday) of a timestamp.
pub fn local_day(ts: u64) -> (i64, u32) {
    let offset = {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let now = crate::util::now() as i64;
        let local = (t.wHour as i64) * 3600 + (t.wMinute as i64) * 60 + t.wSecond as i64;
        let mut d = local - now.rem_euclid(86400);
        if d > 14 * 3600 {
            d -= 86400;
        }
        if d < -12 * 3600 {
            d += 86400;
        }
        (d + 450).div_euclid(900) * 900
    };
    let day = (ts as i64 + offset).div_euclid(86400);
    (day, (day + 3).rem_euclid(7) as u32)
}

/// Open a folder, web page or protocol with its default program.
pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(wide(target).as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

pub fn message(text: &str, error: bool) {
    unsafe {
        MessageBoxW(None, PCWSTR(wide(text).as_ptr()), w!("Firstlight"), if error { MB_ICONERROR } else { MB_ICONINFORMATION } | MB_SETFOREGROUND);
    }
}

pub fn ask(text: &str) -> bool {
    unsafe { MessageBoxW(None, PCWSTR(wide(text).as_ptr()), w!("Firstlight"), MB_ICONQUESTION | MB_YESNO | MB_SETFOREGROUND) == IDYES }
}

pub fn set_clipboard(text: &str) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let data = wide(text);
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(13, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn get_clipboard() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(h) = GetClipboardData(13) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let s = std::slice::from_raw_parts(p, max);
                let n = s.iter().position(|&c| c == 0).unwrap_or(max);
                out = String::from_utf16_lossy(&s[..n]);
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn pick_file(owner: HWND, label: &str, pattern: &str) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let (l, p) = (wide(label), wide(pattern));
        dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(l.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }]).ok()?;
        dlg.Show(Some(owner)).ok()?;
        let path = dlg.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = path.to_string().ok()?;
        CoTaskMemFree(Some(path.0 as *const _));
        Some(PathBuf::from(s))
    }
}

pub fn create_shortcut(link: &Path, exe: &Path, args: &str, about: &str) -> Result<()> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe_w = wide(&exe.to_string_lossy());
        sl.SetPath(PCWSTR(exe_w.as_ptr()))?;
        sl.SetArguments(PCWSTR(wide(args).as_ptr()))?;
        sl.SetDescription(PCWSTR(wide(about).as_ptr()))?;
        sl.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)?;
        if let Some(d) = exe.parent() {
            sl.SetWorkingDirectory(PCWSTR(wide(&d.to_string_lossy()).as_ptr()))?;
        }
        if let Some(d) = link.parent() {
            std::fs::create_dir_all(d)?;
        }
        sl.cast::<IPersistFile>()?.Save(PCWSTR(wide(&link.to_string_lossy()).as_ptr()), true)?;
    }
    Ok(())
}

pub fn desktop_dir() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok()?;
        CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_programs_are_recognised_by_their_file() {
        assert!(in_use(&std::env::current_exe().unwrap()));
        let copy = std::env::temp_dir().join(format!("firstlight-idle-{}.exe", std::process::id()));
        std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        assert!(!in_use(&copy));
        std::fs::remove_file(&copy).unwrap();
        assert!(!in_use(&copy));
    }
}
