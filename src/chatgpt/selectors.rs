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

/// The real pill (`contenteditable=false` inside the composer's `<p>`), confirmed 2026-11-25.
pub const CREATE_IMAGE_PILL_SELECTOR: &str = r#"[data-system-hint-type="picture_v2"]"#;
pub const REASONING_CONTROL_SELECTOR: &str = r#"button[aria-label="Select ChatGPT model"]"#;
/// Preferred: the stable data attribute (its `data-selected-reasoning-effort` holds the level).
pub const REASONING_TARGET_SELECTOR: &str =
    r#"button[data-composer-navigation-target="reasoning"]"#;
pub const REASONING_SLIDER_SELECTOR: &str = r#"[role="menu"] span[role="slider"]"#;
pub const PLUS_SELECTOR: &str = r#"button[aria-label="Add files and more"]"#;
pub const GALLERY_IMAGE_SELECTOR: &str = r#"[data-testid="generated-image-gallery"] img"#;
/// The gallery of trending templates also holds `<img>`; those never are results.
const TEMPLATE_IMAGE_HOST: &str = "persistent.oaistatic.com";

pub fn is_template_image(src: &str) -> bool {
    src.contains(TEMPLATE_IMAGE_HOST)
}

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

/// JS expressions (using the prelude) that evaluate to the element, or null.
pub const CHAT_MODE_FINDER: &str = "[...document.querySelectorAll('button[aria-pressed]')].find((button) => visible(button) && (button.innerText || '').trim().toLowerCase() === 'chat') || null";

/// Menu items are role-less `<button>`s in a `position: fixed` popover (`offsetParent` is
/// null), so visibility comes from the rect and the label from the first line of the text.
pub const CREATE_IMAGE_FINDER: &str = "[...document.querySelectorAll('button')].find((button) => visible(button) && createImageLabel.test((button.innerText || '').trim().split('\\n')[0].trim())) || null";

/// Pill of the image mode: a visible leaf element of the composer form whose text is the label.
const CREATE_IMAGE_PILL_FINDER: &str = "(() => { const composer = [...document.querySelectorAll('[contenteditable=\"true\"][role=\"textbox\"], #prompt-textarea, textarea')].find(visible); if (!composer) return null; const scope = composer.closest('form') || composer.parentElement?.parentElement?.parentElement || document.body; return [...scope.querySelectorAll('*')].find((element) => visible(element) && element.children.length === 0 && createImageLabel.test((element.textContent || '').trim())) || null; })()";

const REASONING_HIGH_FINDER: &str = "[...document.querySelectorAll('[role=menuitemradio],[role=menuitem],[role=option],button')].find((element) => visible(element) && /^(high|alta)$/i.test((element.innerText || '').trim().split('\\n')[0].trim())) || null";

const LOGIN_FINDER: &str = "[...document.querySelectorAll('a,button')].find((element) => visible(element) && /^\\s*(log\\s*in|sign\\s*in|entrar)\\s*$/i.test((element.innerText || '').trim())) || null";

/// Focuses the composer; the caret is moved by a Ctrl+End key event afterwards (no script
/// selection: the real editor ignores those, and select-all would take the pill).
pub fn focus_composer_script() -> String {
    script(format!(
        r#"const composer = firstVisible({composers});
if (!composer) return false;
composer.focus();
return document.activeElement === composer || composer.contains(document.activeElement);"#,
        composers = js_list(COMPOSER_SELECTORS)
    ))
}

/// `{present, text, pill}`: `text` leaves out non-editable nodes (the `Create image` pill is
/// not a draft), `pill` says whether the composer holds one.
pub fn composer_state_script() -> String {
    script(composer_state_body())
}

fn composer_state_body() -> String {
    format!(
        r#"const active = document.activeElement;
const composer = firstVisible({composers}) || (active && (active.isContentEditable || active.tagName === 'TEXTAREA') ? active : null);
if (!composer) return {{ present: false, text: '', pill: false }};
if (composer.value !== undefined) return {{ present: true, text: String(composer.value), pill: false }};
const pills = [...composer.querySelectorAll('[contenteditable="false"]')];
const shown = pills.map((pill) => pill.style.display);
pills.forEach((pill) => {{ pill.style.display = 'none'; }});
let text = '';
try {{ text = String(composer.innerText ?? ''); }} finally {{
  pills.forEach((pill, index) => {{ pill.style.display = shown[index]; }});
}}
return {{ present: true, text, pill: pills.length > 0 }};"#,
        composers = js_list(COMPOSER_SELECTORS)
    )
}

/// `{url, composer_text, stop_visible, user_turns, send_visible, send_disabled}` for the
/// send confirmation (the pill is left out of `composer_text`).
pub fn submit_signals_script() -> String {
    script(format!(
        r#"const state = (() => {{ {state} }})();
const sends = all({sends}).filter((element) => {{
  const style = getComputedStyle(element);
  const rect = element.getBoundingClientRect();
  return style.display !== 'none' && style.visibility !== 'hidden' && rect.width > 0 && rect.height > 0;
}});
return {{
  url: location.href,
  composer_text: state.text,
  stop_visible: all({stops}).some(visible),
  user_turns: document.querySelectorAll('[data-message-author-role="user"], [data-markdown-text-tone="user-message"], .rich-text-user-turn').length,
  send_visible: sends.length > 0,
  send_disabled: sends.length > 0 && sends.every((element) => element.disabled)
}};"#,
        state = composer_state_body(),
        sends = js_list(SEND_SELECTORS),
        stops = js_list(STOP_SELECTORS)
    ))
}

/// True when the topmost element at the point sits inside a Send button.
pub fn send_hit_script(x: f64, y: f64) -> String {
    script(format!(
        r#"const button = document.elementFromPoint({x}, {y})?.closest('button');
if (!button || button.disabled) return false;
if ({sends}.some((selector) => {{ try {{ return button.matches(selector); }} catch (error) {{ return false; }} }})) return true;
const labelled = (button.getAttribute('aria-labelledby') || '').split(' ').map((id) => document.getElementById(id)?.textContent || '').join(' ');
const name = (button.getAttribute('aria-label') || labelled || button.innerText || '').trim();
return /^(send|enviar)/i.test(name);"#,
        sends = js_list(SEND_SELECTORS)
    ))
}

/// `{url, generating, image_count}`; the end signal is no visible Stop button.
pub fn poll_script(exclude: &[String]) -> String {
    script(format!(
        r#"{images}
return {{ url: location.href, generating: all({stops}).some(visible), image_count: generated().length }};"#,
        images = generated_images_fn(exclude),
        stops = js_list(STOP_SELECTORS)
    ))
}

/// Distinct `src` of the generated gallery images that finished loading, minus `exclude`
/// (the images an existing conversation already had before the send).
pub fn generated_images_script(exclude: &[String]) -> String {
    script(format!(
        "{}\nreturn generated();",
        generated_images_fn(exclude)
    ))
}

fn generated_images_fn(exclude: &[String]) -> String {
    format!(
        r#"const excluded = new Set({exclude});
const generated = () => {{
  const seen = new Set();
  return [...document.querySelectorAll({selector})]
    .filter((image) => image.naturalWidth > 0 && image.src && !excluded.has(image.src) && !image.src.includes({host}))
    .map((image) => image.src)
    .filter((src) => !seen.has(src) && seen.add(src));
}};"#,
        exclude = Value::from(exclude.to_vec()),
        selector = Value::from(GALLERY_IMAGE_SELECTOR),
        host = Value::from(TEMPLATE_IMAGE_HOST)
    )
}

/// `{effort, text}` of the reasoning button (`data-selected-reasoning-effort` and its text),
/// or null when no css selector matches.
pub fn reasoning_label_script() -> String {
    let selectors: Vec<&str> = element_spec(Element::ReasoningControl)
        .css
        .iter()
        .filter_map(|css| match css {
            Css::Sel(selector) => Some(*selector),
            Css::Js(_) => None,
        })
        .collect();
    script(format!(
        "const button = firstVisible({});\nreturn button ? {{ effort: button.getAttribute('data-selected-reasoning-effort'), text: (button.innerText || '').trim() }} : null;",
        js_list(&selectors)
    ))
}

/// `{now, max}` of the slider inside the open reasoning menu, or null while it is closed.
pub fn reasoning_slider_script() -> String {
    script(format!(
        r#"const slider = firstVisible([{slider}]);
if (!slider) return null;
const now = Number(slider.getAttribute('aria-valuenow'));
const max = Number(slider.getAttribute('aria-valuemax'));
return Number.isFinite(now) && Number.isFinite(max) ? {{ now, max }} : null;"#,
        slider = Value::from(REASONING_SLIDER_SELECTOR)
    ))
}

/// The `input[type=file]` to hand files to (hidden); the camera input (`capture`) never
/// qualifies. Order: `Attach photos`, a multiple `image/*` one, any that accepts images, the first.
pub const FILE_INPUT_FINDER: &str = "(() => { const inputs = [...document.querySelectorAll('input[type=\"file\"]')].filter((input) => !input.hasAttribute('capture')); return inputs.find((input) => input.getAttribute('aria-label') === 'Attach photos') || inputs.find((input) => input.multiple && (input.accept || '') === 'image/*') || inputs.find((input) => /image/i.test(input.accept || '')) || inputs[0] || null; })()";

/// `{previews, busy}`. Real UI (2026-11-25): attachments live in `[data-composer-attachments]`,
/// one `div.composer-attachment-surface` each (its inner `span` shares the class), and a spinner
/// (`aria-busy`, progressbar or `.animate-spin`) inside that area means the upload is pending.
/// Without the area: the smallest non-zero count of testids, blob images and "Remove …"
/// buttons in the composer form, and any visible spinner there.
pub fn attach_state_script() -> String {
    script(
        r#"const spinner = '[aria-busy="true"], [role="progressbar"], .animate-spin';
const area = document.querySelector('[data-composer-attachments]');
if (area) {
  const surfaces = area.querySelectorAll('div.composer-attachment-surface').length;
  const removes = area.querySelectorAll('button[aria-label^="Remove " i], button[aria-label^="Remover " i]').length;
  return { previews: surfaces || removes, busy: [...area.querySelectorAll(spinner)].some(visible) };
}
const composer = firstVisible(['[contenteditable="true"][role="textbox"]', '#prompt-textarea', 'textarea']);
const scope = (composer && composer.closest('form')) || document.body;
const counts = [
  scope.querySelectorAll('[data-testid*="attachment"], [data-testid*="file-thumbnail"]').length,
  scope.querySelectorAll('img[src^="blob:"]').length,
  scope.querySelectorAll('button[aria-label^="Remove " i], button[aria-label^="Remover " i]').length
].filter((count) => count > 0);
return { previews: counts.length ? Math.min(...counts) : 0, busy: [...scope.querySelectorAll(spinner)].some(visible) };"#
            .to_owned(),
    )
}

/// Every `src` in the gallery, loaded or not: the set an existing conversation already had.
pub const GALLERY_SOURCES_SCRIPT: &str = r#"[...new Set([...document.querySelectorAll('[data-testid="generated-image-gallery"] img')].map((image) => image.src).filter(Boolean))]"#;

/// `{turns, images}`: what an existing conversation shows; two equal readings mean it hydrated.
pub fn conversation_signature_script() -> String {
    script(
        r#"const loading = [...document.querySelectorAll('[role="status"]')].some((node) => /Loading images|Carregando imagens/i.test(node.textContent || '')) || document.querySelector('[data-response-body] [class*="Placeholder-"]') !== null;
return { turns: document.querySelectorAll('[data-message-author-role], [data-markdown-text-tone="user-message"], .rich-text-user-turn').length, images: document.querySelectorAll('[data-testid="generated-image-gallery"] img').length, loading };"#
            .to_owned(),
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

/// Logical targets of the flow (glossary of docs/2026-11-25-sota-bridge.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    Composer,
    Send,
    Stop,
    Plus,
    CreateImageItem,
    CreateImagePill,
    FileInput,
    UploadPreview,
    ReasoningControl,
    ReasoningHighOption,
    ChatMode,
    LoginPrompt,
    GalleryImage,
    UserTurn,
    NewChat,
}

impl Element {
    pub const ALL: [Element; 15] = [
        Self::Composer,
        Self::Send,
        Self::Stop,
        Self::Plus,
        Self::CreateImageItem,
        Self::CreateImagePill,
        Self::FileInput,
        Self::UploadPreview,
        Self::ReasoningControl,
        Self::ReasoningHighOption,
        Self::ChatMode,
        Self::LoginPrompt,
        Self::GalleryImage,
        Self::UserTurn,
        Self::NewChat,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Composer => "composer",
            Self::Send => "send",
            Self::Stop => "stop",
            Self::Plus => "plus",
            Self::CreateImageItem => "create_image_item",
            Self::CreateImagePill => "create_image_pill",
            Self::FileInput => "file_input",
            Self::UploadPreview => "upload_preview",
            Self::ReasoningControl => "reasoning_control",
            Self::ReasoningHighOption => "reasoning_high_option",
            Self::ChatMode => "chat_mode",
            Self::LoginPrompt => "login_prompt",
            Self::GalleryImage => "gallery_image",
            Self::UserTurn => "user_turn",
            Self::NewChat => "new_chat",
        }
    }
}

/// One CSS-side strategy: a selector, or a JS expression (prelude in scope) returning the
/// element or null, for matches a selector cannot express (text of the first line).
#[derive(Debug, Clone, Copy)]
pub enum Css {
    Sel(&'static str),
    Js(&'static str),
}

/// Accessibility-tree strategy: `role` plus accessible names (en/pt). `contains` = the name
/// only has to contain one of `names`, case-insensitive; otherwise it is an exact match.
#[derive(Debug, Clone, Copy)]
pub struct Aria {
    pub role: &'static str,
    pub names: &'static [&'static str],
    pub contains: bool,
}

/// Keyboard shortcut standing in for the element; `needs` must be found by css/aria first
/// (Enter only makes sense with the composer present).
#[derive(Debug, Clone, Copy)]
pub struct KeyFallback {
    pub label: &'static str,
    pub key: &'static str,
    pub code: &'static str,
    pub vk: u32,
    /// CDP bitmask: Ctrl 2, Shift 8.
    pub modifiers: u32,
    pub text: Option<&'static str>,
    pub needs: Option<Element>,
}

#[derive(Debug, Clone, Copy)]
pub struct ElementSpec {
    pub css: &'static [Css],
    pub aria: &'static [Aria],
    pub key: Option<KeyFallback>,
    /// The match may be invisible (hidden `<input type=file>`).
    pub hidden_ok: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Css,
    Aria,
    Key,
}

impl Strategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Css => "css",
            Self::Aria => "aria",
            Self::Key => "key",
        }
    }
}

impl ElementSpec {
    /// Strategies in the order they are tried: css, then aria, then the keyboard.
    pub fn order(&self) -> Vec<Strategy> {
        let mut order = Vec::new();
        if !self.css.is_empty() {
            order.push(Strategy::Css);
        }
        if !self.aria.is_empty() {
            order.push(Strategy::Aria);
        }
        if self.key.is_some() {
            order.push(Strategy::Key);
        }
        order
    }

    #[cfg(test)]
    /// Individual fallbacks available (each selector, each role entry, the shortcut).
    pub fn strategy_count(&self) -> usize {
        self.css.len() + self.aria.len() + usize::from(self.key.is_some())
    }
}

const ENTER: KeyFallback = KeyFallback {
    label: "Enter",
    key: "Enter",
    code: "Enter",
    vk: 13,
    modifiers: 0,
    text: Some("\r"),
    needs: Some(Element::Composer),
};

const NEW_CHAT_SHORTCUT: KeyFallback = KeyFallback {
    label: "Ctrl+Shift+O",
    key: "O",
    code: "KeyO",
    vk: 79,
    modifiers: 2 | 8,
    text: None,
    needs: None,
};

// Macros, not `const fn`s: only struct literals are promoted to `'static` slices.
macro_rules! exact {
    ($role:expr, $names:expr $(,)?) => {
        Aria {
            role: $role,
            names: $names,
            contains: false,
        }
    };
}

macro_rules! containing {
    ($role:expr, $names:expr $(,)?) => {
        Aria {
            role: $role,
            names: $names,
            contains: true,
        }
    };
}

const fn spec(css: &'static [Css], aria: &'static [Aria]) -> ElementSpec {
    ElementSpec {
        css,
        aria,
        key: None,
        hidden_ok: false,
    }
}

/// Strategies per element. The first css entry of the confirmed ones is what v0.1.0 used
/// (docs/chatgpt-element-map.md lists which are still unconfirmed).
pub fn element_spec(element: Element) -> ElementSpec {
    use Css::{Js, Sel};
    match element {
        Element::Composer => spec(
            &[
                Sel(COMPOSER_SELECTOR),
                Sel("#prompt-textarea"),
                Sel("div.ProseMirror[contenteditable='true']"),
                Sel("textarea[data-testid='prompt-textarea']"),
            ],
            &[containing!(
                "textbox",
                &[
                    "ask chatgpt",
                    "pergunte ao chatgpt",
                    "message chatgpt",
                    "mensagem"
                ],
            )],
        ),
        Element::Send => ElementSpec {
            key: Some(ENTER),
            ..spec(
                &[
                    Sel(r#"button[aria-label="Send"]"#),
                    Sel(r#"button[aria-label="Send prompt"]"#),
                    Sel(r#"[data-testid="send-button"]"#),
                    Sel(r#"button[aria-label^="Enviar" i]"#),
                ],
                &[exact!(
                    "button",
                    &["Send", "Send prompt", "Enviar", "Enviar prompt"],
                )],
            )
        },
        Element::Stop => spec(
            &[
                Sel(r#"button[aria-label="Stop"]"#),
                Sel(r#"button[aria-label="Stop streaming"]"#),
                Sel(r#"button[data-testid="stop-button"]"#),
                Sel(r#"button[aria-label^="Parar" i]"#),
            ],
            &[exact!(
                "button",
                &["Stop", "Stop streaming", "Parar", "Parar de transmitir"],
            )],
        ),
        Element::Plus => spec(
            &[
                Sel(PLUS_SELECTOR),
                Sel(r#"button[data-testid="composer-plus-btn"]"#),
            ],
            &[exact!(
                "button",
                &["Add files and more", "Adicionar arquivos e mais"],
            )],
        ),
        Element::CreateImageItem => spec(
            &[Js(CREATE_IMAGE_FINDER)],
            &[
                containing!("button", &["create image", "criar imagem"]),
                containing!("menuitem", &["create image", "criar imagem"]),
            ],
        ),
        Element::CreateImagePill => spec(
            &[
                Sel(CREATE_IMAGE_PILL_SELECTOR),
                Js(CREATE_IMAGE_PILL_FINDER),
            ],
            &[containing!("button", &["create image", "criar imagem"])],
        ),
        Element::FileInput => ElementSpec {
            hidden_ok: true,
            ..spec(
                &[
                    Sel(r#"input[type="file"][aria-label="Attach photos"]"#),
                    Sel(r#"input[type="file"][accept="image/*"][multiple]:not([capture])"#),
                    Sel(r#"input[type="file"]:not([capture])"#),
                ],
                &[containing!(
                    "button",
                    &["upload", "attach", "anexar", "enviar arquivo"]
                )],
            )
        },
        Element::UploadPreview => spec(
            &[
                Sel(r#"[data-composer-attachments] div.composer-attachment-surface"#),
                Sel(r#"[data-testid*="attachment"]"#),
                Sel(r#"[data-testid*="file-thumbnail"]"#),
            ],
            &[containing!(
                "img",
                &["attachment", "uploaded", "anexo", "imagem enviada"],
            )],
        ),
        // Confirmed on the real UI (2026-11-25): the button's text is the current level; its
        // menu holds the "Power" item and a `span[role=slider]` (docs/chatgpt-element-map.md).
        Element::ReasoningControl => spec(
            &[
                Sel(REASONING_TARGET_SELECTOR),
                Sel(REASONING_CONTROL_SELECTOR),
                Sel(r#"button[aria-label*="reasoning" i]"#),
                Sel(r#"button[aria-label*="raciocínio" i]"#),
            ],
            &[
                exact!("button", &["Select ChatGPT model"]),
                containing!(
                    "button",
                    &["reasoning", "esforço de raciocínio", "raciocínio"]
                ),
            ],
        ),
        // High = the slider at its maximum; the menu only exists while it is open.
        Element::ReasoningHighOption => spec(
            &[Sel(REASONING_SLIDER_SELECTOR), Js(REASONING_HIGH_FINDER)],
            &[
                containing!("slider", &[""]),
                exact!("menuitemradio", &["High", "Alta"]),
            ],
        ),
        Element::ChatMode => spec(&[Js(CHAT_MODE_FINDER)], &[exact!("button", &["Chat"])]),
        Element::LoginPrompt => spec(
            &[Js(LOGIN_FINDER)],
            &[
                exact!("button", &["Log in", "Entrar"]),
                exact!("link", &["Log in", "Entrar"]),
            ],
        ),
        Element::GalleryImage => spec(
            &[
                Sel(GALLERY_IMAGE_SELECTOR),
                Sel(r#"[data-testid="generated-image-preview"] img"#),
            ],
            &[containing!("img", &["generated image", "imagem gerada"])],
        ),
        Element::UserTurn => spec(
            &[
                Sel(r#"[data-message-author-role="user"]"#),
                Sel(r#"[data-markdown-text-tone="user-message"]"#),
                Sel(r#"[data-testid="user-message"]"#),
                Sel(r#"article[data-turn="user"]"#),
            ],
            &[containing!("article", &["you said", "você disse"])],
        ),
        Element::NewChat => ElementSpec {
            key: Some(NEW_CHAT_SHORTCUT),
            ..spec(
                &[
                    Sel(r#"a[data-testid="create-new-chat-button"]"#),
                    Sel(r#"[data-testid="new-chat-button"]"#),
                ],
                &[
                    exact!("link", &["New chat", "Novo chat"]),
                    exact!("button", &["New chat", "Novo chat"]),
                ],
            )
        },
    }
}

/// `{index, x, y, pressed, visible}` of the first css strategy that matches, or null; the
/// element is scrolled into view so the point is clickable (a trusted CDP click is needed,
/// `el.click()` does not open the Radix menu).
pub fn locate_css_script(spec: &ElementSpec) -> String {
    let finders: Vec<String> = spec
        .css
        .iter()
        .map(|css| match css {
            Css::Sel(selector) if spec.hidden_ok => {
                format!("() => all([{}])[0] || null", Value::from(*selector))
            }
            Css::Sel(selector) => format!("() => firstVisible([{}])", Value::from(*selector)),
            Css::Js(expression) => format!("() => {expression}"),
        })
        .collect();
    script(format!(
        r#"const finders = [{finders}];
for (let index = 0; index < finders.length; index++) {{
  let element = null;
  try {{ element = finders[index](); }} catch (error) {{ element = null; }}
  if (!element) continue;
  element.scrollIntoView({{ block: 'center' }});
  const rect = element.getBoundingClientRect();
  return {{ index, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, pressed: element.getAttribute('aria-pressed'), visible: visible(element) }};
}}
return null;"#,
        finders = finders.join(",\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_embed_every_selector_as_json() {
        let script = focus_composer_script();
        for selector in COMPOSER_SELECTORS {
            assert!(script.contains(&Value::from(*selector).to_string()));
        }
        let send = locate_css_script(&element_spec(Element::Send));
        for selector in SEND_SELECTORS {
            assert!(send.contains(&Value::from(*selector).to_string()));
        }
        let plus = locate_css_script(&element_spec(Element::Plus));
        assert!(plus.contains("Add files and more") && plus.contains("scrollIntoView"));
        let poll = poll_script(&[]);
        assert!(poll.contains(r#"button[aria-label=\"Stop\"]"#));
        assert!(poll.contains("generated-image-gallery"));
        assert!(poll.contains("persistent.oaistatic.com"));
    }

    #[test]
    fn css_script_keeps_the_finders_and_uses_rect_not_offset_parent() {
        let script = locate_css_script(&element_spec(Element::CreateImageItem));
        assert!(script.contains("createImageLabel"));
        assert!(script.contains("getBoundingClientRect"));
        assert!(!script.contains("offsetParent"));
        let file = locate_css_script(&element_spec(Element::FileInput));
        assert!(file.contains("all([") && !file.contains("firstVisible(["));
    }

    #[test]
    fn registry_covers_the_fifteen_elements_with_two_or_more_strategies() {
        let names: std::collections::BTreeSet<_> =
            Element::ALL.iter().map(|element| element.name()).collect();
        assert_eq!(names.len(), 15);
        for element in Element::ALL {
            assert!(
                element_spec(element).strategy_count() >= 2,
                "{} needs a fallback",
                element.name()
            );
        }
    }

    #[test]
    fn registry_css_matches_the_shared_selector_lists() {
        for (element, list) in [
            (Element::Composer, COMPOSER_SELECTORS),
            (Element::Send, SEND_SELECTORS),
            (Element::Stop, STOP_SELECTORS),
        ] {
            let selectors: Vec<&str> = element_spec(element)
                .css
                .iter()
                .filter_map(|css| match css {
                    Css::Sel(selector) => Some(*selector),
                    Css::Js(_) => None,
                })
                .collect();
            assert_eq!(selectors, list, "{}", element.name());
        }
    }

    #[test]
    fn strategies_run_css_then_aria_then_key() {
        assert_eq!(
            element_spec(Element::Send).order(),
            [Strategy::Css, Strategy::Aria, Strategy::Key]
        );
        assert_eq!(
            element_spec(Element::NewChat).order(),
            [Strategy::Css, Strategy::Aria, Strategy::Key]
        );
        assert_eq!(
            element_spec(Element::Plus).order(),
            [Strategy::Css, Strategy::Aria]
        );
        let send = element_spec(Element::Send);
        assert_eq!(send.key.unwrap().needs, Some(Element::Composer));
        assert!(send.aria[0].names.contains(&"Enviar"));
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
