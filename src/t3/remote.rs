//! Remote launches go to the *local* T3 server over its MCP endpoint.
//! T3 owns the peer credentials and routing. Desktop cache names are never
//! addresses and a missing peer must never turn into a local launch.
use super::{
    Catalog, Environment, Launch, ModelPreference, PermissionMode, Project, array, text,
    transport::{local_port, remote_session, valid_id, valid_thread_id},
    uid,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};

const PROTOCOL: &str = "2025-06-18";
const CHANGED: &str = "The T3 connection changed. Refresh Environments.";
const UNAVAILABLE: &str = "Cannot reach this machine. Check its T3 link and try again.";
const UNLINKED: &str = "Link this machine in T3 with permission to start threads.";
const UNKNOWN: &str = "Launch unconfirmed. Check T3 before changing your draft or retrying.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteOrigin {
    pub host: String,
    request: String,
    // Nightly deduplicates clientRequestId only within the issuing session.
    // The editor, parked draft and worker share this guard, never the token.
    session: Arc<std::sync::OnceLock<uuid::Uuid>>,
}
impl RemoteOrigin {
    pub fn new(host: &str) -> Self {
        Self {
            host: host.into(),
            request: uid(),
            session: Default::default(),
        }
    }
    pub fn submitted(&self) -> bool {
        self.session.get().is_some()
    }

    fn bind(&self, session: uuid::Uuid) -> Result<()> {
        ensure!(*self.session.get_or_init(|| session) == session, UNKNOWN);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteWorkspace {
    pub host: String,
    pub catalog: Catalog,
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteStarted {
    pub host: String,
    pub environment: String,
    pub thread: String,
    pub title: String,
    pub project: Option<String>,
    pub preference: Option<ModelPreference>,
}

struct Job {
    host: String,
    target: Environment,
    launch: Option<Launch>,
}

#[derive(Default)]
pub(super) struct Queue(Option<Sender<Job>>);
impl Queue {
    /// A slow peer must not delay local approvals or sidebar updates. Serialize
    /// discovery and launch separately and reuse one short-lived session.
    pub(super) fn submit(
        &mut self,
        base: &Path,
        events: &Sender<super::Event>,
        config: &Catalog,
        host: &str,
        id: &str,
        launch: Option<&Launch>,
    ) -> Result<(), &'static str> {
        if config.environment.id != host || host == id || !config.peers.contains(id) {
            return Err(UNLINKED);
        }
        if launch.is_some_and(|l| !l.files.is_empty()) {
            return Err("Perch can’t send attachments to another machine.");
        }
        let peer = config.linked.iter().find(|e| e.id == id).ok_or(UNLINKED)?;
        let target = Environment {
            id: id.into(),
            label: peer.label.clone(),
            machine: peer.machine.clone(),
            projects: vec![],
        };
        if self.0.is_none() {
            let (tx, rx) = mpsc::channel::<Job>();
            let base = base.to_path_buf();
            let events = events.clone();
            std::thread::Builder::new()
                .name("Perch remote threads".into())
                .spawn(move || {
                    let mut client: Option<Client> = None;
                    while let Ok(job) = rx.recv() {
                        let event = job.run(&base, &mut client);
                        if matches!(
                            &event,
                            super::Event::Failed(_) | super::Event::RemoteProjects(_, _, Err(_))
                        ) {
                            client = None;
                        }
                        if events.send(event).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| CHANGED)?;
            self.0 = Some(tx);
        }
        self.0
            .as_ref()
            .unwrap()
            .send(Job {
                host: host.into(),
                target,
                launch: launch.cloned(),
            })
            .map_err(|_| CHANGED)
    }
}

impl Job {
    fn run(self, base: &Path, slot: &mut Option<Client>) -> super::Event {
        use super::{Event, Outcome};
        if slot.as_ref().is_some_and(|c| {
            c.started.elapsed() >= Duration::from_secs(540) || local_port(base).ok() != Some(c.port)
        }) {
            *slot = None;
        }
        let connection = match slot {
            Some(c) => Ok(c),
            None => Client::connect(base).map(|client| slot.insert(client)),
        };
        match self.launch {
            Some(req) => match connection.and_then(|c| c.start(&self.target, &req)) {
                Ok(created) => Event::Complete(Outcome::RemoteStarted(Arc::new(created))),
                Err(e) => Event::Failed(e.to_string()),
            },
            None => {
                let result = connection
                    .and_then(|c| c.load(&self.host, &self.target))
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                Event::RemoteProjects(self.host, self.target.id, result)
            }
        }
    }
}

pub(super) struct Client {
    http: ureq::Agent,
    url: String,
    bearer: String,
    session: String,
    generation: uuid::Uuid,
    serial: u64,
    port: u16,
    started: Instant,
}

impl Client {
    pub(super) fn connect(base: &Path) -> Result<Self> {
        let port = local_port(base)?;
        let mut c = Self {
            http: ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .into(),
            url: format!("http://127.0.0.1:{port}/mcp"),
            bearer: remote_session(base)?,
            session: String::new(),
            generation: uuid::Uuid::new_v4(),
            serial: 0,
            port,
            started: Instant::now(),
        };
        let init = c.post(
            "initialize",
            json!({"protocolVersion": PROTOCOL,
            "capabilities":{}, "clientInfo":{"name":"Perch","version":env!("CARGO_PKG_VERSION")}}),
        )?;
        ensure!(
            init["protocolVersion"] == PROTOCOL && !c.session.is_empty(),
            CHANGED
        );
        c.post("notifications/initialized", json!({}))?;
        Ok(c)
    }

    fn post(&mut self, method: &str, params: Value) -> Result<Value> {
        let notify = method == "notifications/initialized";
        let mut body = json!({"jsonrpc":"2.0","method":method,"params":params});
        if !notify {
            self.serial += 1;
            body["id"] = json!(self.serial);
        }
        let mut req = self
            .http
            .post(&self.url)
            .header("Authorization", &self.bearer)
            .header("Accept", "application/json, text/event-stream");
        if !self.session.is_empty() {
            req = req
                .header("Mcp-Session-Id", &self.session)
                .header("MCP-Protocol-Version", PROTOCOL);
        }
        let mut response = req.send_json(body).map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403 | 404) => anyhow::anyhow!(CHANGED),
            _ => anyhow::anyhow!(UNAVAILABLE),
        })?;
        if notify {
            ensure!(response.status().is_success(), CHANGED);
            return Ok(Value::Null);
        }
        ensure!(response.status() == 200, CHANGED);
        if method == "initialize" {
            self.session = response
                .headers()
                .get("mcp-session-id")
                .and_then(|h| h.to_str().ok())
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .context(CHANGED)?
                .into();
        }
        let mut value: Value = response
            .body_mut()
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_json()
            .map_err(|_| anyhow::anyhow!(CHANGED))?;
        ensure!(
            value["jsonrpc"] == "2.0"
                && value["id"] == self.serial
                && value.get("error").is_none()
                && value["result"].is_object(),
            CHANGED
        );
        Ok(value["result"].take())
    }

    fn tool(&mut self, name: &str, args: Value) -> Result<Value> {
        let mut response = self.post("tools/call", json!({"name":name, "arguments":args}))?;
        if response["isError"] == true {
            bail!(UNAVAILABLE);
        }
        ensure!(response["structuredContent"].is_object(), CHANGED);
        Ok(response["structuredContent"].take())
    }

    fn check_link(&mut self, host: &str, id: &str) -> Result<()> {
        ensure!(valid_id(host) && valid_id(id) && host != id, CHANGED);
        let links = self.tool("t3_environment_links", json!({}))?;
        ensure!(links["environmentId"] == host, CHANGED);
        let link = array(&links["links"])
            .iter()
            .find(|l| l["environmentId"] == id)
            .context(UNLINKED)?;
        ensure!(
            matches!(
                text(&link["access"]),
                "approval-required" | "auto-accept-edits" | "auto" | "full-access"
            ),
            UNLINKED
        );
        ensure!(
            link["status"] != "expired",
            "This link expired. Link the machine again in T3, then refresh."
        );
        ensure!(link["status"] == "reachable", UNAVAILABLE);
        let identity = self.tool("t3_environment_read", json!({"environmentId":id}))?;
        ensure!(identity["environmentId"] == id, CHANGED);
        Ok(())
    }

    fn projects(&mut self, id: &str) -> Result<Vec<Project>> {
        let mut result = vec![];
        let mut cursor = 0;
        loop {
            let page = self.tool(
                "t3_project_list",
                json!({"environmentId":id, "cursor":cursor, "limit":100}),
            )?;
            ensure!(page["projects"].is_array(), CHANGED);
            for row in array(&page["projects"]) {
                if !row["deletedAt"].is_null() || !row["archivedAt"].is_null() {
                    continue;
                }
                let mut p = Project::parse(row);
                if !p.scratch && valid_id(&p.id) && !p.title.trim().is_empty() {
                    // A remote root is never a local favicon source.
                    p.favicon = None;
                    result.push(p);
                }
            }
            if page["nextCursor"].is_null() {
                break;
            }
            cursor = page["nextCursor"]
                .as_u64()
                .filter(|n| *n > cursor && *n <= 10000)
                .context(CHANGED)?;
        }
        Ok(result)
    }

    pub(super) fn load(&mut self, host: &str, target: &Environment) -> Result<RemoteWorkspace> {
        self.check_link(host, &target.id)?;
        let projects = self.projects(&target.id)?;
        let caps = self.tool(
            "orchestrator_capabilities",
            json!({"environmentId":target.id}),
        )?;
        Ok(RemoteWorkspace {
            host: host.into(),
            projects,
            catalog: catalog(target, &caps),
        })
    }

    pub(super) fn start(&mut self, target: &Environment, req: &Launch) -> Result<RemoteStarted> {
        let origin = req.remote.as_ref().context(CHANGED)?;
        ensure!(
            req.environment == target.id && req.mode == PermissionMode::ApprovalRequired,
            CHANGED
        );
        ensure!(
            !req.text.trim().is_empty() && req.text.encode_utf16().count() <= 120000,
            "Enter a prompt up to 120,000 characters."
        );
        let live = self.load(&origin.host, target)?;
        let mut args = json!({"environmentId":target.id,"clientRequestId":origin.request,
            "title":req.title(), "generateTitle":true, "message":req.text,
            "interactionMode":"default", "runtimeMode":req.mode});
        if let Some(project) = &req.project {
            ensure!(
                live.projects.iter().any(|p| &p.id == project),
                "This project is no longer available. Choose a project again."
            );
            args["projectId"] = json!(project);
            args["workspaceStrategy"] = req.workspace();
        } else {
            args["scratch"] = json!(true);
        }
        let selection = req.model_selection(&live.catalog)?;
        if !selection.is_null() {
            let model = live
                .catalog
                .model(text(&selection["instanceId"]), text(&selection["model"]))
                .context("The provider or model changed. Choose a model again.")?;
            let mut choice = model.selection.clone();
            if let Some(pick) = &req.effort {
                choice["options"] = json!({&pick.option:&pick.value});
            }
            args["modelSelection"] = choice;
        }
        origin.bind(self.generation)?;
        let result = self.tool("t3_thread_launch", args).context(UNKNOWN)?;
        let thread = confirmed_thread(&result, &target.id, req.project.as_deref())?;
        Ok(RemoteStarted {
            host: origin.host.clone(),
            environment: target.id.clone(),
            thread: thread.into(),
            title: req.title(),
            project: req.project.clone(),
            preference: ModelPreference::capture(&live.catalog, &selection),
        })
    }
}

// The current Nightly returns the destination in a Markdown link. Treat it
// only as a receipt, never as a URL to open or an argument to a shell.
fn confirmed_thread<'a>(
    result: &'a Value,
    machine: &str,
    project: Option<&str>,
) -> Result<&'a str> {
    let thread = text(&result["threadId"]);
    ensure!(
        valid_thread_id(thread)
            && valid_id(machine)
            && project.is_none_or(|p| result["projectId"] == p),
        UNKNOWN
    );
    let link = text(&result["link"]);
    let expected = format!("](t3-thread://v2/{machine}/{thread})");
    ensure!(
        (link.is_empty() || link.ends_with(&expected))
            && (result["environmentId"] == machine
                || (result["environmentId"].is_null() && !link.is_empty())),
        UNKNOWN
    );
    Ok(thread)
}

fn catalog(env: &Environment, caps: &Value) -> Catalog {
    let mut providers = vec![];
    let mut favorites = vec![];
    for provider in array(&caps["providers"]) {
        let id = text(&provider["providerInstanceId"]);
        let modes = array(&provider["runtimeModes"]);
        if id.is_empty()
            || provider["canRunChildTask"] != true
            || !modes.is_empty() && !modes.iter().any(|m| m == "approval-required")
        {
            continue;
        }
        let mut models = vec![];
        for model in array(&provider["models"]) {
            let slug = text(&model["id"]);
            if slug.is_empty() {
                continue;
            }
            let mut descriptors = vec![];
            for option in array(&model["options"]) {
                let values = array(&option["values"]);
                let kind = if values.contains(&json!(true)) && values.contains(&json!(false)) {
                    "boolean"
                } else {
                    "select"
                };
                let choices: Vec<_> = values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|v| {
                        let label = if v == "xhigh" {
                            "Extra High".to_string()
                        } else {
                            let mut letters = v.chars();
                            letters.next().map_or_else(String::new, |first| {
                                first.to_uppercase().to_string() + letters.as_str()
                            })
                        };
                        json!({"id":v,"label":label,"isDefault":option["default"]==v})
                    })
                    .collect();
                descriptors.push(json!({"id":option["id"],"type":kind,"options":choices}));
            }
            models.push(json!({"slug":slug,"name":model["label"],"capabilities":{"optionDescriptors":descriptors}}));
            if model["favorite"] == true {
                favorites.push(json!({"provider":id,"model":slug}));
            }
        }
        providers.push(json!({"instanceId":id,"driver":provider["driverKind"],
            "displayName":provider["displayName"],"models":models}));
    }
    let mut cat =
        Catalog::parse(&json!({"providers":providers,"settings":{"favorites":favorites}}));
    cat.environment = Environment {
        projects: vec![],
        ..env.clone()
    };
    // The peer decides its own defaults when no model was explicitly selected.
    cat.default = Value::Null;
    cat.mode = "approval-required".into();
    cat
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receipt_requires_the_exact_environment_thread_and_project() {
        let id = format!("mcp:launch:{}", "af".repeat(32));
        let mut receipt = json!({"link":format!("[fixture](t3-thread://v2/away/{id})"),"threadId":id,"projectId":"project"});
        assert_eq!(
            confirmed_thread(&receipt, "away", Some("project")).unwrap(),
            id
        );
        assert!(confirmed_thread(&receipt, "local", Some("project")).is_err());
        assert!(confirmed_thread(&receipt, "away", Some("different")).is_err());
        receipt["environmentId"] = json!("local");
        assert!(confirmed_thread(&receipt, "away", None).is_err());
        receipt["link"] = json!("https://example.invalid/");
        assert!(confirmed_thread(&receipt, "local", None).is_err());
        for bad in ["mcp:launch:../other", "x/y", "t%2Fz", "a?prompt=b"] {
            assert!(!valid_thread_id(bad));
        }
    }

    #[test]
    fn remote_catalog_keeps_runnable_accounts_and_boolean_or_select_reasoning() {
        let caps = json!({"providers":[
            {"providerInstanceId":"unavailable","canRunChildTask":false,"models":[{"id":"preview"}]},
            {"providerInstanceId":"unsafe","canRunChildTask":true,"runtimeModes":["full-access"],"models":[{"id":"preview"}]},
            {"providerInstanceId":"work","canRunChildTask":true,"displayName":"My work account","driverKind":"codex",
                "models":[{"id":"standard","label":"Standard","favorite":true,
                    "options":[{"id":"reasoningEffort","values":["low","xhigh"],"default":"low"}]},
                    {"id":"extra","options":[{"id":"thinking","values":[true,false]}]}]}]});
        let catalog = catalog(
            &Environment {
                id: "away".into(),
                ..Default::default()
            },
            &caps,
        );
        assert!(catalog.default.is_null());
        assert_eq!(catalog.profiles.len(), 1);
        assert_eq!(catalog.profiles[0].name, "My work account");
        let model = catalog.model("work", "standard").unwrap();
        assert!(model.favorite);
        let effort = model.effort.as_ref().unwrap();
        assert_eq!(effort.levels[1].label, "Extra High");
        assert!(effort.levels[0].is_default);
        assert_eq!(
            catalog
                .model("work", "extra")
                .unwrap()
                .effort
                .as_ref()
                .unwrap()
                .levels[1]
                .value,
            false
        );
    }
}
