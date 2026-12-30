use perch::platform::window::{HOTKEYS, Look};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentIcon {
    #[default]
    Pip,
    Byte,
    Scout,
    Owl,
}

impl AgentIcon {
    pub const ALL: [Self; 4] = [Self::Pip, Self::Byte, Self::Scout, Self::Owl];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pip => "Pip",
            Self::Byte => "Byte",
            Self::Scout => "Scout",
            Self::Owl => "Owl",
        }
    }
}

/// What stays on screen while the bar is tucked away.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tuck {
    #[default]
    Off,
    Sliver,
    Tab,
}

/// How fast answers are read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    Slow,
    #[default]
    Normal,
    Fast,
    Faster,
}

impl Pace {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Slow, "Slow"),
        (Self::Normal, "Normal"),
        (Self::Fast, "Fast"),
        (Self::Faster, "Faster"),
    ];

    /// Times the voice's own speed.
    pub fn rate(self) -> f32 {
        match self {
            Self::Slow => 0.85,
            Self::Normal => 1.0,
            Self::Fast => 1.2,
            Self::Faster => 1.4,
        }
    }
    fn is_normal(&self) -> bool {
        *self == Self::Normal
    }
}

/// How much of an answer is read aloud. All of it is always on screen.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aloud {
    #[default]
    Full,
    Start,
    Off,
}

impl Aloud {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Full, "All"),
        (Self::Start, "Short"),
        (Self::Off, "Off"),
    ];
    fn is_full(&self) -> bool {
        *self == Self::Full
    }
}

/// The name is kept so Settings can show which monitor is missing.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub floating: bool,
    pub shortcut: usize,
    pub chime: bool,
    /// Pause or lower Spotify during calls.
    #[serde(skip_serializing_if = "Clone::clone")]
    pub quiet_calls: bool,
    /// Pause Spotify while talking to Perch and hearing its answer.
    #[serde(skip_serializing_if = "Clone::clone")]
    pub hush_music: bool,
    /// Hold Ctrl + Alt + V to speak. Off until asked for.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub talk: bool,
    /// Ask T3's cleanup model about short, unrecognized voice commands.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub voice_assist: bool,
    /// Who reads answers aloud. Empty for the Windows default.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub speaker: String,
    #[serde(skip_serializing_if = "Pace::is_normal")]
    pub pace: Pace,
    #[serde(skip_serializing_if = "Aloud::is_full")]
    pub aloud: Aloud,
    pub agent_icon: AgentIcon,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_model: Option<perch::t3::ModelPreference>,
    #[serde(skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub remote_models: std::collections::HashMap<String, perch::t3::ModelPreference>,
    pub glass: bool,
    /// Only counts while glass is on. Apart so older copies can read the file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub liquid: bool,
    #[serde(skip_serializing_if = "Tuck::is_off")]
    pub tuck: Tuck,
    /// Follows the mouse when empty.
    pub monitor: Option<Pin>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            floating: false,
            shortcut: 0,
            chime: true,
            quiet_calls: true,
            hush_music: true,
            talk: false,
            voice_assist: false,
            speaker: String::new(),
            pace: Pace::Normal,
            aloud: Aloud::Full,
            agent_icon: AgentIcon::default(),
            last_model: None,
            remote_models: Default::default(),
            glass: true,
            liquid: false,
            tuck: Tuck::Off,
            monitor: None,
        }
    }
}
impl Tuck {
    fn is_off(&self) -> bool {
        *self == Self::Off
    }
}
impl Settings {
    pub fn look(&self) -> Look {
        match (self.glass, self.liquid) {
            (false, _) => Look::Solid,
            (true, false) => Look::Blur,
            (true, true) => Look::Liquid,
        }
    }
    pub fn set_look(&mut self, look: Look) {
        self.glass = look != Look::Solid;
        self.liquid = look == Look::Liquid;
    }
    pub fn folder() -> io::Result<PathBuf> {
        if let Some(dir) = std::env::var_os("PERCH_CONFIG_DIR").filter(|p| !p.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
        Ok(PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .ok_or_else(|| io::Error::other("Missing local app data"))?,
        )
        .join("Perch"))
    }
    fn path() -> io::Result<PathBuf> {
        Ok(Self::folder()?.join("settings.json"))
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
        assert!(p.floating && p.chime && p.glass && p.monitor.is_none());
        assert_eq!(Settings::decode(b"corrupt"), Settings::default());
    }
    #[test]
    fn choices_saved_before_glass_and_monitor_survive_the_next_save() {
        let model = serde_json::json!({
            "environment": "desk", "provider": "work", "model": "example",
            "reasoning": { "id": "effort", "value": "high" },
        });
        let old = serde_json::json!({
            "floating": true, "shortcut": 0, "chime": true, "agent_icon": "owl",
            "last_model": model, "remote_models": { "desk": model },
        });
        let mut p = Settings::decode(&serde_json::to_vec(&old).unwrap());
        assert!(p.glass && p.monitor.is_none());
        p.glass = false;
        let saved = serde_json::to_value(&p).unwrap();
        for (key, value) in old.as_object().unwrap() {
            assert_eq!(&saved[key], value, "{key}");
        }
    }
    #[test]
    fn tuck_choice_round_trips_and_older_files_keep_the_bar_out() {
        for tuck in [Tuck::Off, Tuck::Sliver, Tuck::Tab] {
            let p = Settings {
                tuck,
                ..Settings::default()
            };
            let saved = Settings::decode(&serde_json::to_vec(&p).unwrap());
            assert_eq!(saved.tuck, tuck);
        }
        assert_eq!(Settings::decode(br#"{"floating":true}"#).tuck, Tuck::Off);
    }
    #[test]
    fn reading_choices_round_trip_and_older_files_read_as_before() {
        for (pace, _) in Pace::ALL {
            for (aloud, _) in Aloud::ALL {
                let p = Settings {
                    pace,
                    aloud,
                    ..Settings::default()
                };
                assert_eq!(Settings::decode(&serde_json::to_vec(&p).unwrap()), p);
            }
        }
        let old = Settings::decode(br#"{"talk":true,"speaker":"af_heart"}"#);
        assert_eq!((old.pace, old.aloud), (Pace::Normal, Aloud::Full));
    }
    #[test]
    fn command_assistance_requires_a_separate_opt_in() {
        let mut settings = Settings::decode(br#"{"talk":true}"#);
        assert!(settings.talk && !settings.voice_assist);
        assert!(
            serde_json::to_value(&settings)
                .unwrap()
                .get("voice_assist")
                .is_none()
        );
        settings.voice_assist = true;
        assert_eq!(
            Settings::decode(&serde_json::to_vec(&settings).unwrap()),
            settings
        );
    }
    #[test]
    fn every_glass_choice_round_trips_and_older_files_keep_theirs() {
        for look in [Look::Solid, Look::Blur, Look::Liquid] {
            let mut p = Settings::default();
            p.set_look(look);
            let saved = Settings::decode(&serde_json::to_vec(&p).unwrap());
            assert_eq!(saved.look(), look);
        }
        assert_eq!(Settings::decode(br#"{"glass":true}"#).look(), Look::Blur);
        assert_eq!(Settings::decode(br#"{"glass":false}"#).look(), Look::Solid);
    }
    #[test]
    fn quieting_music_is_on_until_turned_off() {
        let old = Settings::decode(br#"{"floating":true}"#);
        assert!(old.quiet_calls && old.hush_music);
        let p = Settings {
            quiet_calls: false,
            hush_music: false,
            ..Settings::default()
        };
        let saved = Settings::decode(&serde_json::to_vec(&p).unwrap());
        assert!(!saved.quiet_calls && !saved.hush_music);
    }
    #[test]
    fn preferences_round_trip_without_conversation_content() {
        let p = Settings {
            floating: true,
            shortcut: 3,
            chime: false,
            agent_icon: AgentIcon::Owl,
            glass: false,
            monitor: Some(Pin {
                id: "path".into(),
                name: "Desk".into(),
            }),
            ..Default::default()
        };
        let data = serde_json::to_vec(&p).unwrap();
        assert_eq!(Settings::decode(&data), p);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            6
        )
    }
}
