//! S-viewer host: lets the S-viewer Android app see and control this PC.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

mod auth;
mod backend;
mod claude;
mod config;
mod discovery;
mod input;
mod keys;
mod link;
mod logging;
mod mcp;
mod net;
mod server;
mod service;
mod stream;
mod term;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Let the S-viewer Android app control this PC.
#[derive(Parser)]
#[command(name = "s-viewer-host")]
struct Args {
    #[arg(long, env = "S_VIEWER_PORT", default_value_t = 7788)]
    port: u16,
    /// Address to listen on (default: all)
    #[arg(long, default_value = "0.0.0.0", hide_default_value = true)]
    bind: String,
    /// Require this PIN (implies --require-pin)
    #[arg(long)]
    pin: Option<String>,
    /// Ask the phone for the saved PIN. Off by default: for personal use on a trusted LAN or VPN.
    /// Manage it with --show-pin and --new-pin
    #[arg(long)]
    require_pin: bool,
    #[arg(long, default_value_t = 20.0)]
    fps: f64,
    /// JPEG quality 10-95
    #[arg(long, default_value_t = 60)]
    quality: i32,
    /// Scale pictures down to this width (0: never)
    #[arg(long, default_value_t = 1280)]
    max_width: u32,
    #[arg(long, value_enum, default_value_t = backend::Kind::Auto)]
    backend: backend::Kind,
    /// Do not announce this PC on the local network
    #[arg(long)]
    no_discovery: bool,
    /// Forget the Wayland screen-share permission (asks again at the next start)
    #[arg(long)]
    reset_permissions: bool,
    /// Print the PIN and exit
    #[arg(long)]
    show_pin: bool,
    /// Make a new random PIN and exit
    #[arg(long)]
    new_pin: bool,
    /// Start automatically at login (systemd user service), with the other options given here
    #[arg(long)]
    install_service: bool,
    #[arg(long)]
    uninstall_service: bool,
    /// Give Claude this PC's screen, mouse and keyboard through the running host. For Claude Code:
    /// claude mcp add --scope user s-viewer -- s-viewer-host --mcp
    #[arg(long, verbatim_doc_comment)]
    mcp: bool,
    #[arg(short, long)]
    verbose: bool,
    #[arg(long)]
    version: bool,
}

impl Args {
    /// The options a service should run with: those that aren't the default. The PIN itself goes
    /// to the config file, which only the user can read.
    fn for_service(&self) -> Vec<String> {
        let default = Args::parse_from(["s-viewer-host"]);
        let mut v = vec!["--port".to_owned(), self.port.to_string()];
        let mut add = |changed: bool, name: &str, value: String| {
            if changed {
                v.push(name.into());
                v.extend((!value.is_empty()).then_some(value));
            }
        };
        add(self.bind != default.bind, "--bind", self.bind.clone());
        add(self.pin.is_some() || pin_wanted(self), "--require-pin", String::new());
        add(self.fps != default.fps, "--fps", self.fps.to_string());
        add(self.quality != default.quality, "--quality", self.quality.to_string());
        add(self.max_width != default.max_width, "--max-width", self.max_width.to_string());
        if self.backend != default.backend
            && let Some(b) = clap::ValueEnum::to_possible_value(&self.backend)
        {
            add(true, "--backend", b.get_name().into());
        }
        add(self.no_discovery, "--no-discovery", String::new());
        add(self.verbose, "--verbose", String::new());
        v
    }
}

fn pin_wanted(args: &Args) -> bool {
    args.require_pin || std::env::var("S_VIEWER_REQUIRE_PIN").is_ok_and(|v| !v.is_empty())
}

fn valid_pin(pin: &str) -> bool {
    pin.len() >= 4 && pin.bytes().all(|b| b.is_ascii_digit())
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_owned()).unwrap_or_else(|_| "PC".into())
}

fn print_banner(port: u16, pin: Option<&str>, hostname: &str) {
    let line = "=".repeat(56);
    println!("{line}\n  S-viewer host {VERSION} on {hostname}\n{line}");
    println!("  PIN : {}", pin.unwrap_or("not required (run with --require-pin to enable)"));
    println!("  Port: {port}\n  On this network:");
    for (name, addr) in net::lan_ipv4() {
        println!("    {:<16} ({name})", addr.to_string());
    }
    if let Some(ts) = net::tailscale() {
        println!("  From anywhere (phone needs the Tailscale app, same account):");
        if !ts.dns.is_empty() {
            println!("    {}", ts.dns);
        }
        println!("    {}", ts.ip);
    } else {
        println!("  From other networks: install Tailscale on PC and phone (tailscale.com/download)");
    }
    println!("  Open the S-viewer app, pick this PC (or type an address) and connect.\n{line}");
}

fn main() -> ExitCode {
    let args = Args::parse();
    logging::init(args.verbose);
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            log::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<ExitCode> {
    if args.version {
        println!("{VERSION}");
        return Ok(ExitCode::SUCCESS);
    }
    config::move_old();
    if args.mcp {
        mcp::run(args.port)?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.pin.as_deref().is_some_and(|p| !valid_pin(p)) && !args.show_pin {
        eprintln!("PIN must be at least 4 digits");
        return Ok(ExitCode::from(2));
    }
    if args.install_service {
        if let Some(pin) = &args.pin {
            config::set_pin(pin)?;
        }
        service::install(&args.for_service())?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.uninstall_service {
        service::uninstall()?;
        return Ok(ExitCode::SUCCESS);
    }
    if args.reset_permissions {
        let mut cfg = config::load();
        cfg.remove("portal_restore_token");
        config::save(&cfg)?;
        println!("Screen-share permission forgotten.");
        return Ok(ExitCode::SUCCESS);
    }
    if args.new_pin {
        let pin = config::random_pin()?;
        config::set_pin(&pin)?;
        println!("New PIN: {pin}");
        return Ok(ExitCode::SUCCESS);
    }
    if args.show_pin {
        println!("{}", args.pin.clone().map_or_else(config::get_or_create_pin, Ok)?);
        return Ok(ExitCode::SUCCESS);
    }
    let pin = match &args.pin {
        Some(pin) => Some(pin.clone()),
        None if pin_wanted(args) => Some(config::get_or_create_pin()?),
        None => None,
    };
    if pin.as_deref().is_some_and(|p| !valid_pin(p)) {
        eprintln!("PIN must be at least 4 digits (the saved one is not; make another with --new-pin)");
        return Ok(ExitCode::from(2));
    }
    serve(args, pin)
}

fn serve(args: &Args, pin: Option<String>) -> Result<ExitCode> {
    // scaling a picture is the one thing worth several threads, and four are plenty
    let _ = rayon::ThreadPoolBuilder::new().num_threads(4).thread_name(|_| "scale".into()).build_global();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let listener = rt
        .block_on(TcpListener::bind((args.bind.as_str(), args.port)))
        .with_context(|| format!("can't listen on {}:{} (is s-viewer-host already running?)", args.bind, args.port))?;

    let backend = backend::create(args.backend, rt.handle())?;
    if let Err(e) = backend.start() {
        log::error!("Could not start screen capture: {e:#}");
        log::error!("Tip: run again and accept the screen-share dialog, or use --backend x11.");
        return Ok(ExitCode::FAILURE);
    }
    let settings = stream::Settings { fps: args.fps, quality: args.quality, max_width: args.max_width };
    let stream = stream::Stream::start(backend.clone(), settings);
    let input = input::InputQueue::start(backend.clone());
    let hostname = hostname();
    print_banner(args.port, pin.as_deref(), &hostname);
    log::info!("Config file: {}", config::file().display());
    let advertiser = (!args.no_discovery).then(|| discovery::Advertiser::start(args.port, hostname.clone()));

    let server = server::Server::new(backend.clone(), stream, input.clone(), pin, hostname);
    let stop = Arc::new(watch::Sender::new(false));
    rt.block_on(async {
        // systemd and a logout send SIGTERM: held keys must be let go then, too
        let (mut int, mut term) = (signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?);
        let s = stop.clone();
        tokio::spawn(async move {
            tokio::select! { _ = int.recv() => {}, _ = term.recv() => {} }
            let _ = s.send(true);
            tokio::select! { _ = int.recv() => {}, _ = term.recv() => {} }
            std::process::exit(130); // asked twice: don't wait for anything
        });
        log::info!("Listening on {}:{}", args.bind, args.port);
        let for_claude = tokio::spawn(claude::serve(server.clone(), args.port));
        server.serve(listener, stop.subscribe()).await;
        for_claude.abort();
        if let Some(path) = claude::socket_path(args.port) {
            let _ = std::fs::remove_file(path);
        }
        anyhow::Ok(())
    })?;
    input.flush(Duration::from_secs(1));
    if let Some(a) = advertiser {
        a.stop();
    }
    backend.stop();
    // the capture and input threads have nothing left to do, but never return
    std::process::exit(0)
}
