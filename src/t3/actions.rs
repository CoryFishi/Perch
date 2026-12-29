use super::{Request, Response, Sidebar, Thread, array, text, transport::Link};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub provider: String,
    pub display: String,
    pub slug: String,
    pub name: String,
    pub selection: Value,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub default: Value,
    pub mode: String,
    pub scratch: String,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Launch {
    pub text: String,
    pub project: Option<String>,
    pub selection: Option<Value>,
    pub worktree: bool,
    pub base_ref: String,
    pub plan: bool,
    pub mode: Option<String>,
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
    Message(String, Delivery, String),
    Manage(String, Organize),
    Reply(Box<Request>, Response),
    Diff(String, u64),
    Open(String),
    Hide,
    Desktop(String),
    Reconnect,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Started(String),
    Sent(String),
    Changed(String),
    Answered(String),
    Patch(String, u64, String),
    Desktop,
}

impl Catalog {
    pub fn parse(v: &Value) -> Self {
        let mut models = vec![];
        let mut default = v["settings"]["defaultModelSelection"].clone();
        for p in array(&v["providers"])
            .iter()
            .filter(|p| p["enabled"] != false && p["installed"] != false)
        {
            let provider = text(&p["instanceId"]);
            for m in array(&p["models"]) {
                let slug = text(&m["slug"]);
                if slug.is_empty() {
                    continue;
                }
                let selection = if default["instanceId"] == provider && default["model"] == slug {
                    default.clone()
                } else {
                    json!({"instanceId":provider,"model":slug})
                };
                let display = p["displayName"].as_str().unwrap_or(provider);
                if m["isDefault"] == true && default["model"].is_null() {
                    default = selection.clone()
                }
                models.push(Model {
                    provider: provider.to_string(),
                    display: display.to_string(),
                    slug: slug.into(),
                    name: m["name"].as_str().unwrap_or(slug).into(),
                    selection,
                });
            }
        }
        if default["model"].is_null() {
            if let Some(m) = models.first() {
                default = m.selection.clone()
            }
        } else if !models.iter().any(|m| m.selection == default) {
            let provider = text(&default["instanceId"]).to_string();
            let name = text(&default["model"]).to_string();
            models.insert(
                0,
                Model {
                    display: provider.clone(),
                    provider,
                    slug: name.clone(),
                    name,
                    selection: default.clone(),
                },
            );
        }
        Self {
            models,
            default,
            mode: text(&v["settings"]["defaultRuntimeMode"]).into(),
            scratch: text(&v["scratchWorkspaceRoot"]).into(),
        }
    }
}
pub(crate) fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn build_message(row: &Thread, delivery: Delivery, body: &str) -> Result<Value> {
    ensure!(!body.trim().is_empty(), "Write a message first.");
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
        "commandId":uid(),"threadId":row.id,"messageId":uid(),"text":body,"attachments":[],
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
    ensure!(!req.text.trim().is_empty(), "Write a prompt first.");
    let selection = req.selection.as_ref().unwrap_or(&catalog.default);
    ensure!(
        selection["model"].is_string() && selection["instanceId"].is_string(),
        "Choose a model in T3 before starting work."
    );
    let mode = req
        .mode
        .as_deref()
        .filter(|s| {
            matches!(
                *s,
                "approval-required" | "auto-accept-edits" | "auto" | "full-access"
            )
        })
        .unwrap_or("approval-required");
    let title = req
        .text
        .split_whitespace()
        .take(15)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect::<String>();
    let workspace = if req.project.is_some() && req.worktree {
        let base = req.base_ref.trim();
        json!({"type":"worktree","baseRef":if base.is_empty(){"HEAD"}else{base}})
    } else {
        json!({"type":"root"})
    };
    Ok(
        json!({"commandId":uid(),"creationSource":"web","threadId":id,"projectId":project,
        "title":title,"generateTitle":true,"modelSelection":selection,"runtimeMode":mode,
        "interactionMode":if req.plan{"plan"}else{"default"},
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
            let result = link.call(
                "orchestration.launchThread",
                launch_body(req, &project, cfg, &id)?,
            )?;
            ensure!(
                result["threadId"] == id,
                "Check the newly created thread in T3."
            );
            Outcome::Started(id)
        }
        Action::Manage(id, op) => {
            ensure!(
                !matches!(op, Organize::Snooze(_)) || !s.child_waiting(id),
                "Answer the pending child request first."
            );
            link.call(DISPATCH, manage(get(id)?, op.clone())?)?;
            Outcome::Changed(id.clone())
        }
        Action::Message(id, how, body) => {
            link.call(DISPATCH, build_message(get(id)?, how.clone(), body)?)?;
            Outcome::Sent(id.clone())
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
        assert!(build_message(&child, Delivery::Send, "go").is_err());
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
        assert!(build_message(&child("mcp"), Delivery::Send, "test this").is_ok());
        assert!(build_message(&child("provider"), Delivery::Send, "test this").is_err())
    }
    #[test]
    fn t3_rejects_ambiguous_or_replaced_turns() {
        let mut t = Thread {
            id: "id".into(),
            status: "starting".into(),
            ..Default::default()
        };
        assert!(build_message(&t, Delivery::Steer(String::new()), "hi").is_err());
        t.active_run = "a".into();
        assert!(build_message(&t, Delivery::Send, "late").is_err());
        let stop = manage(&t, Organize::Stop("a".into())).unwrap();
        assert_eq!(stop["type"], "run.interrupt");
        assert_eq!(stop["runId"], "a");
        t.active_run = "b".into();
        assert!(build_message(&t, Delivery::Steer("a".into()), "steer a").is_err());
        assert!(build_message(&t, Delivery::Queue("a".into()), "after a").is_err());
        assert!(manage(&t, Organize::Stop("a".into())).is_err());
    }
    #[test]
    fn t3_no_delivery_confusion() {
        let mut t = Thread {
            id: "id".into(),
            ..Default::default()
        };
        assert!(build_message(&t, Delivery::Steer("current".into()), "late").is_err());
        t.active_run = "current".into();
        let s = build_message(&t, Delivery::Steer("current".into()), "focus").unwrap();
        assert_eq!(s["deliveryIntent"], "steer");
        let q = build_message(&t, Delivery::Queue("current".into()), "later").unwrap();
        assert_eq!(q["dispatchMode"]["type"], "queue_after_active");
        assert_ne!(q["messageId"], s["messageId"]);
        assert!(build_message(&t, Delivery::Send, "  ").is_err());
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
        assert_eq!(l["runtimeMode"], "approval-required");
        let project = Launch {
            project: Some("project".into()),
            ..req
        };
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
