# Perch 0.1.0 on Windows 11

Tested locally on December 29, 2026 with Windows 11 x64 build 26300, stable Rust 1.100.1 (MSVC) and T3 Code Nightly 0.1.19-nightly.20261228.6952.

## Results

The full run passed **81 tests**. The 64 library checks include Windows hardware and T3 integration tests. The application has 14 state and layout checks. Three native tests exercise the actual Windows program. Formatting, Clippy with warnings denied, and the locked release build also passed. The [guide](../README.md#build-and-verify-from-source) has the PowerShell commands.

The packaged executable passed all three native tests separately. Each launch checked that its bytes matched the release build. The package is a portable, unsigned Windows executable. It adds no startup entry.

## Public Windows download

The [v0.1.0 download](https://github.com/CoryFishi/Perch/releases/tag/v0.1.0) is a separate x64 build of the same Rust source. It includes the Visual C++ runtime and remaps local build paths. The executable is 10,097,152 bytes (9.63 MiB). Its SHA-256 is `78d519e5c3e50fb628049b2caf3146de3a4dc9b826ac9b05054eb3cfbb1156b3`.

The release configuration passed 79 checks. Two tests require exclusive access to Perch and were left out while another instance was running. The upload binary passed read-only T3, Spotify and Windows sound discovery. Its seven demo screenshots matched the reviewed images byte for byte. The Windows import table showed no external Visual C++ runtime DLL dependency.

## Original local build and idle sample

The original local executable used for all 81 checks was 9,949,696 bytes (9.49 MiB). Its SHA-256 was `E508A60739F956E8F8C2F33949A0CD9E8761D169C09E88D92DEFBBBD32231F5F`.

I launched the copy in `dist` in normal mode. The process connected to the local Nightly server. Its 462 × 46 window was hidden while a full-screen app was in front. From 11 to 79 seconds after launch, Windows reported a working set of 34.1 to 35.1 MiB and 12.9 to 13.4 MiB of private memory at the sample points. CPU time rose by 0.234 seconds over 68.09 seconds of wall time, about 0.34% of one logical processor. Peak working set through startup was 67.1 MiB. This short sample covers an idle, connected bar. Expanded panels, active agents and long diffs can use more resources.

## What ran against this PC

| Area | Evidence |
| --- | --- |
| T3 discovery | Read-only inventory of 20 project rows, 1,048 listed threads, 12 providers and 49 model choices. The diagnostic saw zero outstanding requests. Counts depend on the snapshot. |
| Sidebar order | Compared the Rust ordering to [T3's thread-list logic](https://github.com/pingdotgg/t3code/blob/main/packages/client-runtime/src/state/threadList.ts) using the same local data. All 1,048 section and position pairs matched. The local list had one Active, two Working and 1,045 Settled entries. A separate comparison covered 8,400 generated entries across three ordering modes, including pins, groups and snoozes. |
| Windows desktop | Centered a transparent test window on all three 1920 × 1080 monitors, including the one left of the primary display. Screen-sized test windows triggered suppression and allowed explicit reveal. Perch also hid its passive window during an actual full-screen session. |
| Shortcut and navigation | Registered and released Ctrl + Alt + Space, sent a targeted hotkey message and tray callback, navigated Threads, Scratch, Sound and Settings, changed layouts and checked the actual Windows hit region around the Floating pill and gap. |
| Windows sound | Detected five outputs. Read the default recording endpoint mute and master level. The available app groups varied between three and five. Activated the output policy interface and adjusted and restored a new, silent, nonpersistent Windows audio session. |
| Media | Queried Windows media sessions. No Spotify session was present. The bar left the other player alone. Automated cases cover Spotify session selection, transport capabilities, paused music and unavailable or stalled controls. |

The local ordering comparison exercised the list data. Remote environments, transient drag state, collapsed groups, desktop-only filters and unsent desktop drafts can differ. Pins, group changes and snoozes were covered by generated scenarios and isolated work. The comparison did not read text from the desktop UI. No real conversations appear in the screenshots or repository.

## Work performed in isolation

The [fixture provider](../examples/fixture_provider.rs) answers a small set of scripted messages inside disposable Nightly profiles. It never contacts a model or executes the displayed commands. The test host uses temporary homes, loopback ports, a temporary Git checkout and a Windows job that closes its children.

- Typed a prompt into the real Scratch composer and submitted it with Enter. The isolated server delivered the expected text once to the offline provider. Back and Escape returned the bar to its compact size.
- Created a thread, pinned and unpinned it, snoozed and woke it, settled and reopened it. Started a project task in plan mode in a separate worktree. Verified the original checkout was untouched and the changed lines appeared in a checkpoint diff.
- Steered an active turn. Received a command request with four decisions, declined, rejected a stale response, answered the subsequent question and saw the completion. Queued more work, stopped the intended turn and rejected a repeated stop against the next turn.
- Retrieved a proposed edit before approval and declined it. Tested the scope of session and project grants with synthetic requests. No remembered permission was granted to a real project.
- Tested cold startup, reconnection, stale approvals and alerts for new approvals, questions, failures and completions. A replacement launch function started a disposable Nightly backend. The real user desktop stayed running. Reconnection produced no duplicate alerts.
- Rendered seven [sample views](../README.md#screens-from-the-app) from the portable executable. Checked dimensions and nonempty pixel content and inspected the resulting images. Native UI input went only to the test child on an inactive Windows desktop.

## Boundaries

No test edited an existing thread or granted a real permission. Playback, microphone mute, system volume and output selection were left alone. No paid prompt ran. Physical shortcut input, opening an actual T3 desktop from a cold start, switching into a real thread via its deep link, listening to the chime, controlling a live Spotify player, switching physical outputs and changing hardware mute or master volume remain manual checks. Private requests and sign-in stay in T3. The Nightly client protocol and the Windows output policy interface can change.
