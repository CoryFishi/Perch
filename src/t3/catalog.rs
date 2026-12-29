use super::{Environment, array, text};
use serde_json::{Value, json};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub driver: String,
    pub name: String,
    pub initials: String,
    pub accent: Option<u32>,
    pub available: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub provider: String,
    pub slug: String,
    pub name: String,
    pub favorite: bool,
    pub hidden: bool,
    pub selection: Value,
    pub effort: Option<super::Effort>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub environment: Environment,
    pub linked: Vec<Environment>,
    /// Machine names also come from the desktop cache. Only T3's peer
    /// registry can make one eligible to fetch live launch destinations.
    pub peers: HashSet<String>,
    pub profiles: Vec<Profile>,
    pub models: Vec<Model>,
    pub default: Value,
    pub mode: String,
    pub scratch: String,
}

fn nonempty<'a>(fields: &[&'a Value]) -> Option<&'a str> {
    fields
        .iter()
        .map(|v| text(v).trim())
        .find(|s| !s.is_empty())
}

fn words(label: &str) -> Vec<String> {
    let mut parts = label
        .nfc()
        .collect::<String>()
        .split(|c: char| {
            c.is_whitespace() || (c.is_ascii_punctuation() && c != '\'') || "·–—".contains(c)
        })
        .map(|w| w.trim_matches(['\'', '’']))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if parts.len() == 1 {
        let word = parts.pop().unwrap();
        let mut last_lower = false;
        let mut start = 0;
        for (index, c) in word.char_indices() {
            if last_lower && c.is_uppercase() {
                parts.push(word[start..index].into());
                start = index;
            }
            last_lower = c.is_lowercase();
        }
        parts.push(word[start..].into());
    }
    parts
}

fn initials(parts: &[String]) -> String {
    let first = |s: &String| s.graphemes(true).next().unwrap_or("").to_uppercase();
    match parts {
        [] => String::new(),
        [word] => word
            .graphemes(true)
            .take(2)
            .collect::<String>()
            .to_uppercase(),
        [a, b, ..] => first(a) + &first(b),
    }
}

fn distinguish_badges(profiles: &mut [Profile]) {
    // Same-driver siblings may share a prefix, e.g. "Claude Code (Alpha)"
    // and "Claude Code (Beta)". Use the first distinct words for their tabs.
    let labels: Vec<_> = profiles.iter().map(|p| words(&p.name)).collect();
    let base: Vec<_> = labels.iter().map(|w| initials(w)).collect();
    let mut taken: HashSet<_> = profiles
        .iter()
        .zip(&base)
        .map(|(p, badge)| (p.driver.clone(), badge.clone()))
        .collect();
    for i in 0..profiles.len() {
        let driver = &profiles[i].driver;
        let siblings: Vec<_> = (0..profiles.len())
            .filter(|&j| profiles[j].driver == *driver && base[i] == base[j] && i != j)
            .collect();
        if siblings.is_empty() {
            continue;
        }
        let unique = labels[i]
            .iter()
            .enumerate()
            .take_while(|(k, word)| {
                siblings.iter().all(|&j| {
                    labels[j]
                        .get(*k)
                        .is_some_and(|other| other.eq_ignore_ascii_case(word))
                })
            })
            .count();
        let badge = initials(&labels[i][unique..]);
        if !badge.is_empty() && taken.insert((driver.clone(), badge.clone())) {
            profiles[i].initials = badge;
        }
    }
}

impl Profile {
    fn parse(p: &Value, settings: &Value) -> Self {
        let id = text(&p["instanceId"]);
        let saved = &settings["providerInstances"][id];
        let driver = nonempty(&[&p["driver"], &saved["driver"]]).unwrap_or(id);
        let name = nonempty(&[&p["displayName"], &saved["displayName"]])
            .map(str::to_owned)
            .unwrap_or_else(|| {
                words(id)
                    .iter()
                    .map(|s| {
                        let mut chars = s.chars();
                        chars.next().map_or_else(String::new, |c| {
                            c.to_uppercase().to_string() + chars.as_str()
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            });
        let accent = nonempty(&[&p["accentColor"], &saved["accentColor"]])
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|s| u32::from_str_radix(s, 16).ok());
        Self {
            id: id.into(),
            driver: driver.into(),
            initials: initials(&words(&name)),
            name,
            accent,
            available: p["installed"] != false && p["availability"] != "unavailable",
        }
    }
}

impl Catalog {
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn model(&self, provider: &str, slug: &str) -> Option<&Model> {
        self.models
            .iter()
            .find(|m| m.provider == provider && m.slug == slug)
    }

    pub fn parse(v: &Value) -> Self {
        let settings = &v["settings"];
        let mut default = settings["defaultModelSelection"].clone();
        let mut models = vec![];
        let mut profiles = vec![];
        let mut drivers = Vec::new();
        for p in array(&v["providers"]) {
            let id = text(&p["instanceId"]);
            if id.is_empty() || p["enabled"] == false {
                continue;
            }
            let profile = Profile::parse(p, settings);
            if !drivers.contains(&profile.driver) {
                drivers.push(profile.driver.clone());
            }
            if profile.available {
                let prefs = &settings["providerModelPreferences"][id];
                let start = models.len();
                for m in array(&p["models"]) {
                    let slug = text(&m["slug"]);
                    if slug.is_empty() || m["isUnavailable"] == true {
                        continue;
                    }
                    let selection = if default["instanceId"] == id && default["model"] == slug {
                        default.clone()
                    } else {
                        json!({"instanceId":id,"model":slug})
                    };
                    if m["isDefault"] == true && default["model"].is_null() {
                        default = selection.clone()
                    }
                    models.push(Model {
                        provider: id.into(),
                        slug: slug.into(),
                        name: nonempty(&[&m["name"]]).unwrap_or(slug).into(),
                        favorite: array(&settings["favorites"])
                            .iter()
                            .any(|f| f["provider"] == id && f["model"] == slug),
                        hidden: array(&prefs["hiddenModels"]).iter().any(|h| h == slug),
                        selection,
                        effort: super::Effort::parse(m),
                    });
                }
                let order = array(&prefs["modelOrder"]);
                if !order.is_empty() {
                    models[start..].sort_by_key(|m| {
                        order
                            .iter()
                            .position(|s| s == &m.slug)
                            .unwrap_or(usize::MAX)
                    });
                }
            }
            profiles.push(profile);
        }
        // Match T3's driver order, with its built-in account before custom accounts.
        profiles.sort_by_key(|p| {
            (
                drivers.iter().position(|d| d == &p.driver),
                p.id != p.driver,
            )
        });
        distinguish_badges(&mut profiles);
        models.sort_by_key(|m| profiles.iter().position(|p| p.id == m.provider));
        if default["model"].is_null()
            && let Some(m) = models.iter().find(|m| !m.hidden)
        {
            default = m.selection.clone()
        }
        Self {
            environment: Environment::from_config(v),
            linked: Vec::new(),
            peers: HashSet::new(),
            profiles,
            models,
            default,
            mode: text(&settings["defaultRuntimeMode"]).into(),
            scratch: text(&v["scratchWorkspaceRoot"]).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_use_words_and_distinguish_siblings() {
        for (name, expected) in [
            ("Codex", "CO"),
            ("Claude (Team)", "CT"),
            ("OtherModel", "OM"),
            ("Personal's agent", "PA"),
            ("👩‍💻 Dev", "👩‍💻D"),
            ("  ", ""),
        ] {
            assert_eq!(initials(&words(name)), expected);
        }
        let c = Catalog::parse(&json!({"providers":[
            {"instanceId":"one","driver":"claudeAgent","displayName":"Claude Code (Alpha)","accentColor":"#123"},
            {"instanceId":"two","driver":"claudeAgent","displayName":"Claude Code (Beta)"}
        ]}));
        assert_eq!(c.profiles[0].initials, "AL");
        assert_eq!(c.profiles[1].initials, "BE");
        assert_eq!(c.profiles[0].accent, None);
    }
}
