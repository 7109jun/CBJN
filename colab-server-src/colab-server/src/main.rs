mod cli;
mod client;
mod common;
#[cfg(unix)]
mod server;

use clap::Parser;
use cli::{Cli, Cmd};

fn main() {
    // reqwest is built without a bundled TLS provider; install `ring` once.
    #[allow(deprecated)] // the ring provider is what keeps the Windows/musl builds free of C deps
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start async runtime");
    let result = rt.block_on(run(cli));
    if let Err(e) = result {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.cmd {
        Cmd::Serve(args) => serve(args).await,
        other => client::run(other).await,
    }
}

#[cfg(unix)]
async fn serve(args: cli::ServeArgs) -> anyhow::Result<()> {
    server::serve(args).await
}

#[cfg(not(unix))]
async fn serve(_args: cli::ServeArgs) -> anyhow::Result<()> {
    anyhow::bail!("`cs serve` is only supported on Linux (run it inside the Colab runtime)")
}
