use super::{array, sidebar::ts, text};
use crate::markdown::{self, Document};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub id: String,
    pub requests: Vec<Request>,
    pub messages: Vec<Chat>,
    pub last_turn: u64,
    pub activity: String,
    pub files: Vec<String>,
    pub has_more: bool,
    pub queued: usize,
    pub cwd: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chat {
    pub who: String,
    pub text: String,
    pub body: Document,
    /// Names of attached files, with whether each is a picture.
    pub files: Vec<(String, bool)>,
    pub streaming: bool,
    /// Milliseconds since the Unix epoch, or 0.
    pub time: i64,
    /// Seconds the turn took, on its last message.
    pub worked: i64,
}
impl Chat {
    pub fn new(who: &str, text: String) -> Self {
        Self {
            who: who.into(),
            body: if who == "user" {
                markdown::parse_prompt(&text)
            } else {
                markdown::parse(&text)
            },
            text,
            ..Default::default()
        }
    }
}
// The bounded projection can omit a pending edit's patch. Its native
// reference joins the approval to the corresponding file tool in this turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ProposedEdit {
    pub id: String,
    pub file: String,
    pub diff: String,
    key: Value,
}
fn edit_text(item: &Value) -> String {
    if let Some(patch) = item["diffStr"].as_str().filter(|s| !s.is_empty()) {
        return patch.to_owned();
    }
    let old = item["oldStr"].as_str();
    let new = item["newStr"].as_str();
    if old.is_none() && item["operation"] != "create"
        || new.is_none() && item["operation"] != "delete"
    {
        return String::new();
    }
    let mut patch = String::new();
    for (prefix, body) in [('-', old), ('+', new)] {
        for line in body.unwrap_or_default().lines() {
            patch.push(prefix);
            patch.push_str(line);
            patch.push('\n');
        }
    }
    patch
}
impl ProposedEdit {
    fn identity(item: &Value) -> Value {
        json!([
            item["threadId"],
            item["runId"],
            item["providerTurnId"],
            item["nativeItemRef"],
            item["id"],
            item["type"],
            item["fileName"],
            item["changes"]
        ])
    }
    pub(super) fn fill(&mut self, item: &Value) -> bool {
        if self.key != Self::identity(item) {
            return false;
        }
        self.diff = edit_text(item);
        true
    }
    fn matching(items: &[Value], request: &Value, thread: &str) -> Option<Self> {
        if request["threadId"] != thread || !request["runId"].is_string() {
            return None;
        }
        let native = &request["nativeItemRef"];
        let mut matched = items.iter().filter(|f| {
            f["type"] == "file_change"
                && f["threadId"] == thread
                && f["runId"] == request["runId"]
                && f["providerTurnId"] == request["providerTurnId"]
                && f["id"].is_string()
                && (request["parentItemId"] == f["id"]
                    || (native["strength"] == "strong"
                        && !text(&native["nativeId"]).is_empty()
                        && f["nativeItemRef"] == *native))
        });
        let file = matched.next()?;
        if matched.next().is_some() {
            return None;
        }
        Some(Self {
            id: text(&file["id"]).into(),
            file: text(&file["fileName"]).into(),
            key: Self::identity(file),
            diff: edit_text(file),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub edit: Option<ProposedEdit>,
    pub connection: String,
    pub origin: Value,
    pub app_name: String,
    pub supports_feedback: bool,
    pub dismissible: bool,
    pub extra: String,
    pub id: String,
    pub thread: String,
    pub kind: String,
    pub session: String,
    pub prompt: String,
    pub reason: String,
    pub options: Vec<Decision>,
    pub questions: Vec<Question>,
    pub active: bool,
    pub warning: String,
    pub cwd: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decision {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub warning: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Question {
    pub initial: String,
    pub id: String,
    pub title: String,
    pub header: String,
    pub options: Vec<Choice>,
    pub multi: bool,
    pub minimum: usize,
    pub required: bool,
    pub custom: bool,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    pub preview: String,
    pub label: String,
    pub value: String,
    pub description: String,
}
pub type Answers = BTreeMap<String, Vec<String>>;
#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    Decide(String),
    Feedback(String),
    Dismiss,
    Answers(Answers),
}

fn readable(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.trim_end().ends_with("[truncated]")
        && s.len() <= 160_000
        && !s.chars().any(|c| {
            matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                || c.is_control() && !matches!(c, '\t' | '\n' | '\r')
        })
}

fn permission_details(item: &Value) -> Option<String> {
    let mut details = vec![];
    match &item["fullAccessOverride"] {
        Value::Null => {}
        v if v == "ask_rule" => {
            details.push("An ask rule requires approval even in full access mode.".to_string())
        }
        v if v == "provider_check" => {
            details.push("The provider requires this check even in full access mode.".to_string())
        }
        _ => return None,
    };
    let hooks = &item["pushHooks"];
    if !hooks.is_null() {
        let branch = hooks["branch"].as_str()?;
        details.push(format!("Push hooks on branch {branch}"));
        for f in hooks["files"].as_array()? {
            let name = f.as_str()?;
            if !readable(name) {
                return None;
            }
            details.push(format!("Hook file  ·  {name}"))
        }
        for c in hooks["commands"].as_array()? {
            let name = c["name"].as_str()?;
            let cmd = c["command"].as_str()?;
            if !readable(cmd) || !readable(name) {
                return None;
            }
            details.push(format!("{name}\n{cmd}"))
        }
    }
    let result = details.join("\n");
    (result.is_empty() || readable(&result)).then_some(result)
}

impl Detail {
    pub fn parse(v: &Value) -> Self {
        let raw = if v["projection"].is_object() {
            &v["projection"]
        } else {
            v
        };
        let row = &raw["thread"];
        let mut d = Self {
            id: text(&row["id"]).into(),
            cwd: text(&row["worktreePath"]).into(),
            has_more: v["hasMoreHistory"] == true,

            ..Default::default()
        };
        let messages = array(&raw["messages"]);
        let skip = messages.len().saturating_sub(70);
        d.has_more |= skip > 0;
        let shown: Vec<_> = messages
            .iter()
            .skip(skip)
            .filter(|m| !text(&m["text"]).trim().is_empty() || !array(&m["attachments"]).is_empty())
            .collect();
        d.messages = shown
            .iter()
            .map(|m| {
                let original = text(&m["text"]);
                let content = original.chars().take(24_000).collect::<String>();
                let cut = content.len() != original.len();
                let mut chat = Chat {
                    streaming: m["streaming"] == true,
                    time: ts(&m["createdAt"]),
                    files: array(&m["attachments"])
                        .iter()
                        .map(|a| (text(&a["name"]).into(), a["type"] == "image"))
                        .collect(),
                    ..Chat::new(text(&m["role"]), content)
                };
                if cut {
                    let note = "… Open T3 for the rest of this message.";
                    chat.text.push('\n');
                    chat.text.push_str(note);
                    // Added after parsing, since the cut can fall inside code.
                    chat.body.append(&mut markdown::parse(note));
                }
                chat
            })
            .collect();
        for run in array(&raw["runs"]) {
            let (start, end) = (ts(&run["startedAt"]), ts(&run["completedAt"]));
            if start > 0
                && end > start
                && let Some(last) = shown.iter().rposition(|m| {
                    m["role"] == "assistant" && run["id"].is_string() && m["runId"] == run["id"]
                })
            {
                d.messages[last].worked = (end - start) / 1000;
            }
        }
        d.queued = array(&raw["runs"])
            .iter()
            .filter(|run| run["status"] == "queued")
            .count();
        let items = array(&raw["turnItems"]);
        if let Some(last) = items
            .iter()
            .rev()
            .find(|i| i["status"] == "running" || i["status"] == "in_progress")
        {
            let title = last["title"]
                .as_str()
                .or_else(|| last["description"].as_str())
                .unwrap_or_else(|| text(&last["type"]));
            d.activity = title.replace('_', " ").chars().take(130).collect();
        }
        for c in array(&raw["checkpoints"]) {
            // latestLocalTurnOrdinal numbers individual items. The diff API
            // instead expects the app run count on a saved checkpoint.
            if c["status"] != "ready" {
                continue;
            }
            d.last_turn = d.last_turn.max(c["appRunOrdinal"].as_u64().unwrap_or(0));
            for file in array(&c["files"]) {
                let name = file["path"]
                    .as_str()
                    .or(file["fileName"].as_str())
                    .or(file.as_str())
                    .unwrap_or("");
                if !name.is_empty() {
                    d.files.push(name.to_string())
                }
            }
        }
        d.files.extend(
            items
                .iter()
                .filter(|i| i["type"] == "file_change")
                .filter_map(|i| i["fileName"].as_str().map(str::to_string)),
        );
        d.files.extend(
            items
                .iter()
                .filter(|i| i["type"] == "file_change")
                .flat_map(|i| array(&i["changes"]))
                .filter_map(|f| {
                    f["path"]
                        .as_str()
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                }),
        );
        d.files.sort();
        d.files.dedup();
        for raw_request in array(&raw["runtimeRequests"])
            .iter()
            .filter(|r| r["status"] == "pending")
        {
            let id = text(&raw_request["id"]);
            let kind = text(&raw_request["kind"]);
            if id.is_empty() || matches!(kind, "dynamic_tool_call" | "auth_refresh") {
                continue;
            }
            let cap = &raw_request["responseCapability"];
            let question = kind == "user_input";
            let want = if question {
                "user_input_request"
            } else {
                "approval_request"
            };
            let item = items
                .iter()
                .rev()
                .find(|i| i["requestId"] == id && i["type"] == want)
                .unwrap_or(&Value::Null);
            let mut r = Request {
                origin: json!([
                    v["eventLogId"],
                    row["projectId"],
                    row["providerInstanceId"],
                    row["handoff"],
                    item["options"],
                    raw_request["createdAt"],
                    item["pushHooks"],
                    item["fullAccessOverride"],
                    item["requestKind"],
                    item["nativeItemRef"],
                    item["runId"],
                    raw_request["nodeId"],
                    raw_request["providerTurnId"]
                ]),
                app_name: text(&item["appName"]).into(),
                supports_feedback: cap["supportsFeedback"] == true,
                dismissible: question
                    && (cap["type"] == "message" || item["responseMode"] == "message"),
                thread: d.id.clone(),
                id: id.to_string(),
                kind: kind.into(),
                session: text(&cap["providerSessionId"]).into(),
                prompt: text(&item["prompt"]).into(),
                reason: text(&item["reason"]).into(),
                cwd: d.cwd.clone(),
                ..Default::default()
            };
            if question {
                for q in array(&item["questions"]) {
                    let choices = array(&q["options"])
                        .iter()
                        .map(|o| Choice {
                            label: text(&o["label"]).into(),
                            preview: text(&o["preview"]).into(),
                            value: o["value"]
                                .as_str()
                                .unwrap_or_else(|| text(&o["label"]))
                                .into(),
                            description: text(&o["description"]).into(),
                        })
                        .collect();
                    r.questions.push(Question {
                        initial: text(&q["initialAnswer"]).into(),
                        id: text(&q["id"]).into(),
                        header: text(&q["header"]).into(),
                        title: text(&q["question"]).into(),
                        options: choices,
                        multi: q["multiSelect"] == true,
                        minimum: q["minSelections"].as_u64().unwrap_or(1) as usize,
                        required: q["required"] != false,
                        custom: q["allowCustomAnswer"] != false,
                    });
                }
                r.active = !r.questions.is_empty()
                    && (cap["type"] == "live" || cap["type"] == "message")
                    && r.questions.iter().all(|q| {
                        !q.id.is_empty()
                            && !q.title.trim().is_empty()
                            && !q.id.starts_with("secret:")
                    });
            } else {
                if kind == "file-change" {
                    r.edit = ProposedEdit::matching(items, item, &d.id);
                }
                r.options = if item["options"].is_null() {
                    [
                        ("decline", "Decline", ""),
                        ("accept", "Approve", ""),
                        ("acceptForSession", "Always allow this session", "session"),
                        ("cancel", "Cancel", ""),
                    ]
                    .into_iter()
                    .map(|(id, label, scope)| Decision {
                        id: id.into(),
                        label: label.into(),
                        scope: scope.into(),
                        warning: String::new(),
                    })
                    .collect()
                } else {
                    array(&item["options"])
                        .iter()
                        .filter(|o| !text(&o["decision"]).is_empty())
                        .map(|o| {
                            let scope = text(&o["scope"]);
                            Decision {
                                id: text(&o["decision"]).into(),
                                label: if scope == "project" {
                                    "Always allow in this project".into()
                                } else {
                                    o["label"]
                                        .as_str()
                                        .unwrap_or_else(|| text(&o["decision"]))
                                        .into()
                                },
                                scope: scope.into(),
                                warning: text(&o["warning"]).into(),
                            }
                        })
                        .collect()
                };
                let extra = permission_details(item);
                let choices_ok = !r.options.is_empty()
                    && r.options.iter().all(|opt| {
                        matches!(
                            opt.id.as_str(),
                            "decline" | "cancel" | "accept" | "acceptForSession" | "acceptAlways"
                        ) && readable(&opt.label)
                            && (opt.warning.is_empty() || readable(&opt.warning))
                    });
                r.active = extra.is_some()
                    && readable(&r.prompt)
                    && (r.reason.is_empty() || readable(&r.reason))
                    && cap["type"] == "live"
                    && choices_ok
                    && matches!(
                        kind,
                        "command" | "file-read" | "file-change" | "mcp-elicitation" | "permission"
                    )
                    && (item["requestKind"].is_null() || item["requestKind"] == kind);
                r.extra = extra.unwrap_or_default();
            }
            if cap["type"] == "live" && r.session.is_empty()
                || matches!(text(&row["handoff"]["state"]), "departing" | "departed")
            {
                r.active = false;
            }
            if !r.active && r.warning.is_empty() {
                r.warning="Open T3 to review this request. Its full details or live response are unavailable.".into()
            }
            Self::check_edit(&mut r);
            d.requests.push(r);
        }
        d
    }
    pub(super) fn check_edit(r: &mut Request) {
        if let Some(edit) = &r.edit
            && !edit.diff.is_empty()
            && !readable(&edit.diff)
        {
            r.active = false;
            r.warning = "This patch needs a full review in T3.".into();
        }
    }
    // Re-read the request just before answering. Equality includes the session, prompt, and exact choices.
    pub fn reply(&self, r: &Request, response: &Response) -> anyhow::Result<Value> {
        anyhow::ensure!(
            self.id == r.thread && r.active && self.requests.contains(r),
            "The request changed. Review the latest version in T3."
        );
        let mut out = json!({"type":"runtime-request.respond","threadId":self.id,"requestId":r.id});
        match response {
            Response::Dismiss => {
                anyhow::ensure!(
                    r.kind == "user_input" && r.dismissible,
                    "This question cannot be dismissed."
                );
                out["type"] = json!("thread.user-input.dismiss");
            }
            Response::Feedback(message) => {
                anyhow::ensure!(
                    r.supports_feedback
                        && r.kind != "user_input"
                        && !message.trim().is_empty()
                        && r.options.iter().any(|d| d.id == "decline"),
                    "Feedback is unavailable for this request."
                );
                out["decision"] = json!("decline");
                out["feedback"] = json!(message.trim());
            }
            Response::Decide(decision) => {
                anyhow::ensure!(
                    r.kind != "user_input" && r.options.iter().any(|d| d.id == *decision),
                    "This permission option is unavailable."
                );
                out["decision"] = json!(decision);
            }
            Response::Answers(answers) => {
                anyhow::ensure!(
                    r.kind == "user_input",
                    "The thread needs a permission decision."
                );
                let mut result = json!({});
                for q in &r.questions {
                    let picks = answers
                        .get(&q.id)
                        .map(|v| {
                            v.iter()
                                .filter(|p| !p.trim().is_empty())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if picks.is_empty() && !q.required {
                        continue;
                    }
                    anyhow::ensure!(
                        !picks.is_empty() && (!q.multi || picks.len() >= q.minimum),
                        "Complete all required answers first."
                    );
                    anyhow::ensure!(q.multi || picks.len() == 1, "Choose one answer.");
                    anyhow::ensure!(
                        q.custom
                            || picks
                                .iter()
                                .all(|s| q.options.iter().any(|o| o.value.as_str() == s.as_str())),
                        "Choose from the listed answers."
                    );
                    result[&q.id] = if q.multi {
                        json!(picks)
                    } else {
                        json!(picks[0])
                    };
                }
                out["answers"] = result;
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        json!({"projection":{
           "thread":{"id":"one","worktreePath":"C:/sample"},
           "runtimeRequests":[{"id":"x","kind":"command","status":"pending","responseCapability":{"type":"live","providerSessionId":"s"}}],
           "turnItems":[{"type":"approval_request","requestId":"x","prompt":"cargo test","options":[{"decision":"accept","label":"Allow once"},{"decision":"acceptForSession","label":"Allow session","scope":"session"}]}],
           "messages":[{"role":"user","text":"Test my changes"}]
        }})
    }
    #[test]
    fn replies_show_when_they_ended_and_how_long_the_turn_took() {
        let long = format!("```sh\n{}", "x".repeat(24_100));
        let d = Detail::parse(&json!({"projection":{
            "runs":[{"id":"r","startedAt":"2026-01-01T00:00:00Z","completedAt":"2026-01-01T00:00:45.900Z"},
                {"id":"live","startedAt":"2026-01-01T00:01:00Z","completedAt":null}],
            "messages":[
                {"role":"user","runId":"r","text":"Go","createdAt":"2026-01-01T00:00:00Z"},
                {"role":"assistant","runId":"r","text":"First"},
                {"role":"assistant","runId":"r","text":" "},
                {"role":"assistant","runId":"r","text":"Last","createdAt":"2026-01-01T00:00:40Z"},
                {"role":"assistant","runId":"live","text":long}]
        }}));
        let worked: Vec<_> = d.messages.iter().map(|m| m.worked).collect();
        assert_eq!(worked, [0, 0, 45, 0]);
        assert_eq!(d.messages[2].time - d.messages[0].time, 40_000);
        // The notice stays outside the code that was cut short.
        assert!(matches!(
            &d.messages[3].body[..],
            [markdown::Block::Code(_), markdown::Block::Text(_)]
        ));
    }
    #[test]
    fn t3_approval_preserves_hook_commands_and_full_access_reason() {
        let mut v = fixture();
        let info = json!({"branch":"review","files":[".git/hooks/pre-push"],"commands":[{"name":"verify","command":"cargo check"}]});
        let item = &mut v["projection"]["turnItems"][0];
        item["pushHooks"] = info;
        item["fullAccessOverride"] = json!("ask_rule");
        item["options"] = json!([{"decision":"acceptAlways","label":"Remember","scope":"project","warning":"Applies to matching actions"}]);
        let d = Detail::parse(&v);
        let r = &d.requests[0];
        assert!(r.active);
        assert!(
            r.extra.contains("cargo check")
                && r.extra.contains("review")
                && r.extra.contains("pre-push")
        );
        assert!(r.extra.contains("ask rule"));
        assert_eq!(
            d.reply(r, &Response::Decide("acceptAlways".into()))
                .unwrap()["decision"],
            "acceptAlways"
        );
        v["projection"]["turnItems"][0]["pushHooks"]["commands"][0]["command"] = json!("cargo fmt");
        assert!(
            Detail::parse(&v)
                .reply(r, &Response::Decide("acceptAlways".into()))
                .is_err()
        );
        v["projection"]["turnItems"][0]["fullAccessOverride"] = json!("unknown_future_rule");
        assert!(!Detail::parse(&v).requests[0].active);
    }
    #[test]
    fn t3_decline_feedback_is_only_sent_when_offered() {
        let mut v = fixture();
        v["projection"]["turnItems"][0]["options"] =
            json!([{"decision":"decline","label":"Decline"}]);
        let d = Detail::parse(&v);
        let feedback = Response::Feedback("Please run only the unit suite.".into());
        assert!(d.reply(&d.requests[0], &feedback).is_err());
        v["projection"]["runtimeRequests"][0]["responseCapability"]["supportsFeedback"] =
            json!(true);
        let d = Detail::parse(&v);
        let packet = d.reply(&d.requests[0], &feedback).unwrap();
        assert_eq!(packet["decision"], "decline");
        assert_eq!(packet["feedback"], "Please run only the unit suite.");
    }
    #[test]
    fn messages_keep_the_names_of_their_attachments() {
        let d = Detail::parse(&json!({"thread":{"id":"t"},"messages":[
            {"id":"m","role":"user","text":"","attachments":[
                {"type":"image","id":"a","name":"shot.png"},
                {"type":"file","id":"b","name":"notes.md"}]}]}));
        assert_eq!(d.messages.len(), 1, "A message can be files alone");
        let files = [("shot.png".into(), true), ("notes.md".into(), false)];
        assert_eq!(d.messages[0].files, files);
    }
    #[test]
    fn t3_only_message_questions_can_be_dismissed() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["kind"] = json!("user_input");
        v["projection"]["turnItems"] = json!([{"type":"user_input_request","requestId":"x","questions":[{"question":"Where?","id":"where"}]}]);
        let d = Detail::parse(&v);
        assert!(d.reply(&d.requests[0], &Response::Dismiss).is_err());
        v["projection"]["runtimeRequests"][0]["responseCapability"] = json!({"type":"message"});
        let d = Detail::parse(&v);
        assert_eq!(
            d.reply(&d.requests[0], &Response::Dismiss).unwrap()["type"],
            "thread.user-input.dismiss"
        );
    }
    #[test]
    fn t3_proposed_patch_is_tied_to_the_request_and_invalidates_on_change() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["kind"] = json!("file-change");
        let mut card = v["projection"]["turnItems"][0].clone();
        card["requestKind"] = json!("file-change");
        card["threadId"] = json!("one");
        card["runId"] = json!("turn");
        card["providerTurnId"] = json!("native-turn");
        card["nativeItemRef"] = json!({"nativeId":"edit","driver":"codex","strength":"strong"});
        let edit = json!({"type":"file_change","id":"file","threadId":"one","runId":"turn",
            "providerTurnId":"native-turn","nativeItemRef":card["nativeItemRef"],
            "fileName":"src/a.rs","changes":[{"path":"src/a.rs"},{"path":"src/b.rs"}],
            "diffStr":"@@ -1 +1 @@\n-old\n+new"});
        let mut other = edit.clone();
        other["runId"] = json!("earlier");
        other["diffStr"] = json!("wrong turn");
        v["projection"]["turnItems"] = json!([edit, other.clone(), card.clone()]);
        let before = Detail::parse(&v);
        let r = &before.requests[0];
        assert!(r.edit.as_ref().unwrap().diff.contains("+new"));
        assert_eq!(before.files, ["src/a.rs", "src/b.rs"]);
        v["projection"]["turnItems"][0]["diffStr"] = json!("-old\n+changed");
        assert!(
            Detail::parse(&v)
                .reply(r, &Response::Decide("accept".into()))
                .is_err()
        );
        v["projection"]["turnItems"] = json!([other, card]);
        assert!(Detail::parse(&v).requests[0].edit.is_none());
    }
    #[test]
    fn t3_file_replacements_preserve_empty_lines_and_never_invent_missing_content() {
        assert_eq!(
            edit_text(&json!({"oldStr":"old\n\ntext","newStr":"new"})),
            "-old\n-\n-text\n+new\n"
        );
        assert!(edit_text(&json!({"newStr":"after"})).is_empty());
        assert_eq!(
            edit_text(&json!({"operation":"create","newStr":"new"})),
            "+new\n"
        );
        assert_eq!(
            edit_text(&json!({"operation":"delete","oldStr":"removed"})),
            "-removed\n"
        );
    }
    #[test]
    fn t3_diff_uses_ready_run_checkpoint_not_turn_item_ordinal() {
        let d = Detail::parse(&json!({"latestLocalTurnOrdinal":1_000_006,"projection":{
            "thread":{"id":"t"},"checkpoints":[{"status":"ready","appRunOrdinal":1,"files":[{"path":"src/main.rs"}]},
            {"status":"pending","appRunOrdinal":2,"files":[]}]
        }}));
        assert_eq!(d.last_turn, 1);
        assert_eq!(d.files, ["src/main.rs"])
    }
    #[test]
    fn t3_decision_cannot_cross_environments_or_sessions() {
        let mut v = fixture();
        v["eventLogId"] = json!("alpha");
        let before = Detail::parse(&v);
        v["eventLogId"] = json!("beta");
        let d = Detail::parse(&v);
        assert!(
            d.reply(&before.requests[0], &Response::Decide("accept".into()))
                .is_err()
        );
        v["projection"]["runtimeRequests"][0]["responseCapability"]["providerSessionId"] =
            json!("");
        assert!(!Detail::parse(&v).requests[0].active);
    }
    #[test]
    fn t3_approval_bound_to_live_request_and_server_options() {
        let v = fixture();
        let d = Detail::parse(&v);
        assert_eq!(d.requests.len(), 1);
        let r = &d.requests[0];
        assert_eq!(r.prompt, "cargo test");
        assert!(r.active);
        assert_eq!(
            d.reply(r, &Response::Decide("acceptForSession".into()))
                .unwrap()["requestId"],
            "x"
        );
        assert!(
            d.reply(r, &Response::Decide("acceptForProject".into()))
                .is_err()
        );
        let mut stale = v.clone();
        stale["projection"]["turnItems"][0]["prompt"] = json!("something else");
        assert!(
            Detail::parse(&stale)
                .reply(r, &Response::Decide("accept".into()))
                .is_err()
        );
        stale["projection"]["runtimeRequests"][0]["status"] = json!("resolved");
        assert!(Detail::parse(&stale).requests.is_empty());
    }
    #[test]
    fn t3_missing_content_and_dead_requests_are_blocked() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["responseCapability"]["type"] =
            json!("not_resumable");
        assert!(
            Detail::parse(&v)
                .requests
                .first()
                .is_some_and(|r| !r.active)
        );
        v["projection"]["runtimeRequests"][0]["responseCapability"]["type"] = json!("live");
        v["projection"]["turnItems"] = json!([]);
        assert!(!Detail::parse(&v).requests[0].active);
    }
    #[test]
    fn t3_answers_preserve_multi_selection_and_custom_text() {
        let mut v = fixture();
        v["projection"]["runtimeRequests"][0]["kind"] = json!("user_input");
        v["projection"]["turnItems"] = json!([{"type":"user_input_request","requestId":"x","questions":[
          {"id":"a","question":"Pick colors","multiSelect":true,"minSelections":2,"options":[{"value":"g","label":"Green"},{"value":"b","label":"Blue"}]},
          {"id":"b","question":"Name?"}
        ]}]);
        let d = Detail::parse(&v);
        assert_eq!(d.requests.len(), 1);
        let r = &d.requests[0];
        assert!(d.reply(r, &Response::Answers(Answers::new())).is_err());
        let a = Answers::from([
            ("a".into(), vec!["g".into(), "b".into()]),
            ("b".into(), vec!["Snow".into()]),
        ]);
        let obj = d.reply(r, &Response::Answers(a)).unwrap();
        assert_eq!(obj["answers"], json!({"a":["g","b"],"b":"Snow"}));
    }
}
