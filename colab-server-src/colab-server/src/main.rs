use clap::Parser;
use colab_server::cli::{Cli, Cmd};

fn main() {
    colab_server::init_tls();
    let cli = Cli::parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start async runtime");
    if let Err(e) = rt.block_on(run(cli)) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.cmd {
        Cmd::Serve(args) => serve(args).await,
        other => colab_server::client::run(other).await,
    }
}

#[cfg(unix)]
async fn serve(args: colab_server::cli::ServeArgs) -> anyhow::Result<()> {
    colab_server::server::serve(args).await
}

#[cfg(not(unix))]
async fn serve(_args: colab_server::cli::ServeArgs) -> anyhow::Result<()> {
    anyhow::bail!("`cs serve` is only supported on Linux (run it inside the Colab/Kaggle runtime)")
}
