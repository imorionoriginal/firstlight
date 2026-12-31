//! Quiet Wi-Fi: while a game runs, Windows does not look for other networks. The search takes
//! the radio away from the connection for a moment, which shows up in games as a ping spike.
//!
//! Windows ties the change to our handle and undoes it when the handle closes, so nothing is
//! left behind, not even after a crash.

use crate::util::log;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::*;

/// Windows switches the search back on after a reconnect, so look again this often.
const AGAIN: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct QuietWifi {
    handle: Option<HANDLE>,
    checked: Option<Instant>,
}

impl QuietWifi {
    /// Call this regularly while the game runs. Turning it off gives Windows its default back.
    pub fn keep(&mut self, on: bool) {
        if !on {
            self.release();
            return;
        }
        if self.checked.is_some_and(|t| t.elapsed() < AGAIN) {
            return;
        }
        self.checked = Some(Instant::now());
        if self.handle.is_none() {
            self.handle = open();
        }
        let Some(h) = self.handle else { return };
        for id in connected(h) {
            if scanning(h, &id) != Some(true) {
                continue;
            }
            let scan = set(h, &id, wlan_intf_opcode_background_scan_enabled, false);
            let stream = set(h, &id, wlan_intf_opcode_media_streaming_mode, true);
            log(format!("quiet Wi-Fi: search off ({scan}), streaming mode on ({stream})"));
        }
    }

    fn release(&mut self) {
        self.checked = None;
        if let Some(h) = self.handle.take() {
            unsafe { WlanCloseHandle(h, None) };
        }
    }
}

impl Drop for QuietWifi {
    fn drop(&mut self) {
        self.release();
    }
}

/// Fails on computers without Wi-Fi, where there is nothing to do.
fn open() -> Option<HANDLE> {
    let (mut version, mut h) = (0, HANDLE::default());
    (unsafe { WlanOpenHandle(2, None, &mut version, &mut h) } == 0).then_some(h)
}

fn connected(h: HANDLE) -> Vec<GUID> {
    let mut list = std::ptr::null_mut();
    unsafe {
        if WlanEnumInterfaces(h, None, &mut list) != 0 || list.is_null() {
            return vec![];
        }
        let first = (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
        let all = std::slice::from_raw_parts(first, (*list).dwNumberOfItems as usize);
        let ids = all.iter().filter(|i| i.isState == wlan_interface_state_connected).map(|i| i.InterfaceGuid).collect();
        WlanFreeMemory(list as *const c_void);
        ids
    }
}

fn scanning(h: HANDLE, id: &GUID) -> Option<bool> {
    let (mut size, mut data) = (0, std::ptr::null_mut());
    unsafe {
        if WlanQueryInterface(h, id, wlan_intf_opcode_background_scan_enabled, None, &mut size, &mut data, None) != 0 || data.is_null() {
            return None;
        }
        let v = (size >= 4).then(|| *(data as *const i32) != 0);
        WlanFreeMemory(data);
        v
    }
}

/// Returns the Windows error code, 0 means done.
fn set(h: HANDLE, id: &GUID, what: WLAN_INTF_OPCODE, on: bool) -> u32 {
    let v = on as i32;
    unsafe { WlanSetInterface(h, id, what, size_of::<i32>() as u32, &v as *const i32 as *const c_void, None) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_nothing_while_switched_off() {
        let mut w = QuietWifi::default();
        w.keep(false);
        assert!(w.handle.is_none() && w.checked.is_none());
    }

    /// Changes the real connection for a moment: `cargo test -- --ignored`, never during a game.
    #[test]
    #[ignore]
    fn windows_undoes_it_when_the_handle_closes() {
        let look = open().expect("this computer has Wi-Fi");
        let id = *connected(look).first().expect("Wi-Fi is connected");
        assert_eq!(scanning(look, &id), Some(true));
        let mut w = QuietWifi::default();
        w.keep(true);
        assert_eq!(scanning(look, &id), Some(false));
        w.keep(false);
        assert_eq!(scanning(look, &id), Some(true));
        unsafe { WlanCloseHandle(look, None) };
    }
}
