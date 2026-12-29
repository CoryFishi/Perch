use super::*;
use serde_json::Value;

impl App {
    pub fn selection(&self) -> &Value {
        self.launch
            .selection
            .as_ref()
            .unwrap_or(&self.model_catalog().default)
    }

    pub(super) fn selected_scope(&self) -> ModelScope {
        self.model_catalog()
            .profile(t3::text(&self.selection()["instanceId"]))
            .map_or(ModelScope::All, |p| ModelScope::Profile(p.id.clone()))
    }

    pub fn visible_models(&self) -> Vec<(&t3::Profile, &t3::Model)> {
        let query = self.filter.trim().to_lowercase();
        self.model_catalog()
            .models
            .iter()
            .filter(|m| !m.hidden)
            .filter_map(|model| {
                let profile = self.model_catalog().profile(&model.provider)?;
                let visible = if query.is_empty() {
                    match &self.model_scope {
                        ModelScope::All => true,
                        ModelScope::Favorites => model.favorite,
                        ModelScope::Profile(id) => *id == model.provider,
                    }
                } else {
                    // Search every profile. A model slug alone need not be unique.
                    let terms = format!(
                        "{} {} {} {} {}",
                        profile.name, profile.initials, profile.driver, model.name, model.slug
                    )
                    .to_lowercase();
                    query.split_whitespace().all(|term| terms.contains(term))
                };
                visible.then_some((profile, model))
            })
            .collect()
    }

    pub fn selected_model_visible(&self) -> bool {
        let current = self.selection();
        self.visible_models().iter().any(|(profile, model)| {
            current["instanceId"] == profile.id && current["model"] == model.slug
        })
    }

    pub(super) fn select_model(&mut self, key: Option<(String, String)>) -> bool {
        let reset = key.is_none();
        self.launch.selection = if let Some((provider, slug)) = key {
            let Some(model) = self
                .model_catalog()
                .model(&provider, &slug)
                .filter(|m| !m.hidden)
            else {
                self.error = "That model is no longer available. Choose another model.".into();
                return false;
            };
            let current = self.selection();
            // Selecting the project's existing model should keep its reasoning
            // and service options. A different account gets its own selection.
            Some(
                if current["instanceId"] == provider && current["model"] == slug {
                    current.clone()
                } else {
                    model.selection.clone()
                },
            )
        } else {
            None
        };
        if reset
            || self.launch.effort.as_ref().is_some_and(|pick| {
                self.selection()["instanceId"] != pick.provider
                    || self.selection()["model"] != pick.model
                    || !self
                        .model_catalog()
                        .model(&pick.provider, &pick.model)
                        .is_some_and(|m| pick.valid_for(m))
            })
        {
            self.launch.effort = None;
        }
        self.launch.deferred_model = None;
        self.explicit_model = true;
        if self.launch.environment.is_empty() {
            self.launch
                .environment
                .clone_from(&self.catalog.environment.id);
        }
        self.error.clear();
        true
    }
}

pub struct EffortState<'a> {
    pub model: &'a t3::Model,
    pub control: &'a t3::Effort,
    pub level: Option<&'a t3::EffortLevel>,
    pub locked: bool,
}

#[cfg(test)]
impl EffortState<'_> {
    pub fn label(&self) -> &str {
        if self.locked {
            "Ultrathink"
        } else {
            self.level.map_or("Default", |l| l.label.as_str())
        }
    }
}

impl App {
    pub fn effort_state(&self) -> Option<EffortState<'_>> {
        let (model, options, pending) = match self.panel {
            Panel::Scratch => {
                let selection = self.selection();
                let model = self.model_catalog().model(
                    t3::text(&selection["instanceId"]),
                    t3::text(&selection["model"]),
                )?;
                (model, &selection["options"], self.launch.effort.as_ref())
            }
            Panel::Thread if self.tab == Tab::Chat && self.editable() => {
                let thread = self.row()?;
                (
                    self.model_catalog()
                        .model(&thread.provider, &thread.model)?,
                    &thread.model_options,
                    self.reply_efforts.get(&thread.id),
                )
            }
            _ => return None,
        };
        let control = model.effort.as_ref()?;
        let locked = control.has_prompt_control() && control.prompt_controlled(&self.editor.text());
        let level = control.selected(options, pending.filter(|p| p.valid_for(model)));
        Some(EffortState {
            model,
            control,
            level,
            locked,
        })
    }

    pub(super) fn select_effort(&mut self, pick: t3::EffortChoice) -> bool {
        if self.picker != Some(Picker::Model)
            || (self.panel == Panel::Scratch && !self.selected_model_visible())
        {
            return false;
        }
        if !self
            .effort_state()
            .is_some_and(|state| !state.locked && pick.valid_for(state.model))
        {
            self.error = "The reasoning options changed. Check the model and try again.".into();
            return false;
        }
        if self.panel == Panel::Thread {
            self.reply_efforts.insert(self.current.clone(), pick);
        } else {
            // Pin the exact instance and model when overriding a dynamic T3 default.
            if self.launch.selection.is_none() {
                self.launch.selection = Some(self.model_catalog().default.clone());
            }
            if self.launch.environment.is_empty() {
                self.launch
                    .environment
                    .clone_from(&self.catalog.environment.id);
            }
            self.launch.effort = Some(pick);
            self.explicit_model = true;
        }
        self.error.clear();
        true
    }
}
