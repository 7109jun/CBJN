use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Profile {
    pub url: String,
    pub token: String,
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

/// `CS_URL` + `CS_TOKEN` override the saved profile.
pub fn load() -> Result<Profile> {
    if let (Ok(url), Ok(token)) = (std::env::var("CS_URL"), std::env::var("CS_TOKEN")) {
        return Ok(Profile { url, token });
    }
    let path = path()?;
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).with_context(|| format!("corrupt profile {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("not connected yet. Run `cs serve` in your Colab notebook, then `cs connect <url> --token <token>` here")
        }
        Err(e) => Err(e.into()),
    }
}
