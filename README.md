<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-paper.png">
    <img src="docs/images/banner.png" alt="Windup" width="800">
  </picture>
</p>

<p align="center">Small tools behind a <b>hotkey</b> for Windows and Linux: clipboard history, plain-text paste, screenshots, screen recording, step-by-step guides and a colour picker.</p>

## Download

**Windup 0.4.9** · [All files and checksums](https://github.com/Spillebulle/Windup/releases/latest)

| System | x86-64 | ARM64 |
|---|---|---|
| Windows | [Installer](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/windup-setup-0.4.9-x64.exe) | [Installer](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/windup-setup-0.4.9-arm64.exe) |
| Debian, Ubuntu, Mint | [`.deb`](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/windup_0.4.9_amd64.deb) | |
| Fedora, openSUSE | [`.rpm`](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/windup-0.4.9-1.x86_64.rpm) | |
| Arch, CachyOS | [`.pkg.tar.zst`](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/windup-bin-0.4.9-1-x86_64.pkg.tar.zst) | |
| Any other Linux | [AppImage](https://github.com/Spillebulle/Windup/releases/download/v0.4.9/Windup-0.4.9-x86_64.AppImage) | |

## Install

| System | After downloading |
|---|---|
| Ubuntu, Debian, Mint | `sudo apt install ./windup_0.4.9_amd64.deb` |
| Fedora, openSUSE | `sudo dnf install ./windup-0.4.9-1.x86_64.rpm` |
| Arch, CachyOS | `sudo pacman -U ./windup-bin-0.4.9-1-x86_64.pkg.tar.zst` |
| Any other Linux | `chmod +x Windup-0.4.9-x86_64.AppImage`, then open it |
| Windows | Open the installer; if SmartScreen warns, choose More info, then Run anyway |

The Linux packages add the [Spillebulle archive](https://github.com/Spillebulle/packages) so Windup updates with the
system, and the Windows installer updates itself when you choose Update now. You need Windows 10 or 11, or Linux on
Wayland or X11, with a GPU that has Direct3D 12 or Vulkan; most Wayland desktops need Super+V bound once by hand, as
[`docs/linux.md`](docs/linux.md) shows.

To build from source, see [`docs/building.md`](docs/building.md).

## Clipboard history

Win+V (Super+V on Linux) opens everything you have copied at your cursor, images included, and pastes the entry you
pick into the window you were in. It replaces the Windows clipboard panel, and copies a password manager marks as
secret are never recorded on Linux.

## Paste plain text

Win+Shift+V (Super+Shift+V) pastes the clipboard with its fonts, colours and links stripped, for copying out of a web
page or a document into anything that would otherwise keep the formatting.

## Screenshots

Print Screen freezes the screen under a capture bar: drag an area, click a window or take the whole screen, then draw,
box, blur or mosaic it and copy or save it. Ctrl+Shift+S skips the bar and opens the editor at once.

## Screen recording

Win+Shift+R (Super+Shift+R) records an area, a window or the whole screen, with the computer's sound or the microphone
if you turn them on. The file lands in Videos, Windup, as MP4, WebM, MOV, MKV or a GIF, encoded on the graphics card
where it can be.

## Steps

Win+Shift+G (Super+Shift+G) records a step-by-step guide: every click takes a picture with a marker where you clicked.
Press it again to caption, trim or edit the steps, then export one web page, a PDF, Markdown or the numbered pictures.

## Colour picker

Win+Shift+C (Super+Shift+C) puts a magnifier under the pointer with the colour beneath it. Click to copy it as hex, or
as RGB, HSL, HSV, CMYK or OKLCH if the settings say so.

## Shortcuts

| Shortcut | Does |
|---|---|
| Win+V, Super+V | Open clipboard history at the cursor |
| Win+Shift+V, Super+Shift+V | Paste the clipboard as plain text |
| Print Screen, Ctrl+Shift+S | Open the capture bar, or take a screenshot at once |
| Win+Shift+R, Super+Shift+R | Start a recording, or stop it |
| Win+Shift+P, Super+Shift+P | Pause or resume a recording, or Steps |
| Win+Shift+G, Super+Shift+G | Start recording steps, or stop and review them |
| Win+Shift+X, Super+Shift+X | Take a step by hand |
| Win+Shift+C, Super+Shift+C | Pick a colour from the screen |
| Esc | Close the popup or the picker, or cancel a recording or Steps |

Every tool can be switched off and every shortcut changed in the settings window.

## Credits

| What | By | Licence |
|---|---|---|
| [Archivo](https://github.com/Omnibus-Type/Archivo), the typeface | Omnibus-Type | SIL Open Font License 1.1 |
| [Lucide](https://lucide.dev), the icons | Lucide Contributors | ISC |
| [FFmpeg](https://ffmpeg.org), bundled to encode recordings ([build](https://github.com/BtbN/FFmpeg-Builds)) | The FFmpeg developers | GNU GPL |

## Licence

GNU General Public License v3.0 or later. See [LICENSE](LICENSE).
