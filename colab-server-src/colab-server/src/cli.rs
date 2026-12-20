use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "cs",
    version,
    about = "Colab Server: manage files on a remote Colab runtime from your own terminal",
    propagate_version = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Run the server (Linux only; this is what you start inside the Colab notebook)
    Serve(ServeArgs),
    /// Save the server address and token printed by `cs serve`
    Connect {
        /// Server URL, e.g. https://xxxx.trycloudflare.com
        url: String,
        #[arg(long, env = "CS_TOKEN")]
        token: String,
    },
    /// Show server, disk and Google Drive status
    Info,
    /// List a remote directory
    Ls {
        #[arg(default_value = "/")]
        path: String,
        /// Long format
        #[arg(short, long)]
        long: bool,
    },
    /// Print a remote file to stdout
    Cat { path: String },
    /// Edit a remote file in your local $EDITOR
    Edit { path: String },
    /// Write text to a remote file (from --text or stdin)
    Write {
        path: String,
        #[arg(long)]
        text: Option<String>,
    },
    /// Upload a local file or directory
    Put {
        local: String,
        /// Remote destination (directory if it ends with `/` or already exists)
        remote: Option<String>,
        /// Overwrite existing remote files
        #[arg(short, long)]
        force: bool,
        /// Skip files that already exist remotely
        #[arg(short = 'n', long)]
        no_clobber: bool,
    },
    /// Download a remote file, or a whole directory (streamed as tar.gz and unpacked locally)
    Get {
        remote: String,
        /// Local destination (default: ./<name>)
        local: Option<String>,
        /// Overwrite existing local file
        #[arg(short, long)]
        force: bool,
        /// For directories: save the .tar.gz instead of unpacking it
        #[arg(long)]
        archive: bool,
    },
    /// Create a remote directory (with parents)
    Mkdir { path: String },
    /// Delete a remote file or directory
    Rm {
        path: String,
        /// Delete directories recursively
        #[arg(short, long)]
        recursive: bool,
    },
    /// Move/rename on the server (cross-device moves, e.g. to Drive, run as a job)
    Mv {
        from: String,
        to: String,
        #[arg(short, long)]
        force: bool,
    },
    /// Copy on the server (runs as a job)
    Cp {
        from: String,
        to: String,
        #[arg(short, long)]
        force: bool,
    },
    /// Make the server download a URL (multi-connection, resumable, optional checksum/extract)
    Dl {
        url: String,
        /// Destination path; a trailing `/` means "directory, use the server's file name"
        #[arg(default_value = "/")]
        dest: String,
        #[arg(long)]
        sha256: Option<String>,
        /// Extract .zip / .tar / .tar.gz after downloading
        #[arg(short = 'x', long)]
        extract: bool,
        /// Parallel connections (default 8, max 16)
        #[arg(short = 'c', long)]
        connections: Option<usize>,
        /// Extra header, e.g. -H "Authorization: Bearer hf_xxx" (repeatable)
        #[arg(short = 'H', long = "header")]
        headers: Vec<String>,
        #[arg(short, long)]
        force: bool,
        /// Return immediately instead of following progress
        #[arg(short, long)]
        detach: bool,
    },
    /// List background jobs, or show one
    Jobs { id: Option<u64> },
    /// Follow a job until it finishes
    Wait { id: u64 },
    /// Cancel a job
    Cancel { id: u64 },
}

#[derive(Args, Debug, Clone)]
pub struct ServeArgs {
    /// Directory exposed to clients (default: /content on Colab, /kaggle/working on Kaggle)
    #[arg(long, env = "CS_ROOT")]
    pub root: Option<String>,
    #[arg(long, default_value_t = 8765, env = "CS_PORT")]
    pub port: u16,
    #[arg(long, default_value = "127.0.0.1")]
    pub bind: String,
    /// Access token (default: random, printed at startup)
    #[arg(long, env = "CS_TOKEN")]
    pub token: Option<String>,
    /// cloudflared | none
    #[arg(long, default_value = "cloudflared")]
    pub tunnel: String,
    /// Path to a cloudflared binary (default: PATH, else downloaded to ~/.cache/cs)
    #[arg(long, env = "CS_CLOUDFLARED")]
    pub cloudflared: Option<String>,
    /// auto | colab | kaggle | generic
    #[arg(long, default_value = "auto")]
    pub platform: String,
}
