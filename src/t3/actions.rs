use super::{
    Attachment, Attachments, Catalog, EffortChoice, ModelPreference, Prompt, Request, Response,
    Sidebar, Thread, array, text, transport::Link,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

/// Perch chooses a mode only for new threads. Existing turns keep T3's policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    ApprovalRequired,
    AutoAcceptEdits,
    #[default]
    Auto,
    FullAccess,
}

impl PermissionMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::ApprovalRequired => "Ask first",
            Self::AutoAcceptEdits => "Accept edits",
            Self::Auto => "Auto",
            Self::FullAccess => "Full access",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Launch {
    pub text: String,
    pub files: Attachments,
    pub environment: String,
    pub remote: Option<super::RemoteOrigin>,
    pub project: Option<String>,
    pub selection: Option<Value>,
    pub effort: Option<EffortChoice>,
    pub worktree: bool,
    pub base_ref: String,
    pub deferred_model: Option<Box<ModelPreference>>,
    pub mode: PermissionMode,
}
impl Launch {
    pub(super) fn title(&self) -> String {
        if self.text.trim().is_empty() {
            return self.files.first().map_or("", |f| &f.name).into();
        }
        self.text
            .split_whitespace()
            .take(15)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(100)
            .collect()
    }

    pub(super) fn workspace(&self) -> Value {
        if self.project.is_some() && self.worktree {
            let base = self.base_ref.trim();
            json!({"type":"worktree","baseRef":if base.is_empty(){"HEAD"}else{base}})
        } else {
            json!({"type":"root"})
        }
    }

    pub fn model_selection(&self, catalog: &Catalog) -> Result<Value> {
        let deferred = self
            .deferred_model
            .as_ref()
            .map(|saved| {
                saved.resolve(catalog, self.selection.as_ref()).context(
                    "The last model is unavailable. Check the model picker before sending again.",
                )
            })
            .transpose()?;
        let (base, effort) = match &deferred {
            Some((model, choice)) => (*model, choice.as_ref()),
            None => (
                self.selection.as_ref().unwrap_or(&catalog.default),
                self.effort.as_ref(),
            ),
        };
        match effort {
            Some(pick) => pick.apply(catalog, base),
            None => Ok(base.clone()),
        }
    }

    pub fn check_environment(&self, catalog: &Catalog) -> Result<()> {
        ensure!(
            self.environment.is_empty() || self.environment == catalog.environment.id,
            "The T3 environment changed. Choose a project or Scratch again."
        );
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    Send,
    Steer(String),
    Queue(String),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Organize {
    Pin,
    Unpin,
    Snooze(i64),
    Wake,
    Settle,
    Reopen,
    Stop(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Start(Launch),
    Message(String, Delivery, Prompt, Option<EffortChoice>),
    Manage(String, Organize),
    Reply(Box<Request>, Response),
    Diff(String, u64),
    Open(String),
    Hide,
    Desktop(String),
    DesktopEnvironment(String, Option<String>),
    DesktopStarted(std::sync::Arc<super::RemoteStarted>),
    LoadRemote(String, String),
    Reconnect,
    RefreshProjects,
    RefreshModels,
    RefreshEnvironments,
    PrepareVoice,
    Transcribe(u64, std::sync::Arc<Vec<u8>>),
    Interpret(u64, String),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Started(String, Option<ModelPreference>),
    RemoteStarted(std::sync::Arc<super::RemoteStarted>),
    Sent(String, Option<ModelPreference>),
    Changed(String),
    Answered(String),
    Patch(String, u64, String),
    Desktop,
}

pub(crate) fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn build_message(row: &Thread, delivery: Delivery, body: &Prompt) -> Result<Value> {
    ensure!(!body.is_empty(), "Write a message first.");
    ensure!(row.can_message(), "Open the parent thread to continue.");
    let current = match &delivery {
        Delivery::Send => !row.busy(),
        Delivery::Queue(target) | Delivery::Steer(target) => {
            !target.is_empty() && *target == row.active_run
        }
    };
    ensure!(
        current,
        "The turn changed. Review your draft before sending again."
    );
    let mut packet = json!({"type":"message.dispatch","createdBy":"user","creationSource":"web",
        "commandId":uid(),"threadId":row.id,"messageId":uid(),"text":body.text,"attachments":[],
        "dispatchMode":{"type":"start_immediately"}});
    match delivery {
        Delivery::Queue(_) => {
            packet["dispatchMode"]["type"] = json!("queue_after_active");
            packet["explicitQueue"] = json!(true)
        }
        Delivery::Steer(target) => {
            packet["deliveryIntent"] = json!("steer");
            packet["dispatchMode"] = json!({"type":"steer_active","targetRunId":target})
        }
        Delivery::Send => packet["deliveryIntent"] = json!("auto"),
    }
    Ok(packet)
}
fn launch_body(req: &Launch, project: &str, catalog: &Catalog, id: &str) -> Result<Value> {
    ensure!(
        !req.text.trim().is_empty() || !req.files.is_empty(),
        "Write a prompt first."
    );
    let selection = req.model_selection(catalog)?;
    ensure!(
        selection["model"].is_string() && selection["instanceId"].is_string(),
        "Choose a model in T3 before starting work."
    );
    if req.selection.is_some() || !catalog.profiles.is_empty() {
        ensure!(
            catalog
                .profile(text(&selection["instanceId"]))
                .is_some_and(|p| p.available),
            "This provider profile is no longer available. Choose a model again."
        );
    }
    let title = req.title();
    let workspace = req.workspace();
    Ok(
        json!({"commandId":uid(),"creationSource":"web","threadId":id,"projectId":project,
        "title":title,"generateTitle":true,"modelSelection":selection,"runtimeMode":req.mode,
        "interactionMode":"default",
        "workspaceStrategy":workspace,
        "initialMessage":{"messageId":uid(),"text":req.text,"attachments":[]}}),
    )
}
fn manage(t: &Thread, action: Organize) -> Result<Value> {
    ensure!(
        !t.child && t.parent.is_empty() && !t.detached,
        "Open the parent or destination thread in T3."
    );
    let kind = match action {
        Organize::Pin => "pin",
        Organize::Unpin => "unpin",
        Organize::Snooze(_) => "snooze",
        Organize::Wake => "unsnooze",
        Organize::Settle => "settle",
        Organize::Reopen => "unsettle",
        Organize::Stop(ref target) => {
            ensure!(
                !target.is_empty() && *target == t.active_run,
                "The active turn changed. Check the thread before stopping."
            );
            return Ok(
                json!({"type":"run.interrupt","commandId":uid(),"threadId":t.id,"runId":target}),
            );
        }
    };
    let mut packet = json!({"type":format!("thread.{kind}"),"commandId":uid(),"threadId":t.id});
    match action {
        Organize::Snooze(time) => {
            ensure!(
                (t.request.is_empty() || t.request_kind == "user_input")
                    && !t.guest
                    && !t.queued_start(chrono::Utc::now().timestamp_millis()),
                "Resolve pending approvals, guest requests or queued starts before snoozing."
            );
            packet["snoozedUntil"] = json!(
                chrono::DateTime::from_timestamp_millis(time)
                    .context("Invalid snooze time.")?
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
        }
        Organize::Reopen | Organize::Wake => packet["reason"] = json!("user"),
        Organize::Settle if !t.run.is_empty() => packet["expectedLatestRunId"] = json!(t.run),
        _ => {}
    }
    Ok(packet)
}
/// Called once everything else about the message is known to be valid.
fn upload(link: &mut Link, files: &[std::sync::Arc<Attachment>]) -> Result<Value> {
    super::check_attachments(files).map_err(anyhow::Error::msg)?;
    files
        .iter()
        .map(|file| link.upload(file))
        .collect::<Result<Vec<_>>>()
        .map(Value::from)
}
const DISPATCH: &str = "orchestration.dispatchCommand";
pub(crate) fn perform(link: &mut Link, s: &Sidebar, cfg: &Catalog, a: &Action) -> Result<Outcome> {
    let get = |id: &str| {
        s.threads
            .get(id)
            .map(|t| &**t)
            .filter(|t| !t.detached)
            .context("The thread changed. Refresh or open it in T3.")
    };
    Ok(match a {
        Action::Start(req) => {
            ensure!(
                req.remote.is_none(),
                "A remote draft cannot run on this PC."
            );
            req.check_environment(cfg)?;
            let project = if let Some(id) = &req.project {
                ensure!(
                    s.project(id).is_some(),
                    "The project is no longer available."
                );
                id.clone()
            } else {
                link.call("projects.ensureScratch", json!({}))?["projectId"]
                    .as_str()
                    .context("Scratch is unavailable in T3.")?
                    .to_string()
            };
            let id = uid();
            let mut body = launch_body(req, &project, cfg, &id)?;
            body["initialMessage"]["attachments"] = upload(link, &req.files)?;
            let used = ModelPreference::capture(cfg, &body["modelSelection"]);
            let result = link.call("orchestration.launchThread", body)?;
            ensure!(
                result["threadId"] == id,
                "Check the newly created thread in T3."
            );
            Outcome::Started(id, used)
        }
        Action::Manage(id, op) => {
            ensure!(
                !matches!(op, Organize::Snooze(_)) || !s.child_waiting(id),
                "Answer the pending child request first."
            );
            link.call(DISPATCH, manage(get(id)?, op.clone())?)?;
            Outcome::Changed(id.clone())
        }
        Action::Message(id, how, body, effort) => {
            let row = get(id)?;
            let mut packet = build_message(row, how.clone(), body)?;
            let mut selection =
                json!({"instanceId":row.provider, "model":row.model, "options":row.model_options});
            if let Some(pick) = effort {
                ensure!(
                    !matches!(how, Delivery::Steer(_)),
                    "Steering cannot change a running turn’s effort."
                );
                // Merge with the latest server options so a concurrent change
                // to an unrelated setting is not overwritten by an older draft.
                selection = pick.apply(cfg, &selection)?;
                packet["modelSelection"] = selection.clone();
            }
            packet["attachments"] = upload(link, &body.files)?;
            link.call(DISPATCH, packet)?;
            let used = if matches!(how, Delivery::Steer(_)) {
                None
            } else {
                ModelPreference::capture(cfg, &selection)
            };
            Outcome::Sent(id.clone(), used)
        }
        Action::Reply(request, response) => {
            let thread = get(&request.thread)?;
            ensure!(
                !thread.user_only,
                "Answer this private request directly in T3."
            );
            let detail = link.detail(&request.thread)?;
            let mut packet = detail.reply(request, response)?;
            packet["commandId"] = json!(uid());
            link.call(DISPATCH, packet)?;
            Outcome::Answered(request.thread.clone())
        }
        Action::Diff(id, to) => {
            get(id)?;
            let result = link.call(
                "orchestration.getFullThreadDiff",
                json!({"threadId":id,"toTurnCount":to}),
            )?;
            Outcome::Patch(id.clone(), *to, collect_patch(&result))
        }
        _ => anyhow::bail!("This is a local command."),
    })
}
pub fn collect_patch(result: &Value) -> String {
    let mut patch = text(&result["diff"]).to_string();
    for repo in array(&result["repositories"]) {
        let changes = text(&repo["diff"]);
        if changes.is_empty() {
            continue;
        }
        if !patch.is_empty() {
            patch.push('\n')
        }
        patch.push_str(&format!(
            "Repository · {}\n{}",
            repo["repositoryPath"]
                .as_str()
                .unwrap_or_else(|| text(&repo["name"])),
            changes
        ))
    }
    patch
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t3_keeps_main_and_tracked_diffs() {
        assert_eq!(
            collect_patch(
                &json!({"diff":"root","repositories":[{"diff":"patch","repositoryPath":"folder"}]})
            ),
            "root\nRepository · folder\npatch"
        );
    }
    #[test]
    fn t3_child_cannot_be_managed_directly() {
        let t = Thread {
            parent: "parent".into(),
            id: "child".into(),
            ..Default::default()
        };
        assert!(manage(&t, Organize::Stop("run".into())).is_err());
        assert!(manage(&t, Organize::Pin).is_err());
    }
    #[test]
    fn t3_no_messages_to_workflow_steps_or_snooze_for_pending_guest_and_queued_work() {
        let child = Thread {
            child: true,
            ..Default::default()
        };
        assert!(build_message(&child, Delivery::Send, &"go".into()).is_err());
        let guest = Thread {
            guest: true,
            ..Default::default()
        };
        assert!(manage(&guest, Organize::Snooze(9999999999999)).is_err());
        let queued = Thread {
            status: "queued".into(),
            ..Default::default()
        };
        assert!(manage(&queued, Organize::Snooze(9999999999999)).is_err());
    }
    #[test]
    fn t3_accepts_followups_to_app_children_but_not_native_children() {
        let child = |source: &str| {
            Thread::parse(
                &json!({"id":"task","creationSource":source,"lineage":{"relationshipToParent":"subagent","parentThreadId":"parent"}}),
            )
        };
        assert!(build_message(&child("mcp"), Delivery::Send, &"test this".into()).is_ok());
        assert!(build_message(&child("provider"), Delivery::Send, &"test this".into()).is_err())
    }
    #[test]
    fn t3_rejects_ambiguous_or_replaced_turns() {
        let mut t = Thread {
            id: "id".into(),
            status: "starting".into(),
            ..Default::default()
        };
        assert!(build_message(&t, Delivery::Steer(String::new()), &"hi".into()).is_err());
        t.active_run = "a".into();
        assert!(build_message(&t, Delivery::Send, &"late".into()).is_err());
        let stop = manage(&t, Organize::Stop("a".into())).unwrap();
        assert_eq!(stop["type"], "run.interrupt");
        assert_eq!(stop["runId"], "a");
        t.active_run = "b".into();
        assert!(build_message(&t, Delivery::Steer("a".into()), &"steer a".into()).is_err());
        assert!(build_message(&t, Delivery::Queue("a".into()), &"after a".into()).is_err());
        assert!(manage(&t, Organize::Stop("a".into())).is_err());
    }
    #[test]
    fn t3_no_delivery_confusion() {
        let mut t = Thread {
            id: "id".into(),
            ..Default::default()
        };
        assert!(build_message(&t, Delivery::Steer("current".into()), &"late".into()).is_err());
        t.active_run = "current".into();
        let s = build_message(&t, Delivery::Steer("current".into()), &"focus".into()).unwrap();
        assert_eq!(s["deliveryIntent"], "steer");
        let q = build_message(&t, Delivery::Queue("current".into()), &"later".into()).unwrap();
        assert_eq!(q["dispatchMode"]["type"], "queue_after_active");
        assert_ne!(q["messageId"], s["messageId"]);
        assert!(build_message(&t, Delivery::Send, &"  ".into()).is_err());
    }
    #[test]
    #[ignore = "mutates only an explicitly marked isolated profile, never sends a prompt"]
    fn t3_isolated_roundtrip() {
        let run = crate::t3::integration::Isolated::start().unwrap();
        let base = run.base.clone();
        assert_ne!(
            base.canonicalize().unwrap(),
            crate::t3::transport::home()
                .canonicalize()
                .unwrap_or_default()
        );
        assert!(base.join("perch-test-only").is_file());
        let mut link = Link::connect(&base, false).unwrap();
        let c = Catalog::parse(&link.call("server.getConfig", json!({})).unwrap());
        let p = link.call("projects.ensureScratch", json!({})).unwrap()["projectId"]
            .as_str()
            .unwrap()
            .to_owned();
        let now = chrono::Utc::now().timestamp_millis();
        let mut s = Sidebar::from_value(&link.shell().unwrap(), true, false, now);
        link.subscribe(&s).unwrap();
        let id = uid();
        let req = Launch {
            text: "Empty Perch test".into(),
            ..Default::default()
        };
        let mut payload = launch_body(&req, &p, &c, &id).unwrap();
        payload.as_object_mut().unwrap().remove("initialMessage");
        payload["generateTitle"] = json!(false);
        let result = link.call("orchestration.launchThread", payload).unwrap();
        assert_eq!(result["threadId"], id);
        let d = link.detail(&id).unwrap();
        assert!(d.messages.is_empty());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
        while !s.threads.contains_key(&id) && std::time::Instant::now() < end {
            link.poll().unwrap();
            for e in std::mem::take(&mut link.events) {
                match text(&e["kind"]) {
                    "snapshot" => s = Sidebar::from_value(&e["snapshot"], true, false, now),
                    "snapshot-required" => {
                        s = Sidebar::from_value(&link.shell().unwrap(), true, false, now)
                    }
                    _ => {
                        s.apply(&e);
                    }
                }
            }
        }
        assert!(
            s.threads.contains_key(&id),
            "did not get new thread on the event stream"
        );
        for op in [
            Organize::Pin,
            Organize::Unpin,
            Organize::Snooze(now + 3600000),
            Organize::Wake,
            Organize::Settle,
            Organize::Reopen,
        ] {
            perform(&mut link, &s, &c, &Action::Manage(id.clone(), op.clone())).unwrap();
            s = Sidebar::from_value(&link.shell().unwrap(), true, false, now);
            let row = &s.threads[&id];
            assert_eq!(row.pinned, op == Organize::Pin);
            assert_eq!(row.snooze > now, matches!(op, Organize::Snooze(_)));
            assert_eq!(row.settled, op == Organize::Settle);
        }
    }
    #[test]
    fn permission_overrides_are_explicit_and_independent_of_the_desktop_default() {
        let catalog = Catalog {
            default: json!({"instanceId":"fixture","model":"demo"}),
            mode: "full-access".into(),
            ..Default::default()
        };
        let mut req = Launch {
            text: "test".into(),
            ..Default::default()
        };
        let packet = |req: &Launch| launch_body(req, "scratch", &catalog, "id").unwrap();
        assert_eq!(packet(&req)["runtimeMode"], "auto");
        for (mode, wire) in [
            (PermissionMode::ApprovalRequired, "approval-required"),
            (PermissionMode::AutoAcceptEdits, "auto-accept-edits"),
            (PermissionMode::FullAccess, "full-access"),
            (PermissionMode::Auto, "auto"),
        ] {
            req.mode = mode;
            assert_eq!(packet(&req)["runtimeMode"], wire);
        }
        assert_eq!(catalog.mode, "full-access");
    }

    #[test]
    fn t3_scratch_is_never_a_worktree() {
        let c = Catalog {
            default: json!({"instanceId":"codex","model":"demo"}),
            ..Default::default()
        };
        let req = Launch {
            text: "try this".into(),
            worktree: true,
            ..Default::default()
        };
        let l = launch_body(&req, "scratch", &c, "id").unwrap();
        assert_eq!(l["workspaceStrategy"]["type"], "root");
        assert_eq!(l["initialMessage"]["text"], "try this");
        assert_eq!(l["runtimeMode"], "auto");
        assert_eq!(l["interactionMode"], "default");
        let project = Launch {
            project: Some("project".into()),
            ..req
        };
        assert_eq!(
            launch_body(&project, "project", &c, "id").unwrap()["runtimeMode"],
            "auto"
        );
        assert_eq!(
            launch_body(&project, "project", &c, "id").unwrap()["workspaceStrategy"]["type"],
            "worktree"
        );
        assert_eq!(
            launch_body(&project, "project", &c, "id").unwrap()["workspaceStrategy"]["baseRef"],
            "HEAD"
        );
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn same_model_has_separate_profiles_badges_preferences_and_launch_ids() {
        let catalog = Catalog::parse(&json!({
            "settings":{
                "providerInstances":{"dev":{"displayName":"Claude (Dev)","accentColor":"#ffde00"}},
                "providerModelPreferences":{"dev":{"hiddenModels":["legacy"],"modelOrder":["lite","opus"]}},
                "favorites":[{"provider":"dev","model":"opus"}],
                "defaultModelSelection":{"instanceId":"dev","model":"opus","options":{"effort":"high"}}
            },
            "providers":[
                {"driver":"codex","instanceId":"codex","displayName":"Codex","models":[{"slug":"solo"}]},
                {"driver":"claudeAgent","instanceId":"dev","models":[{"slug":"opus"},{"slug":"legacy"},{"slug":"lite"}]},
                {"driver":"claudeAgent","instanceId":"claudeAgent","displayName":"Claude (Studio)","accentColor":"#A000FF","models":[{"slug":"opus"},{"slug":"legacy"}]},
                {"driver":"codex","instanceId":"hidden","enabled":false,"models":[{"slug":"secret"}]}
            ]
        }));
        let badges = catalog
            .profiles
            .iter()
            .map(|p| p.initials.as_str())
            .collect::<Vec<_>>();
        assert_eq!(badges, ["CO", "CS", "CD"]);
        assert_eq!(catalog.profile("dev").unwrap().accent, Some(0xffde00));
        assert_eq!(catalog.profile("dev").unwrap().name, "Claude (Dev)");
        assert_eq!(
            catalog
                .models
                .iter()
                .filter(|m| m.provider == "dev" && !m.hidden)
                .map(|m| m.slug.as_str())
                .collect::<Vec<_>>(),
            ["lite", "opus"]
        );
        assert!(catalog.model("dev", "opus").unwrap().favorite);
        assert!(!catalog.model("claudeAgent", "opus").unwrap().favorite);
        assert!(!catalog.model("claudeAgent", "legacy").unwrap().hidden);
        for provider in ["dev", "claudeAgent"] {
            let selection = catalog.model(provider, "opus").unwrap().selection.clone();
            let req = Launch {
                text: "test".into(),
                selection: Some(selection),
                ..Default::default()
            };
            let packet = launch_body(&req, "test", &catalog, "thread").unwrap();
            assert_eq!(packet["modelSelection"]["instanceId"], provider);
            assert_eq!(
                packet["modelSelection"]["options"]["effort"].as_str(),
                (provider == "dev").then_some("high")
            );
        }
    }
}
