//! Closed `error.kind` vocabulary (glossary of the plan) and the flow error that carries it.

use serde::Serialize;
use std::{fmt, path::PathBuf};

/// Some variants are produced only by later tasks (attach, send classification).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Validation,
    Busy,
    XvfbUnavailable,
    ChromeStart,
    LoginRequired,
    ElementNotFound,
    AttachFailed,
    SendDisabled,
    SendIgnored,
    ComposerStuck,
    Timeout,
    NoImage,
    DownloadInvalid,
    Cancelled,
    Internal,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::Busy => "busy",
            Self::XvfbUnavailable => "xvfb_unavailable",
            Self::ChromeStart => "chrome_start",
            Self::LoginRequired => "login_required",
            Self::ElementNotFound => "element_not_found",
            Self::AttachFailed => "attach_failed",
            Self::SendDisabled => "send_disabled",
            Self::SendIgnored => "send_ignored",
            Self::ComposerStuck => "composer_stuck",
            Self::Timeout => "timeout",
            Self::NoImage => "no_image",
            Self::DownloadInvalid => "download_invalid",
            Self::Cancelled => "cancelled",
            Self::Internal => "internal",
        }
    }

    /// Kinds that can leave a live page worth capturing (AC6): the failure happened after
    /// Chrome was up, and it is not a cancellation.
    pub fn has_page(self) -> bool {
        !matches!(
            self,
            Self::Validation
                | Self::Busy
                | Self::XvfbUnavailable
                | Self::ChromeStart
                | Self::Cancelled
        )
    }
}

/// Maps the legacy message texts to a kind. Specific prefixes first; a refusal text that
/// happens to mention other words stays `no_image`.
pub fn classify(message: &str) -> ErrorKind {
    let starts = |prefix: &str| message.starts_with(prefix);
    if starts("login necessário") {
        ErrorKind::LoginRequired
    } else if starts("ocupado") {
        ErrorKind::Busy
    } else if starts("xvfb_unavailable") {
        ErrorKind::XvfbUnavailable
    } else if starts("timeout") {
        ErrorKind::Timeout
    } else if starts("o ChatGPT respondeu sem imagem") || message.contains("nenhuma imagem pronta")
    {
        ErrorKind::NoImage
    } else if starts("o ChatGPT não aceitou a mensagem") {
        if message.contains("nunca habilitou") {
            ErrorKind::SendDisabled
        } else if message.contains("ignorou o clique") {
            ErrorKind::SendIgnored
        } else {
            ErrorKind::ComposerStuck
        }
    } else if starts("falha ao baixar a imagem")
        || (starts("a imagem ") && message.contains("não é PNG"))
    {
        ErrorKind::DownloadInvalid
    } else if message.contains("não encontrado") {
        ErrorKind::ElementNotFound
    } else if message.ends_with("timed out") || message.contains("did not finish loading") {
        ErrorKind::Timeout
    } else {
        ErrorKind::Internal
    }
}

/// Error of the generation path: a kind, the user-facing text and, when a failure left a
/// live page, the directory with its artifacts.
#[derive(Debug, Clone)]
pub struct FlowError {
    pub kind: ErrorKind,
    pub message: String,
    pub artifact: Option<PathBuf>,
}

impl FlowError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            artifact: None,
        }
    }
}

impl fmt::Display for FlowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FlowError {}

impl From<String> for FlowError {
    fn from(message: String) -> Self {
        Self::new(classify(&message), message)
    }
}

impl From<FlowError> for String {
    fn from(error: FlowError) -> Self {
        error.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_messages_classify() {
        let cases = [
            (
                "login necessário: rode `azam-images-bridge login`",
                ErrorKind::LoginRequired,
            ),
            (
                "ocupado: outra geração está usando o perfil",
                ErrorKind::Busy,
            ),
            ("xvfb_unavailable: display :94", ErrorKind::XvfbUnavailable),
            ("timeout: a geração passou de 30 s", ErrorKind::Timeout),
            ("Browser CDP command X timed out", ErrorKind::Timeout),
            (
                "o ChatGPT respondeu sem imagem: não encontrado timeout",
                ErrorKind::NoImage,
            ),
            (
                "seletor `x` não encontrado: nenhuma imagem pronta para baixar",
                ErrorKind::NoImage,
            ),
            (
                "o ChatGPT não aceitou a mensagem: o composer ainda contém o texto",
                ErrorKind::ComposerStuck,
            ),
            (
                "o ChatGPT não aceitou a mensagem: o botão Enviar nunca habilitou",
                ErrorKind::SendDisabled,
            ),
            (
                "o ChatGPT não aceitou a mensagem: o botão Enviar estava habilitado, mas ignorou o clique e o Enter",
                ErrorKind::SendIgnored,
            ),
            ("seletor `plus` não encontrado", ErrorKind::ElementNotFound),
            ("falha ao baixar a imagem 1: x", ErrorKind::DownloadInvalid),
            (
                "a imagem 2 baixada não é PNG, WebP nem JPEG (3 bytes); nada foi gravado",
                ErrorKind::DownloadInvalid,
            ),
            ("Could not read the composer state: x", ErrorKind::Internal),
        ];
        for (message, kind) in cases {
            assert_eq!(classify(message), kind, "{message}");
        }
    }

    #[test]
    fn kinds_serialize_in_snake_case_and_match_as_str() {
        for kind in [
            ErrorKind::XvfbUnavailable,
            ErrorKind::ComposerStuck,
            ErrorKind::ElementNotFound,
            ErrorKind::Internal,
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
        }
    }

    #[test]
    fn page_capture_only_after_chrome_is_up() {
        assert!(ErrorKind::ComposerStuck.has_page());
        assert!(ErrorKind::Timeout.has_page());
        for kind in [
            ErrorKind::Validation,
            ErrorKind::Busy,
            ErrorKind::XvfbUnavailable,
            ErrorKind::ChromeStart,
        ] {
            assert!(!kind.has_page());
        }
    }

    #[test]
    fn display_is_the_message() {
        let error = FlowError::from("ocupado: x".to_owned());
        assert_eq!(error.to_string(), "ocupado: x");
        assert_eq!(error.kind, ErrorKind::Busy);
    }
}
