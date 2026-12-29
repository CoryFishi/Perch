use std::collections::HashMap;
mod detail;
mod sidebar;
pub use detail::*;
#[cfg(test)]
mod integration;
mod transport;
mod worker;
pub use transport::{can_connect, desktop, home, local_port};
pub use worker::*;
mod actions;
pub use actions::*;
pub use sidebar::*;

#[derive(Default)]
pub struct Attention {
    last: Option<HashMap<String, String>>,
}

impl Attention {
    pub fn advance(&mut self, changes: &[(String, String)]) -> Vec<String> {
        let previous = self.last.replace(changes.iter().cloned().collect());
        let Some(previous) = previous else {
            return Vec::new();
        };
        changes
            .iter()
            .filter(|(id, state)| {
                let kind = state.split(':').next().unwrap_or_default();
                matches!(kind, "completed" | "failed" | "question" | "approval")
                    && previous.get(id) != Some(state)
                    && (previous.contains_key(id) || matches!(kind, "question" | "approval"))
            })
            .map(|(id, _)| id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t3_first_snapshot_is_quiet() {
        let mut baseline = Attention::default();
        let next = [
            ("one".to_string(), "running".to_string()),
            ("two".to_string(), "completed".to_string()),
        ];
        assert!(baseline.advance(&next).is_empty());
        let finished = [
            ("one".to_string(), "completed".to_string()),
            ("two".to_string(), "completed".to_string()),
        ];
        assert_eq!(baseline.advance(&finished), vec!["one"]);
        assert!(baseline.advance(&finished).is_empty());
    }
}
