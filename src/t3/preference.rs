//! A remembered model is a lookup key, never a stored launch request.
use super::{Catalog, EffortChoice, Launch, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPreference {
    environment: String,
    provider: String,
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning: Option<Reasoning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Reasoning {
    id: String,
    value: Value,
}

impl ModelPreference {
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Only record identifiers and an advertised reasoning value. In particular,
    /// prompt keywords, permissions and unrelated provider options stay out.
    pub fn capture(catalog: &Catalog, selection: &Value) -> Option<Self> {
        let model = catalog.model(text(&selection["instanceId"]), text(&selection["model"]))?;
        if model.hidden || catalog.environment.id.is_empty() {
            return None;
        }
        let reasoning = model.effort.as_ref().and_then(|control| {
            let level = control.selected(&selection["options"], None)?;
            Some(Reasoning {
                id: control.id.clone(),
                value: level.value.clone(),
            })
        });
        Some(Self {
            environment: catalog.environment.id.clone(),
            provider: model.provider.clone(),
            model: model.slug.clone(),
            reasoning,
        })
    }

    pub(super) fn resolve<'a>(
        &self,
        catalog: &'a Catalog,
        project: Option<&'a Value>,
    ) -> Option<(&'a Value, Option<EffortChoice>)> {
        if self.environment.is_empty() || self.environment != catalog.environment.id {
            return None;
        }
        let model = catalog
            .model(&self.provider, &self.model)
            .filter(|m| !m.hidden)?;
        let base = project
            .filter(|p| p["instanceId"] == model.provider && p["model"] == model.slug)
            .unwrap_or(&model.selection);
        let effort = self.reasoning.as_ref().and_then(|saved| {
            let control = model.effort.as_ref().filter(|c| c.id == saved.id)?;
            let level = control.levels.iter().find(|l| l.value == saved.value)?;
            Some(control.choice(model, level))
        });
        Some((base, effort))
    }
}

impl Launch {
    /// Pin a fresh draft to the resolved account. An offline Scratch can be
    /// submitted before T3 starts, so leave that lookup to the connected worker.
    pub fn restore_model(&mut self, catalog: &Catalog, saved: Option<&ModelPreference>) {
        self.deferred_model = None;
        self.effort = None;
        let Some(saved) = saved else { return };
        if catalog.environment.id.is_empty() {
            self.deferred_model = Some(Box::new(saved.clone()));
        } else if let Some((base, pick)) = saved.resolve(catalog, self.selection.as_ref()) {
            if self.environment.is_empty() {
                self.environment.clone_from(&catalog.environment.id);
            }
            self.selection = Some(base.clone());
            self.effort = pick;
        }
    }
}
