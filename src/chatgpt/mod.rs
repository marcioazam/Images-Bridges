//! ChatGPT web UI automation on top of `browser::BrowserSession`: selectors, composer, flow, downloads.

mod compose;
mod download;
mod flow;
mod locate;
pub(crate) mod selectors;

pub use download::SavedImage;

pub const LOGIN_REQUIRED: &str = "login necessário: rode `azam-images-bridge login`";

/// Result of one generation: the chat URL and the images already saved under `out/`.
#[derive(Debug)]
pub struct Generated {
    pub chat_url: String,
    pub images: Vec<SavedImage>,
}
