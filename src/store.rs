//! The Microsoft Store edition of Roblox: detection, launching and link translation.

use crate::util::wide;
use anyhow::{anyhow, Result};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Foundation::Uri;
use windows::System::{Launcher, LauncherOptions};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::GetPackagesByPackageFamily;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::UI::Shell::{ApplicationActivationManager, IApplicationActivationManager, AO_NONE};

/// The current desktop build first, then the retired UWP app.
const FAMILIES: [(&str, &str); 2] =
    [("ROBLOXCorporation.RobloxGDK_55nm5eh3cm0pr", "Game"), ("ROBLOXCORPORATION.ROBLOX_55nm5eh3cm0pr", "App")];

#[derive(Clone, Debug)]
pub struct StoreApp {
    pub family: &'static str,
    pub app_id: &'static str,
    pub version: String,
}

pub fn find() -> Option<StoreApp> {
    FAMILIES.iter().find_map(|&(family, app_id)| {
        let full = full_name(family)?;
        let version = full.split('_').nth(1).unwrap_or_default().to_string();
        Some(StoreApp { family, app_id, version })
    })
}

fn full_name(family: &str) -> Option<String> {
    unsafe {
        let fam = wide(family);
        let (mut count, mut len) = (0u32, 0u32);
        let r = GetPackagesByPackageFamily(PCWSTR(fam.as_ptr()), &mut count, None, &mut len, None);
        if r != ERROR_INSUFFICIENT_BUFFER || count == 0 {
            return None;
        }
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buf = vec![0u16; len as usize];
        let r = GetPackagesByPackageFamily(PCWSTR(fam.as_ptr()), &mut count, Some(names.as_mut_ptr()), &mut len, Some(PWSTR(buf.as_mut_ptr())));
        if r != ERROR_SUCCESS {
            return None;
        }
        names.first()?.to_string().ok()
    }
}

/// Start the Store app, either plainly or with a `roblox://` link aimed at exactly that package.
pub fn launch(app: &StoreApp, link: Option<&str>) -> Result<()> {
    if let Some(link) = link {
        let opts = LauncherOptions::new()?;
        opts.SetTargetApplicationPackageFamilyName(&HSTRING::from(app.family))?;
        let ok = Launcher::LaunchUriWithOptionsAsync(&Uri::CreateUri(&HSTRING::from(link))?, &opts)?.join()?;
        return if ok { Ok(()) } else { Err(anyhow!("Windows refused to open the link in the Store app")) };
    }
    unsafe {
        let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        m.ActivateApplication(&HSTRING::from(format!("{}!{}", app.family, app.app_id)), PCWSTR::null(), AO_NONE)?;
    }
    Ok(())
}

pub fn open_store_page() {
    crate::win::open("ms-windows-store://search/?query=Roblox");
}
