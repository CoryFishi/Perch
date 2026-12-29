use super::*;

/// Browsing a machine and addressing a draft are independent. Async replies
/// populate a directory, never select a destination or move editor content.
#[derive(Default)]
pub struct RemoteState {
    pub live: HashMap<String, Arc<t3::RemoteWorkspace>>,
    pub loading: HashSet<String>,
    pub errors: HashMap<String, String>,
    pub started: HashMap<String, Arc<t3::RemoteStarted>>,
}

impl App {
    pub(super) fn load_machine(&mut self, id: &str) {
        if !self.online
            || !self.catalog.peers.contains(id)
            || self.waiting
            || self.demo && self.t3.is_none()
            || !self.machines.loading.insert(id.into())
        {
            return;
        }
        self.machines.errors.remove(id);
        self.dispatch(t3::Action::LoadRemote(
            self.catalog.environment.id.clone(),
            id.into(),
        ));
    }

    pub(super) fn receive_machine(
        &mut self,
        host: String,
        id: String,
        response: Result<Arc<t3::RemoteWorkspace>, String>,
    ) {
        if self.catalog.environment.id != host {
            return;
        }
        self.machines.loading.remove(&id);
        if !self.online || !self.catalog.peers.contains(&id) {
            return;
        }
        match response {
            Ok(live) if live.host == host && live.catalog.environment.id == id => {
                self.machines.errors.remove(&id);
                self.machines.live.insert(id, live);
            }
            Ok(_) => {
                self.machines
                    .errors
                    .insert(id, "The machine changed. Refresh Environments.".into());
            }
            Err(error) => {
                self.machines.errors.insert(id, error);
            }
        }
    }

    pub fn remote_ready(&self, id: &str) -> Option<&t3::RemoteWorkspace> {
        let state = &self.machines;
        state.live.get(id).map(Arc::as_ref).filter(|live| {
            self.online
                && !state.loading.contains(id)
                && !state.errors.contains_key(id)
                && self.catalog.peers.contains(id)
                && live.host == self.catalog.environment.id
                && live.catalog.environment.id == id
        })
    }

    pub fn remote_draft(&self) -> bool {
        self.panel == Panel::Scratch && self.launch.remote.is_some()
    }

    pub fn model_catalog(&self) -> &t3::Catalog {
        if !self.remote_draft() {
            return &self.catalog;
        }
        // Retain the name and profile on disconnect, but never substitute this
        // computer's profiles when a remote draft cannot be resolved.
        static MISSING: std::sync::LazyLock<t3::Catalog> =
            std::sync::LazyLock::new(Default::default);
        self.machines
            .live
            .get(&self.launch.environment)
            .map_or(&MISSING, |live| &live.catalog)
    }

    pub fn draft_project(&self, id: &str) -> Option<&t3::Project> {
        if self.remote_draft() {
            self.machines
                .live
                .get(&self.launch.environment)?
                .projects
                .iter()
                .find(|p| p.id == id)
        } else {
            self.list.project(id)
        }
    }

    pub fn can_send_remote(&self) -> bool {
        self.launch.remote.as_ref().is_some_and(|origin| {
            origin.host == self.catalog.environment.id
                && self.launch.environment != origin.host
                && self
                    .remote_ready(&self.launch.environment)
                    .is_some_and(|live| {
                        self.launch
                            .project
                            .as_ref()
                            .is_none_or(|id| live.projects.iter().any(|p| p.id == *id))
                    })
        })
    }
}
