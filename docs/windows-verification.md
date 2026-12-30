# Perch on Windows 11

0.1.0 was tested locally on December 29, 2026 with Windows 11 x64 build 26300 and T3 Code Nightly 0.1.19-nightly.20261228.6952. The original build used Rust 1.100.1 (MSVC).

## 0.2.0 download

Checked on December 30, 2026 with Rust 1.101.0 (MSVC).

The [v0.2.0 download](https://github.com/CoryFishi/Perch/releases/tag/v0.2.0) is a separate x64 build of the same source. It includes the Visual C++ runtime and remaps local build paths. The executable is 43,325,952 bytes (41.3 MiB). Most of the growth since 0.1.0 is the pronunciation data for the natural voices. Its SHA-256 is `ec21b32009cf7a0499e13421ed464916f98f7367173d48d51b6552f86218225e`.

- All 230 checks passed: 124 library tests, 73 app tests, nine Windows UI tests, 14 T3 tests, and ten live tests of sound, voice and windows.
- The UI tests ran the download itself. The library, app, sound and voice tests also ran in the same build configuration, including all six natural voices.
- The Windows import table showed no external Visual C++ runtime DLL dependency. A search of the executable found no local user paths.

## Voice

Checked on December 30, 2026.

- Voice commands were tried with a real microphone, answered by the default Windows voice.
- The three files for the natural voices were downloaded and matched their hashes. All six voices made audio from a test sentence. The player was tested with silence.
- How the natural voices sound through Perch, and a PC without the Visual C++ runtime, were not tested.

## Music during calls

Checked with real calls on December 30, 2026, using the debug build.

- A Discord voice channel turned Spotify down from 27% to 8%. The volume was back at 27% after leaving.
- A Teams meeting with one person paused Spotify. Three checks over about ten seconds while muted still found the call. Spotify was playing again after leaving.
- The Windows microphone privacy record had stopped updating on this PC and missed the Discord call. Perch reads the live audio sessions instead.
- Teams recording through a web view, calls in a browser and changing the output during a call were not tried with real calls.

## One text box with attachments and dictation

The debug build passed its unit tests, the isolated T3 tests and all eight Windows tests on December 29, 2026.

- An isolated Nightly server took a picture and a text file on a new thread and on a follow-up, both without any text. The offline provider received both files each time.
- On an inactive desktop, a test clicked the paperclip, chose a file in the Windows picker and sent it. The [draft](screens/attached.png) stayed open behind the picker.
- The T3 on this PC transcribed a sentence spoken by a Windows voice with its local model. No microphone was opened, so [recording](screens/dictating.png) from a real one was not tested. Pasting from the clipboard was tested only below the user interface.
- Typing before T3 finished connecting used to stop when a notice above the text box disappeared. A test now checks that the text box keeps the keyboard through each change around it.

## Starting threads on linked machines

The local build passed 144 tests on December 29, 2026. These included 90 library tests, 48 app tests and six Windows tests of the packaged executable. Formatting and Clippy with warnings denied passed.

- Two isolated Nightly servers on loopback used separate disposable data directories and offline providers. A project launch reached the chosen folder, secondary profile and Extra High reasoning. Scratch used the peer’s default provider. Both used **Ask first**. No turn appeared on the local server.
- A retry in the same session returned the original thread. Switching sessions with the same draft initially created a duplicate. Perch now blocks that retry. The regression test checks that the peer has exactly one thread. Read-only and disconnected peers, a missing project, a missing profile and a mismatched destination each blocked work.
- The worker received the remote launch receipt and opened only the returned machine and thread through a substitute desktop launcher. The test did not open a real conversation. Editor tests covered two machines sharing project IDs, out-of-order selections, drafts with different text, remembered preferences and refreshing after linking.
- The packaged Windows app opened the composer via its hotkey, selected a linked machine, submitted Scratch with Enter and started a project thread with the Start button. The test checked the original user message separately from the provider input because T3 adds a tool provenance notice. Both providers received the exact synthetic prompt after that notice. Only the project used the secondary profile and Extra High. Perch saved those choices for the remote machine without changing the local default.
- Both installed copies matched the tested binary. The running bar used the existing startup path, reconnected to local T3 and reported all three expected environments. The user's preferences remained unchanged. All launch tests ran against disposable machines.
- Packaged rendering checks covered 35 sample screens. Screenshots of [linked projects](screens/desktop-projects.png), [a remote draft](screens/remote-project.png), [the model picker](screens/remote-model.png), [a receipt](screens/remote-started.png) and [an offline machine](screens/remote-offline.png) use simulated data.

## Earlier local environment discovery update

The December 29 build used Rust 1.101.0 (MSVC). All 135 checks passed, including 85 library tests, 45 app tests and five packaged Windows tests. Formatting and Clippy with warnings denied passed.

- On a PC with no server peer links or legacy saved-environments file, a read-only comparison initially returned one machine. The same test now finds all three expected names. It checked the environment and thread ID in each of 46 desktop links without opening any personal conversations or sending work.
- Cache tests covered updated and deleted records, a different profile, missing or mismatched stores, malformed values, compressed Unicode strings, project icons, archived entries and child threads. The cache is optional and gives Perch no authority to launch remote work.
- UI tests opened [Environments](screens/environments.png) from Threads and the [new thread picker](screens/choose-environment.png), selected the second remote machine and checked the destination on a thread click. A local project, remote project and their threads intentionally shared IDs. The unsent draft stayed local. A refreshed catalog or a local filter cleared a stale remote selection.
- Packaged tests rendered 31 sample screens, including the [Edge](screens/desktop-projects.png) and [Floating](screens/float-desktop-projects.png) remote project browsers. The installed and portable executables matched the tested build. The existing Windows startup shortcut still targets that installation. The running copy reconnected to T3 and the installed diagnostic reported three environments.

## Earlier local preferences and agent icon update

The December 29 build used Rust 1.101.0 (MSVC). All 127 checks passed, including 80 library tests, 42 app tests and five native Windows tests. Formatting and Clippy with warnings denied passed. The installed app and portable EXE matched the tested build. Perch reconnected from its existing Windows startup location. The public download remains unchanged.

- A Windows test started with the previous settings format in a disposable folder. Two offline profiles advertised the same model. The test chose the second account, **Extra High** and **Ask first**, then launched a project thread. After restarting the executable, the test submitted a fresh Scratch without opening the picker. Only the second account received the prompts. The second used **Extra High** and **Auto**.
- App and Nightly tests covered accepted launches, replies and queued messages, steering, failed sends, offline startup, unavailable profiles, changed reasoning levels, preserving project options and keeping unrelated drafts intact.
- Windows tests rendered 28 sample screens. They selected and saved all four [agent icons](screens/agents.png), opened Sound from the bar and toggled a simulated microphone. App tests checked that the bar no longer emits microphone commands and that the bot prioritizes decisions over work in progress.
- Long project lists in [Edge](screens/projects.png) and [Floating](screens/float-projects.png) showed a gap between the buttons and scrollbar. Hit tests confirmed the gap is outside the **+ New** button in both layouts.

## Earlier local model picker and Auto update

The December 29 build used Rust 1.101.0 (MSVC). All 119 checks passed, including 80 library tests, 34 app tests and five native Windows tests. Formatting and Clippy with warnings denied passed. The installed app and portable EXE matched the tested build. The Windows startup shortcut still launches the installed copy, which reconnected to T3 after restart. The public download remains unchanged.

- New threads use **Auto** even when the disposable T3 desktop defaults to **Ask first**. The packaged Scratch test verified the automatic reviewer and approval policy at the synthetic provider. The project test selected **Ask first** and **Extra High** in one visit to the [model picker](screens/permissions.png). Only the selected account received the message, with the expected project directory and both options.
- App tests clicked all four permission choices, reasoning and **Done** in the narrower Edge and Floating layouts. They covered draft restoration, resetting the model independently of permissions and returning to **Auto** on the next fresh draft. The [Full access warning](screens/unrestricted.png) remains visible when Worktree is enabled.
- The native tests rendered 25 sample screens on an inactive desktop. The isolated Nightly test confirmed that choosing different effort levels on follow-up and queued messages preserves the thread’s permission mode. The live profile received no test prompts or permission changes.

## Earlier local reasoning effort update

The December 29 build used Rust 1.101.0 (MSVC). All 116 checks passed, including 79 library tests, 32 app tests and five native Windows tests. Formatting and Clippy with warnings denied also passed. Both local copies matched the tested executable, and Perch reconnected to T3 from the existing Windows startup location. The public download remains unchanged.

- The read-only inventory found effort options on 24 of the 26 visible models across four profiles. It matched ten saved project levels against T3. The other two models had no reasoning control.
- In an isolated Nightly project, a synthetic provider received Extra High for the starting message, Low for a follow-up and High for a queued turn. The test verified the effort in both the turn request and the collaboration settings. The other account offered the same model and received no prompts.
- The packaged UI selected Extra High in the model picker and sent it to the chosen offline account in the selected project. Native tests exercised the separate composer menu and rendered 23 screens. App tests covered narrow monitors, changing profiles and preserving unrelated model options. The live profile was used only for read-only inventory and display checks.

## Earlier local provider and composer update

The earlier build passed all 107 checks on December 29. This included 76 library tests, 26 app tests and five native Windows tests. Formatting and Clippy with warnings denied passed. The two local EXEs matched that tested release build byte for byte. The existing Windows startup shortcut still points to the installed copy. The public release is unchanged.

- The read-only check found four active provider profiles. Their picker counts were 9, 5, 6 and 6 after T3's visibility settings were applied. The two accounts sharing a driver each had one separate favorite.
- An isolated Nightly backend supplied two synthetic accounts offering the same model. The Windows test opened the composer by hotkey, selected the environment and project, searched for the other account and clicked **Start**. Only that account received the prompt. The provider verified both the exact keyboard text and the project folder. The standalone Scratch test also passed.
- The packaged app rendered 18 sample views on an inactive desktop. Navigation tests opened both destination pickers, switched provider profiles and used **+ New** from the project list. State tests covered separate drafts, changing destinations, late acknowledgments and a removed model. No live model received a test prompt.

## Earlier local project and environment update

The earlier project and environment build passed 97 tests on December 29. The run included 73 library tests, 20 app tests and four Windows tests. Formatting and Clippy with warnings denied also passed. The executable used for the Windows tests matched both local copies byte for byte. The running instance used the path in the existing Windows startup shortcut and connected to T3 over loopback. The public download remains the original 0.1.0 build.

- Read-only checks found one connected environment, 19 named projects and one Scratch entry. The T3 asset service returned nine images. The other ten named projects used monograms. Synthetic tests covered saved and linked machine names, duplicate project names, changes to project icons and changing environments with an open draft.
- The Rust and T3 ordering comparison matched all 1,048 listed rows in the same snapshot. The result was two Active, one Working and 1,045 Settled. Perch counts top-level entries here. The larger settled count seen in the desktop UI was not reproduced from the server list.
- On the inactive desktop, the packaged executable navigated between environments, projects and Scratch, started a simulated project draft from the list and rendered 14 sample screens. A disposable Nightly server verified that refreshing projects preserved the connection for a pending approval. Linked machines were tested with sample metadata only.

## Original 0.1.0 results

The full run passed **81 tests**. The 64 library checks include Windows hardware and T3 integration tests. The application has 14 state and layout checks. Three native tests exercise the actual Windows program. Formatting, Clippy with warnings denied, and the locked release build also passed. The [guide](../README.md#build-and-verify-from-source) has the PowerShell commands.

The packaged executable passed all three native tests separately. Each launch checked that its bytes matched the release build. The package is a portable, unsigned Windows executable. It adds no startup entry.

## 0.1.0 public Windows download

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
- Rendered seven [sample views](guide.md#screens-from-the-app) from the portable executable. Checked dimensions and nonempty pixel content and inspected the resulting images. Native UI input went only to the test child on an inactive Windows desktop.

## Boundaries

No test edited an existing thread or granted a real permission. Playback, microphone mute, system volume and output selection were left alone. No paid prompt ran. Physical shortcut input, opening an actual T3 desktop from a cold start, switching into a real thread via its deep link, listening to the chime, controlling a live Spotify player, switching physical outputs and changing hardware mute or master volume remain manual checks. Private requests and sign-in stay in T3. The Nightly client protocol and the Windows output policy interface can change.
