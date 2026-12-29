# Perch for Windows 11

Perch is a small Rust desktop companion for T3 Code. From any app you can start a thought in Scratch, see which thread needs attention, review work and send a correction. Music and audio controls stay within reach even while T3 is closed. Perch is a working name.

## The daily workflow

1. A single compact bar sits at the top center of the display under the mouse, or of the monitor pinned in Settings. A missing pinned monitor falls back to the mouse and keeps the preference. Hold position during typing, clicks and slider drags. Recalculate after display or scale changes, including monitors with negative coordinates.
2. Clicking T3 shows the thread list. A configurable global shortcut, initially Ctrl+Alt+Space, opens an empty Scratch composer. Scratch remains the default after a project launch. A project picker, model selection and applicable workspace options are available before sending. Keep unfinished text on dismissal, layout changes and connection errors. Enter sends and Shift+Enter inserts a line. Escape closes the active menu, backs out or collapses. The tray provides a recovery path if the shortcut is taken.
3. T3 questions, approval requests, failures and completed turns briefly light the bar and play a soft cue. Show the thread and event type. Keep an outstanding count without reordering threads. Do not steal focus, repeat alerts on initial sync, or replay long backlogs on reconnect. Suppress passive overlays over full-screen games, videos and presentations. An explicit shortcut still opens the bar.
4. A mic button shows and toggles the Windows default recording endpoint's mute state. This is independent of Discord and does not imply that apps using a different input are muted. A speaker button opens output selection and per-app volume. A small Spotify area shows the current cover, track and artist, play or pause and next. Clicking the song opens a Music panel with seeking, previous, shuffle, repeat, Spotify’s volume and a shortcut to the desktop player. A seek applies only to the song it was made on.

## Two layouts

The [interactive design reference](../../concepts/windows-bar.html) uses simulated data. It makes no changes to T3 or Windows. The shipping app renders its own interface.

* **Edge** is the default. A dark strip meets the top edge and unfolds into one compact view. A thread replaces the list and Back restores it.
* **Floating** leaves a small margin above a rounded pill. When space permits, the expanded view shows a thread list beside the conversation or diff. On narrow screens it uses one pane.

Settings switch the layout without losing a draft, pending request or selected thread. Keep controls in the same order, with distinct icons and text for status. Use legible code, accessible keyboard focus, readable contrast, restrained transitions, and no constant redraw while idle. The bar should never block clicks in a large transparent rectangle.

## T3 behavior

* Mirror the user's T3 sidebar, including pinned, active, grouped, working where enabled, snoozed and settled threads. Match the connected server's order keys and the desktop's grouping, sort and visibility settings. Preserve stable identities across refreshes. Keep attention indicators separate from ordering. Compare the result to T3 on this PC and document any unsupported client-local views.
* Open a thread for its recent conversation, live activity, questions and file changes. Support replies, steering an active turn, queueing work, stopping a run, pinning, snoozing and waking, settling and reopening. Distinguish a steer from a queued message. Disable invalid actions for read-only children, moved threads and disconnected sessions.
* Present the request's actual command, working folder, explanation, file changes and scope when provided. Offer the same provider and permission choices T3 authorizes, including remembered grants when offered. Show the target scope before submission. Bind a decision to its original environment, thread and live request ID. A dismissal never grants permission. When content or capability is missing, make the limitation clear and offer T3. Do not replace a permission response with chat text. Remove stale choices on cancellation, resolution elsewhere or disconnect.
* Connect to an already-running local T3 instance. When it is absent, starting Perch, browsing a cached list or composing a draft must leave T3 alone. Launch the installed T3 desktop app only on a user's open-thread or send action. Wait for a usable connection. Never resubmit a start or message after an ambiguous failure without checking its outcome. Do not install a background service or change T3 preferences.

## Architecture and data

Use Rust, Iced and a small Win32 integration layer. Keep layout and state transitions separate from platform calls. The UI dispatches typed actions and receives snapshots or events. Background workers own the local T3 client, Windows media session and Core Audio objects. Avoid work on the UI thread during process launch, network calls and device enumeration. Use the installed media player through Windows media sessions, without requiring a Spotify account connection. Only target the Spotify session.

Use authenticated T3 client operations for full sidebar data, launch, messages and approvals. Isolate the Nightly-specific protocol and verify it against the installed version. Use supported CLI or MCP actions where they match the requested behavior. Use the minimum session scopes needed. Keep authentication data out of settings, command output, logs and source control. Do not edit the T3 database. Treat remote labels, commands, patches and replies as text. A change in a Nightly protocol must fail visibly and leave music and sound controls working.

Use Windows Core Audio for device state and session volume, confirming writes against the actual device. Switching the default output uses a version-sensitive Windows interface. Verify the selected endpoint and fall back to Windows Sound settings on failure. Do not imply that apps pinned to their own device were moved. Handle unplugged equipment, changing default inputs, missing Spotify, and inactive sessions. Do not open a microphone stream. Keep preferences per Windows user. No app analytics, network listener or new service is required.

## What counts as ready

* Test both layouts, keyboard paths, transitions, default Scratch, optional project selection, draft retention, and input across monitors. Check that the overlay can always be recovered or exited.
* Test the protocol with synthetic events for a busy project, group order, duplicate events, stale decisions, diffs, missing capabilities, errors and disconnects. Verify live reads against this machine without changing real work. Use an isolated server or fixtures for mutating tests. Do not launch a paid task or approve a real command as a smoke test.
* Check real Windows device discovery and Spotify integration where available. Simulate missing devices and media. Keep user playback, mute and volume unchanged after testing. Report exactly which behaviors were exercised on real integrations.
* Run format, lint, unit and integration checks. Build a Windows release, launch it, check memory and idle work, and provide the executable location, controls and known limitations. Any unverified part of sidebar or approval parity remains an explicit limitation.

## Reference points

T3 documents [external clients](https://t3.codes/docs/outside-agents) and [thread behavior](https://t3.codes/docs/thread-sidebar). The desktop uses [additional ordering rules](https://github.com/pingdotgg/t3code/blob/main/packages/client-runtime/src/state/threadList.ts) and [provider-specific approval choices](https://github.com/pingdotgg/t3code/blob/main/apps/web/src/components/chat/ComposerPendingApprovalActions.tsx). Microsoft documents [media controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssession), [session volume](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-isimpleaudiovolume) and [endpoint mute](https://learn.microsoft.com/en-us/windows/win32/api/endpointvolume/nn-endpointvolume-iaudioendpointvolume).
