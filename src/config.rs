use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

#[allow(dead_code)] // used by the MCP tool (task 7)
pub const MAX_PROMPT_CHARS: usize = 4000;
#[allow(dead_code)] // used by the MCP tool (task 7)
pub const MIN_TIMEOUT_S: u64 = 30;
#[allow(dead_code)] // used by the MCP tool (task 7)
pub const MAX_TIMEOUT_S: u64 = 480;
#[allow(dead_code)] // used by the MCP tool (task 7)
pub const DEFAULT_TIMEOUT_S: u64 = 300;
#[allow(dead_code)] // used by the download step (task 6)
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

const DEFAULT_URL: &str = "https://chatgpt.com/";
/// Where `login --nanobanana` opens when no project is configured.
const FLOW_HOME_URL: &str = "https://flow.google.com/";
const FLOW_PROJECT_PREFIX: &str = "https://flow.google.com/project/";
const DEFAULT_CHROME: &str = "/usr/bin/google-chrome";
const DEFAULT_DISPLAY: &str = ":94";
const DEFAULT_XVFB_WAIT_S: u64 = 10;
/// How long the NanoBanana browser stays open after the last call (ADR 0012).
const DEFAULT_FLOW_IDLE_S: u64 = 300;
const MAX_FLOW_IDLE_S: u64 = 3600;
const HOME_RELATIVE: &str = ".local/share/azam-images-bridge";

#[derive(Debug, Clone)]
pub struct Config {
    pub chatgpt_url: String,
    pub browser_executable: PathBuf,
    /// Dedicated X display for `serve`/`probe` (`AZAM_IMAGES_DISPLAY`).
    pub display: String,
    /// How long to wait for that display to accept connections (`AZAM_IMAGES_XVFB_WAIT`).
    pub xvfb_wait: Duration,
    /// Google Flow project of the NanoBanana tools (`AZAM_IMAGES_FLOW_URL`); `None` = unset.
    pub flow_url: Option<String>,
    /// Idle time before the warm NanoBanana browser closes (`AZAM_IMAGES_FLOW_IDLE_SECONDS`);
    /// zero turns the warm session off: Chrome closes at the end of every call.
    pub flow_idle: Duration,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            chatgpt_url: validate_url(env::var("AZAM_IMAGES_URL").ok().as_deref())?,
            browser_executable: env::var_os("AZAM_IMAGES_CHROME")
                .filter(|value| !value.is_empty())
                .map_or_else(|| PathBuf::from(DEFAULT_CHROME), PathBuf::from),
            display: validate_display(env::var("AZAM_IMAGES_DISPLAY").ok().as_deref())?,
            xvfb_wait: validate_xvfb_wait(env::var("AZAM_IMAGES_XVFB_WAIT").ok().as_deref())?,
            flow_url: validate_flow_url(env::var("AZAM_IMAGES_FLOW_URL").ok().as_deref())?,
            flow_idle: validate_flow_idle(
                env::var("AZAM_IMAGES_FLOW_IDLE_SECONDS").ok().as_deref(),
            )?,
        })
    }

    /// The configured Flow project, else the Flow home (sign-in works from either).
    pub fn flow_login_url(&self) -> &str {
        self.flow_url.as_deref().unwrap_or(FLOW_HOME_URL)
    }
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
    pub chrome_profile: PathBuf,
    pub lock_file: PathBuf,
    #[allow(dead_code)] // used by the download step (task 6)
    pub out_dir: PathBuf,
}

impl Paths {
    pub fn from_home(home: &Path) -> Self {
        Self {
            chrome_profile: home.join("chrome-profile"),
            lock_file: home.join("profile.lock"),
            out_dir: home.join("out"),
            home: home.to_path_buf(),
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let user_home = env::var_os("HOME").map(PathBuf::from);
        resolve_home(env::var_os("AZAM_IMAGES_HOME"), user_home.as_deref())
            .map(|home| Self::from_home(&home))
    }

    /// Own profile and lock of the NanoBanana (Google Flow) provider; same home and `out/`.
    pub fn flow(&self) -> Self {
        Self {
            chrome_profile: self.home.join("flow-profile"),
            lock_file: self.home.join("flow-profile.lock"),
            ..self.clone()
        }
    }
}

/// `AZAM_IMAGES_HOME` (absolute) wins; otherwise `$HOME/.local/share/azam-images-bridge`.
pub fn resolve_home(
    override_home: Option<OsString>,
    user_home: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(value) = override_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        return if path.is_absolute() {
            Ok(path)
        } else {
            Err("AZAM_IMAGES_HOME must be an absolute path".to_owned())
        };
    }
    user_home
        .filter(|home| home.is_absolute())
        .map(|home| home.join(HOME_RELATIVE))
        .ok_or_else(|| "HOME is not set to an absolute path".to_owned())
}

/// `None` (env unset) gives the default. When set, only chatgpt.com over https or a
/// `http://127.0.0.1:<port>` fixture is accepted.
pub fn validate_url(value: Option<&str>) -> Result<String, String> {
    let Some(url) = value else {
        return Ok(DEFAULT_URL.to_owned());
    };
    let bad = || format!("AZAM_IMAGES_URL not allowed: {url}");
    if url.contains(char::is_whitespace) {
        return Err(bad());
    }
    if let Some(rest) = url.strip_prefix("https://chatgpt.com") {
        return if rest.is_empty() || rest.starts_with(['/', '?', '#']) {
            Ok(url.to_owned())
        } else {
            Err(bad())
        };
    }
    if let Some(rest) = url.strip_prefix("http://127.0.0.1:") {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        return match rest[..end].parse::<u16>() {
            Ok(port) if port > 0 => Ok(url.to_owned()),
            _ => Err(bad()),
        };
    }
    Err(bad())
}

/// Unset or empty gives `None`. When set, only `https://flow.google.com/project/<id>` or a
/// `http://127.0.0.1:<port>` fixture is accepted.
pub fn validate_flow_url(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(url) = value.filter(|url| !url.is_empty()) else {
        return Ok(None);
    };
    let bad = || format!("AZAM_IMAGES_FLOW_URL not allowed: {url}");
    if let Some(id) = url.strip_prefix(FLOW_PROJECT_PREFIX) {
        let id = id.strip_suffix('/').unwrap_or(id);
        let valid = (1..=64).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        return if valid {
            Ok(Some(url.to_owned()))
        } else {
            Err(bad())
        };
    }
    if url.starts_with("http://127.0.0.1:") {
        return validate_url(Some(url)).map(Some).map_err(|_| bad());
    }
    Err(bad())
}

/// `:N` with N digits; `None` (env unset) gives `:94`.
pub fn validate_display(value: Option<&str>) -> Result<String, String> {
    let Some(display) = value else {
        return Ok(DEFAULT_DISPLAY.to_owned());
    };
    match display.strip_prefix(':') {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => Ok(display.to_owned()),
        _ => Err(format!(
            "AZAM_IMAGES_DISPLAY must look like :94, got {display:?}"
        )),
    }
}

/// Whole seconds from 1 to 60; `None` gives 10.
pub fn validate_xvfb_wait(value: Option<&str>) -> Result<Duration, String> {
    let Some(text) = value else {
        return Ok(Duration::from_secs(DEFAULT_XVFB_WAIT_S));
    };
    match text.parse::<u64>() {
        Ok(seconds) if (1..=60).contains(&seconds) => Ok(Duration::from_secs(seconds)),
        _ => Err(format!(
            "AZAM_IMAGES_XVFB_WAIT must be between 1 and 60 seconds, got {text:?}"
        )),
    }
}

/// Whole seconds from 0 (warm session off) to 3600; `None` gives 300.
pub fn validate_flow_idle(value: Option<&str>) -> Result<Duration, String> {
    let Some(text) = value else {
        return Ok(Duration::from_secs(DEFAULT_FLOW_IDLE_S));
    };
    match text.parse::<u64>() {
        Ok(seconds) if seconds <= MAX_FLOW_IDLE_S => Ok(Duration::from_secs(seconds)),
        _ => Err(format!(
            "AZAM_IMAGES_FLOW_IDLE_SECONDS must be between 0 and {MAX_FLOW_IDLE_S} seconds, got {text:?}"
        )),
    }
}

#[allow(dead_code)] // used by the MCP tool (task 7)
/// Returns the trimmed prompt and the timeout, or the rejection message (before any Chrome).
pub fn validate_request(prompt: &str, timeout: Option<u64>) -> Result<(String, Duration), String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("prompt must not be empty".to_owned());
    }
    if prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(format!("prompt exceeds {MAX_PROMPT_CHARS} characters"));
    }
    let seconds = timeout.unwrap_or(DEFAULT_TIMEOUT_S);
    if !(MIN_TIMEOUT_S..=MAX_TIMEOUT_S).contains(&seconds) {
        return Err(format!(
            "timeout_seconds must be between {MIN_TIMEOUT_S} and {MAX_TIMEOUT_S}"
        ));
    }
    Ok((prompt.to_owned(), Duration::from_secs(seconds)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_defaults_and_accepts_only_allowed_forms() {
        assert_eq!(validate_url(None).unwrap(), "https://chatgpt.com/");
        assert!(validate_url(Some("https://chatgpt.com/c/1")).is_ok());
        assert!(validate_url(Some("https://chatgpt.com")).is_ok());
        assert!(validate_url(Some("http://127.0.0.1:8080/fake.html")).is_ok());
        assert!(validate_url(Some("http://127.0.0.1:8080")).is_ok());
        for bad in [
            "",
            "https://chatgpt.com.evil.com/",
            "https://chatgpt.comx",
            "http://chatgpt.com/",
            "http://127.0.0.1/",
            "http://127.0.0.1:0/",
            "http://127.0.0.1:99999/",
            "http://127.0.0.1:80@evil.com/",
            "http://localhost:80/",
            "https://example.com/",
            "https://chatgpt.com/ x",
            "file:///etc/passwd",
        ] {
            assert!(validate_url(Some(bad)).is_err(), "{bad} must be rejected");
        }
    }

    #[test]
    fn home_resolution_prefers_the_override() {
        assert_eq!(
            resolve_home(Some("/tmp/x".into()), Some(Path::new("/home/u"))).unwrap(),
            PathBuf::from("/tmp/x")
        );
        assert_eq!(
            resolve_home(None, Some(Path::new("/home/u"))).unwrap(),
            PathBuf::from("/home/u/.local/share/azam-images-bridge")
        );
        assert_eq!(
            resolve_home(Some("".into()), Some(Path::new("/home/u"))).unwrap(),
            PathBuf::from("/home/u/.local/share/azam-images-bridge")
        );
        assert!(resolve_home(Some("rel".into()), None).is_err());
        assert!(resolve_home(None, None).is_err());
        assert!(resolve_home(None, Some(Path::new("rel"))).is_err());
    }

    #[test]
    fn paths_follow_the_layout() {
        let paths = Paths::from_home(Path::new("/h"));
        assert_eq!(paths.chrome_profile, PathBuf::from("/h/chrome-profile"));
        assert_eq!(paths.lock_file, PathBuf::from("/h/profile.lock"));
        assert_eq!(paths.out_dir, PathBuf::from("/h/out"));
        let flow = paths.flow();
        assert_eq!(flow.chrome_profile, PathBuf::from("/h/flow-profile"));
        assert_eq!(flow.lock_file, PathBuf::from("/h/flow-profile.lock"));
        assert_eq!((flow.home, flow.out_dir), (paths.home, paths.out_dir));
    }

    #[test]
    fn flow_url_accepts_only_a_project_or_the_fixture() {
        assert_eq!(validate_flow_url(None).unwrap(), None);
        assert_eq!(validate_flow_url(Some("")).unwrap(), None);
        for good in [
            "https://flow.google.com/project/00000000-0000-4000-8000-000000000000",
            "https://flow.google.com/project/abc/",
            "http://127.0.0.1:8080/flow?mode=ok",
        ] {
            assert_eq!(
                validate_flow_url(Some(good)).unwrap().as_deref(),
                Some(good)
            );
        }
        for bad in [
            "https://flow.google.com/",
            "https://flow.google.com/project/",
            "https://flow.google.com/project/a/b",
            "https://flow.google.com/project/a?x=1",
            "https://flow.google.com.evil.com/project/a",
            "http://flow.google.com/project/a",
            "http://127.0.0.1:0/flow",
            "https://labs.google/fx/tools/flow",
        ] {
            assert!(
                validate_flow_url(Some(bad)).is_err(),
                "{bad} must be rejected"
            );
        }
        let mut config = Config {
            chatgpt_url: DEFAULT_URL.to_owned(),
            browser_executable: PathBuf::from(DEFAULT_CHROME),
            display: DEFAULT_DISPLAY.to_owned(),
            xvfb_wait: Duration::from_secs(1),
            flow_url: None,
            flow_idle: Duration::from_secs(300),
        };
        assert_eq!(config.flow_login_url(), "https://flow.google.com/");
        config.flow_url = Some("https://flow.google.com/project/p".to_owned());
        assert_eq!(config.flow_login_url(), "https://flow.google.com/project/p");
    }

    #[test]
    fn request_validation_bounds() {
        let (prompt, timeout) = validate_request("  gato  ", None).unwrap();
        assert_eq!(prompt, "gato");
        assert_eq!(timeout, Duration::from_secs(DEFAULT_TIMEOUT_S));
        assert!(validate_request("", None).is_err());
        assert!(validate_request("  \n\t ", None).is_err());
        assert!(validate_request(&"a".repeat(MAX_PROMPT_CHARS), Some(30)).is_ok());
        assert!(validate_request(&"a".repeat(MAX_PROMPT_CHARS + 1), None).is_err());
        assert!(validate_request(&"é".repeat(MAX_PROMPT_CHARS), Some(480)).is_ok());
        assert!(validate_request("x", Some(29)).is_err());
        assert!(validate_request("x", Some(481)).is_err());
        assert!(validate_request("x", Some(0)).is_err());
    }

    #[test]
    fn display_and_xvfb_wait_validation() {
        assert_eq!(validate_display(None).unwrap(), ":94");
        assert_eq!(validate_display(Some(":7")).unwrap(), ":7");
        for bad in ["", ":", "94", ":9x", ":94.0", "localhost:0", ": 1"] {
            assert!(validate_display(Some(bad)).is_err(), "{bad}");
        }
        assert_eq!(validate_xvfb_wait(None).unwrap(), Duration::from_secs(10));
        assert_eq!(
            validate_xvfb_wait(Some("1")).unwrap(),
            Duration::from_secs(1)
        );
        assert_eq!(
            validate_xvfb_wait(Some("60")).unwrap(),
            Duration::from_secs(60)
        );
        for bad in ["", "0", "61", "-1", "x", "1.5"] {
            assert!(validate_xvfb_wait(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn flow_idle_defaults_to_five_minutes_and_zero_turns_it_off() {
        let seconds = |value| validate_flow_idle(value).map(|idle| idle.as_secs());
        assert_eq!(seconds(None), Ok(300));
        assert_eq!(seconds(Some("0")), Ok(0));
        assert_eq!(seconds(Some("1")), Ok(1));
        assert_eq!(seconds(Some("3600")), Ok(3600));
        for bad in ["", "3601", "-1", "x", "1.5", " 60", "60s"] {
            let error = seconds(Some(bad)).unwrap_err();
            assert!(
                error.contains("AZAM_IMAGES_FLOW_IDLE_SECONDS"),
                "{bad}: {error}"
            );
        }
    }
}
