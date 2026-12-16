# Keyboard Wallpaper

A live desktop wallpaper for **Windows 10/11**, **macOS 13+** and **Linux**. A clean keyboard outline sits on your desktop, keys light up as you press them, what you type on the desktop floats above it and fades away, and typing a keyword like `chrome` opens that app.

One small program. No browser engine, no Wallpaper Engine, no admin rights needed. It uses about 60 MB of memory and no CPU while you don't type.

> **Mac users:** jump to [macOS](#macos). **Linux users:** jump to [Linux](#linux). Everything else below describes the Windows version.

![Idle](docs/idle.png)

| Typing on the desktop | Autocomplete | Typing a keyword |
|---|---|---|
| ![Typing](docs/typing.png) | ![Autocomplete](docs/autocomplete.png) | ![Keyword](docs/keyword.png) |

## Features

- **Keys light up** when you press them, anywhere in Windows, and fade out softly.
- **Typed text** floats above the keyboard and fades letter by letter, so there's never much on screen. It only appears while you're on the desktop (the desktop has the focus, or nothing but the desktop is on screen), never while you type in an app.
- **Installed apps, always up to date**: a built-in auto-updater keeps a list of your installed apps (`apps.json`). When you install or remove a program or Store app, Windows tells the wallpaper and the list updates within seconds. No restart, no `keywords.json` entry, no scanning in a loop.
- **Autocomplete**: type part of an app name on the desktop and the full name appears above the typed text. Matching ignores case, spaces and punctuation, so `vis` or `visual st` proposes *Visual Studio Code*, and `chr` proposes *Google Chrome*. Press `Tab` or `Enter` to open it.
- **Suggestions stay while you type**: the typed text and the proposed app stay on screen for the whole typing session, including long names and spaces. They only clear after you stop typing.
- **Keywords**: type `chrome`, `notes`, `files`, ... on the desktop and that app opens and comes to the front, even if it was already running or minimized. The word and its keys flash green. You can add your own.
- **European (ISO) and US (ANSI) layouts**, picked from your keyboard language.
- **Sits behind your desktop icons** like a normal wallpaper and works with multiple monitors and display scaling.
- **Pauses itself** while a game or video runs in full screen.
- **Windows key shows the desktop** (optional): press it on its own and your windows get out of the way, so you can type a keyword right away. Press it again to get them back.
- Changes to the settings apply as soon as you save the file.

## Install

1. Download `keyboard-wallpaper.exe` from the [latest release](../../releases/latest).
2. Double-click it. The keyboard appears on your desktop and a small keyboard icon appears in the tray (bottom right, maybe under the `^` arrow).
3. Right-click the tray icon → **Install on this PC**. That copies the program to `%LOCALAPPDATA%\Programs\Keyboard Wallpaper`, adds it to the Start menu and to Settings → Apps, makes it start with Windows, and removes the downloaded file. No admin rights needed.

Windows SmartScreen may warn you because the program isn't signed. Click **More info → Run anyway**, or build it yourself (see below).

**Updating:** download the new `keyboard-wallpaper.exe` and double-click it. It asks whether to replace the installed version and does the rest.

## Tray menu

Right-click the tray icon:

| Item | What it does |
|---|---|
| Pause | Shows your normal wallpaper again until you un-pause |
| Settings… | Opens `settings.json` in Notepad (also: double-click the icon) |
| Keywords… | Opens `keywords.json` in Notepad |
| Open settings folder | Opens `%APPDATA%\Keyboard Wallpaper` |
| Start with Windows | Starts the wallpaper when you log in (tick or untick) |
| Install on this PC | Shown while it runs from somewhere else (e.g. Downloads): installs it, see above |
| Uninstall… | Shown once installed: removes the program, its Start menu entry and autostart (your settings stay) |
| Quit | Closes it and puts your normal wallpaper back |

## Settings

`%APPDATA%\Keyboard Wallpaper\settings.json`. Save the file and the change shows right away.

| Setting | Default | Meaning |
|---|---|---|
| `keyColor` | `#EDEDF2` | Colour of pressed keys and of the text |
| `keywordColor` | `#66D999` | Colour when a keyword is recognised |
| `outlineColor` | `#FFFFFF` | Colour of the key outlines |
| `outlineOpacity` | `22` | Outline visibility, 0–100 |
| `background` | `#101012` | Background colour |
| `keyFadeMs` | `300` | How long a key glows after you let go, in milliseconds |
| `showText` | `true` | Show typed text above the keyboard |
| `textSeconds` | `1.2` | How long typed text stays after the idle pause ends, before it fades |
| `textSize` | `100` | Text size in percent |
| `font` | `OCR A Extended` | An installed font name, e.g. `Bahnschrift`, `Cascadia Mono`, `Consolas`, or a path to a `.ttf`, `.otf` or `.ttc` file. Relative paths are relative to the settings folder |
| `size` | `60` | Keyboard width in percent of the screen |
| `verticalPosition` | `50` | 0 = top, 100 = bottom |
| `layout` | `auto` | `auto`, `iso` (European, tall Enter) or `ansi` (US) |
| `pauseInFullscreen` | `true` | Stop drawing while a full-screen app runs |
| `winKeyShowsDesktop` | `false` | `true`: pressing the Windows key on its own shows the desktop (like `Win + D`) instead of opening Start; press it again to get your windows back. Shortcuts like `Win + E` still work, and Start still opens with a click or `Ctrl + Esc` |
| `discoverApps` | `true` | Suggest installed apps while you type (see [Installed apps](#installed-apps-and-autocomplete)). `false`: only `keywords.json` |
| `hiddenApps` | `[]` | App names never suggested, e.g. `["Kali*", "*Documentation*", "Steam Support Center"]`. `*` matches anything, case doesn't matter |
| `updateKeywords` | `true` | When an app comes back under a new app ID (reinstalled, moved to another folder), fix the `keywords.json` entries that opened it |

If a value is wrong (e.g. a missing comma), the last working settings stay in use and the reason is written to `log.txt` in the same folder.

To use a custom font, put the font file in the settings folder and set `"font"` to its path, e.g. `"font": "fonts/MyFont.ttf"`. An absolute path also works. On Windows, use `/` or `\\` in the path.

## Installed apps and autocomplete

### The auto-updater

The wallpaper keeps `%APPDATA%\Keyboard Wallpaper\apps.json` up to date with every app in the Start menu's **All apps** list: classic programs, Store/MSIX apps and the shortcuts installers create. It is on by default; there is nothing to set up.

It doesn't scan in a loop. It waits for Windows to report a change in the places installers touch:

| Watched | Catches |
|---|---|
| Your Start menu folder and the one for all users | Programs that add or remove a shortcut (almost all installers) |
| The `Uninstall` registry keys (current user, all users, 32-bit) | The entries behind Settings → Apps |
| Your Store package list in the registry | Store and MSIX apps |

After a change it scans the app list a few times over the next 20 seconds (Windows updates the list a moment after the installer, and many installers create the shortcut last). A new app usually shows up within 5–10 seconds. A full scan every 10 minutes catches anything Windows didn't report. Changes made while the wallpaper wasn't running are picked up when it starts.

What the auto-updater changes:

- **`apps.json`**: the installed apps (name and how to open them). It is rewritten whenever the list changes, so don't edit it. To hide an app, use `hiddenApps` in `settings.json`; for your own words, use `keywords.json`.
- **`keywords.json`**: only if an app comes back under a new app ID (uninstalled and installed again, or moved to another folder): entries that opened the old ID are switched to the new one, and nothing else in the file changes. Turn this off with `"updateKeywords": false`. A keyword whose app was removed is only reported in `log.txt`, never deleted.
- **`log.txt`**: `new app detected: …`, `app removed: …`, `app reinstalled under a new ID: …`, and keywords that point at an app that's gone.

Uninstallers, read-me files and help pages from the Start menu are left out of autocomplete.

From PowerShell you can also refresh the list once, e.g. from a script or a scheduled task:

```powershell
& "$env:LOCALAPPDATA\Programs\Keyboard Wallpaper\keyboard-wallpaper.exe" --update-apps | Write-Output
```

`--watch-apps 60` runs only the auto-updater for 60 seconds and prints every app that is installed or removed meanwhile. Use it to check that a new app is picked up. Neither command needs the wallpaper to be running, and neither touches it.

### Autocomplete

When you're on the desktop, type any part of an app's name:

- `vis` or `visual st` proposes *Visual Studio Code*.
- `chr` proposes *Google Chrome*; `edge` proposes *Microsoft Edge*.
- Spaces, punctuation and case are ignored for matching. Text before the app name is ignored too, so `open vis` works.

The proposed app name appears in green above the typed text. It stays there as long as you keep typing, even for long names, and only clears after a 5-second idle pause. Press `Tab` or `Enter` to open the proposed app; that key press goes only to the wallpaper, so Explorer doesn't also open a desktop icon it selected while you typed. The space bar continues typing a multi-word name. `Esc` clears the text.

Entries in `keywords.json` still open as soon as their keyword is typed. They also appear in autocomplete while you type their prefix.

## Keywords

`%APPDATA%\Keyboard Wallpaper\keywords.json`:

```json
{
  "chrome": { "label": "Chrome",   "open": "shell:AppsFolder\\Chrome" },
  "notes":  { "label": "Obsidian", "open": "shell:AppsFolder\\md.obsidian" },
  "files":  { "label": "Explorer", "open": "shell:MyComputerFolder" },
  "mail":   { "label": "Mail",     "open": "https://mail.example.com" },
  "music":  { "label": "Music",    "open": "%USERPROFILE%\\Music" }
}
```

- The keyword is the name on the left (letters and numbers, lowercase).
- To open a program with extra options (e.g. a specific Chrome profile), make a Windows shortcut (`.lnk`) with those options and use its path as `open`.
- Add `"switch": true` to jump to the program's window if it is already open, instead of starting it again (handy for browsers that would open a second window):
  `"zen": { "label": "Zen", "open": "shell:AppsFolder\\F0DC299D809B9700", "switch": true }`.
  The app works out the program from `open` (an `.exe`, a shortcut or a Start menu app). If it can't (Store apps), also add `"process": "name.exe"`.
  For a Chrome shortcut with `--profile-directory`, it only switches to a window of **that** profile, so one keyword per profile works. For other programs with several app IDs you can set `"appId"` yourself.
- `open` can be a program (`C:\\...\\app.exe`), a file, a folder, a web link, or a Store/Start-menu app as `shell:AppsFolder\\<AppID>`.
- To find an app's ID, run `Get-StartApps` in PowerShell.
- In JSON, write every `\` as `\\`.
- Keywords only work on the desktop: click an empty spot on the desktop or press `Win + D` first (or the Windows key, with `winKeyShowsDesktop`). If all windows are closed or minimized, you can type right away, even when the taskbar has the focus. Typing the same word in an app does nothing.
- A pause of 5 seconds, `Esc` or clicking elsewhere starts the word over. Backspace works.

## Remove it

If you installed it: tray icon → **Uninstall…**, or Settings → Apps → Installed apps → *Keyboard Wallpaper* → Uninstall. Your normal wallpaper comes back. Delete the folder `%APPDATA%\Keyboard Wallpaper` too if you don't want to keep your settings.

If you didn't install it:

1. Tray icon → untick **Start with Windows** (or Settings → Apps → Startup → turn off *KeyboardWallpaper*).
2. Tray icon → **Quit**. Your normal wallpaper comes back.
3. Delete `keyboard-wallpaper.exe` and the folder `%APPDATA%\Keyboard Wallpaper`.

If the tray icon is gone, stop the program in PowerShell:

```powershell
Stop-Process -Name keyboard-wallpaper
```

and remove the autostart entry with:

```powershell
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name KeyboardWallpaper
```

## Privacy

The program has to see your keystrokes to light up the keys, so here is exactly what it does with them:

- Keystrokes are used only to draw the wallpaper and to recognise keywords. They are never saved, logged or sent anywhere. The program makes no network connections at all.
- Text and keywords are only processed while the desktop has the focus. In apps (browsers, chats, password fields) only the key *positions* light up, no characters are read.
- The typed text on screen goes away a few seconds after you stop typing and is not stored.
- `log.txt` contains only start/stop messages, settings errors, which keyword or app opened, and the app names detected or removed during automatic app discovery.
- `apps.json` lists the names of installed apps and how to open them, nothing else. Like everything else, it stays on this PC.
- The keys are passed on to Windows unchanged. The one exception is optional: with `winKeyShowsDesktop`, a lone Windows key press is turned into `Win + D`.
- The source code is all here, about 3,500 lines of Rust: [`src/`](src).

Some games' anti-cheat systems dislike programs that watch the keyboard. With `pauseInFullscreen` the wallpaper stops drawing during full-screen games, but the keyboard hook stays active. If a game complains, quit the wallpaper while you play.

## Troubleshooting

| Problem | Fix |
|---|---|
| Nothing appears | Look at `%APPDATA%\Keyboard Wallpaper\log.txt`. If it says "could not find the desktop window", restart Explorer (Task Manager → Windows Explorer → Restart). The wallpaper re-attaches by itself. |
| Typed text doesn't show | Click an empty spot on the desktop first. Text only shows while you're on the desktop. |
| The Windows key opens Start | Set `"winKeyShowsDesktop": true` in `settings.json`. |
| A new app isn't suggested | Check `log.txt` for `new app detected`. Apps without a Start menu entry can't be found; add them to `keywords.json`. Also check `hiddenApps`, and that `showText` is on (suggestions show above the typed text). `keyboard-wallpaper.exe --update-apps` refreshes the list by hand. |
| A keyword doesn't open anything | Check `open` in `keywords.json` (`\\` instead of `\`, correct app ID from `Get-StartApps`) and look at `log.txt`. |
| Wrong layout (Enter key shape) | Set `"layout": "iso"` or `"ansi"` in `settings.json`. |
| A different font is used | The font isn't installed. `OCR A Extended` comes with Microsoft Office; use e.g. `Bahnschrift` or `Consolas` otherwise. |
| Old wallpaper missing after a crash | Right-click the desktop → Personalize → pick your wallpaper again. |

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools (rustup offers to install them).

```powershell
git clone https://github.com/woldbx/keyboard-wallpaper-autocomplete
cd keyboard-wallpaper-autocomplete
cargo build --release
```

The program is then at `target\release\keyboard-wallpaper.exe`.

Render the README screenshots: `keyboard-wallpaper.exe --screenshot out.png idle|typing|suggest|keyword [iso|ansi] [width height]`

## How it works

- **Drawing**: Direct2D and DirectWrite on a Direct3D 11 swap chain shown through DirectComposition. It only draws while something changes, so an idle wallpaper costs nothing.
- **Behind the icons**: the program asks Explorer to create the wallpaper layer (`WorkerW`) and places its window inside it, between the picture wallpaper and the icons. This works with the old and the new (Windows 11 24H2+) desktop structure.
- **Keys**: a low-level keyboard hook (`WH_KEYBOARD_LL`) reports key positions. Characters come from `ToUnicodeEx` with your active layout, including AltGr and dead keys (`^` + `e` = `ê`), without disturbing the app you type in.
- **Keywords** are opened through `explorer.exe`. Windows normally won't let a background program put a window in front (it only flashes in the taskbar), so for a few seconds the app looks for the window that the keyword opened or changed (for example Chrome adding a tab to a minimized window) and brings it forward.
- **Settings** are plain JSON files checked twice a second for changes.
- **Installed apps** come from the shell's Applications folder (`shell:AppsFolder`, the Start menu's "All apps"). A background thread sleeps on change notifications for the Start menu folders (`FindFirstChangeNotification`) and the uninstall and package registry keys (`RegNotifyChangeKeyValue`), and rescans only after a change ([`src/appwatch.rs`](src/appwatch.rs)).

## macOS

![Mac version](docs/mac-keyword.png)

The Mac version lives in [`mac/`](mac). It is a native Swift app for macOS 13 (Ventura) and newer, on Apple Silicon and Intel. It works like the Windows version and reads the same settings. It has a MacBook-style bottom row with fn ⌃ ⌥ ⌘ and the arrow keys.

> The Mac version is new and has been tested on GitHub's macOS build machines, but not much on real Macs yet. If something doesn't work, please [open an issue](../../issues) and attach `log.txt` (see below).

### Install

1. Download `Keyboard-Wallpaper-mac.zip` from the [latest release](../../releases/latest) and unzip it.
2. Move **Keyboard Wallpaper.app** into your **Applications** folder.
3. Open it. macOS will say it can't check the app for malware, because the app isn't signed with a paid Apple developer account. Click **Done** (not "Move to Trash"). Then go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to "Keyboard Wallpaper", and confirm.
4. macOS asks whether the app may **receive keystrokes**. Click **Open System Settings** and turn on **Keyboard Wallpaper** under **Input Monitoring**. The app needs this to light up the keys. If the keys stay dark after allowing it, quit the app from the menu bar and open it again.

A keyboard icon appears in the menu bar at the top of the screen.

### Menu bar

| Item | What it does |
|---|---|
| Pause | Hides the wallpaper until you un-pause |
| Settings… | Opens `settings.json` in your text editor |
| Keywords… | Opens `keywords.json` |
| Open Settings Folder | Opens `~/Library/Application Support/Keyboard Wallpaper` |
| Start at Login | Starts the wallpaper when you log in |
| Quit Keyboard Wallpaper | Closes it; your normal wallpaper is visible again |

### Settings and keywords

The files are in `~/Library/Application Support/Keyboard Wallpaper/`. They use the same settings as the [Windows table above](#settings), except `pauseInFullscreen`: on a Mac, full-screen apps have their own Space, so the wallpaper isn't drawn there anyway.

Macs don't come with the font *OCR A Extended*, so the app uses **Menlo** instead. Install OCR A, set `"font"` to any font you have, e.g. `"Andale Mono"`, `"Courier New"` or `"SF Mono"` (if installed), or set it to a font file path, e.g. `"font": "fonts/MyFont.ttf"`.

Keywords on the Mac look like this:

```json
{
  "chrome": { "label": "Chrome",    "open": "Google Chrome" },
  "code":   { "label": "VS Code",   "open": "com.microsoft.VSCode" },
  "dl":     { "label": "Downloads", "open": "~/Downloads" },
  "mail":   { "label": "Mail",      "open": "https://mail.example.com" }
}
```

`open` can be an app name as it appears in Applications, a bundle ID, a file or folder, or a link.

The Mac version also discovers installed apps automatically: it scans `/Applications`, `/System/Applications` and `~/Applications` (plus their `Utilities` folders) at launch and every 4 seconds. Type part of an app name while you're on the desktop and its full name appears above the typed text. It stays while you keep typing; press `Tab` or `Return` to open it.

**When can you type on the desktop?** macOS has no single desktop window, so the app counts you as being on the desktop when

- you **click an empty spot of the desktop** (until you switch to another app, click a Finder window or use a ⌘ shortcut), or
- Finder is in front and none of its windows is open, or
- no app window is on screen at all (all closed or minimized).

It never counts while Spotlight is open.

### Remove it

1. Menu bar icon → untick **Start at Login**, then **Quit Keyboard Wallpaper**.
2. Delete **Keyboard Wallpaper.app** from Applications and the folder `~/Library/Application Support/Keyboard Wallpaper`.
3. Optional: remove it from System Settings → Privacy & Security → Input Monitoring.

### Privacy on the Mac

The same rules as on Windows apply: no network connections, nothing typed is saved, text and keywords only while the desktop is focused. macOS hides keys typed in password fields (secure input) from all apps, including this one.

### Build it yourself

On a Mac with Xcode or the Xcode command line tools (`xcode-select --install`):

```bash
git clone https://github.com/woldbx/keyboard-wallpaper-autocomplete
cd keyboard-wallpaper-autocomplete
mac/build-app.sh
```

The app is then in `mac/build/`. GitHub Actions builds it on every change to `mac/` ([workflow](.github/workflows/mac.yml)).

## Linux

![Linux version](docs/linux-keyword.png)

The Linux version lives in [`linux/`](linux). It is written in Rust with GTK 3, looks the same and reads the same settings as the Windows version.

> The Linux version is new. It is built and tested on every change on GitHub's Ubuntu machines (X11), but not on many real desktops yet. If something doesn't work, please [open an issue](../../issues) with your desktop (GNOME, KDE, ...), X11 or Wayland, and `log.txt`.

**Where it works**

| Desktop | How |
|---|---|
| KDE Plasma, Sway, Hyprland, other Wayland compositors with *wlr-layer-shell* | As a background layer, behind everything |
| X11 desktops (Xfce, Cinnamon, MATE, i3, KDE/GNOME on X11, ...) | As a window of the "desktop" type |
| GNOME on Wayland | Restarts itself on XWayland as a "desktop" window |

It replaces your wallpaper and desktop icons while it runs. If your desktop draws its own icons (Nautilus/DING, Nemo, xfdesktop, ...), the two may fight over the desktop. Turn the desktop icons off if the keyboard doesn't show.

### Install

1. Install the small *gtk-layer-shell* library if you don't have it (GTK 3 itself is on every common desktop):
   - Ubuntu / Debian / Mint: `sudo apt install libgtk-layer-shell0`
   - Fedora: `sudo dnf install gtk-layer-shell`
   - Arch: `sudo pacman -S gtk-layer-shell`
2. Download `keyboard-wallpaper-linux-x86_64.tar.gz` from the [latest release](../../releases/latest) and unpack it.
3. Run `./keyboard-wallpaper` from the unpacked folder.
4. Tray icon → **Install on this PC**. That copies it to `~/.local/bin`, adds it to your app menu and to autostart, and removes the downloaded file.

The program is built on Ubuntu 22.04 and needs glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+, current Arch).

**Keys light up while you type in other apps** only if the program may read the keyboards. Add yourself to the `input` group once, then log out and in again:

```bash
sudo usermod -aG input $USER
```

Without it, keys only light up while the desktop has the focus. That is also what `log.txt` tells you.

**Tray icon:** KDE, Xfce, Cinnamon and Ubuntu show it right away. On plain GNOME, install the *AppIndicator and KStatusNotifierItem Support* extension. Without a tray icon, edit the files directly (see below) and stop it with `pkill keyboard-wallpaper`.

### Tray menu

The same as on Windows: Pause, Settings…, Keywords…, Open settings folder, Start at login, Install on this PC / Uninstall, Quit.

### Settings and keywords

The files are in `~/.config/keyboard-wallpaper/`. They use the same settings as the [Windows table above](#settings), except `pauseInFullscreen` and `winKeyShowsDesktop`.

Most Linux systems don't have *OCR A Extended*, so the app uses **DejaVu Sans Mono** (or another monospace font) instead. Set `"font"` to any installed font, e.g. `"Ubuntu Mono"` or `"Fira Code"`, or to a font file path, e.g. `"font": "fonts/MyFont.ttf"`.

**Click an empty spot of the desktop**, then type. Keywords look like this:

```json
{
  "web":     { "label": "Browser",  "open": "https://start.duckduckgo.com" },
  "files":   { "label": "Files",    "open": "~" },
  "code":    { "label": "VS Code",  "open": "code.desktop" },
  "discord": { "label": "Discord",  "open": "flatpak run com.discordapp.Discord" }
}
```

`open` can be a link, a file or folder (`~/...` works), an app ID (the `.desktop` file name from `/usr/share/applications` or `~/.local/share/applications`) or any command.

The Linux version also discovers installed apps automatically: it scans `~/.local/share/applications`, `/usr/share/applications`, `/usr/local/share/applications`, Flatpak and Snap exports at launch and every 4 seconds. Type part of an app name while the desktop has the focus and its full name appears above the typed text. It stays while you keep typing, even for long names, and only clears after a 5-second idle pause. Press `Tab` or `Return` to open it.

### Remove it

Tray icon → **Uninstall**. Or by hand: `pkill keyboard-wallpaper`, then delete `~/.local/bin/keyboard-wallpaper`, `~/.config/autostart/keyboard-wallpaper.desktop`, `~/.local/share/applications/keyboard-wallpaper.desktop` and, for the settings, `~/.config/keyboard-wallpaper`.

### Privacy on Linux

The same rules as on Windows apply: no network connections, nothing typed is saved. The keyboard devices are only used to see *which key* moved. Characters and keywords come only from typing into the desktop window itself.

### Build it yourself

```bash
sudo apt install build-essential libgtk-3-dev libgtk-layer-shell-dev   # Ubuntu/Debian
git clone https://github.com/woldbx/keyboard-wallpaper-autocomplete
cd keyboard-wallpaper-autocomplete/linux
cargo build --release
```

The program is then at `linux/target/release/keyboard-wallpaper`. GitHub Actions builds and tests it on every change ([workflow](.github/workflows/linux.yml)).

## License

[MIT](LICENSE)
