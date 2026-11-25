//! Real chatgpt.com with the real profile; run by hand or in the final gate.

mod common;

use common::*;
use std::{collections::HashSet, fs, path::PathBuf, time::Duration};

#[test]
#[ignore = "chatgpt.com real, perfil real e Chrome + Xvfb (DISPLAY)"]
fn live_generates_image_on_chatgpt() {
    let out: PathBuf = PathBuf::from(std::env::var("HOME").expect("HOME"))
        .join(".local/share/azam-images-bridge/out");
    let before: HashSet<PathBuf> = files_in(&out).into_iter().collect();
    let (mut client, _) = McpClient::start(None, None);
    let outcome = client.generate(
        "um gato azul em aquarela",
        Some(300),
        Duration::from_secs(360),
    );
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let new: Vec<PathBuf> = files_in(&out)
        .into_iter()
        .filter(|path| !before.contains(path))
        .collect();
    assert!(!new.is_empty(), "no new file in {}", out.display());
    let bytes = fs::read(&new[0]).unwrap();
    let is_png = bytes.starts_with(&PNG_MAGIC);
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_webp = bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    assert!(
        is_png || is_jpeg || is_webp,
        "not PNG/WebP/JPEG: {}",
        new[0].display()
    );
    assert!(!outcome.image_blocks().is_empty() || outcome.text().contains("só o path"));
}
