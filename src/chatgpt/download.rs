//! Image download (in-page `fetch` → base64), format check and atomic save under `out/`.

use super::selectors::{self, Element, Strategy};
use crate::browser::{ensure_private_dir, BrowserSession};
use crate::telemetry::error::{ErrorKind, FlowError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct SavedImage {
    pub path: PathBuf,
    pub mime: &'static str,
    pub bytes_len: usize,
    pub data: Vec<u8>,
}

/// `(mime, extension)` from the magic number; only PNG, WebP and JPEG are accepted.
pub(super) fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// `<UTC-ms>-<pid>-<n>.<ext>`, `n` starting at 1.
pub(super) fn file_name(utc_ms: i64, pid: u32, n: usize, ext: &str) -> String {
    format!("{utc_ms}-{pid}-{n}.{ext}")
}

fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let target = dir.join(name);
    let temporary = dir.join(format!(".{name}.tmp"));
    let write = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &target)
    };
    write().map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("não consegui gravar {}: {error}", target.display())
    })?;
    Ok(target)
}

/// Validates every image first (any non-PNG/WebP/JPEG fails the whole call with nothing
/// written), then saves them in order; a failed write removes the files already saved.
pub(super) fn save_all(
    out_dir: &Path,
    utc_ms: i64,
    pid: u32,
    raw: Vec<Vec<u8>>,
) -> Result<Vec<SavedImage>, String> {
    let mut kinds = Vec::with_capacity(raw.len());
    for (index, bytes) in raw.iter().enumerate() {
        kinds.push(sniff(bytes).ok_or_else(|| {
            format!(
                "a imagem {} baixada não é PNG, WebP nem JPEG ({} bytes); nada foi gravado",
                index + 1,
                bytes.len()
            )
        })?);
    }
    ensure_private_dir(out_dir)?;
    let mut saved: Vec<SavedImage> = Vec::with_capacity(raw.len());
    for (index, (bytes, (mime, ext))) in raw.into_iter().zip(kinds).enumerate() {
        let name = file_name(utc_ms, pid, index + 1, ext);
        match write_atomic(out_dir, &name, &bytes) {
            Ok(path) => saved.push(SavedImage {
                path,
                mime,
                bytes_len: bytes.len(),
                data: bytes,
            }),
            Err(error) => {
                for image in &saved {
                    let _ = fs::remove_file(&image.path);
                }
                return Err(error);
            }
        }
    }
    Ok(saved)
}

impl BrowserSession {
    /// Downloads every generated image through the page (step `download`), then saves them
    /// in `out/` (step `save`).
    pub(super) async fn download_images(&self) -> Result<Vec<SavedImage>, FlowError> {
        let steps = self.steps.clone();
        let raw = steps.run("download", self.fetch_images()).await?;
        let utc_ms = jiff::Timestamp::now().as_millisecond();
        steps
            .time("save", || {
                save_all(&self.paths.out_dir, utc_ms, std::process::id(), raw)
            })
            .map_err(FlowError::from)
    }

    async fn fetch_images(&self) -> Result<Vec<Vec<u8>>, FlowError> {
        let value = self.evaluate(&selectors::generated_images_script()).await?;
        let mut sources: Vec<String> = serde_json::from_value(value)
            .map_err(|error| format!("Could not read the generated images: {error}"))?;
        if sources.is_empty() {
            sources = self.aria_image_sources().await?;
            if !sources.is_empty() {
                self.note_strategy(Element::GalleryImage, Strategy::Aria);
            }
        } else {
            self.note_strategy(Element::GalleryImage, Strategy::Css);
        }
        if sources.is_empty() {
            return Err(FlowError::new(
                ErrorKind::NoImage,
                format!(
                    "seletor `{}` não encontrado: nenhuma imagem pronta para baixar",
                    selectors::GALLERY_IMAGE_SELECTOR
                ),
            ));
        }
        let invalid = |message: String| FlowError::new(ErrorKind::DownloadInvalid, message);
        let mut raw = Vec::with_capacity(sources.len());
        for (index, source) in sources.iter().enumerate() {
            let encoded = self
                .evaluate(&selectors::fetch_image_script(source))
                .await
                .map_err(|error| {
                    invalid(format!("falha ao baixar a imagem {}: {error}", index + 1))
                })?;
            let Value::String(encoded) = encoded else {
                return Err(invalid(format!(
                    "falha ao baixar a imagem {}: resposta vazia",
                    index + 1
                )));
            };
            raw.push(STANDARD.decode(encoded).map_err(|error| {
                invalid(format!(
                    "falha ao baixar a imagem {}: base64 inválido ({error})",
                    index + 1
                ))
            })?);
        }
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    #[test]
    fn sniff_detects_the_three_formats_and_rejects_the_rest() {
        assert_eq!(sniff(PNG), Some(("image/png", "png")));
        assert_eq!(
            sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0]),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            sniff(b"RIFF\x10\0\0\0WEBPVP8 "),
            Some(("image/webp", "webp"))
        );
        assert_eq!(sniff(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(sniff(b"RIFF"), None);
        assert_eq!(sniff(b"GIF89a"), None);
        assert_eq!(sniff(b"<html></html>"), None);
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G']), None);
        assert_eq!(sniff(&[]), None);
    }

    #[test]
    fn file_names_follow_the_pattern() {
        assert_eq!(
            file_name(1_700_000_000_123, 42, 1, "png"),
            "1700000000123-42-1.png"
        );
    }

    #[test]
    fn save_all_writes_private_files_and_returns_the_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("out");
        let saved = save_all(&out, 7, 9, vec![PNG.to_vec(), b"\xFF\xD8\xFFabc".to_vec()]).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].path, out.join("7-9-1.png"));
        assert_eq!(saved[0].mime, "image/png");
        assert_eq!(saved[0].bytes_len, PNG.len());
        assert_eq!(saved[1].path, out.join("7-9-2.jpg"));
        assert_eq!(fs::read(&saved[0].path).unwrap(), PNG);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&saved[0].path), 0o600);
        assert_eq!(mode(&out), 0o700);
        let leftovers = fs::read_dir(&out).unwrap().count();
        assert_eq!(leftovers, 2, "no temporary file may remain");
    }

    #[test]
    fn save_all_rejects_an_invalid_image_without_writing_anything() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("out");
        let error = save_all(&out, 7, 9, vec![PNG.to_vec(), b"<html>".to_vec()]).unwrap_err();
        assert!(error.contains("imagem 2"), "{error}");
        assert!(!out.exists() || fs::read_dir(&out).unwrap().count() == 0);
    }
}
