mod browser;
mod chatgpt;
mod config;
mod flow;
mod map;
mod mcp;
mod status;
mod telemetry;

use config::{Config, Paths};
use map::MapOptions;
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = "usage: azam-images-bridge <serve|login [--nanobanana]|map|probe|report>";
const LOGIN_USAGE: &str = "usage: azam-images-bridge login [--nanobanana]";
const REPORT_USAGE: &str = "usage: azam-images-bridge report [--since <N>(m|h|d)] [--json]";
const MAP_USAGE: &str =
    "usage: azam-images-bridge map [--dump <dir>] [--create-image] [--attach <png>] [--open <url>]";
const PROBE_USAGE: &str = "usage: azam-images-bridge probe --dump <dir> [--click-plus]";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Serve,
    /// `nanobanana`: the Google Flow profile instead of the ChatGPT one.
    Login {
        nanobanana: bool,
    },
    Map(MapOptions),
    Report {
        since: String,
        json: bool,
    },
    /// Alias kept for the old flags.
    Probe {
        dir: PathBuf,
        click_plus: bool,
    },
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args.skip(1);
    match args.next().as_deref() {
        Some("serve") if args.next().is_none() => Ok(Command::Serve),
        Some("login") => match (args.next().as_deref(), args.next()) {
            (None, _) => Ok(Command::Login { nanobanana: false }),
            (Some("--nanobanana"), None) => Ok(Command::Login { nanobanana: true }),
            _ => Err(LOGIN_USAGE.to_owned()),
        },
        Some("map") => {
            let mut options = MapOptions::default();
            while let Some(argument) = args.next() {
                let mut value = || args.next().ok_or(MAP_USAGE);
                match argument.as_str() {
                    "--dump" => options.dump = Some(PathBuf::from(value()?)),
                    "--create-image" => options.create_image = true,
                    "--attach" => options.attach = Some(PathBuf::from(value()?)),
                    "--open" => {
                        let url = value()?;
                        if !(url.starts_with("https://") || url.starts_with("http://")) {
                            return Err(MAP_USAGE.to_owned());
                        }
                        options.open = Some(url);
                    }
                    _ => return Err(MAP_USAGE.to_owned()),
                }
            }
            Ok(Command::Map(options))
        }
        Some("report") => {
            let (mut since, mut json) = (telemetry::report::DEFAULT_SINCE.to_owned(), false);
            while let Some(argument) = args.next() {
                match argument.as_str() {
                    "--since" => since = args.next().ok_or(REPORT_USAGE)?,
                    "--json" => json = true,
                    _ => return Err(REPORT_USAGE.to_owned()),
                }
            }
            telemetry::report::parse_since(&since)?;
            Ok(Command::Report { since, json })
        }
        Some("probe") => {
            let (mut dir, mut click_plus) = (None, false);
            while let Some(argument) = args.next() {
                match argument.as_str() {
                    "--dump" => dir = Some(PathBuf::from(args.next().ok_or(PROBE_USAGE)?)),
                    "--click-plus" => click_plus = true,
                    _ => return Err(PROBE_USAGE.to_owned()),
                }
            }
            Ok(Command::Probe {
                dir: dir.ok_or(PROBE_USAGE)?,
                click_plus,
            })
        }
        _ => Err(USAGE.to_owned()),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    // One CryptoProvider (ring) before any TLS use; Err means one is already installed.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let telemetry = telemetry::init();
    let code = match parse_args(std::env::args()) {
        Ok(command) => match run(command).await {
            Ok(Exit::Normal) => ExitCode::SUCCESS,
            Ok(Exit::Signalled) => {
                telemetry.shutdown().await;
                // Exit now: a pending stdin read would keep the runtime from shutting down.
                std::process::exit(0);
            }
            Err(message) => {
                eprintln!("azam-images-bridge: {message}");
                ExitCode::FAILURE
            }
        },
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    };
    telemetry.shutdown().await;
    code
}

enum Exit {
    Normal,
    /// `serve` stopped on SIGTERM/SIGINT with the stdio read still pending.
    Signalled,
}

async fn run(command: Command) -> Result<Exit, String> {
    // Reads only calls.jsonl: no browser config, no profile directory.
    if let Command::Report { since, json } = &command {
        return telemetry::report::run_report(since, *json).map(|()| Exit::Normal);
    }
    let config = Config::from_env()?;
    let paths = Paths::from_env()?;
    browser::ensure_private_dir(&paths.home)?;
    match command {
        Command::Login { nanobanana: false } => {
            browser::run_login(&config, &paths, &config.chatgpt_url, false)
                .await
                .map(|()| Exit::Normal)
        }
        Command::Login { nanobanana: true } => {
            browser::run_login(&config, &paths.flow(), config.flow_login_url(), true)
                .await
                .map(|()| Exit::Normal)
        }
        Command::Map(options) => map::run_map(&config, &paths, &options)
            .await
            .map(|()| Exit::Normal),
        Command::Report { .. } => unreachable!("handled above"),
        Command::Probe { dir, click_plus } => map::run_probe(&config, &paths, &dir, click_plus)
            .await
            .map(|()| Exit::Normal),
        Command::Serve => match mcp::serve(config, paths).await? {
            mcp::ServeEnd::Closed => Ok(Exit::Normal),
            mcp::ServeEnd::Signalled => Ok(Exit::Signalled),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn subcommands_parse() {
        assert_eq!(parse(&["x", "serve"]), Ok(Command::Serve));
        assert_eq!(
            parse(&["x", "login"]),
            Ok(Command::Login { nanobanana: false })
        );
        assert_eq!(
            parse(&["x", "login", "--nanobanana"]),
            Ok(Command::Login { nanobanana: true })
        );
        assert!(parse(&["x", "login", "--bogus"]).is_err());
        assert!(parse(&["x", "login", "--nanobanana", "x"]).is_err());
        assert_eq!(
            parse(&["x", "probe", "--dump", "/tmp/d", "--click-plus"]),
            Ok(Command::Probe {
                dir: "/tmp/d".into(),
                click_plus: true
            })
        );
        assert_eq!(
            parse(&["x", "map"]),
            Ok(Command::Map(MapOptions::default()))
        );
        assert_eq!(
            parse(&[
                "x",
                "map",
                "--dump",
                "/tmp/d",
                "--create-image",
                "--attach",
                "/tmp/a.png",
                "--open",
                "http://127.0.0.1:1/?mode=nocss"
            ]),
            Ok(Command::Map(MapOptions {
                dump: Some("/tmp/d".into()),
                create_image: true,
                attach: Some("/tmp/a.png".into()),
                open: Some("http://127.0.0.1:1/?mode=nocss".into()),
            }))
        );
        assert!(parse(&["x", "map", "--dump"]).is_err());
        assert!(parse(&["x", "map", "--open", "file:///etc/passwd"]).is_err());
        assert!(parse(&["x", "map", "--bogus"]).is_err());
        assert_eq!(
            parse(&["x", "report"]),
            Ok(Command::Report {
                since: "24h".into(),
                json: false
            })
        );
        assert_eq!(
            parse(&["x", "report", "--json", "--since", "30m"]),
            Ok(Command::Report {
                since: "30m".into(),
                json: true
            })
        );
        for bad in [
            &["x", "report", "--since"][..],
            &["x", "report", "--since", "24"],
            &["x", "report", "--since", "0h"],
            &["x", "report", "--bogus"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(parse(&["x"]).is_err());
        assert!(parse(&["x", "serve", "extra"]).is_err());
        assert!(parse(&["x", "probe"]).is_err());
        assert!(parse(&["x", "probe", "--dump"]).is_err());
    }
}
