//! Gives the Windows bridge (`lettai-mcp.exe`) its own file icon and a readable
//! description, so Task Manager and Explorer show "LettAi MCP Bridge" with the
//! MCP icon instead of the default executable icon. Other targets have no
//! file icons for plain executables, so nothing is embedded there.

fn main() {
    println!("cargo:rerun-if-changed=../desktop/icons/mcp/lettai-mcp.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources();
    }
}

/// The resource compiler ships with the Windows SDK, as for the app itself.
#[cfg(windows)]
fn embed_windows_resources() {
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../desktop/icons/mcp/lettai-mcp.ico");
    let mut resource = tauri_winres::WindowsResource::new();
    resource
        .set_icon(icon.to_str().expect("UTF-8 icon path"))
        .set("FileDescription", "LettAi MCP Bridge")
        .set("ProductName", "LettAi")
        .set("CompanyName", "LettAi")
        .set("LegalCopyright", "Copyright © 2026 GuqierMcl and MailX contributors. Modifications © 2026 LettAi contributors.")
        .set("InternalName", "lettai-mcp")
        .set("OriginalFilename", "lettai-mcp.exe");
    resource
        .compile()
        .expect("embed the MCP bridge icon and version information");
}

/// Cross builds for Windows from another host skip the icon.
#[cfg(not(windows))]
fn embed_windows_resources() {}
