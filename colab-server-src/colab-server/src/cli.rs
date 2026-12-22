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
    /// One-time setup for automatic reconnects: creates a secret gist and a fixed access token
    Setup {
        /// GitHub token with the `gist` scope
        #[arg(long, env = "CS_GITHUB_TOKEN", hide_env_values = true)]
        github_token: String,
        /// Fixed access token to use (default: a random one is generated)
        #[arg(long, env = "CS_TOKEN", hide_env_values = true)]
        token: Option<String>,
        /// Reuse an existing gist instead of creating a new one
        #[arg(long)]
        gist_id: Option<String>,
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
    /// Mirror a local directory to the server (or --pull the other way); only changed files move
    Sync {
        local: String,
        remote: String,
        /// Download instead: make the local directory match the server
        #[arg(long)]
        pull: bool,
        /// Delete files on the destination that do not exist on the source
        #[arg(long)]
        delete: bool,
        /// Show what would happen without changing anything
        #[arg(short = 'n', long)]
        dry_run: bool,
        /// Overwrite destination files even if they are newer
        #[arg(short, long)]
        force: bool,
        /// Skip paths matching this glob (repeatable), e.g. --exclude '*.pyc' --exclude .git/
        #[arg(long = "exclude")]
        exclude: Vec<String>,
    },
    /// Show the end of a remote file; -f keeps following it (training logs)
    Tail {
        path: String,
        #[arg(short = 'f', long)]
        follow: bool,
        /// Number of lines to show first
        #[arg(short = 'n', long, default_value_t = 10)]
        lines: usize,
    },
    /// Save a remote folder or file as a local archive (tar.gz or zip) to continue later
    Save {
        remote: String,
        /// Output file or directory (default: ./<name>-<timestamp>.<format>)
        #[arg(short, long)]
        out: Option<String>,
        /// tar.gz | zip
        #[arg(long, default_value = "tar.gz")]
        format: String,
        #[arg(short, long)]
        force: bool,
    },
    /// Upload a saved archive and unpack it on the server (the counterpart of `cs save`)
    Restore {
        archive: String,
        /// Where to unpack on the server (archive entries keep their top-level folder name)
        #[arg(default_value = "/")]
        dest: String,
        /// Keep the uploaded archive on the server
        #[arg(long)]
        keep: bool,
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
    #[arg(long, env = "CS_TOKEN", hide_env_values = true)]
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
    /// Publish the tunnel URL for automatic reconnects: auto (when a gist is configured) | gist | none
    #[arg(long, default_value = "auto")]
    pub publish: String,
    /// Id of the secret gist to publish the URL to (see `cs setup`)
    #[arg(long, env = "CS_GIST_ID")]
    pub gist_id: Option<String>,
    /// GitHub token with the `gist` scope
    #[arg(long, env = "CS_GITHUB_TOKEN", hide_env_values = true)]
    pub github_token: Option<String>,
}
