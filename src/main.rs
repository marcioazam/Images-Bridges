mod browser;
mod chatgpt;
mod config;
mod mcp;
mod probe;

use config::{Config, Paths};
use std::{path::PathBuf, process::ExitCode};
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: azam-images-bridge <serve|login>";
const PROBE_USAGE: &str = "usage: azam-images-bridge probe --dump <dir> [--click-plus]";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Serve,
    Login,
    Probe { dir: PathBuf, click_plus: bool },
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args.skip(1);
    match args.next().as_deref() {
        Some("serve") if args.next().is_none() => Ok(Command::Serve),
        Some("login") if args.next().is_none() => Ok(Command::Login),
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

/// stdout belongs to the MCP protocol in `serve`: every log goes to stderr.
fn init_logging() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("azam_images_bridge=info,warn")),
        )
        .with_ansi(false)
        .init();
}

#[tokio::main]
async fn main() -> ExitCode {
    init_logging();
    let command = match parse_args(std::env::args()) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("azam-images-bridge: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<(), String> {
    let config = Config::from_env()?;
    let paths = Paths::from_env()?;
    browser::ensure_private_dir(&paths.home)?;
    match command {
        Command::Login => browser::run_login(&config, &paths).await,
        Command::Probe { dir, click_plus } => probe::run(&config, &paths, &dir, click_plus).await,
        Command::Serve => mcp::serve(config, paths).await,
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
        assert_eq!(parse(&["x", "login"]), Ok(Command::Login));
        assert_eq!(
            parse(&["x", "probe", "--dump", "/tmp/d", "--click-plus"]),
            Ok(Command::Probe {
                dir: "/tmp/d".into(),
                click_plus: true
            })
        );
        assert!(parse(&["x"]).is_err());
        assert!(parse(&["x", "serve", "extra"]).is_err());
        assert!(parse(&["x", "probe"]).is_err());
        assert!(parse(&["x", "probe", "--dump"]).is_err());
    }
}
