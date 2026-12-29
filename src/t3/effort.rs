//! T3 options are keyed by the provider instance and model. Only a user
//! selection writes an override. Reported and default values are display hints.
use super::{Catalog, Model, array, text};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortLevel {
    pub value: Value,
    pub label: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effort {
    pub id: String,
    pub label: String,
    pub levels: Vec<EffortLevel>,
    current: Value,
    ultrathink: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortChoice {
    pub provider: String,
    pub model: String,
    pub option: String,
    pub value: Value,
}

impl Effort {
    pub(super) fn parse(model: &Value) -> Option<Self> {
        const IDS: &[&str] = &[
            "reasoningEffort",
            "effort",
            "reasoning",
            "variant",
            "reasoning_effort",
            "thinking_level",
            "thought_level",
            "thinking",
        ];
        array(&model["capabilities"]["optionDescriptors"])
            .iter()
            .find_map(|d| {
                let id = text(&d["id"]);
                if id.is_empty()
                    || d["role"] == "mode"
                    || !(IDS.contains(&id) || d["role"] == "reasoning")
                {
                    return None;
                }
                // Some Claude models list Ultrathink as a prompt keyword. T3
                // deliberately excludes those values from its selectable levels.
                let injected = array(&d["promptInjectedValues"]);
                let levels: Vec<_> = match text(&d["type"]) {
                    "select" => array(&d["options"])
                        .iter()
                        .filter(|o| !text(&o["id"]).is_empty() && !injected.contains(&o["id"]))
                        .map(|o| EffortLevel {
                            value: o["id"].clone(),
                            label: o["label"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| text(&o["id"]))
                                .into(),
                            is_default: o["isDefault"] == true,
                        })
                        .collect(),
                    "boolean" => [true, false]
                        .into_iter()
                        .map(|on| EffortLevel {
                            value: Value::Bool(on),
                            label: if on { "On" } else { "Off" }.into(),
                            is_default: false,
                        })
                        .collect(),
                    _ => return None,
                };
                (!levels.is_empty()).then(|| Self {
                    id: id.into(),
                    label: d["label"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Reasoning")
                        .into(),
                    levels,
                    current: d["currentValue"].clone(),
                    ultrathink: injected.iter().any(|v| v == "ultrathink"),
                })
            })
    }

    pub fn has_prompt_control(&self) -> bool {
        self.ultrathink
    }

    pub fn prompt_controlled(&self, prompt: &str) -> bool {
        self.ultrathink
            && prompt
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|word| word.eq_ignore_ascii_case("ultrathink"))
    }

    pub fn selected(
        &self,
        options: &Value,
        pending: Option<&EffortChoice>,
    ) -> Option<&EffortLevel> {
        let stored = if let Some(pick) = pending {
            Some(&pick.value)
        } else if let Some(items) = options.as_array() {
            items
                .iter()
                .find(|entry| entry["id"] == self.id)
                .map(|entry| &entry["value"])
        } else {
            options.get(&self.id)
        };
        let find = |value: &Value| self.levels.iter().find(|l| l.value == *value);
        stored
            .and_then(find)
            .or_else(|| find(&self.current))
            .or_else(|| self.levels.iter().find(|l| l.is_default))
    }

    pub fn choice(&self, model: &Model, level: &EffortLevel) -> EffortChoice {
        EffortChoice {
            provider: model.provider.clone(),
            model: model.slug.clone(),
            option: self.id.clone(),
            value: level.value.clone(),
        }
    }
}

impl EffortChoice {
    pub fn valid_for(&self, model: &Model) -> bool {
        self.provider == model.provider
            && self.model == model.slug
            && model.effort.as_ref().is_some_and(|effort| {
                self.option == effort.id && effort.levels.iter().any(|l| l.value == self.value)
            })
    }

    pub fn apply(&self, catalog: &Catalog, selection: &Value) -> Result<Value> {
        ensure!(
            selection["instanceId"] == self.provider
                && selection["model"] == self.model
                && catalog
                    .model(&self.provider, &self.model)
                    .is_some_and(|model| self.valid_for(model)),
            "The model or its reasoning choices changed. Choose an effort level again."
        );
        let mut next = selection.clone();
        let mut options = match &selection["options"] {
            Value::Null => Vec::new(),
            Value::Array(items) => items.clone(),
            // Older T3 projects store the same options as a dictionary.
            Value::Object(entries) => entries
                .iter()
                .map(|(id, val)| json!({"id":id,"value":val}))
                .collect(),
            _ => bail!("T3 returned unrecognized model options. Reopen the model picker."),
        };
        options.retain(|o| o["id"] != self.option);
        options.push(json!({"id":self.option,"value":self.value}));
        next["options"] = Value::Array(options);
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(descriptor: Value) -> Catalog {
        Catalog::parse(&json!({"providers":[{
            "instanceId":"primary","driver":"test",
            "models":[{"slug":"demo","capabilities":{"optionDescriptors":[
                {"type":"select","id":"serviceTier","options":[{"id":"fast","label":"Fast"}]},
                descriptor
            ]}}]
        }]}))
    }

    #[test]
    fn effort_uses_the_models_labels_order_defaults_and_current_value() {
        let c = catalog(json!({
            "id":"reasoningEffort", "type":"select", "label":"Reasoning",
            "options":[{"id":"medium","label":"Medium","isDefault":true},
                {"id":"xhigh","label":"Extra High"},{"id":"persistent","label":"Persistent"}],
            "currentValue":"xhigh"
        }));
        let effort = c.models[0].effort.as_ref().unwrap();
        assert_eq!(effort.id, "reasoningEffort");
        assert_eq!(effort.levels.len(), 3);
        assert!(effort.levels[0].is_default);
        assert_eq!(
            effort.selected(&Value::Null, None).unwrap().label,
            "Extra High"
        );
        assert_eq!(
            effort
                .selected(
                    &json!([{"id":"reasoningEffort","value":"persistent"}]),
                    None
                )
                .unwrap()
                .label,
            "Persistent"
        );
        assert_eq!(
            effort
                .selected(&json!({"reasoningEffort":"medium"}), None)
                .unwrap()
                .label,
            "Medium"
        );
    }

    #[test]
    fn excludes_prompt_only_modes_and_keeps_profile_specific_options() {
        let c = catalog(json!({"id":"effort", "type":"select", "label":"Reasoning",
            "promptInjectedValues":["ultrathink"],
            "options":[{"id":"medium","label":"Medium","isDefault":true},{"id":"max","label":"Max"},{"id":"ultrathink","label":"Ultrathink"}]}));
        let model = &c.models[0];
        let effort = model.effort.as_ref().unwrap();
        assert_eq!(effort.levels.len(), 2);
        assert!(effort.prompt_controlled("Try ULTRATHINK: here"));
        assert!(!effort.prompt_controlled("ultrathinking"));
        let pick = effort.choice(model, &effort.levels[1]);
        for options in [
            json!([{"id":"effort","value":"medium"},{"id":"fastMode","value":false}]),
            json!({"effort":"medium","fastMode":false}),
        ] {
            let base = json!({"instanceId":"primary","model":"demo","options":options});
            let result = pick.apply(&c, &base).unwrap();
            assert_eq!(
                result["options"],
                json!([{"id":"fastMode","value":false},{"id":"effort","value":"max"}])
            );
            assert_eq!(result["instanceId"], "primary");
            assert_eq!(result["model"], "demo");
        }
        let wrong = json!({"instanceId":"another","model":"demo"});
        assert!(pick.apply(&c, &wrong).is_err());
        let stale = EffortChoice {
            value: json!("ultrathink"),
            ..pick
        };
        assert!(stale.apply(&c, &model.selection).is_err());
    }

    #[test]
    fn role_based_options_booleans_and_non_reasoning_controls_are_distinct() {
        let custom = catalog(
            json!({"id":"brain_level","type":"select","role":"reasoning","label":"Thinking Level",
            "currentValue":"light","options":[{"id":"light","label":"Light"}]}),
        );
        let effort = custom.models[0].effort.as_ref().unwrap();
        assert_eq!(effort.label, "Thinking Level");
        assert_eq!(effort.selected(&Value::Null, None).unwrap().label, "Light");
        let boolean = catalog(json!({"id":"thinking","type":"boolean","currentValue":false}));
        let m = &boolean.models[0];
        let effort = m.effort.as_ref().unwrap();
        assert_eq!(effort.selected(&Value::Null, None).unwrap().label, "Off");
        let on = effort
            .choice(m, &effort.levels[0])
            .apply(&boolean, &m.selection)
            .unwrap();
        assert_eq!(on["options"][0]["value"], true);
        for d in [
            json!({"id":"fastMode","type":"boolean"}),
            json!({"id":"effort","type":"select","options":[]}),
            json!({"id":"variant","type":"select","role":"mode","options":[{"id":"other","label":"Other"}]}),
        ] {
            assert!(catalog(d).models[0].effort.is_none());
        }
    }
}
