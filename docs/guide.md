# Using Perch

Every control in the bar and how it behaves. For the download and a short tour, see the [README](../README.md).

## Start here

Click the **bot → + New thread** or press **Ctrl + Alt + Space**. A fresh draft starts in Scratch. Use **Environment** and **Project** at the top to choose where to work. Click the model name inside the text box to pick a provider profile, then type a prompt and click the **arrow** or press **Enter**. **Shift + Enter** inserts a line. **Esc** closes a menu, goes back or collapses the bar. When you collapse it, Perch tries to return focus to the previous window.

Use the local **T3 Code Nightly** desktop app for agent work. Sound controls run independently. To control Spotify, start playback in the Spotify desktop app. No Spotify sign-in is needed.

The app runs as your regular Windows user. It installs no service or startup entry. Launching it again reveals the existing bar. Right-click its **P** in the system tray to open Scratch, Threads, Sound or Settings, hide or show the bar, or quit.

## Controls

| Control | What it does |
| --- | --- |
| **Bot** | Open the local thread list. The number beside the bot counts running or waiting work. Search by title, group, project, folder or environment. |
| **Environment name** | Choose this PC or a linked machine. Start in Scratch or a project, or open a recent remote thread in T3. |
| **All projects** | Search projects by name or folder. Select one to filter the thread list, or use **+ New** beside it to start a thread there. Select **All projects** to clear the filter. |
| **Bell** | Show pending requests across every local project. Click again for all threads. |
| **+ New thread** | Start in Scratch or the filtered project. Choose **Environment** and **Project**, then click the model name for more settings. For a new Git worktree, turn on **Worktree** and optionally change the base from HEAD. |
| **Model name** | Choose a profile, model, reasoning level and permissions in one picker. Click **Done** to return to your draft. Local threads default to **Auto**. Linked machines use **Ask first**. |
| **Chat** | Read [formatted replies](screens/reply.png) with links, tables and code blocks. Web links open in your browser and file links show the file in File Explorer. Code blocks have **copy** and **wrap** buttons. Send a follow-up, steer the active turn or queue a separate one. When a turn is active, Enter steers. The buttons beside the arrow stop the turn or queue the message for after it. |
| **Paperclip** | [Attach files or pictures](screens/attached.png), or paste them into the text box with **Ctrl + V**. |
| **Microphone in the text box** | [Dictate](screens/dictating.png). Click the check mark or press **Enter** to add the words to your message, or **Esc** to discard the recording. |
| **Review** or **Question** | Review the details, choose a response and confirm a permission, or send answers. Closing the panel grants nothing. |
| **Changes** | See saved changes from T3 checkpoints. Use the arrows on large diffs to move through pages. |
| **Manage** | Pin, unpin, snooze, wake, settle, reopen, stop an active turn or open related threads. Stopping one turn lets the queue continue. |
| **Open icon** | Ask T3 Code to open the selected thread. Use this for private requests and full history. |
| **Song title** | Open [Music](screens/music.png) for the album cover, seeking, previous, next, shuffle, repeat and Spotify’s volume. Play or pause and next are also on the bar. When no song is available, it opens Spotify. |
| **Speaker** | Open Sound to switch outputs and adjust master and app volume. **Windows Sound** opens system settings. |
| **Sound → Windows default mic** | Click the row or switch to mute or unmute the default Windows input. Green means on, a red slash means muted, and gray means unavailable. |

## Projects and environments

Active rows show the project above the title and the T3 environment below it. Settled rows use the project icon for a compact history. Perch displays T3's artwork, chosen emoji, Lucide icon or colored initials. **No project** means the thread started in Scratch.

Open [Environments](screens/choose-environment.png) from **New thread**, or click the machine name in **Threads**. Choose a [linked machine](screens/desktop-projects.png), then **+ Scratch** or **New** next to a project. From an existing draft, click **Choose** to move the prompt. Check the [machine and project](screens/remote-project.png), type your prompt and click the arrow. After T3 accepts it, [Open in T3](screens/remote-started.png) takes you to that thread for replies and approvals.

Seeing a machine in T3 Desktop means you can browse its cached shortcuts. To start work there, ask T3 on this PC to link the machine for new threads. Approve the link card with **Ask first** or broader access and refresh Environments. A read-only link allows browsing only. If the machine is [offline](screens/remote-offline.png), the prompt stays in Perch.

If T3 rejects a plain HTTP address for a Tailscale IP, use the machine’s full MagicDNS name ending in `.ts.net` and the same T3 port in the link card. Check that the name resolves to the intended machine. A working HTTPS address is another option.

The [remote model picker](screens/remote-model.png) uses the profiles, models and reasoning levels advertised by the destination. **Machine default** lets T3 select the model there. Perch remembers explicit choices separately for each machine. Remote launches use **Ask first**, even when the link allows more. T3 identifies these prompts to the agent as sent through its tools.

The project list filters existing threads. **+ New** opens that project's draft directly, including when you have text in Scratch. The keyboard shortcut opens Scratch or resumes an unfinished draft. To move a prompt, use **Project** inside the composer. If the destination already has a draft, Perch restores it and keeps the original under its previous project. Drafts and their settings stay in memory until you quit.

## Provider profiles

The [model picker](screens/model.png) shows T3's profile names, colored initials, visible models and favorites. Opening the picker refreshes the local list while T3 is running. Select a linked machine or refresh its project page to reload its remote list. Type a profile name, initials or model name to search across accounts. Selecting a profile filters the list. Clicking a model sets the account for the thread. The [composer](screens/selected.png) shows both before you send.

Perch remembers the profile, model and reasoning level of the last message T3 accepted through the bar, including follow-ups and queued messages. Steering, browsing and failed sends leave that preference unchanged. The next fresh Scratch or project draft uses it, even after a restart. Existing threads and unfinished drafts keep their own choices.

Perch matches the exact profile within the same T3 environment. If that combination is unavailable, a new draft uses its project or T3 defaults. If only the reasoning level is missing, the model stays selected. Worktree settings still come from the project. **T3 default** restores the environment’s model and reasoning for the current draft. Manage accounts, favorites and hidden models in T3.

## Attachments and dictation

You can attach up to 100 files to a message. T3 accepts pictures up to 10 MB each and other files up to 50 MB. A message can be files alone. Perch reads a file again when you send it, so the agent gets its current contents. Attachments wait with their draft and are sent only to T3 on this PC. T3 doesn't accept them for a linked machine.

Dictation uses the speech model, language, custom words and microphone order you chose in T3 under **Settings → Voice**. T3 must be running and a model must be installed. Perch adds the words at the cursor and never sends them for you. Opening another thread or closing the panel ends the recording and keeps the words in the draft you spoke them for. If T3 can't transcribe a recording, click **Try again**.

## Voice

Turn on **Voice** in Settings, then hold **Ctrl + Alt + V**, speak and let go. Perch shows its answer under the bar and most answers are read aloud. Hold the key again to interrupt it, or click the line to dismiss it.

| Say | What happens |
|---|---|
| “What needs me?”, “What’s running?”, “What finished?”, “What failed?” | Names up to three threads. |
| “Open the README thread” | Opens the thread whose title fits best. |
| “Read it”, “Read the mixer thread” | Reads the last reply. Code and tables are described. |
| “What’s it asking?” | Reads a question and its options, or what an agent wants permission for. |
| “Option two”, “Choose the first one” | Marks that answer. Click **Send answers** to send it. |
| “Keep going”, “Say that again”, “Stop” | Continues a long reply, repeats or stops. |
| “Reply, use the second option”, “Tell the mixer thread to add tests” | Writes the reply in the thread and reads it back. |
| “New thread in Perch, fix the mixer” | Writes a new thread and reads it back. Without a project, it goes to Scratch. |
| “Send it”, “Cancel” | Sends or clears what was read back. |
| “Skip this song”, “Pause the music”, “Shuffle on”, “What’s playing?” | Controls Spotify. |
| “Volume 40”, “Turn it down”, “Turn Spotify up” | Changes the volume. |
| “Mute my mic”, “Switch to my headphones” | Mutes the microphone or changes where sound plays. |
| “Show my threads”, “Open settings”, “Close” | Opens or closes a panel. |
| “What can I do?”, “What can I say?”, “Help” | Gives a few examples. |

“It” means the last thread you talked about or opened. Titles, projects and outputs match when speech recognition gets a letter or two wrong. If two fit equally well, Perch names both and does nothing.

Say “send” or “send it” to send a draft. “Yes” and “go ahead” don’t send. If the draft changed after Perch read it back, Perch doesn’t send it. After five minutes, Perch reads the draft again first. A reply to a working thread is queued. A new thread uses the model and permissions Perch reads back. Voice never starts one in **Full access**. Choose that with a click.

Permissions always need a click. Voice can mark an answer to a question, but only **Send answers** sends it. If you mute your microphone, unmute it in **Sound** before you talk to Perch again.

The microphone is open only while you hold the key. T3 turns the recording into text with the speech model you chose for dictation, so T3 must be running. Perch tries to match the words on your PC first. If you hear “I heard…” followed by the wrong words, check the microphone, language and custom words in **T3 → Settings → Voice**.

Under **Reads with** in Settings, [choose who reads](screens/voices.png). Windows voices work straight away. The six natural voices sound less robotic. Choosing one downloads 137 MB from GitHub and the Python package site, once, into `%LOCALAPPDATA%\Perch\voices`. They then run on your PC and nothing you hear is sent anywhere. If one can’t start, Perch uses the default Windows voice. To remove them, quit Perch and delete that folder.

**Reading speed** goes from **Slow** to **Faster**. Under **Read aloud**, **Short** reads the start of a reply and waits for “keep going”. **Off** shows the answers without speaking.

Spotify pauses while you hold the key and until Perch finishes its answer, then plays again. Music that was already paused stays paused, and “pause the music” keeps it that way. Turn this off with **Pause Spotify for voice** in Settings.

### Help with missed questions

With **Voice** on, you can turn on [**Retry unclear commands with AI**](screens/voice-assist.png) in Settings. It’s off by default. If Perch misses a short command like “Anybody looking for my input?”, it can ask [T3’s cleanup model](https://t3.codes/docs/text-generation) to match the words to a question. Choose a model in **T3 → Settings → Voice → Cleanup model** or use T3’s default text generation model. You can leave transcript cleanup off for regular dictation.

The model gets the missed transcript and a fixed list of questions. Perch leaves out the audio, dictionary, drafts and thread contents. The transcript itself can contain personal information. Depending on your T3 setup, it may leave your PC and incur provider charges. Dictation in the text box, commands Perch recognized and speech while a voice draft awaits confirmation skip this step.

The model can identify requests for examples, agent status, the current song, volume, microphone status or sound output. Perch looks up the answer on your PC. The model can’t send, approve, edit drafts or change audio. Hold the shortcut again or dismiss the line to ignore a pending answer. Perch remembers up to 16 matched phrases in memory so repeats are faster. Turning off the option or Voice clears them.

## Reasoning and permissions

Click the model name in [New thread](screens/scratch.png). In the [model picker](screens/reasoning.png), choose a level under **Reasoning** on the right and a permission mode along the bottom. Click **Done** to return to the draft. On narrow screens, hover over a profile badge to see the full name.

**Auto** uses the provider’s automatic approval policy. The other choices are **Ask first**, **Accept edits** and **Full access**. Hover over a choice for details. A permission change stays with the draft. New local drafts start in Auto, regardless of the T3 desktop default.

A check marks the selected level. **Default** marks the model's default when T3 reports one. Project and thread settings can override that default. Some providers call this control **Thinking Level**. If your Claude prompt contains the word *ultrathink*, remove it to change the level manually.

In an [existing thread](screens/followup.png), click the model name to set the effort for your next message. While a turn runs, the [model settings](screens/effort.png) apply to the next queued message. Steering keeps the running turn's effort. Existing thread permissions stay unchanged.

## Layout and alerts

Click the bot and then the gear. In [**Agent icon**](screens/agents.png), choose Pip, Byte, Scout or Owl. Pip starts with a lilac [idle face](screens/idle.png), uses green [chevrons while working](screens/working.png) and shows an [amber exclamation mark](screens/bar.png) when a request needs an answer. A new error also shows the attention face while its alert is visible. The icon dims when T3 is offline.

**Edge** opens a single panel flush with the top of the monitor. **Floating** leaves a small margin and shows a split view when the display is wide enough. Change the Scratch shortcut here if another program already uses it. The tray still works if the shortcut is off.

**Tuck away** hides the bar until you point at it. **Sliver** leaves a thin edge at the top of the screen, with an amber mark when an agent needs you. **Status tab** leaves a small tab that counts running and waiting threads. Rest the mouse on either to bring the bar out. It goes back shortly after you leave, and stays out while a panel or an alert is open. The shortcut and tray work as usual. The slide follows **Animation effects** in Windows Settings, and Liquid glass skips it.

**Glass** changes what is behind the bar. **Blur** softens the windows underneath. **Liquid** bends and lights them like a piece of glass. It uses more memory and some graphics power, and it keeps Perch out of screenshots and screen shares because it has to capture the screen behind itself. That picture never leaves your PC and is not saved. If Liquid cannot run, Perch shows Blur. **Off** uses solid colors, and so does turning off **Transparency effects** in Windows Settings before launch.

Perch moves one bar between screens and follows the mouse, no click needed. An open panel stays where it is until you close it. To keep the bar on one screen, choose it under **Monitor**. If that monitor is disconnected, the bar follows the mouse until it returns. Full-screen apps suppress the compact window and alert sounds. The shortcut can still summon Scratch. The temporary alert shows the thread that completed, failed or needs a decision. Click the alert to open it. Turn the sound off or try the soft cue in Settings.

## Music during calls

**Quiet Spotify on calls** in Settings is on by default. When Teams starts a call, Perch pauses Spotify and resumes it a few seconds after the call ends. During a Discord call, it turns Spotify down to 30% of its volume and puts it back afterward. Music that was already paused stays paused. If you press play or change Spotify’s volume during the call, Perch keeps your choice.

Perch counts Teams or Discord as being on a call while it is using a microphone. It reads this from the Windows list of audio sessions and never opens the microphone or contacts either app. A microphone test or an empty Discord voice channel also counts. Calls in a browser do not. Quitting Perch restores the volume but leaves paused music paused. If Perch is closed by force during a Discord call, turn Spotify back up in **Sound**.

## Screens from the app

These examples use simulated projects, profiles, threads, music and devices. [Scratch](screens/scratch.png), [Threads](screens/activity.png), [Environments](screens/environments.png), [Projects](screens/projects.png), [Selected project](screens/float-filtered.png), [Question](screens/float-question.png), [Music](screens/music.png), [Sound mixer](screens/mixer.png) and [Settings](screens/settings.png) show the other controls. The Windows region clips the area beside and under the Floating pill after rendering.

![Floating view with a proposed edit and the available permission choices](screens/float-edit.png)

## How your work is handled

- Opening the bar, browsing its last in-memory list, changing audio or writing a draft leaves a closed T3 alone. Opening a thread or submitting work can launch T3. A fresh Perch session has no cached list until it connects.
- **Auto** can approve actions without prompting you. To review protected actions yourself, choose **Ask first** in the model picker before starting the thread. **Full access** requires an explicit selection and displays a warning in the composer.
- The app uses T3's own agent accounts and permissions. Real prompts run real work and can incur provider charges. If a send times out, check the thread in T3 before trying again.
- Review cards use T3's permitted choices. Session and project approvals may affect future actions. Perch displays warnings and checks that the same request and proposed edit are still live before sending a decision. If T3 supplies paths without a patch, the card says so. Secret, sign-in and unsupported requests stay in T3.
- Perch saves the layout, glass, monitor, shortcut, alert sound, call setting, voice settings, agent icon and model preferences in `%LOCALAPPDATA%\Perch\settings.json`. Each preference contains only the environment, profile and model identifiers plus an available reasoning option. Unsent text, attachments and recordings are held in memory and lost on exit. T3 stores work you submit. A copy button writes the selected message, code block or diff to your Windows clipboard.
- An agent chooses the links in its replies. Perch opens only http and https addresses, never launches a linked file and refuses network paths. It has no button to run a code block.

## Compatibility and recovery

Perch targets the local Windows installation of T3 Code Nightly. It reads the local profile in `%USERPROFILE%\.t3` or `T3CODE_HOME` and looks for the desktop in `%LOCALAPPDATA%\Programs\t3code`. **Settings → Reconnect** refreshes the connection and model list without launching a closed desktop. If an update changes Nightly's protocol, use T3 for work until the adapter is updated. Windows sound and Spotify operate independently.

The sidebar shows threads and projects from the connected local profile. The environment picker also shows saved machines. Their cached projects and recent thread titles can be incomplete or out of date. Open the machine in T3 and refresh the picker to update them. Perch sends remote launches through the local T3 server, which manages the links and credentials. A failed remote launch never reroutes the prompt to this PC. If the result is uncertain, check T3 for the thread before clicking **Allow retry** and the arrow. Private filters, transient drag positions, unsent desktop drafts and each client's collapsed groups may differ. Perch shows recent text and activity. Open T3 for older history, attachments and special tools.

The mic switch in Sound controls the default Windows input. An app with its own mute or a different input can behave differently. Perch records only while you hold the voice shortcut or the composer shows the level meter. The recording stays in memory, goes only to T3 on this PC and is discarded once it becomes text. Output selection targets the console and multimedia defaults and preserves the communications role. Some apps pin their own devices. If switching fails, use **Windows Sound**. The mixer lists Windows audio sessions on the chosen output, grouped by executable when possible. Spotify requires a desktop media session. A browser playing music is left alone. Songs, covers and positions come from Windows and are not saved. Spotify can turn off controls, such as skipping during an ad, and Perch grays them out. Playlists, search, the queue and liked songs stay in Spotify.
