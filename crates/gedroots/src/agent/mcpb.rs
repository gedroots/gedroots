//! Claude Desktop extension (`.mcpb`, MCP Bundle): a zip with a `manifest.json` and a small Node.js
//! script that passes Claude Desktop's stdio messages to the app's HTTP server. Claude Desktop runs
//! it with the Node.js it ships (macOS and Windows), so the user installs nothing, edits no file and
//! never sees the token: the script reads it from the agents setting file at each session.
//!
//! The bundle is written to the cache folder and opened with the system, which hands it to Claude
//! Desktop's install window.

use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const SERVER: &str = include_str!("mcpb/server.js");
const ICON: &[u8] = include_bytes!("../../../../packaging/icon.png");

/// Manifest of the bundle (MCPB spec 0.3). `settings` is the absolute path of the agents setting
/// file, where the script reads the token.
pub fn manifest(url: &str, settings: &Path) -> serde_json::Value {
    serde_json::json!({
        "manifest_version": "0.3",
        "name": "gedroots",
        "display_name": "GEDRoots",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Your family tree open in GEDRoots: search, read records, plan research and propose records to review.",
        "author": { "name": "GEDRoots", "url": env!("CARGO_PKG_REPOSITORY") },
        "homepage": env!("CARGO_PKG_REPOSITORY"),
        "license": "MIT OR Apache-2.0",
        "icon": "icon.png",
        "server": {
            "type": "node",
            "entry_point": "server/index.js",
            "mcp_config": {
                "command": "node",
                "args": ["${__dirname}/server/index.js"],
                "env": {
                    "GEDROOTS_URL": url,
                    "GEDROOTS_SETTINGS": settings.to_string_lossy(),
                },
            },
        },
        "tools_generated": true,
        "prompts_generated": true,
        "compatibility": {
            "platforms": ["darwin", "win32"],
            "runtimes": { "node": ">=18.0.0" },
        },
    })
}

/// The bundle's bytes.
pub fn bundle(url: &str, settings: &Path) -> Result<Vec<u8>, String> {
    let err = |e: zip::result::ZipError| e.to_string();
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).unix_permissions(0o644);
    let manifest = serde_json::to_string_pretty(&manifest(url, settings)).map_err(|e| e.to_string())?;
    for (name, bytes, opts) in [
        ("manifest.json", manifest.as_bytes(), deflated),
        ("server/index.js", SERVER.as_bytes(), deflated),
        ("icon.png", ICON, deflated.compression_method(CompressionMethod::Stored)),
    ] {
        zip.start_file(name, opts).map_err(err)?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(err)?.into_inner())
}

/// Writes `GEDRoots.mcpb` in the cache folder (replaced each time) and returns its path.
pub fn write() -> Result<PathBuf, String> {
    let settings = super::settings_path().ok_or("no configuration folder")?;
    let dir = dirs::cache_dir().ok_or("no cache folder")?.join("GEDRoots");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("GEDRoots.mcpb");
    std::fs::write(&path, bundle(&super::url(), &settings)?).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn bundle_has_manifest_script_and_no_token() {
        let settings = Path::new("/home/me/.config/GEDRoots/agents");
        let bytes = bundle("http://127.0.0.1:47280/mcp", settings).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name("manifest.json").unwrap().read_to_string(&mut text).unwrap();
        let m: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(m["server"]["type"], "node");
        assert_eq!(m["server"]["mcp_config"]["env"]["GEDROOTS_SETTINGS"], "/home/me/.config/GEDRoots/agents");
        assert!(!text.contains("Bearer"));
        assert!(zip.by_name("server/index.js").is_ok());
        assert!(zip.by_name("icon.png").is_ok());
    }
}
