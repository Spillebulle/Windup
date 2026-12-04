# Windup on Linux

2026-10-12

Windup works on Wayland and on X11, on every desktop. What differs between
desktops is how much each lets an application do, so Windup looks at what
the desktop offers when it starts and uses the best route there is. This page
says what that means on yours, and how to bind the shortcut where you have to.

## What works where

| | Super+V | Watches the clipboard | Popup | Pastes into your window |
|---|---|---|---|---|
| **COSMIC** | by itself | yes | at the cursor | yes |
| **KDE Plasma 6** | asks on first start | yes | at the cursor | yes, or asks once |
| **Sway, Hyprland, river, Wayfire, labwc, niri** | bind once (Hyprland asks) | yes | at the cursor | yes |
| **GNOME 48+** (Wayland) | asks on first start | best effort, through XWayland | middle of the screen | asks once |
| **GNOME before 48** (Wayland) | bind once | best effort, through XWayland | middle of the screen | asks once |
| **Any X11 session** (XFCE, MATE, Cinnamon, i3, Openbox…) | by itself | yes | at the cursor | yes |

"Asks" is the desktop's own permission dialog (an XDG portal). Windup asks
for two things at most: to bind its two shortcuts, and to press Ctrl+V for
you where the desktop has no other way to let it. The second permission is
remembered across logins on desktops that support that.

GNOME is the one desktop that keeps the clipboard and the overlay layer to
itself, so there Windup reads the clipboard through XWayland and opens the
popup as an ordinary window in the middle of the screen.

## Binding the shortcuts

Bind **Super+V** to `windup --popup` and **Super+Shift+V** to
`windup --paste-plain`. If Windup is not running, either command starts it.

### COSMIC

Windup adds both shortcuts to COSMIC's custom shortcuts the first time it
starts, as "Clipboard history" and "Paste plain text"; they show in Settings →
Keyboard → Keyboard shortcuts → Custom shortcuts, where they can be changed or
removed. It does this once, and never takes a key you have already bound: if
Super+V does something else on your machine, bind `windup --popup` to another
key there. To have Windup check again, delete
`~/.config/windup/cosmic-shortcuts`.

### GNOME

GNOME 48 and newer ask on Windup's first start; accept. Older GNOME:
Settings → Keyboard → View and Customise Shortcuts → Custom Shortcuts → **+**.
GNOME uses Super+V for the notification list, so first move that one
(System → Show the notification list) to another key.

### KDE Plasma

Plasma asks on Windup's first start; accept. Plasma's own clipboard
(Klipper) also wants Meta+V: in System Settings → Keyboard → Shortcuts →
Klipper, clear "Show clipboard items at mouse position" first. To bind by
hand instead: Shortcuts → **Add New** → Command or Script.

### Sway and i3

```
bindsym Mod4+v exec windup --popup
bindsym Mod4+Shift+v exec windup --paste-plain
exec windup --background
```

(On i3, an X11 window manager, Windup grabs the keys itself and only the
`exec` line is needed.)

### Hyprland

Hyprland's portal asks on first start. Or:

```
bind = SUPER, V, exec, windup --popup
bind = SUPER SHIFT, V, exec, windup --paste-plain
exec-once = windup --background
```

### niri

```
binds {
    Mod+V { spawn "windup" "--popup"; }
    Mod+Shift+V { spawn "windup" "--paste-plain"; }
}
spawn-at-startup "windup" "--background"
```

### river

```
riverctl map normal Super V spawn 'windup --popup'
riverctl map normal Super+Shift V spawn 'windup --paste-plain'
```

### labwc, Wayfire and others

Any key binding that runs a command will do: run `windup --popup` and
`windup --paste-plain`.

## Screenshots

Bind **Print** to `windup --capture`, which opens the capture bar, and
**Ctrl+Shift+S** to `windup --screenshot`, which takes a screenshot at once. Where
Windup binds the other two shortcuts for you (COSMIC, KDE, GNOME 48 and newer,
Hyprland, X11), it binds these two the same way.

Windup photographs the screen first and draws the capture bar over the photo,
so which route it takes depends on the desktop:

| | Takes the picture with | Finds windows to pick with |
|---|---|---|
| **COSMIC, Sway, Hyprland, river, Wayfire, labwc, niri** | the compositor's screencopy protocol | Sway and Hyprland: their IPC; the others: edge detection |
| **KDE Plasma 6** | KWin's ScreenShot2 interface | a KWin script Windup loads for the moment |
| **GNOME** | the screenshot portal, which asks once | edge detection |
| **X11** | the X server directly | the window manager's window list |

- **KDE and the AppImage.** KWin only lets a program it recognises use
  ScreenShot2, and it recognises the installed package. From the AppImage,
  Windup falls back to the portal, whose dialog appears every time.
- **Edge detection** means Windup looks for the edges of windows in the
  picture itself. It is a good guess, not the compositor's own list, so
  drag an area when the edges matter.

Shortcuts you change in Windup's settings: on X11 they take effect at once. On
the desktops that bind them for you the key is registered once, when Windup
starts. Through the GlobalShortcuts portal (KDE, GNOME 48 and newer) a key
changed later is not registered again until you restart Windup, and the
desktop may need the old one removed in its own settings. On COSMIC, Windup
writes its defaults into Custom shortcuts once and never moves them again, so
change the key in COSMIC Settings, Keyboard, Custom shortcuts as well.

## Recording the screen

Bind **Super+Shift+R** to `windup --record`, which opens the capture bar ready
to record and, pressed again, stops the recording. Where Windup binds the
other shortcuts for you, it binds this one the same way. While a recording
runs there are three more commands, for desktops where you bind keys by hand:

| Command | Does | Usual key |
|---|---|---|
| `windup --record-pause` | Pause or resume | Super+Shift+P |
| `windup --record-stop` | Stop and save | |
| `windup --record-cancel` | Stop and throw the recording away | Esc |

Where the frames come from depends on the desktop:

| | Records with | The recording bar |
|---|---|---|
| **COSMIC, Sway, Hyprland, river, Wayfire, labwc, niri** | the compositor's screencopy protocol, no question asked | beside the recorded area |
| **KDE Plasma 6, GNOME** | the screen sharing portal, which asks once | KDE: beside the recorded area; GNOME: none |
| **X11** | the X server directly | beside the recorded area |

- **KDE and GNOME ask once.** The first time, the desktop asks whether Windup
  may share every screen; the answer is remembered, so it does not ask
  again. Stopping the sharing from the desktop's own indicator ends the
  recording.
- **The bar is never in the picture.** It sits just outside the recorded
  area, or on another monitor when there is no room. On GNOME and Weston
  there is nowhere to put it, so there is no bar: Super+Shift+R stops the
  recording.
- **The outline round the area** stays while recording, just outside it, and
  clicks go through it. A side at the edge of the screen has none, nor does
  any on GNOME and Weston.
- **Sound** (the computer's and the microphone's) needs PipeWire.

Esc always cancels a recording, where the desktop lets Windup hear it:

- **X11, COSMIC, KDE, GNOME 48 and newer:** from anywhere. On COSMIC,
  Windup adds the recording's keys to Custom shortcuts while it runs and
  takes them out again afterwards; KDE and GNOME may ask once to let Windup
  have them.
- **Hyprland:** from anywhere with its GlobalShortcuts portal
  (xdg-desktop-portal-hyprland), which may ask once; without it, as Sway.
- **Sway, river, niri, labwc, Wayfire:** only while the recording bar has
  the keyboard. Bind Esc, or another key, to `windup --record-cancel` to
  cancel from anywhere.
- **GNOME before 48, Weston:** Esc does not cancel, as there is no bar to
  press it on. Bind `windup --record-cancel`.

The Video settings pane says which of these applies on your desktop.

## Steps

Bind **Super+Shift+G** to `windup --steps`, which starts recording steps at
once and, pressed again, stops and opens the review. While a session runs,
**Super+Shift+X** takes a step by hand. Where Windup binds the other
shortcuts for you, it binds these the same way; elsewhere:

| Command | Does | Usual key |
|---|---|---|
| `windup --steps` | Start recording steps, or stop and review them | Super+Shift+G |
| `windup --step` | Take a step | Super+Shift+X |
| `windup --steps-stop` | Stop and review; does nothing to a recording | |
| `windup --record-pause` | Pause or resume, Steps or a recording | Super+Shift+P |
| `windup --record-stop` | Stop whichever is running | |
| `windup --record-cancel` | Throw the steps or the recording away | Esc |

Each step is a picture of the monitor under the pointer, with a marker where
the pointer was. Where the picture and the pointer come from depends on the
desktop:

| | Takes the picture with | The marker |
|---|---|---|
| **COSMIC**, and wlroots desktops with ext-image-copy-capture | the compositor's image copy protocol | yes |
| **Hyprland** | the compositor's screencopy protocol | yes, from Hyprland's IPC |
| **Sway** | screencopy of the focused monitor, with the pointer painted in | no |
| **river, Wayfire, labwc, niri** with only the older screencopy | the compositor's screencopy protocol | no |
| **KDE Plasma 6**, installed package | KWin's ScreenShot2 interface, no dialog | yes, from a KWin script |
| **KDE Plasma 6** AppImage, **GNOME** | the screen sharing portal, which asks once | yes |
| **X11** | the X server directly | yes |

- **Sway** does not tell applications where the pointer is, so its steps
  show the pointer itself and no marker. The Steps settings pane says so.
- **KDE and GNOME ask once**, with the same grant as Video: answer it once
  and neither asks again. While a session runs, **GNOME shows its
  screen-sharing indicator** in the top bar, and so in every step's picture.
- **GNOME and Weston show no steps bar**, as for Video. Press the Steps key
  again to stop.
- **Esc** cancels and throws the steps away where it cancels a recording
  (see above): from anywhere on X11, COSMIC, KDE and GNOME 48 and newer, only
  from the bar on Sway and the other wlroots desktops.

### Clicks on Wayland

On X11 every click is a step with no setup. Wayland does not let
applications see clicks in other windows, so Windup reads the mouse and the
touchpad itself, and a tap on the touchpad counts as a click. It needs
permission to, one of two ways:

- **The `.deb`, `.rpm` and Arch package** install a udev rule,
  `/usr/lib/udev/rules.d/70-windup-pointer.rules`, which lets the person
  logged in at the screen read mice and touchpads. It never covers a
  keyboard, or any device that is also one. Nothing to do: it works as soon
  as the package is installed.
- **The AppImage** cannot install a rule. The Steps settings pane offers
  **Capture clicks too**, which asks for your password and adds your account
  to the `input` group. That group can also read the keyboard, which is why
  it is a choice and not the default. It takes effect after you log out and
  back in.

Without either, the Steps key still takes steps, and the settings say why
clicks do not. The Steps settings pane says which route your desktop uses.

### Exporting

The review exports to `Documents/Windup`, unless the settings name another
folder, as one of:

- **A web page** (the default): one HTML file with every picture inside it.
- **PDF**: one step per page.
- **Markdown**: `steps.md` and an `images` folder, in a folder of their own.
- **Images**: the numbered pictures, in a folder of their own.

Markdown and Images will not write into a folder that is not empty.

## Colour picker

Bind **Super+Shift+C** to `windup --pick-colour`. Where Windup binds the other
shortcuts for you, it binds this one the same way; COSMIC gets it the first
time a Windup that has it starts, as "Colour picker".

The picker works on a picture of the screen, taken as a screenshot is, so the
same permission covers both and the screen stands still while you pick. The
magnifier appears once the desktop says where the pointer is, which on
Wayland is as the picker opens or at the first movement.

## Starting at login

Turn on **Launch at login** in Windup's General settings. It writes
`~/.config/autostart/io.github.spillebulle.windup.desktop`, which every
desktop with a session manager reads. Window managers without one need the
`windup --background` line shown above for theirs.

Closing the settings window does not stop Windup: the history and the
shortcuts keep working. Run `windup` again, or pick Windup in the app menu,
to bring the window back.

## When something does not work

Start it from a terminal with logging, and look for the line that says which
route it chose:

```sh
pkill windup; RUST_LOG=windup=info windup
```

```
backend: Plan { host: Layer, watch: DataControl(Ext), paste: VirtualKeyboard, hotkeys: Command }
```

- **Super+V does nothing.** The binding is missing, or another program owns
  the key (Klipper, GNOME's notification list). Run `windup --popup` in a
  terminal: if the popup opens, it is the binding.
- **The popup opens in the middle of the screen on a desktop listed above as
  "at the cursor".** The compositor did not report the pointer until it
  moved. Move the mouse a little before pressing the shortcut; please report
  it with the log.
- **The entry is on the clipboard but was not pasted.** The paste permission
  was refused, or the window you were in does not accept Ctrl+V (terminals
  want Ctrl+Shift+V). Paste it yourself; it is already on the clipboard.
- **A password showed up in the history.** The password manager did not mark
  it secret. KeePassXC, Bitwarden and 1Password do by default. Windup also
  remembers each marked password while it runs, so a clipboard manager that
  keeps the text after the password manager quits (GNOME's, Klipper) does
  not sneak it in. Weston is the exception: it can replace the marked copy
  with its own before Windup has looked.

## No Flatpak, no Snap

Both sandboxes hide the clipboard and keyboard protocols from the apps
inside them, on purpose, and those protocols are Windup's whole job. The
`.deb`, `.rpm`, Arch package and AppImage are the ways to install it.

## Checking a new desktop

A short list to run through on a desktop Windup has not been tried on, in
the order things depend on each other:

1. `RUST_LOG=windup=info windup` prints a `backend:` line; note it.
2. Copy some text in another app. Open the popup: it is at the top.
3. Copy an image (a screenshot tool's "copy"). It shows with a preview.
4. Copy a password from a password manager. It does **not** show.
5. Open the popup over a text field, pick the second entry with the arrow
   keys and Enter. It is pasted there, and the field has focus again.
6. Same with the mouse, and with Escape and a click outside to dismiss.
7. Paste plain text from a web page into a rich editor: no formatting.
8. Close the settings window; the popup and history keep working.
9. Turn on Launch at login, log out and in: Super+V works straight away.
10. At a fractional scale (125 %, 150 %) the popup is sharp, not blurred.
11. On KDE and GNOME: `RUST_LOG=windup=info windup --record-test out.mp4
    --seconds 5` asks to share the screens, says the portal gave a restore
    token, and leaves a five-second `out.mp4`.
12. `windup --step-shot-test step.png` takes one step's picture of the
    pointer's monitor and prints where the pointer was in it (`pointer
    unknown` on Sway).
