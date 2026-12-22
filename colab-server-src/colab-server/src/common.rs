//! Types shared by the server and the client (the wire format of the API).

use serde::{Deserialize, Serialize};

pub const PART_SUFFIX: &str = ".cs-part";
/// Upload chunk size. Kept well below the ~100 MB request body cap of Cloudflare tunnels.
pub const CHUNK_SIZE: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ErrorBody {
    pub error: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ListResp {
    pub path: String,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Stat {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<u64>,
    pub etag: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PutResp {
    pub size: u64,
    pub done: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MkdirReq {
    pub path: String,
    #[serde(default = "yes")]
    pub parents: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MoveCopyReq {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub overwrite: bool,
}

/// Result of an operation that may finish instantly or continue as a background job.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OpResult {
    pub job: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DriveInfo {
    pub mounted: bool,
    pub path: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SystemInfo {
    pub version: String,
    pub platform: String,
    pub root: String,
    pub disk_total: u64,
    pub disk_free: u64,
    pub drive: Option<DriveInfo>,
    pub uptime_secs: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DownloadRequest {
    pub url: String,
    /// Destination path. A trailing `/` (or an existing directory) means "put it in this
    /// directory using the server-provided file name".
    pub dest: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub extract: bool,
    #[serde(default)]
    pub connections: Option<usize>,
    /// Extra request headers as `Name: value`.
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_finished(self) -> bool {
        !matches!(self, JobState::Running)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct JobInfo {
    pub id: u64,
    pub kind: String,
    pub state: JobState,
    pub label: String,
    pub dest: String,
    pub done: u64,
    /// 0 = unknown
    pub total: u64,
    pub speed_bps: u64,
    pub message: Option<String>,
    pub error: Option<String>,
    pub started: u64,
    pub finished: Option<u64>,
}

fn yes() -> bool {
    true
}

/// Flat, recursive listing entry; `path` is relative to the requested directory ('/'-separated).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TreeEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TreeResp {
    pub entries: Vec<TreeEntry>,
    pub truncated: bool,
}

/// Unpack an archive that already lives on the server (used by `cs restore`).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ExtractRequest {
    pub path: String,
    pub dest: String,
    #[serde(default)]
    pub remove_archive: bool,
}

/// What the server publishes (to a private Gist) so clients can find it after a restart.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Endpoint {
    pub url: String,
    /// "running" | "stopped"
    pub state: String,
    pub updated: u64,
    pub platform: String,
    pub version: String,
}
