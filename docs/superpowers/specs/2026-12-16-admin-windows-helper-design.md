# Windup in admin windows: the elevated helper (Windows)

## Why

Windows keeps the input of an elevated window (Task Manager, an admin terminal, regedit) away from programs that are
not elevated (UIPI). Windup is not elevated, so while such a window is in front none of its shortcuts reach it, Steps
misses clicks in it, and its simulated Ctrl+V cannot reach it. The owner: "I really need it working everywhere. That
is the whole point of Windup."

## Goals

- Every Windup shortcut works while an elevated window is in front.
- Win+V and Win+Shift+V paste into elevated windows.
- Steps records clicks in elevated windows.
- Esc and the session keys work during a recording or Steps over an elevated window.
- No UAC prompt in daily use: set up by the installer, which is already elevated.

## Non-goals

- The secure desktop (UAC prompt, lock screen, Ctrl+Alt+Del): no program can reach it.
- Linux: UIPI does not exist there.
- Running Windup itself elevated (rejected: prompt at every start, everything it opens runs elevated, every bug becomes
  an admin bug, drag and drop from normal windows breaks).
- uiAccess (needs code signing, which Windup does not have).

## Anti-goals

- A way for any program to get admin rights through Windup. The helper must never type into an elevated window on a
  request alone.
- Anything that changes how Windup behaves over normal windows.

## Approaches considered

1. **Run Windup elevated.** Rejected (above).
2. **uiAccess.** Cleanest, but needs a signed exe; Windup is unsigned. Possible later.
3. **A small elevated helper (chosen).** The same `windup.exe`, started as `--helper` by a scheduled task that runs
   with highest privileges, so Windup starts it with no prompt. It does only input: watches keys, watches clicks
   during Steps, and presses Ctrl+V into elevated windows after a check.

## Design

**Process.** `windup.exe --helper` is elevated, shows nothing, opens nothing, makes no network use, starts no
programs. It lives only while a Windup is connected: it waits up to 60 s for one, and exits when the connection
closes. It exits at once if it is not elevated (a standard account gains nothing).

**Start.** The task is `\Windup helper <SID>`, no trigger, principal = the user's SID, `InteractiveToken`,
`HighestAvailable`, no time limit, ignore new instances, and a security descriptor that lets that user read and run it.
Windup runs `schtasks /run /tn <name>` at start (Windows, the main app only) and connects. If the helper goes away
Windup tries again later (a few times, backing off). No task, or no helper: Windup works exactly as before.

**Registration.** `windup --register-helper [SID]` writes the task XML to a temporary file and runs
`schtasks /create /xml /f`; `--unregister-helper [SID]` deletes it. The MSI runs them as deferred, non-impersonated
custom actions with `[UserSID]` (the user who runs the install; under the setup exe and the updater that is the person
at the machine): register after `InstallFiles` on install, upgrade and repair; unregister before `RemoveFiles` on a full
uninstall that is not an upgrade. Errors there are ignored: a missing helper must not fail an install. Development
builds: run `target\debug\windup --register-helper` once from an elevated prompt.

**Connection.** Two one-way named pipes per user and session (`\\.\pipe\windup-helper-<SID>-<session>-in` and
`-out`), made by the helper with `FILE_FLAG_FIRST_PIPE_INSTANCE`, remote clients rejected, a DACL for SYSTEM,
Administrators and the user, and a medium mandatory label so non-elevated Windup can open them. Each side checks the
other: the helper takes a client only if its executable is its own executable; Windup trusts a server only if its
executable is Windup's own. Messages are text lines, encoded and decoded by pure tested code in
`windup_core::helper`.

- Windup → helper: the three key tables (the same rows the hook uses) and the live session kind, on every change;
  Steps clicks on/off; paste `<hwnd> <trigger vk>`.
- Helper → Windup: key `<action> <hwnd>`; click `<button> <x> <y>` (Steps).

**Keys.** The helper runs the very hook Windup runs (`hotkey.rs`), filled with the tables Windup sent. It is installed
after Windup's, so it is called first: it fires and swallows the key, and Windup's own hook never sees that press.
Over normal windows nothing else changes. If the helper is gone, Windup's hook works as before. When it fires, the
helper lets Windup take the foreground (`AllowSetForegroundWindow` with Windup's pid), so the popup and the capture
can come up over an elevated window.

**Paste.** Windup decides per paste: if the target window belongs to a process it cannot open the token of (elevated)
and the helper is connected, it asks the helper; otherwise it pastes itself, as today. The helper pastes only if
`windup_core::helper::may_paste` says so:
- the helper itself fired Win+V or Win+Shift+V (the clipboard popup or Paste plain text) with that same window in
  front, at most 2 minutes ago, and no paste has used that press yet;
- it saw real (not injected) input at most 3 s before the request and not before that press: a key, or a mouse button
  (the helper watches the mouse from the popup press until the paste or the 2 minutes run out).

Programs cannot make input that is not marked injected, so a request alone never types. What gets pasted is the
clipboard, which any program can change anyway: the same as the user pressing Ctrl+V. The paste itself is the
existing `dispatch_paste_to_target`, run in the helper.

**Steps.** While a Steps session runs Windup asks for clicks; the helper's `WH_MOUSE_LL` hook forwards presses over
elevated windows (checked off the hook thread), with their point. Windup feeds them into the same `Trigger::Click`
stream, dropping one that matches a local click (same button, same point) within 100 ms, in case its own hook saw it
too.

## Found while building

- Over an elevated window Windup cannot take the keyboard for its overlay, even after the helper's
  `AllowSetForegroundWindow`: Esc did nothing until the overlay was clicked. Windup now asks the helper (`focus`
  request) to attach to the foreground thread and focus the window, only ever a window of Windup's own process.
- With the helper in play Windup crashed in `nvoglv64.dll` (NVIDIA's OpenGL and Vulkan driver), a call into an
  unloaded DLL. Windows now uses the DirectX 12 backend only.
- A Windup that opens a pipe only to see whether the helper is there uses up its one connection: it never does.

## What is left to the builder

Names of modules and functions; retry timings; the exact SDDL; whether the click elevation check uses the window under
the point or the foreground window. Testing on the owner's machine: Task Manager and an admin terminal in front, for
Win+V paste, Win+Shift+V, Print Screen, Ctrl+Shift+S, the colour picker, Video with Esc, Steps clicks.
