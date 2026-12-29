use perch::platform::window::HOTKEYS;
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub floating: bool,
    pub shortcut: usize,
    pub chime: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            floating: false,
            shortcut: 0,
            chime: true,
        }
    }
}
impl Settings {
    fn path() -> io::Result<PathBuf> {
        Ok(PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .ok_or_else(|| io::Error::other("Missing local app data"))?,
        )
        .join("Perch")
        .join("settings.json"))
    }
    fn decode(data: &[u8]) -> Self {
        let mut p: Self = serde_json::from_slice(data).unwrap_or_default();
        if p.shortcut >= HOTKEYS.len() {
            p.shortcut = 0
        }
        p
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(std::fs::read)
            .map(|s| Self::decode(&s))
            .unwrap_or_default()
    }
    pub fn save(&self) -> io::Result<()> {
        let file = Self::path()?;
        std::fs::create_dir_all(file.parent().unwrap())?;
        let temp = file.with_extension("tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temp, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_settings_and_outdated_shortcut_are_safe() {
        let p = Settings::decode(br#"{"floating":true,"shortcut":123,"caption":"An old setting"}"#);
        assert_eq!(p.shortcut, 0);
        assert!(p.floating && p.chime);
        assert_eq!(Settings::decode(b"corrupt"), Settings::default());
    }
    #[test]
    fn preferences_round_trip_without_conversation_content() {
        let p = Settings {
            floating: true,
            shortcut: 3,
            chime: false,
        };
        let data = serde_json::to_vec(&p).unwrap();
        assert_eq!(Settings::decode(&data), p);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            3
        )
    }
}
