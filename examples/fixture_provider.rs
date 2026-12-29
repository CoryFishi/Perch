//! Local integration fixture for tests against an isolated T3 server.
//! This never launches a command or reads credentials. All output is synthetic.
//! Enable only with a disposable CODEX_HOME containing the test marker.
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
};
fn emit(v: Value) {
    println!("{v}");
    let _ = io::stdout().flush();
}
fn event(method: &str, mut params: Value) {
    if method == "item/started" {
        params["startedAtMs"] = json!(chrono::Utc::now().timestamp_millis());
    }
    if method == "item/completed" {
        params["completedAtMs"] = json!(chrono::Utc::now().timestamp_millis());
    }
    emit(json!({"method":method,"params":params}))
}
fn turn(id: &str, status: &str) -> Value {
    json!({"id":id,"items":[],"status":status,"error":null})
}

fn main() {
    let home = PathBuf::from(std::env::var_os("CODEX_HOME").expect("fixture home"));
    if !home.join("perch-test-only").is_file() {
        std::process::exit(2)
    }
    let mut log = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(home.join("fixture-events.txt"))
        .unwrap();
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("codex-cli 0.180.0");
        let _ = writeln!(log, "fixture version");
        return;
    }
    if !args.iter().any(|s| s == "app-server") {
        let _ = writeln!(log, "fixture unhandled subcommand");
        return;
    }
    let _ = writeln!(log, "fixture app-server");
    let mut th = uuid::Uuid::new_v4().to_string();
    let mut tid = String::new();
    let mut work = String::new();
    let mut serial = 1000u64;
    let mut step = "";
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let p = &v["params"];
        let method = v["method"].as_str().unwrap_or_default();
        if method.is_empty() && v["id"] == serial {
            let valid = match step {
                "approval" | "file" => v["result"]["decision"] == "decline",
                "question" => v["result"]["answers"]["tone"]["answers"] == json!(["Blue"]),
                _ => false,
            };
            if !v["error"].is_null() || !valid {
                let _ = writeln!(log, "fixture rejected unexpected response to {step}");
                return;
            }
            let _ = writeln!(log, "fixture received expected {step} result");
            if step == "file" {
                event(
                    "item/completed",
                    json!({"threadId":th,"turnId":tid,"item":{"type":"fileChange","id":"edit1","changes":[],"status":"declined"}}),
                );
                event(
                    "turn/completed",
                    json!({"threadId":th,"turn":turn(&tid,"completed")}),
                );
                step = "";
            } else if step == "approval" {
                serial += 1;
                step = "question";
                emit(
                    json!({"id":serial,"method":"item/tool/requestUserInput","params":{"threadId":th,"turnId":tid,"itemId":"choice","isBlocking":true,
                    "questions":[{"id":"tone","header":"Test input","question":"Which color?","isOther":true,
                    "isSecret":false,"options":[{"label":"Blue","description":"Choose blue."},{"label":"Green","description":"Choose green."}]}]}}),
                );
            } else {
                let item = json!({"type":"agentMessage","id":"reply","text":"The offline fixture finished.","phase":"final_answer"});
                event(
                    "item/started",
                    json!({"threadId":th,"turnId":tid,"item":{"type":"agentMessage","id":"reply","text":"","phase":"final_answer"}}),
                );
                event(
                    "item/agentMessage/delta",
                    json!({"threadId":th,"turnId":tid,"itemId":"reply","delta":"The offline fixture finished."}),
                );
                event(
                    "item/completed",
                    json!({"threadId":th,"turnId":tid,"item":item}),
                );
                event(
                    "turn/completed",
                    json!({"threadId":th,"turn":turn(&tid,"completed")}),
                );
                step = "";
            }
            continue;
        }
        if !method
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '_')
        {
            continue;
        }
        let _ = writeln!(log, "{method}");
        if v["id"].is_null() {
            continue;
        }
        let result = match method {
            "initialize" => {
                json!({"userAgent":"Perch/0.1 (Windows; x86_64)","codexHome":home,"platformFamily":"windows","platformOs":"windows"})
            }
            "account/read" => json!({"account":{"type":"apiKey"},"requiresOpenaiAuth":false}),
            "account/rateLimits/read" => {
                json!({"rateLimits":{"primary":null,"secondary":null,"credits":null,"planType":null},"rateLimitsByLimitId":null})
            }
            "model/list" => {
                json!({"data":[{"id":"perch-fixture","model":"perch-fixture","displayName":"Perch fixture","description":"Offline synthetic data","hidden":false,"supportedReasoningEfforts":[{"reasoningEffort":"low","description":"Low"},{"reasoningEffort":"medium","description":"Medium"},{"reasoningEffort":"high","description":"High"},{"reasoningEffort":"xhigh","description":"Extra High"}],"defaultReasoningEffort":"medium","isDefault":true,"inputModalities":["text"]}],"nextCursor":null})
            }
            "thread/start" | "thread/resume" | "thread/fork" => {
                th = p["threadId"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                work = p["cwd"].as_str().unwrap_or("").into();
                if let Some(parent) = home.parent()
                    && let Ok(expected) = parent.join("sample-project").canonicalize()
                    && PathBuf::from(&work).canonicalize().ok().as_ref() == Some(&expected)
                {
                    let _ = writeln!(log, "fixture received expected project folder");
                }
                let now = chrono::Utc::now().timestamp();
                let thread = json!({"id":th,"sessionId":th,"projectId":null,"preview":"Perch test","ephemeral":false,"modelProvider":"fixture","createdAt":now,"updatedAt":now,
                    "status":{"type":"idle"},"path":null,"cwd":work,"cliVersion":"0.180.0","source":"cli","turns":[],"gitInfo":null});
                json!({"thread":thread,"model":"perch-fixture","modelProvider":"fixture","cwd":work,"approvalPolicy":"on-request","approvalsReviewer":"user","sandbox":{"type":"readOnly"},"reasoningEffort":null})
            }
            "turn/start" => {
                match (
                    p["approvalPolicy"].as_str(),
                    p["approvalsReviewer"].as_str(),
                ) {
                    (Some("on-request"), Some("auto_review")) => {
                        let _ = writeln!(log, "fixture permissions auto");
                    }
                    (Some("untrusted"), Some("user")) => {
                        let _ = writeln!(log, "fixture permissions ask first");
                    }
                    _ => {}
                }
                if let Some(effort @ ("low" | "medium" | "high" | "xhigh")) = p["effort"].as_str()
                    && p["collaborationMode"]["settings"]["reasoning_effort"] == effort
                {
                    let _ = writeln!(log, "fixture effort {effort}");
                }
                // T3 preserves the original chat text and prepends provenance
                // to the provider input for a launch through its MCP tools.
                if p["input"][0]["text"]
                    .as_str()
                    .and_then(|s| s.split_once("\n\n"))
                    .is_some_and(|(prefix, body)| {
                        prefix.starts_with("[T3 Code: ")
                            && prefix.ends_with(']')
                            && !prefix.contains('\n')
                            && body.eq_ignore_ascii_case("test")
                    })
                {
                    let _ = writeln!(log, "fixture received exact remote keyboard text");
                }
                if p["input"][0]["text"]
                    .as_str()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("test"))
                {
                    let _ = writeln!(log, "fixture received exact keyboard text");
                }
                for part in p["input"].as_array().into_iter().flatten() {
                    let kind = part["type"].as_str().unwrap_or_default();
                    if kind.to_ascii_lowercase().contains("image") {
                        let _ = writeln!(log, "fixture received a picture");
                    }
                    if part["text"]
                        .as_str()
                        .is_some_and(|s| s.contains("notes.md"))
                    {
                        let _ = writeln!(log, "fixture received the notes file");
                    }
                }
                tid = uuid::Uuid::new_v4().to_string();
                json!({"turn":turn(&tid,"inProgress")})
            }
            "turn/steer" => json!({"turnId":tid}),
            "config/read" => json!({"config":{},"origins":{},"layers":null}),
            "skills/list" => json!({"data":[]}),
            "mcpServerStatus/list" | "thread/list" => json!({"data":[],"nextCursor":null}),
            _ => json!({}),
        };
        emit(json!({"id":v["id"],"result":result}));
        if method == "turn/start" {
            event(
                "turn/started",
                json!({"threadId":th,"turn":turn(&tid,"inProgress")}),
            );
            let item = json!({"type":"userMessage","id":format!("start-{tid}"),"clientId":p["clientUserMessageId"],"content":p["input"]});
            event(
                "item/started",
                json!({"threadId":th,"turnId":tid,"item":item}),
            );
            event(
                "item/completed",
                json!({"threadId":th,"turnId":tid,"item":item}),
            );
            if p["input"][0]["text"]
                .as_str()
                .is_some_and(|s| s.contains("Simulate an offline failure"))
            {
                let mut failed = turn(&tid, "failed");
                failed["error"] = json!({"message":"Deliberate failure in an offline test","codexErrorInfo":null,"additionalDetails":null});
                event("turn/completed", json!({"threadId":th,"turn":failed}));
            }
            if p["input"][0]["text"]
                .as_str()
                .is_some_and(|s| s.contains("Test a pending edit"))
            {
                let changes = json!([{"kind":{"type":"update","movePath":null},"path":"example.txt","diff":"@@ -1 +1 @@\n-before\n+after\n"}]);
                event(
                    "item/started",
                    json!({"threadId":th,"turnId":tid,"item":{"type":"fileChange","id":"edit1","status":"inProgress","changes":changes}}),
                );
                step = "file";
                serial += 1;
                emit(
                    json!({"id":serial,"method":"item/fileChange/requestApproval","params":{
                    "threadId":th,"turnId":tid,"itemId":"edit1","startedAtMs":chrono::Utc::now().timestamp_millis(),
                    "grantRoot":work,"reason":"Review a simulated file edit."}}),
                );
            }
        } else if method == "turn/steer" {
            assert!(p["clientUserMessageId"].is_string());
            let sent = json!({"type":"userMessage","id":"steer-input","clientId":p["clientUserMessageId"],"content":p["input"]});
            event(
                "item/started",
                json!({"threadId":th,"turnId":tid,"item":sent}),
            );
            event(
                "item/completed",
                json!({"threadId":th,"turnId":tid,"item":sent}),
            );
            step = "approval";
            serial += 1;
            emit(
                json!({"id":serial,"method":"item/commandExecution/requestApproval","params":{
                "threadId":th,"turnId":tid,"itemId":"test-command","approvalId":"review","startedAtMs":chrono::Utc::now().timestamp_millis(),
                "command":"echo PERCH_FIXTURE","cwd":work,"reason":"An inert test. The provider runs no commands.","commandActions":[]}}),
            )
        } else if method == "turn/interrupt" {
            event(
                "turn/completed",
                json!({"threadId":th,"turn":turn(&tid,"interrupted")}),
            );
        }
    }
}
