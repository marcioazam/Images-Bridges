//! ChatGPT web UI automation on top of `browser::BrowserSession`: selectors, composer, flow, downloads.

mod compose;
mod download;
mod flow;
mod locate;
mod options;
pub(crate) mod selectors;

pub use download::SavedImage;
pub use options::{allowed_roots, validate as validate_options, ImageOptions, RawOptions};

pub const LOGIN_REQUIRED: &str = "login necessário: rode `azam-images-bridge login`";

/// Result of one generation: the chat URL and the images already saved under `out/`.
#[derive(Debug)]
pub struct Generated {
    pub chat_url: String,
    pub images: Vec<SavedImage>,
    /// `high` | `unavailable` (SOTA-AC18).
    #[allow(dead_code)] // structuredContent of task 11
    pub reasoning_effort: &'static str,
}
