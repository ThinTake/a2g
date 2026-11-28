//! CLI end-to-end (M2.5 gate): spawn `abusd` on an isolated endpoint,
//! connect a mock GUI app, then drive the real `abus` binary via
//! `assert_cmd` — `apps ls`, `inspect`, `state read`, `call` (inline /
//! `@file` / stdin), `undo` (+ superseded `-32004`), `events tail`,
//! window/workspace deferred stubs, and the offline exit-2 path.
//!
//! NOTE: the broker + mock app run on this test's tokio runtime while each
//! `abus` child is a separate OS process. `Command::output()` blocks the
//! calling thread until the child exits, so every child invocation goes
//! through `tokio::task::spawn_blocking` — running it inline would starve
//! the in-process broker while the child waits for a reply.

use std::time::Duration;

use assert_cmd::Command;
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_util::codec::{Framed, LinesCodec};

fn test_endpoint() -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\agentbus-test-{}-v1", std::process::id())
    }
    #[cfg(unix)]
    {
        let dir = std::env::temp_dir().join(format!("agentbus-cli-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("abusd.sock").to_string_lossy().to_string()
    }
}

fn abus() -> Command {
    Command::cargo_bin("abus").expect("abus binary")
}

/// `abus --socket <ep> --json <rest...>`
fn jargs(endpoint: &str, rest: &[&str]) -> Command {
    let mut c = abus();
    c.arg("--socket").arg(endpoint).arg("--json");
    for a in rest {
        c.arg(a);
    }
    c
}

/// `abus --socket <ep> <rest...>` (human mode, no `--json`).
fn hargs(endpoint: &str, rest: &[&str]) -> Command {
    let mut c = abus();
    c.arg("--socket").arg(endpoint);
    for a in rest {
        c.arg(a);
    }
    c
}

/// Run the child on a blocking pool thread and return its `Assert`.
async fn run_abus(cmd: Command) -> assert_cmd::assert::Assert {
    tokio::task::spawn_blocking(move || {
        let mut cmd = cmd;
        let out = cmd.output().expect("run abus");
        assert_cmd::assert::Assert::new(out)
    })
    .await
    .expect("blocking pool")
}

/// Run the child and parse stdout as a single JSON document (`--json` mode).
async fn stdout_json(cmd: Command) -> Value {
    let out = run_abus(cmd).await.success().get_output().stdout.clone();
    serde_json::from_slice(&out).expect("stdout must be a single JSON document")
}

fn manifest() -> Value {
    json!({
        "protocolVersion": "0.2.0",
        "appId": "studio.j2v.editor",
        "appName": "J2V",
        "appVersion": "0.9.0",
        "instanceId": "win-1",
        "pid": 34912,
        "windowTitle": "Launch",
        "focused": true,
        "capabilities": {
            "tools": [{
                "name": "timeline.seek",
                "description": "seek",
                "tier": "mutate",
                "defaultVisualMode": "telegraph",
                "executionMode": "sync",
                "undoable": true,
                "inputSchema": {"type": "object", "required": ["timestampMs"],
                    "properties": {"timestampMs": {"type": "number", "minimum": 0}}}
            }],
            "states": [{
                "name": "timeline.selection",
                "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
                "description": "sel",
                "schema": {"type": "object"},
                "revision": 14,
                "initialSnapshot": {"selectedClipId": "clip-intro", "playheadMs": 2400}
            }],
            "events": [{
                "topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
                "description": "render failed",
                "payloadSchema": {"type": "object"}
            }]
        }
    })
}

async fn send_line<S>(framed: &mut Framed<S, LinesCodec>, v: &Value)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    framed
        .send(serde_json::to_string(v).unwrap())
        .await
        .unwrap();
}

/// Read the next line that is NOT a heartbeat `a2g.session.ping` notification.
async fn next_non_ping<S>(framed: &mut Framed<S, LinesCodec>) -> Value
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        let line = tokio::time::timeout(Duration::from_secs(10), framed.next())
            .await
            .expect("timed out waiting for line")
            .expect("stream ended")
            .expect("framing");
        if line.contains("a2g.session.ping") && !line.contains("\"id\"") {
            continue;
        }
        return serde_json::from_str(&line).expect("valid JSON");
    }
}

#[cfg(unix)]
async fn connect_client(endpoint: &str) -> Framed<tokio::net::UnixStream, LinesCodec> {
    Framed::new(
        tokio::net::UnixStream::connect(endpoint)
            .await
            .expect("connect"),
        LinesCodec::new_with_max_length(16 * 1024 * 1024),
    )
}

#[cfg(windows)]
async fn connect_client(
    endpoint: &str,
) -> Framed<tokio::net::windows::named_pipe::NamedPipeClient, LinesCodec> {
    use tokio::net::windows::named_pipe::ClientOptions;
    Framed::new(
        ClientOptions::new().open(endpoint).expect("pipe connect"),
        LinesCodec::new_with_max_length(16 * 1024 * 1024),
    )
}

/// Mock GUI app: registers, then answers forwarded `invoke`/`undo` calls.
/// Undoable invokes mint `act-N`; undo always reports `reverted: true`.
async fn spawn_mock_app(endpoint: String) {
    let mut framed = connect_client(&endpoint).await;
    send_line(
        &mut framed,
        &json!({"jsonrpc": "2.0", "id": "reg-1", "method": "a2g.session.register",
            "params": {"manifest": manifest()}}),
    )
    .await;
    let reply = next_non_ping(&mut framed).await;
    assert_eq!(reply["result"]["registered"], json!(true));
    let mut n = 0u64;
    tokio::spawn(async move {
        while let Some(Ok(line)) = framed.next().await {
            if line.contains("a2g.session.ping") && !line.contains("\"id\"") {
                continue;
            }
            let v: Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
            let id = v.get("id").cloned().unwrap_or(json!(null));
            match method {
                "a2g.ui.locate" => {
                    send_line(
                        &mut framed,
                        &json!({"jsonrpc": "2.0", "id": id,
                            "result": {"targetRect": {"x": 120.0, "y": 240.0, "width": 80.0, "height": 32.0}, "cursorHint": "pointer"}}),
                    )
                    .await;
                }
                "a2g.tool.invoke" => {
                    n += 1;
                    send_line(
                        &mut framed,
                        &json!({"jsonrpc": "2.0", "id": id,
                            "result": {"status": "completed",
                                "resolvedInstance": "a2g://studio.j2v.editor/win-1",
                                "actionId": format!("act-{n}"),
                                "undoAvailable": true, "data": {"ok": true}}}),
                    )
                    .await;
                }
                "a2g.tool.undo" => {
                    let aid = v
                        .get("params")
                        .and_then(|p| p.get("actionId"))
                        .cloned()
                        .unwrap_or(json!(null));
                    send_line(
                        &mut framed,
                        &json!({"jsonrpc": "2.0", "id": id,
                            "result": {"reverted": true, "actionId": aid}}),
                    )
                    .await;
                }
                _ => {}
            }
        }
    });
}

#[cfg(unix)]
async fn spawn_broker(endpoint: String) -> tokio::task::JoinHandle<()> {
    let broker =
        abusd::broker::Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    if std::path::Path::new(&endpoint).exists() {
        let _ = std::fs::remove_file(&endpoint);
    }
    let ep = endpoint.clone();
    tokio::spawn(async move {
        let _ = abusd::transport::ipc_unix::serve_unix(broker, ep).await;
    })
}

#[cfg(windows)]
async fn spawn_broker(endpoint: String) -> tokio::task::JoinHandle<()> {
    let broker =
        abusd::broker::Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let ep = endpoint.clone();
    tokio::spawn(async move {
        let _ = abusd::transport::ipc_win::serve_pipe(broker, ep).await;
    })
}

async fn wait_for_bind(endpoint: &str) {
    #[cfg(unix)]
    for _ in 0..100 {
        if std::path::Path::new(endpoint).exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    #[cfg(windows)]
    {
        let _ = endpoint;
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}

#[tokio::test]
async fn cli_e2e_full() {
    let endpoint = test_endpoint();
    let srv = spawn_broker(endpoint.clone()).await;
    wait_for_bind(&endpoint).await;
    spawn_mock_app(endpoint.clone()).await;
    // Give the mock a moment to register before the CLI queries.
    tokio::time::sleep(Duration::from_millis(300)).await;

    // 3. apps ls --json contains the mock app.
    let list = stdout_json(jargs(&endpoint, &["apps", "ls"])).await;
    let apps = list["apps"].as_array().expect("apps array");
    assert!(
        apps.iter()
            .any(|a| a["instanceUri"] == json!("a2g://studio.j2v.editor/win-1")),
        "mock app missing in {list}"
    );

    // Human table has the §14 columns.
    run_abus(hargs(&endpoint, &["apps", "ls"]))
        .await
        .success()
        .stdout(predicates::str::contains("INSTANCE URI"));

    // 4. inspect --json + @focused alias + state read.
    let insp = stdout_json(jargs(
        &endpoint,
        &["inspect", "a2g://studio.j2v.editor/win-1"],
    ))
    .await;
    assert_eq!(insp["instanceUri"], json!("a2g://studio.j2v.editor/win-1"));
    assert!(insp["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == json!("timeline.seek")));

    let insp_focused = stdout_json(jargs(
        &endpoint,
        &["inspect", "a2g://studio.j2v.editor/@focused"],
    ))
    .await;
    assert_eq!(
        insp_focused["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );

    let st = stdout_json(jargs(
        &endpoint,
        &[
            "state",
            "read",
            "a2g://studio.j2v.editor/win-1/states/timeline.selection",
        ],
    ))
    .await;
    assert_eq!(st["revision"], json!(14));
    assert_eq!(st["snapshot"]["playheadMs"], json!(2400));

    // Unknown state → exit 1 with -32001.
    run_abus(jargs(
        &endpoint,
        &["state", "read", "a2g://studio.j2v.editor/win-1/states/nope"],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32001"));

    // 5. call --args inline → actionId; @file and stdin give identical shapes.
    let target = "a2g://studio.j2v.editor/win-1/tools/timeline.seek";
    let call1 = stdout_json(jargs(
        &endpoint,
        &["call", target, "--args", r#"{"timestampMs":2400}"#],
    ))
    .await;
    let _act1 = call1["actionId"].as_str().expect("actionId").to_string();
    assert_eq!(call1["status"], json!("completed"));

    let dir = std::env::temp_dir();
    let argfile = dir.join(format!("abus-e2e-args-{}.json", std::process::id()));
    std::fs::write(&argfile, r#"{"timestampMs":2400}"#).unwrap();
    let at_spec = format!("@{}", argfile.display());
    let call2 = stdout_json(jargs(&endpoint, &["call", target, "--args", &at_spec])).await;
    assert_eq!(call2["status"], json!("completed"));

    let mut stdin_cmd = jargs(&endpoint, &["call", target, "--args", "-"]);
    stdin_cmd.write_stdin(r#"{"timestampMs":2400}"#);
    let call3 = stdout_json(stdin_cmd).await;
    assert_eq!(call3["status"], json!("completed"));
    let _ = std::fs::remove_file(&argfile);

    // Bad args → -32602, exit 1, app untouched.
    run_abus(jargs(
        &endpoint,
        &["call", target, "--args", r#"{"wrong":1}"#],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32602"));

    // Stale expectedStateRevisions → -32009.
    run_abus(jargs(
        &endpoint,
        &[
            "call",
            target,
            "--args",
            r#"{"timestampMs":1}"#,
            "--expected-revisions",
            r#"{"timeline.selection": 1}"#,
        ],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32009"));

    // undo: invalid (never-issued) id → -32004 without app traffic.
    run_abus(jargs(
        &endpoint,
        &["undo", "a2g://studio.j2v.editor/win-1", "act-1"],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32004"));

    // undo the LATEST action (call3's) → reverted:true.
    let latest = call3["actionId"].as_str().unwrap().to_string();
    let undone = stdout_json(jargs(
        &endpoint,
        &["undo", "a2g://studio.j2v.editor/win-1", &latest],
    ))
    .await;
    assert_eq!(undone["reverted"], json!(true));
    // Re-undo of the same id is no longer the top → -32004.
    run_abus(jargs(
        &endpoint,
        &["undo", "a2g://studio.j2v.editor/win-1", &latest],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32004"));

    // 6. events tail --json: emit from a raw client, assert the line arrives.
    let bin = assert_cmd::cargo::cargo_bin("abus");
    let mut tail = tokio::process::Command::new(bin)
        .arg("--socket")
        .arg(&endpoint)
        .arg("--json")
        .arg("events")
        .arg("tail")
        .arg("a2g://*/*/events/render.*")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn tail");
    tokio::time::sleep(Duration::from_millis(800)).await;
    {
        let mut emit_conn = connect_client(&endpoint).await;
        send_line(
            &mut emit_conn,
            &json!({"jsonrpc": "2.0", "method": "a2g.events.emit",
                "params": {"topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
                    "timestamp": 7, "payload": {"jobId": "j-e2e"}}}),
        )
        .await;
    }
    use tokio::io::AsyncBufReadExt;
    let stdout = tail.stdout.take().expect("tail stdout");
    let mut reader = tokio::io::BufReader::new(stdout).lines();
    let line = tokio::time::timeout(Duration::from_secs(10), reader.next_line())
        .await
        .expect("tail timeout")
        .expect("read line")
        .expect("tail emitted a line");
    let ev: Value = serde_json::from_str(&line).expect("tail --json is NDJSON");
    assert_eq!(
        ev["topic"],
        json!("a2g://studio.j2v.editor/win-1/events/render.failed")
    );
    tail.kill().await.ok();
    let _ = tail.wait().await;

    // 7. Phase 5 live window/workspace surface.
    // `list-displays` is live on Windows, `-32008` stub elsewhere.
    #[cfg(windows)]
    {
        let displays = stdout_json(jargs(&endpoint, &["window", "list-displays"])).await;
        let arr = displays["displays"].as_array().expect("displays array");
        assert!(!arr.is_empty(), "expected at least one display");
        assert!(arr.iter().any(|d| d["isPrimary"] == json!(true)));
    }
    #[cfg(not(windows))]
    {
        run_abus(jargs(&endpoint, &["window", "list-displays"]))
            .await
            .failure()
            .code(1)
            .stderr(predicates::str::contains("-32008"));
    }

    // The mock app's pid (34912) has no real HWND: snap fails honestly with
    // -32008 (no fake success, no deferred stub).
    run_abus(jargs(
        &endpoint,
        &[
            "window",
            "snap",
            "a2g://studio.j2v.editor/win-1",
            "left-half",
        ],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32008"));

    // One slot with main-and-stack needs ≥2 windows → caller bug -32602.
    run_abus(jargs(
        &endpoint,
        &[
            "workspace",
            "tile",
            "main-and-stack",
            "a2g://studio.j2v.editor/win-1",
        ],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32602"));

    // Unknown snapshot → -32001 on every platform.
    run_abus(jargs(
        &endpoint,
        &["workspace", "restore", "pre-agent-session"],
    ))
    .await
    .failure()
    .code(1)
    .stderr(predicates::str::contains("-32001"));

    // No snapshots stored yet → empty list, exit 0.
    let snaps = stdout_json(jargs(&endpoint, &["workspace", "snapshots"])).await;
    assert_eq!(snaps["snapshots"], json!([]));

    // daemon status --json.
    let status = stdout_json(jargs(&endpoint, &["daemon", "status"])).await;
    assert_eq!(status["ok"], json!(true));
    assert_eq!(status["appCount"], json!(1));
    assert_eq!(status["brokerVersion"], json!("0.3.0"));

    // 7b. v0.3.0 CLI: `call --cursor click`, `cursor gesture`, and `record start|chapter|status|stop`.
    std::env::set_var("AGENTBUS_RECORD_BACKEND", "mock");
    let rec_dir = std::env::temp_dir().join(format!("abus-rec-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&rec_dir);
    let rec_out = rec_dir.join("cli_demo.mp4");
    let rec_out_str = rec_out.to_string_lossy().to_string();
    let rec_start = stdout_json(jargs(
        &endpoint,
        &[
            "record",
            "start",
            "--output",
            &rec_out_str,
            "--auto-zoom",
            "--trim-dead-air",
        ],
    ))
    .await;
    assert!(rec_start["recordingId"].as_str().is_some());

    let call_cursor = stdout_json(jargs(
        &endpoint,
        &[
            "call",
            "a2g://studio.j2v.editor/@focused/tools/timeline.seek",
            "--args",
            r#"{"timestampMs": 2400}"#,
            "--cursor",
            "click",
            "--reason",
            "Testing 2-phase cursor click",
        ],
    ))
    .await;
    assert_eq!(call_cursor["status"], json!("completed"));

    let gest = stdout_json(jargs(
        &endpoint,
        &[
            "cursor",
            "gesture",
            "a2g://studio.j2v.editor/@focused/states/timeline.selection",
            "--type",
            "circle",
            "--ink-trail",
            "--loops",
            "2",
            "--duration-ms",
            "50",
        ],
    ))
    .await;
    assert_eq!(gest["performed"], json!(true));

    let chap = stdout_json(jargs(
        &endpoint,
        &["record", "chapter", "Adding Spring Keyframes"],
    ))
    .await;
    assert_eq!(chap["title"], json!("Adding Spring Keyframes"));

    let st = stdout_json(jargs(&endpoint, &["record", "status"])).await;
    assert_eq!(st["active"], json!(true));

    let rec_stop = stdout_json(jargs(&endpoint, &["record", "stop"])).await;
    assert!(std::path::Path::new(rec_stop["timelinePath"].as_str().unwrap()).exists());
    assert!(rec_out.exists());
    std::env::remove_var("AGENTBUS_RECORD_BACKEND");
    let _ = std::fs::remove_dir_all(&rec_dir);

    // 8. Offline: bogus socket → exit 2 + hint.
    let bogus = if cfg!(windows) {
        r"\\.\pipe\agentbus-test-bogus-offline-v1".to_string()
    } else {
        "/tmp/agentbus-cli-test-bogus-offline/abusd.sock".to_string()
    };
    run_abus(jargs(&bogus, &["apps", "ls"]))
        .await
        .failure()
        .code(2)
        .stderr(predicates::str::contains("abusd is not running"));

    srv.abort();
    #[cfg(unix)]
    {
        let _ = std::fs::remove_dir_all(std::path::Path::new(&endpoint).parent().unwrap());
    }
}
