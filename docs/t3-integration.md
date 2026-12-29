# Local T3 integration

Perch targets the desktop protocol used by T3 Code Nightly 0.1.19-nightly.20261228.6952 on Windows 11. The [host CLI](https://t3.codes/docs/cli) is the entry point for authentication. The [external tools](https://t3.codes/docs/outside-agents) can answer questions but do not grant command permissions. Perch uses the authenticated client protocol for this reason.

## Data flow

- Read the port from the current T3 home under `userdata/server-runtime.json`. Connect to IPv4 loopback only, with redirects and proxies disabled. While T3 is offline, passive checks never launch it. Open a thread or submit a prompt to request startup.
- Use the installed T3 CLI to issue a time-limited, named Perch session. A normal session uses `orchestration:read`, `orchestration:operate`, and `settings:write`. The latter allows T3 to expose project-scoped permissions. Diagnostic reads only request `orchestration:read`. Tokens stay in memory in Perch and are omitted from logs. T3 manages revocation and expiry.
- Fetch protocol 2 shell data from the [snapshot endpoints](https://github.com/pingdotgg/t3code/blob/main/packages/contracts/src/environmentHttp.ts). Follow [shell events](https://github.com/pingdotgg/t3code/blob/main/packages/contracts/src/orchestrationV2.ts) over an authenticated WebSocket. Refresh a bounded conversation on selection and on changes. A resync establishes a new notification baseline.
- Respect persisted section and order metadata. T3's transient drag positions, remote-only environments, local unsent outboxes and private UI filters cannot be inferred from another client. The target is the local sidebar, including its Working preference.
- Use T3's own Scratch project creation and thread launch. Send normal, steering and queued messages with distinct delivery modes. A timed-out operation can have succeeded. Perch retains the draft and asks you to check instead of retrying a write.
- A permission or question is matched to the live thread, provider session, request, prompt and options. Refresh it on submit. Private, missing, incomplete or unsupported requests stay in T3. Server-provided choices are preserved. File history uses T3's checkpoint diff, separate from a proposed change awaiting approval.

## Verification

`cargo test --lib t3` runs offline checks. With your T3 server already running, `cargo test --lib t3_read_only_inventory -- --ignored --nocapture` requests a short-lived read session and prints counts only.

The isolated integration tests use a throwaway T3 profile outside any Git repository. Set `PERCH_TEST_HOME` to that profile's root, put an empty `perch-test-only` marker file there, and run a separate T3 server for that profile. The tests intentionally reject the normal active profile. Run `cargo test --lib t3_isolated -- --ignored --nocapture`. They exercise the stream and manage a new empty thread without a prompt. Do not use a personal or shared profile for mutation tests.

## Compatibility

T3's desktop protocol evolves. When a Nightly update changes a contract, check the [client command implementation](https://github.com/pingdotgg/t3code/blob/main/packages/client-runtime/src/operations/commands.ts), update the adapter, then repeat the isolated tests. Perch must not write directly to T3's data store or infer an approval from an ordinary message.
