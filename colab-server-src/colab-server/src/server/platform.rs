use crate::common::{DriveInfo, SystemInfo};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Colab,
    Kaggle,
    Generic,
}

impl Platform {
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        match s {
            "auto" => Ok(Self::detect()),
            "colab" => Ok(Self::Colab),
            "kaggle" => Ok(Self::Kaggle),
            "generic" => Ok(Self::Generic),
            other => anyhow::bail!("unknown platform '{other}' (auto|colab|kaggle|generic)"),
        }
    }

    pub fn detect() -> Self {
        let has = |k: &str| std::env::var_os(k).is_some();
        if has("COLAB_RELEASE_TAG") || has("COLAB_GPU") || has("COLAB_BACKEND_VERSION") {
            Self::Colab
        } else if has("KAGGLE_KERNEL_RUN_TYPE") || has("KAGGLE_URL_BASE") {
            Self::Kaggle
        } else {
            Self::Generic
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Colab => "colab",
            Self::Kaggle => "kaggle",
            Self::Generic => "generic",
        }
    }

    pub fn default_root(self) -> PathBuf {
        match self {
            Self::Colab => PathBuf::from("/content"),
            Self::Kaggle => PathBuf::from("/kaggle/working"),
            Self::Generic => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    }

    /// Shown when the tunnel cannot start: the usual platform-specific cause.
    pub fn network_hint(self) -> Option<&'static str> {
        match self {
            Self::Kaggle => Some(
                "Kaggle: turn Internet ON in the notebook's right-hand Session options panel (it needs a phone-verified account).",
            ),
            Self::Colab => Some("Colab: check that the runtime is connected and has network access."),
            Self::Generic => None,
        }
    }

    /// Google Drive is only handled on Colab, where the notebook mounts it at /content/drive.
    pub fn drive(self) -> Option<DriveInfo> {
        if self != Self::Colab {
            return None;
        }
        let path = "/content/drive";
        Some(DriveInfo { mounted: is_mount_point(path), path: path.into() })
    }
}

fn is_mount_point(path: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .map(|m| m.lines().any(|l| l.split_whitespace().nth(1) == Some(path)))
        .unwrap_or(false)
}

/// (total, free) bytes of the filesystem holding `path`.
pub fn disk_usage(path: &Path) -> (u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return (0, 0);
    };
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a properly sized, zeroed struct.
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) != 0 {
            return (0, 0);
        }
        let frsize = st.f_frsize as u64;
        (st.f_blocks as u64 * frsize, st.f_bavail as u64 * frsize)
    }
}

pub fn system_info(platform: Platform, root: &Path, uptime_secs: u64) -> SystemInfo {
    let (disk_total, disk_free) = disk_usage(root);
    SystemInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        platform: platform.name().into(),
        root: root.display().to_string(),
        disk_total,
        disk_free,
        drive: platform.drive(),
        uptime_secs,
    }
}
