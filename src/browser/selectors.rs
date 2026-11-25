//! Every ChatGPT DOM assumption lives here; adjust only this file. Image-flow selectors come
//! from the real-site spike of 2026-11-25 (docs/2026-11-25-azam-images-bridge.md, "Seletores").

use serde_json::Value;

pub const COMPOSER_SELECTOR: &str = r#"[contenteditable="true"][role="textbox"]"#;
pub const COMPOSER_SELECTORS: &[&str] = &[
    COMPOSER_SELECTOR,
    "#prompt-textarea",
    "div.ProseMirror[contenteditable='true']",
    "textarea[data-testid='prompt-textarea']",
];

pub const PLUS_SELECTOR: &str = r#"button[aria-label="Add files and more"]"#;
pub const CREATE_IMAGE_ITEM: &str = "item `Create image`/`Criar imagem` do menu +";
pub const CREATE_IMAGE_PILL: &str = "pílula `Create image`/`Criar imagem` no composer";
pub const SEND_NAME: &str =
    r#"button[aria-label="Send"] / button[aria-label="Send prompt"] / [data-testid="send-button"]"#;
pub const GALLERY_IMAGE_SELECTOR: &str = r#"[data-testid="generated-image-gallery"] img"#;
/// The gallery of trending templates also holds `<img>`; those never are results.
const TEMPLATE_IMAGE_HOST: &str = "persistent.oaistatic.com";

pub const SEND_SELECTORS: &[&str] = &[
    r#"button[aria-label="Send"]"#,
    r#"button[aria-label="Send prompt"]"#,
    r#"[data-testid="send-button"]"#,
    r#"button[aria-label^="Enviar" i]"#,
];

pub const STOP_SELECTORS: &[&str] = &[
    r#"button[aria-label="Stop"]"#,
    r#"button[aria-label="Stop streaming"]"#,
    r#"button[data-testid="stop-button"]"#,
    r#"button[aria-label^="Parar" i]"#,
];

/// Upper bound for one in-page download, before base64 (keeps the CDP message bounded).
const MAX_DOWNLOAD_BYTES: u64 = 48 * 1024 * 1024;

const PRELUDE: &str = r#"
const visible = (element) => {
  if (!element || element.disabled) return false;
  const style = getComputedStyle(element);
  const rect = element.getBoundingClientRect();
  return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0;
};
const all = (selectors) => selectors.flatMap((selector) => {
  try { return [...document.querySelectorAll(selector)]; } catch (error) { return []; }
});
const firstVisible = (selectors) => all(selectors).find(visible) || null;
const createImageLabel = /^(create image|criar imagem)$/i;
"#;

fn js_list(selectors: &[&str]) -> String {
    Value::from(selectors.to_vec()).to_string()
}

fn script(body: String) -> String {
    format!("(() => {{{PRELUDE}\n{body}\n}})()")
}

/// JS expressions (using the prelude) that evaluate to the element to click, or null.
pub fn plus_finder() -> String {
    format!("firstVisible({})", js_list(&[PLUS_SELECTOR]))
}

pub fn send_finder() -> String {
    format!("firstVisible({})", js_list(SEND_SELECTORS))
}

pub const CHAT_MODE_FINDER: &str = "[...document.querySelectorAll('button[aria-pressed]')].find((button) => visible(button) && (button.innerText || '').trim().toLowerCase() === 'chat') || null";

/// Menu items are role-less `<button>`s in a `position: fixed` popover (`offsetParent` is
/// null), so visibility comes from the rect and the label from the first line of the text.
pub const CREATE_IMAGE_FINDER: &str = "[...document.querySelectorAll('button')].find((button) => visible(button) && createImageLabel.test((button.innerText || '').trim().split('\\n')[0].trim())) || null";

/// Scrolls the element into view and returns its center (and `aria-pressed`) for a trusted
/// CDP click; synthetic `el.click()` does not open the Radix menu.
pub fn click_point_script(finder: &str) -> String {
    script(format!(
        r#"const element = {finder};
if (!element) return null;
element.scrollIntoView({{ block: 'center' }});
const rect = element.getBoundingClientRect();
return {{ x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, pressed: element.getAttribute('aria-pressed') }};"#
    ))
}

pub fn focus_composer_script() -> String {
    script(format!(
        r#"const composer = firstVisible({composers});
if (!composer) return false;
composer.focus();
if (composer.isContentEditable) {{
  window.getSelection().selectAllChildren(composer);
}} else {{
  composer.select?.();
}}
return document.activeElement === composer || composer.contains(document.activeElement);"#,
        composers = js_list(COMPOSER_SELECTORS)
    ))
}

pub fn composer_state_script() -> String {
    script(format!(
        r#"const composer = firstVisible({composers});
const text = composer ? String(composer.value ?? composer.innerText ?? '') : '';
return {{ present: Boolean(composer), text }};"#,
        composers = js_list(COMPOSER_SELECTORS)
    ))
}

pub fn composer_ready_script() -> String {
    script(format!(
        "return Boolean(firstVisible({composers}));",
        composers = js_list(COMPOSER_SELECTORS)
    ))
}

/// True once the composer shows the "Create image" pill (a leaf element inside its form).
pub fn create_image_pill_script() -> String {
    script(format!(
        r#"const composer = firstVisible({composers});
if (!composer) return false;
const scope = composer.closest('form') || composer.parentElement?.parentElement?.parentElement || document.body;
return [...scope.querySelectorAll('*')].some((element) => visible(element) && element.children.length === 0 && createImageLabel.test((element.textContent || '').trim()));"#,
        composers = js_list(COMPOSER_SELECTORS)
    ))
}

/// `{url, generating, image_count}`; the end signal is no visible Stop button.
pub fn poll_script() -> String {
    script(format!(
        r#"{images}
return {{ url: location.href, generating: all({stops}).some(visible), image_count: generated().length }};"#,
        images = generated_images_fn(),
        stops = js_list(STOP_SELECTORS)
    ))
}

/// Distinct `src` of the generated gallery images that finished loading.
pub fn generated_images_script() -> String {
    script(format!("{}\nreturn generated();", generated_images_fn()))
}

fn generated_images_fn() -> String {
    format!(
        r#"const generated = () => {{
  const seen = new Set();
  return [...document.querySelectorAll({selector})]
    .filter((image) => image.naturalWidth > 0 && image.src && !image.src.includes({host}))
    .map((image) => image.src)
    .filter((src) => !seen.has(src) && seen.add(src));
}};"#,
        selector = Value::from(GALLERY_IMAGE_SELECTOR),
        host = Value::from(TEMPLATE_IMAGE_HOST)
    )
}

/// Last text of the page body, for the "no image" error (refusal or usage limit).
pub const MAIN_TEXT_SCRIPT: &str =
    "String((document.querySelector('main') || document.body)?.innerText || '')";

/// Fetches `src` inside the page (cookies and blob URLs work there) and returns base64.
pub fn fetch_image_script(src: &str) -> String {
    format!(
        r#"(async () => {{
  const response = await fetch({src}, {{ credentials: 'include' }});
  if (!response.ok) throw new Error('HTTP ' + response.status);
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.length > {MAX_DOWNLOAD_BYTES}) throw new Error('image larger than {MAX_DOWNLOAD_BYTES} bytes');
  let binary = '';
  for (let offset = 0; offset < bytes.length; offset += 0x8000) {{
    binary += String.fromCharCode.apply(null, bytes.subarray(offset, offset + 0x8000));
  }}
  return btoa(binary);
}})()"#,
        src = Value::from(src)
    )
}

pub const PAGE_STATE_SCRIPT: &str = r#"(() => {
  const visible = (element) => {
    if (!element) return false;
    const style = getComputedStyle(element);
    return style.display !== 'none' && style.visibility !== 'hidden' &&
      element.getAttribute('aria-hidden') !== 'true';
  };
  const labelOf = (element) => `${element?.getAttribute('aria-label') || ''} ${element?.getAttribute('title') || ''} ${element?.textContent || ''}`.replace(/\s+/g, ' ').trim();
  const login = [...document.querySelectorAll('a,button')].some((element) => visible(element) && /\blog\s*in\b|\bsign\s*in\b|\bentrar\b/i.test(labelOf(element)));
  const composer = [...document.querySelectorAll('textarea,[contenteditable="true"]')].some(visible);
  return { url: location.href, title: document.title, logged_in: !login && composer, login_prompt: login };
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_embed_every_selector_as_json() {
        let script = focus_composer_script();
        for selector in COMPOSER_SELECTORS {
            assert!(script.contains(&Value::from(*selector).to_string()));
        }
        let send = send_finder();
        for selector in SEND_SELECTORS {
            assert!(send.contains(&Value::from(*selector).to_string()));
        }
        assert!(plus_finder().contains("Add files and more"));
        let poll = poll_script();
        assert!(poll.contains(r#"button[aria-label=\"Stop\"]"#));
        assert!(poll.contains("generated-image-gallery"));
        assert!(poll.contains("persistent.oaistatic.com"));
    }

    #[test]
    fn click_script_wraps_the_finder() {
        let script = click_point_script(CREATE_IMAGE_FINDER);
        assert!(script.contains("scrollIntoView"));
        assert!(script.contains("getBoundingClientRect"));
        assert!(!script.contains("offsetParent"));
    }

    #[test]
    fn fetch_script_encodes_the_source_as_a_json_string() {
        let script = fetch_image_script("blob:https://chatgpt.com/a\"b");
        assert!(script.contains(r#"fetch("blob:https://chatgpt.com/a\"b""#));
    }

    #[test]
    fn selector_lists_have_fallbacks() {
        assert!(COMPOSER_SELECTORS.len() >= 3);
        assert!(SEND_SELECTORS.len() >= 3);
        assert!(STOP_SELECTORS.len() >= 2);
    }
}
