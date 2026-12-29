use super::text;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub id: String,
    pub label: String,
    pub machine: String,
    pub projects: Vec<DesktopProject>,
}

/// Desktop shortcuts are intentionally separate from live launch targets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopProject {
    pub id: String,
    pub title: String,
    pub icon: ProjectIcon,
    pub threads: Vec<DesktopThread>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopThread {
    pub id: String,
    pub title: String,
}

impl Environment {
    pub(super) fn from_config(cfg: &Value) -> Self {
        let env = &cfg["environment"];
        let settings = &cfg["settings"];
        let first = |values: &[&Value]| {
            values
                .iter()
                .copied()
                .map(text)
                .map(str::trim)
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            id: text(&env["environmentId"]).into(),
            label: first(&[
                &settings["environmentName"],
                &env["label"],
                &cfg["hostname"],
            ]),
            machine: first(&[&settings["environmentIcon"], &env["platform"]["machine"]]),
            projects: vec![],
        }
    }
    pub fn name(&self) -> &str {
        if self.label.is_empty() {
            "This PC"
        } else {
            &self.label
        }
    }
}

impl super::Catalog {
    fn add_environment(&mut self, id: &str, name: &str) {
        if id.is_empty()
            || name.trim().is_empty()
            || id == self.environment.id
            || self.linked.iter().any(|e| e.id == id)
        {
            return;
        }
        self.linked.push(Environment {
            id: id.into(),
            label: name.trim().into(),
            machine: "server".into(),
            projects: vec![],
        });
    }

    // The desktop registry and server links can overlap. Read display metadata
    // only, without importing connection URLs or saved credentials.
    pub(super) fn saved_names(&mut self, reader: impl std::io::Read) {
        use serde::Deserialize;
        #[derive(Deserialize)]
        struct Record {
            #[serde(rename = "environmentId")]
            id: String,
            label: String,
        }
        #[derive(Deserialize)]
        struct Registry {
            records: Vec<Record>,
        }
        if let Ok(data) = serde_json::from_reader::<_, Registry>(reader.take(4 * 1024 * 1024)) {
            for record in data.records {
                self.add_environment(&record.id, &record.label);
            }
        }
    }

    pub(super) fn add_links(&mut self, reply: &Value) {
        for link in super::array(&reply["links"]) {
            let id = text(&link["environmentId"]);
            self.add_environment(id, text(&link["label"]));
            if id != self.environment.id && super::transport::valid_id(id) {
                self.peers.insert(id.into());
            }
        }
    }
}

/// The desktop's palette order is significant for automatic project colors.
const COLORS: [(&str, u32); 18] = [
    ("gray", 0x99a1af),
    ("red", 0xff6467),
    ("orange", 0xff8904),
    ("amber", 0xffb900),
    ("yellow", 0xfdc700),
    ("lime", 0x9ae600),
    ("green", 0x05df72),
    ("emerald", 0x00d492),
    ("teal", 0x00d5be),
    ("cyan", 0x00d3f2),
    ("sky", 0x00bcff),
    ("blue", 0x51a2ff),
    ("indigo", 0x7c86ff),
    ("violet", 0xa684ff),
    ("purple", 0xc27aff),
    ("fuchsia", 0xed6aff),
    ("pink", 0xfb64b6),
    ("rose", 0xff637e),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProjectIcon {
    #[default]
    NoProject,
    Monogram(String, u32),
    Emoji(String),
    Lucide(String, u32),
}

/// The signed URL is short-lived. Only its input is kept as a cache key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Favicon {
    pub root: String,
    pub path: String,
}

impl ProjectIcon {
    pub(super) fn explicit(value: &Value) -> Option<Self> {
        let color = COLORS
            .iter()
            .find(|(key, _)| *key == text(&value["color"]))
            .map_or(COLORS[11].1, |(_, c)| *c);
        let field = |name: &str| {
            let v = text(&value[name]).trim();
            (!v.is_empty() && v.len() <= 128).then(|| v.to_owned())
        };
        match text(&value["kind"]) {
            "monogram" => Some(Self::Monogram(field("text")?, color)),
            "emoji" => Some(Self::Emoji(field("emoji")?)),
            "lucide" => Some(Self::Lucide(field("name")?, color)),
            _ => None,
        }
    }
    pub fn automatic(title: &str) -> Self {
        let title = title.nfkc().collect::<String>();
        let seed = title.trim().to_lowercase();
        let seed = if seed.is_empty() { "project" } else { &seed };
        let index = seed
            .chars()
            .fold(0, |n, c| (31 * n + c as usize) % COLORS.len());
        Self::Monogram(initials(&title), COLORS[index].1)
    }
}

fn initials(title: &str) -> String {
    let mut first = None;
    let mut last = "";
    let mut digit = None;
    let mut last_word = None;
    let mut in_word = false;
    for glyph in title.graphemes(true) {
        let Some(c) = glyph.chars().next().filter(|c| c.is_alphanumeric()) else {
            in_word = false;
            continue;
        };
        if first.is_none() {
            if matches!(
                c.script(),
                Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul
            ) {
                return glyph.to_owned();
            }
            first = Some(glyph);
        } else if !in_word {
            last_word = Some(glyph);
        } else if last_word.is_none() && digit.is_none() && c.is_numeric() {
            digit = Some(glyph);
        }
        last = glyph;
        in_word = true;
    }
    let Some(first) = first else {
        return "PR".into();
    };
    let second = digit.or(last_word).unwrap_or(last);
    let upper = |s: &str| {
        s.to_uppercase()
            .graphemes(true)
            .next()
            .unwrap_or(s)
            .to_owned()
    };
    upper(first) + &upper(second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn environment_uses_desktop_name_machine_and_configuration_fallbacks() {
        let cfg = json!({"hostname":"tower","environment":{"environmentId":"local","label":"Studio","platform":{"machine":"laptop"}},"settings":{"environmentIcon":"desktop","environmentName":"  Lab  "}});
        let env = Environment::from_config(&cfg);
        assert_eq!(
            (env.id.as_str(), env.name(), env.machine.as_str()),
            ("local", "Lab", "desktop")
        );
        let env = Environment::from_config(
            &json!({"hostname":"tower","environment":cfg["environment"],"settings":{"environmentName":" "}}),
        );
        assert_eq!((env.name(), env.machine.as_str()), ("Studio", "laptop"));
        assert_eq!(
            Environment::from_config(&json!({"hostname":"tower"})).name(),
            "tower"
        );
        assert_eq!(Environment::default().name(), "This PC");
    }

    #[test]
    fn multiple_environment_sources_use_the_saved_display_name_and_skip_duplicates() {
        let mut cfg = super::super::Catalog::parse(
            &json!({"environment":{"environmentId":"local","label":"Studio"}}),
        );
        cfg.saved_names(
            br#"{"records":[
            {"environmentId":"local","label":"Self"},
            {"environmentId":"remote1","label":"  Workshop  ","httpBaseUrl":"unused"},
            {"environmentId":"invalid","label":" "}]}"#
                .as_slice(),
        );
        cfg.add_links(&json!({"links":[
            {"environmentId":"remote1","label":"tower"},
            {"environmentId":"remote2","label":"Lab"},
            {"environmentId":"local","label":"This PC"}]}));
        assert_eq!(
            cfg.linked.iter().map(|e| e.name()).collect::<Vec<_>>(),
            ["Workshop", "Lab"]
        );
        cfg.saved_names(b"invalid".as_slice());
        assert_eq!(cfg.linked.len(), 2);
        assert_eq!(cfg.environment.id, "local");
    }

    #[test]
    fn initials_use_the_desktop_word_digit_and_unicode_rules() {
        for (name, want) in [
            ("audiotrack", "AK"),
            ("River One App", "RA"),
            ("studio42-ui", "S4"),
            ("Ｗｉｄｅ９", "W9"),
            ("éclair", "ÉR"),
            ("雪山", "雪"),
            ("테스트 앱", "테"),
            ("🌲", "PR"),
            ("ßeta", "SA"),
            ("x", "XX"),
        ] {
            let ProjectIcon::Monogram(actual, _) = ProjectIcon::automatic(name) else {
                panic!()
            };
            assert_eq!(actual, want, "{name}");
        }
        assert_eq!(
            ProjectIcon::automatic("  Atlas "),
            ProjectIcon::automatic("ATLAS")
        );
        assert_eq!(
            ProjectIcon::automatic("b"),
            ProjectIcon::Monogram("BB".into(), COLORS[8].1)
        );
    }

    #[test]
    fn explicit_icons_take_precedence_over_automatic_artwork() {
        assert_eq!(
            ProjectIcon::explicit(&json!({"kind":"monogram","text":"HQ","color":"red"})),
            Some(ProjectIcon::Monogram("HQ".into(), 0xff6467))
        );
        assert_eq!(
            ProjectIcon::explicit(&json!({"kind":"lucide","name":"coffee","color":"violet"})),
            Some(ProjectIcon::Lucide("coffee".into(), 0xa684ff))
        );
        assert!(ProjectIcon::explicit(&json!({"kind":"future"})).is_none());
        assert!(ProjectIcon::explicit(&json!({"kind":"emoji","emoji":" "})).is_none());
    }
}
