use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Profile {
    /// Last known server address (kept fresh from the gist when automatic reconnect is set up).
    #[serde(default)]
    pub url: String,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_token: Option<String>,
}

pub fn path() -> Result<PathBuf> {
    Ok(dirs::config_dir().context("cannot determine the config directory")?.join("cs").join("profile.json"))
}

pub fn save(p: &Profile) -> Result<()> {
    let path = path()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let json = serde_json::to_string_pretty(p)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
        f.write_all(json.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&path, json)?;
    Ok(())
}

/// Read the saved profile (the `CS_URL` + `CS_TOKEN` override is handled by `Api::from_config`).
pub fn load() -> Result<Profile> {
    let path = path()?;
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).with_context(|| format!("corrupt profile {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("not connected yet. Run `cs setup` once (automatic), or `cs connect <url> --token <token>`")
        }
        Err(e) => Err(e.into()),
    }
}

/// Random lowercase-hex token (256 bits), works on every OS.
pub fn random_token() -> Result<String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| anyhow::anyhow!("cannot get random bytes: {e}"))?;
    Ok(hex::encode(buf))
}
