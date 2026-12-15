use clap::{Parser, Subcommand};
use herald::{
    cli::{self, ListenArgs, SendArgs},
    Config,
};
use tracing_subscriber::EnvFilter;

/// Herald: a fast, self-hosted push notification server.
#[derive(Parser)]
#[command(name = "herald", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the notification server.
    Serve(Config),
    /// Publish a message using an application token.
    Send(SendArgs),
    /// Stream incoming messages to the terminal using a client token.
    Listen(ListenArgs),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let default_filter = match cli.command {
        Command::Serve(_) => "herald=info,tower_http=info",
        _ => "warn",
    };
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter)))
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();

    match cli.command {
        Command::Serve(config) => herald::serve(config).await,
        Command::Send(args) => cli::send(args).await,
        Command::Listen(args) => cli::listen(args).await,
    }
}
