# Changelog

## 0.4.13

- Windup uses much less video memory. On Windows with three monitors it went from about 450 MB to about 70 MB while it waits in the notification area. It asks the graphics driver for less on Linux too.
- On Windows, the capture bar, Screenshot and the colour picker open about twice as fast. The picture of the screen is now taken in about 25 ms instead of 70 to 130.
- On Windows, the other monitors no longer flash black when a capture or the colour picker closes, and a capture no longer comes up black now and then.
- On Windows, the frozen picture no longer moves down by a pixel when a capture opens.
- On Windows, "do not disturb" no longer turns on by itself while a capture is open.
- On Windows, the text in the clipboard popup no longer wobbles while you resize it.

## 0.4.12

- On Windows, Windup now works in windows that run as administrator, such as Task Manager or an admin terminal. Its shortcuts work while one is in front, Win+V and Win+Shift+V paste into it, Steps records clicks in it, and Esc closes a capture opened over it. Before, Windows kept those windows' keys and clicks away from Windup. The installer sets up a small helper for this that runs with administrator rights while Windup runs, so there is no prompt. It only watches the keyboard and mouse for Windup, and it pastes into an admin window only right after you chose something in Win+V or pressed Win+Shift+V yourself.
- On Windows, minimising the Windup window now puts it in the notification area. Minimised, its shortcuts used to stop working until the window was brought back.
- On Windows, Windup draws with DirectX 12 only. On some NVIDIA machines it could crash in the graphics driver.

## 0.4.11

- On Windows, a screenshot copied by Windup now pastes into terminal apps with Ctrl+V, for example into Claude Code in Windows Terminal. The picture also goes on the clipboard as a file, as with Win+Shift+S, so pasting into a folder makes a PNG of it.

## 0.4.10

- In Steps, the review list no longer draws each step over the picture of the one before it, so every picture and its caption can be read.

## 0.4.9

- New: a colour picker. Press Win+Shift+C (Super+Shift+C on Linux) and a magnifier follows the pointer, showing the colour under it with its hex and RGB values. Click to copy it, or press Esc to leave. It copies hex unless you choose RGB, HSL, HSV, CMYK or OKLCH in the settings.
- On Windows, the capture bar, the colour picker and the clipboard popup open much faster, also while other programs keep the PC busy. Their windows are now kept ready instead of being made when you press the shortcut, which uses some more memory.
- On Windows, the magnifier keeps up with the pointer. With several monitors it used to trail far behind.
- On Windows, Windup uses less of the processor while it waits in the notification area.

## 0.4.8

- The outline round the area stays while you record it, so you can see what is in the picture. It sits just outside the area, is never in the recording, and clicks go through it. A side that lies along the edge of the screen has no line, and GNOME does not allow one.
- On Linux, recording works again where the system has its own FFmpeg. The installed packages used that one instead of the FFmpeg that comes with Windup, and with FFmpeg 9.1, now in Arch and CachyOS, every recording stopped at once with "Recording stopped because the encoder failed."

## 0.4.7

- On Windows, Windup updates itself. It asks once whether it may look for new versions on GitHub; after that it checks a few times a day, tells you from the notification area when there is one, and "Update now" downloads it, installs it and starts Windup again. Windows still asks for permission, and an update waits for a capture or recording to be over.
- The General settings have an Updates section with the switch and "Check now". A copy that was unpacked rather than installed is shown the download page instead.

## 0.4.6

- On Windows, "Launch at login" works. Windup starts in the notification area when you sign in, without opening its window; the setting used to be saved and nothing more. If it was already on, start Windup once after updating.
- On Windows, the settings button on the capture bar opens the window when Windup is in the notification area.
- On X11, turning "Launch at login" on or off takes effect at once instead of the next time Windup starts.

## 0.4.5

- The Linux packages no longer ask for libxdo, which Windup stopped using some time ago. Fedora 45 ships a newer libxdo than the one asked for, so the `.rpm` could not be installed there, and Windup and the other Spillebulle applications stopped receiving updates through apt, dnf and pacman.

## 0.4.4

- Pictures in the clipboard popup and the Steps review stay inside their rounded corners; the square corners used to show past the outline.
- Pictures in the clipboard popup are no longer squashed into their square: a wide or tall picture shows its middle, cropped to fit.

## 0.4.3

- On Windows, closing the window no longer quits Windup when "Run in background" is on (it is by default): the shortcuts and the clipboard history keep working, and Windup has an icon in the notification area. Click it to open the window again, or right-click it for Open Windup and Quit Windup. Starting Windup again also brings the window back.

## 0.4.2

- Windup starts quickly again with a long clipboard history full of pictures. Pictures were stored inside the history file itself, uncompressed, so a few screenshots of several monitors made a file of gigabytes that Windup read in full before showing anything. Each picture is now a PNG file of its own beside the history, the pictures kept in memory are capped at 256 MB (the newest is always kept, and text always stays), and an old history file over 1 GB is set aside as `clipboard_history.too-large.json` instead of being read. Smaller history files from earlier versions are read as before.
- On Windows, starting Windup while it is already running brings up the running one instead of starting a second, which would have written the same history.
- On Windows, the screen no longer flashes black when the capture bar opens or closes. A window exactly the size of a monitor is taken for a fullscreen game, and the display switched over to it; the capture overlay now reaches one pixel past an edge with no monitor beside it.
- On Windows, choosing an entry in the clipboard popup always pastes it. Windup could swallow its own Ctrl+V when Windows had not told it that V was let go after Win+V; the next V you typed could be lost the same way.
- On Windows, the clipboard popup no longer sometimes closes as soon as it opens, closes at the first click outside it, and no longer shows an old-style window frame while closing.
- On Windows, shortcuts on the arrow keys, Insert, Delete, Home, End, Page Up and Page Down, and the numeric keypad's Enter now work: the keyboard hook ignored those keys.

## 0.4.1

- Print Screen opens the capture bar again on Windows builds that no longer pass that key to keyboard hooks: a shortcut on Print Screen is now also registered as a system hotkey.

## 0.4.0

- Steps, a click-by-click recorder for step-by-step guides. Win+Shift+G (Super+Shift+G on Linux) starts it from anywhere, or choose Steps on the capture bar. Each click takes a picture of the monitor under the pointer with a marker where you clicked, a ring, a numbered badge or an arrow in the colour and size you choose, and Win+Shift+X takes a step by hand. A small bar counts the steps, with pause and stop, and is never in a picture. Win+Shift+P pauses, as for Video; the same keys again stop; Esc throws the steps away and leaves no files.
- Stopping opens a review: number, caption and remove each step, or open one in the editor to draw on it or blur part of it. Export as one web page with the pictures inside, a PDF, Markdown with an images folder, or the numbered pictures, to Documents, Windup unless you choose another folder. Markdown and Images will not write into a folder that is not empty.
- A Steps settings pane: the keys, whether clicks, the hotkey or both take a step, the marker with a preview, and the export format, folder and file name. A choice that cannot work on this desktop is greyed out and says why.
- On Linux, `windup --steps`, `--step` and `--steps-stop`, for desktops where the keys are bound in their own settings; `--record-pause`, `--record-stop` and `--record-cancel` act on Steps too. Wayland does not let applications see clicks in other windows: the deb, rpm and Arch packages install a udev rule that lets Windup read mice and touchpads, never keyboards, and the AppImage offers "Capture clicks too", which adds you to the input group once you give your password. KDE's installed package takes the pictures through KWin with no dialog; the AppImage on KDE, and GNOME, ask once to share the screen, as for Video. Sway does not say where the pointer is, so its steps show the pointer itself and no marker. The Linux page of the docs has the details.
- The Video settings warn when the Pause shortcut is also another tool's shortcut, with the same caution keycap as a clashing tool shortcut: while a recording runs, those keys pause it instead.
- On Windows laptops with Intel graphics and an NVIDIA or AMD card, recordings stay on the NVIDIA or AMD encoder. When it cannot read the screen straight from the Intel card, Windup copies the frames over instead of falling back to the much slower software encoder.
- The recording bar's timer starts at 0:00 when the recording really starts. On KDE and GNOME it no longer counts the time the screen-sharing dialog was open, at the start or when resuming from a pause.
- On X11, a shortcut pressed right after a recording starts or ends is no longer lost: Windup used to let go of every key for about a second while it rebound them.

## 0.3.1

- Recordings with sound play in every player. The sound track was stamped with the time of day, so the MP4 claimed to be decades long, and GStreamer players such as COSMIC's and GNOME's found nothing to play in it. Recordings made with 0.3.0 can be fixed with `ffmpeg -i old.mp4 -c:v copy -af asetpts=PTS-STARTPTS fixed.mp4`.
- After a selection is made, the Area, Window and Full screen dropdown stays on the bar, in the editor and before recording. Dragging outside the selection draws a new area, whatever tool is in hand; with Window or Full screen chosen, a click outside picks the window or screen under the pointer, which is highlighted as it moves. The edges and corners still resize the selection, and the edits stay where they are.

## 0.3.0

- Screen recording. Win+Shift+R (Super+Shift+R on Linux) opens the capture bar ready to record an area, a window or the whole screen, to MP4, WebM, MOV, MKV or a GIF, with the computer's sound and the microphone if you turn them on. A small bar with a timer, pause and stop stays out of the recording; the same keys stop it, Win+Shift+P pauses it and Esc throws it away. A notice says where the file went, with a button that opens the folder.
- Recordings are encoded on the graphics card where it can (NVENC, AMF, Quick Sync, VA-API), and Windup only offers the encoders it has seen work on your computer. FFmpeg comes with Windup, with its licence and a note saying where its source is.
- A Video settings pane: the shortcuts, the save folder and file name, the container, codec and encoder, the frame rate and bitrate (or the colours of a GIF), and the sound devices. A setting that cannot work here is greyed out and says why.
- On Linux, `windup --record`, `--record-pause`, `--record-stop` and `--record-cancel`, for desktops where the keys are bound in their own settings. KDE and GNOME ask once to share the screen; the Linux page of the docs says how each desktop records and where Esc cancels.
- The colour wheel's triangle stays pointing right instead of turning with the hue.

## 0.2.2

- On Linux, an update no longer leaves the old Windup answering the shortcuts until it is killed. Windup notices when a package update has replaced it and starts the new version within a few seconds, once no popup or capture is open. The first update to this version still needs the old one stopped once, since it predates this.

## 0.2.1

- Print Screen opens the capture bar and Ctrl+Shift+S takes a screenshot at once, for new settings. Settings from 0.2.0 keep their keys; Revert on each shortcut row sets the new ones.
- Print Screen, Scroll Lock and Pause can be chosen for any shortcut: the shortcut editor offers them as buttons, since the settings window cannot hear them pressed.
- Redo in the editor is Ctrl+Y by default; Ctrl+Shift+Z still redoes too.
- Blur has an eye-off icon in the capture bar.

## 0.2.0

- Screenshots. Win+Shift+S (Super+Shift+S on Linux) opens the capture bar over a frozen copy of the screen: drag an area, click a window or take the whole screen, then draw on it, blur or mosaic parts of it, and copy or save it. Print Screen takes a screenshot at once and opens it in the editor.
- Two new settings panes, Capture launcher and Screenshot: the shortcuts, the save folder, the file name and format, and the editor's keys.
- The shortcuts you set in the settings window are used now: on Windows the keyboard hook follows them, and on X11 they are grabbed again when you change them. A shortcut that two tools share is marked in the settings.
- On Linux, `windup --capture` and `windup --screenshot` open the capture bar and take a screenshot, for desktops where the keys are bound in their own settings. The Linux page of the docs says which route each desktop uses.

## 0.1.2

- On COSMIC, the clipboard history opens at the pointer instead of in the middle of the screen, even when the mouse is not moving.
- The clipboard history shows when each entry was copied as a clock time, such as 14:32, or 27 Oct 14:32 for an earlier day.
- The settings window shows Windup's version at the bottom left, with a link to the source on GitHub.

## 0.1.1

- On COSMIC, Windup binds Super+V and Super+Shift+V itself the first time it starts, in COSMIC's own custom shortcuts, where they can be changed or removed. A key you have already bound is left as it is.
- On Linux, the screen no longer turns black when the clipboard history opens. Only the card is drawn by the graphics card now; the rest of the screen stays as it was, on every driver.

## 0.1.0

- Clipboard history at your cursor with Win+V, images included, replacing the Windows clipboard panel.
- Paste the clipboard as plain text with Win+Shift+V.
- A settings window for both tools, with light and dark themes, an accent colour and custom themes.
- A Windows installer that shows Windup's own window, adds Windup to the Start menu and to Add or remove programs, and starts it when it is done.
- The Windup icon on the program file, the Start menu entry and the taskbar.
- Linux, on Wayland and X11: `.deb`, `.rpm`, Arch and AppImage packages, with Super+V bound in your desktop's keyboard settings where the desktop does not let Windup take it. Each package adds the Spillebulle package archive, so Windup updates with the rest of the system, `pacman -Syu` included.
