//! Reference images: copied under names unique to the call, uploaded through the "+" picker
//! (the native file chooser is intercepted over CDP), the one-time usage-rights dialog
//! accepted, then each one included in the prompt as a chip.

use super::{
    next_event,
    selectors::{asset_item, Target},
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{sleep, Instant};

const STEP_WAIT: Duration = Duration::from_secs(10);
const CHOOSER_WAIT: Duration = Duration::from_secs(10);
const UPLOAD_WAIT: Duration = Duration::from_secs(90);
const CHIP_WAIT: Duration = Duration::from_secs(10);
/// After clicking an entry, how long the chip gets before "Incluir no comando" is clicked.
const DIRECT_INCLUDE: Duration = Duration::from_millis(1500);
const POLL: Duration = Duration::from_millis(400);

#[derive(Debug, Deserialize)]
struct UploadState {
    dialog: bool,
    picker: bool,
    uploading: Vec<String>,
    ready: Vec<String>,
    chips: usize,
    busy_chips: usize,
}

fn upload_state_script(names: &[String]) -> String {
    format!(
        r#"const names = {names};
const items = [...document.querySelectorAll('button.asset-item, [role=option]')].filter(visible);
const busy = (i) => /enviando|uploading/i.test(i.innerText || '') || !!i.querySelector('mat-spinner, mat-progress-spinner, [role=progressbar]');
const uploading = names.filter((n) => items.some((i) => (i.innerText || '').includes(n) && busy(i)));
const ready = names.filter((n) => !uploading.includes(n) && items.some((i) => (i.innerText || '').includes(n)));
const chips = [...document.querySelectorAll('flow-image-ingredient-chip')].filter(visible);
return {{ dialog: [...document.querySelectorAll('mat-dialog-container')].some(visible), picker: items.length > 0, uploading, ready, chips: chips.length, busy_chips: chips.filter((c) => c.querySelector('[aria-busy="true"]')).length }};"#,
        names = Value::from(names)
    )
}

/// Copies each reference into `dir` as `ref-<n>-<8 hex>.<ext>`: the picker lists files by
/// name, so a fresh name finds this call's upload and never an older one.
pub(super) fn stage_references(references: &[PathBuf], dir: &Path) -> Result<Vec<PathBuf>, String> {
    let tag = uuid::Uuid::now_v7().simple().to_string();
    references
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let ext = source
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("png")
                .to_lowercase();
            let target = dir.join(format!("ref-{}-{}.{ext}", index + 1, &tag[tag.len() - 8..]));
            fs::copy(source, &target)
                .map(|_| target)
                .map_err(|error| format!("não consegui preparar {}: {error}", source.display()))
        })
        .collect()
}

fn attach_error(message: impl Into<String>) -> FlowError {
    FlowError::new(ErrorKind::AttachFailed, message)
}

impl BrowserSession {
    async fn upload_state(&self, names: &[String]) -> Result<UploadState, String> {
        self.flow_eval(&upload_state_script(names)).await
    }

    async fn open_picker(&self, names: &[String]) -> Result<(), FlowError> {
        if !self.upload_state(names).await?.picker {
            self.flow_click(&Target::AddMenu.find(), STEP_WAIT).await?;
        }
        Ok(())
    }

    /// Upload, consent, wait, include: all `files` end up as ready chips in the composer.
    pub(super) async fn attach_flow_references(&self, files: &[PathBuf]) -> Result<(), FlowError> {
        let names: Vec<String> = files
            .iter()
            .filter_map(|file| file.file_name()?.to_str().map(str::to_owned))
            .collect();
        let paths: Vec<&str> = files.iter().filter_map(|file| file.to_str()).collect();
        let cdp = self.cdp()?;
        cdp.call("DOM.enable", json!({})).await?;
        cdp.call(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled": true}),
        )
        .await?;
        let mut events = cdp.subscribe();
        self.open_picker(&names).await?;
        self.flow_click(&Target::Upload.find(), STEP_WAIT).await?;
        let chooser = next_event(&mut events, "Page.fileChooserOpened", CHOOSER_WAIT, |_| {
            true
        })
        .await
        .ok_or_else(|| {
            attach_error("o Flow não abriu o seletor de arquivos para as referências")
        })?;
        cdp.call(
            "DOM.setFileInputFiles",
            json!({"files": paths, "backendNodeId": chooser["backendNodeId"]}),
        )
        .await?;
        let base_chips = self.wait_uploads(&names).await?;
        for (index, name) in names.iter().enumerate() {
            self.include(name, base_chips + index + 1, &names).await?;
        }
        let _ = cdp
            .call(
                "Page.setInterceptFileChooserDialog",
                json!({"enabled": false}),
            )
            .await;
        self.wait_chips_ready(&names).await
    }

    /// Accepts the usage-rights dialog when it shows; returns the chip count before including.
    async fn wait_uploads(&self, names: &[String]) -> Result<usize, FlowError> {
        let started = Instant::now();
        loop {
            let state = self.upload_state(names).await?;
            if state.dialog {
                let consent = Target::Consent.find();
                if let Some((strategy, _)) = self.flow_find(&consent, true).await? {
                    self.note_flow_strategy(consent.name, strategy);
                    // The dialog may close under the click: keep polling, as before.
                    match self.flow_click(&consent, STEP_WAIT).await {
                        Err(error) if error.kind != ErrorKind::ElementNotFound => {
                            return Err(error)
                        }
                        _ => {}
                    }
                }
            } else if state.ready.len() == names.len() {
                return Ok(state.chips);
            }
            if started.elapsed() >= UPLOAD_WAIT {
                return Err(attach_error(format!(
                    "as referências não terminaram de subir para o Flow em {} s (enviando: {:?})",
                    UPLOAD_WAIT.as_secs(),
                    state.uploading
                )));
            }
            sleep(POLL).await;
        }
    }

    /// Clicks the entry of `name`; when no chip shows up, clicks "Incluir no comando".
    async fn include(&self, name: &str, want: usize, names: &[String]) -> Result<(), FlowError> {
        self.open_picker(names).await?;
        self.flow_click(&asset_item(&[name]), STEP_WAIT).await?;
        let started = Instant::now();
        let mut included = false;
        loop {
            sleep(POLL).await;
            if self.upload_state(names).await?.chips >= want {
                return Ok(());
            }
            if !included && started.elapsed() >= DIRECT_INCLUDE {
                self.flow_click(&Target::Include.find(), STEP_WAIT).await?;
                included = true;
            }
            if started.elapsed() >= CHIP_WAIT {
                return Err(attach_error(format!(
                    "a referência {name} não entrou no comando do Flow"
                )));
            }
        }
    }

    async fn wait_chips_ready(&self, names: &[String]) -> Result<(), FlowError> {
        let started = Instant::now();
        loop {
            let state = self.upload_state(names).await?;
            if state.picker {
                self.press_escape().await?;
            } else if state.busy_chips == 0 {
                return Ok(());
            }
            if started.elapsed() >= CHIP_WAIT {
                return Err(attach_error(
                    "as referências ficaram carregando no comando do Flow",
                ));
            }
            sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_copies_get_unique_numbered_names() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let first = source.path().join("Gato.PNG");
        let second = source.path().join("noext");
        fs::write(&first, b"a").unwrap();
        fs::write(&second, b"b").unwrap();
        let staged = stage_references(&[first, second], target.path()).unwrap();
        let names: Vec<String> = staged
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(
            names[0].starts_with("ref-1-") && names[0].ends_with(".png"),
            "{names:?}"
        );
        assert!(
            names[1].starts_with("ref-2-") && names[1].ends_with(".png"),
            "{names:?}"
        );
        assert_eq!(names[0].len(), "ref-1-12345678.png".len());
        assert_eq!(fs::read(&staged[1]).unwrap(), b"b");
        let again = stage_references(&[staged[0].clone()], target.path()).unwrap();
        assert_ne!(again[0], staged[0], "every call gets its own tag");
        let missing = stage_references(&[source.path().join("x.png")], target.path());
        assert!(missing.unwrap_err().starts_with("não consegui preparar"));
    }

    #[test]
    fn the_state_script_embeds_the_names() {
        let script = upload_state_script(&["ref-1-ab.png".to_owned()]);
        assert!(
            script.contains(r#"const names = ["ref-1-ab.png"];"#),
            "{script}"
        );
        assert!(script.contains("flow-image-ingredient-chip"));
    }
}
