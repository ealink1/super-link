//! The first-launch handshake an update helper waits for after a replacement.
//!
//! `--health-file` and `--health-token` are only passed by the update helper,
//! so a normal launch carries no handshake at all.
use std::path::PathBuf;

/// Parsed `--health-file PATH --health-token TOKEN`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthHandshake {
    pub file: PathBuf,
    pub token: String,
}

impl HealthHandshake {
    /// Returns `None` when either flag is missing or the path is relative.
    pub fn new(file: Option<PathBuf>, token: Option<String>) -> Option<Self> {
        let file = file?;
        let token = token.filter(|token| !token.trim().is_empty())?;
        file.is_absolute().then_some(Self { file, token })
    }

    /// Writes the handshake atomically; the helper polls for it.
    pub fn write(&self) -> Result<(), String> {
        superlink_app::updates::mark_healthy(&self.file, &self.token)
    }
}

/// Reads `--flag value` or `--flag=value`; unknown flags are ignored.
pub fn arg_value(flag: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(value) = arg
            .strip_prefix(flag)
            .and_then(|rest| rest.strip_prefix('='))
        {
            return Some(value.to_string());
        }
        if arg == flag {
            return args.next();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_both_flags_and_an_absolute_path() {
        assert!(HealthHandshake::new(None, Some("t".into())).is_none());
        assert!(HealthHandshake::new(Some(std::env::temp_dir().join("h.json")), None).is_none());
        assert!(
            HealthHandshake::new(Some(PathBuf::from("relative.json")), Some("t".into())).is_none()
        );
        assert!(
            HealthHandshake::new(Some(std::env::temp_dir().join("h.json")), Some(" ".into()))
                .is_none()
        );
        let handshake = HealthHandshake::new(
            Some(std::env::temp_dir().join("h.json")),
            Some("tok".into()),
        );
        assert_eq!(handshake.unwrap().token, "tok");
    }
}
