//! Draws the application icon and embeds it together with the manifest.

use std::path::PathBuf;

#[path = "src/art/logo.rs"]
mod logo;

fn frame(n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes());
    out.extend((n as i32).to_le_bytes());
    out.extend((n as i32 * 2).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]);
    for y in (0..n).rev() {
        for x in 0..n {
            let [r, g, b, a] = logo::icon((x * 16 / n) as i32, (y * 16 / n) as i32);
            out.extend([b, g, r, a]);
        }
    }
    out.extend(std::iter::repeat_n(0u8, n.div_ceil(32) * 4 * n));
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/art/logo.rs");
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let frames: Vec<Vec<u8>> = sizes.iter().map(|&n| frame(n)).collect();
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (n, f) in sizes.iter().zip(&frames) {
        ico.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((f.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += f.len() as u32;
    }
    frames.iter().for_each(|f| ico.extend(f));
    let path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("firstlight.ico");
    std::fs::write(&path, ico).unwrap();

    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id(path.to_str().unwrap(), "1");
    res.set("ProductName", "Firstlight");
    res.set("FileDescription", "Firstlight");
    res.set("LegalCopyright", "MIT License. Not affiliated with Roblox Corporation.");
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
<activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
</windowsSettings></application>
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>"#,
    );
    res.compile().expect("embedding resources");
}
