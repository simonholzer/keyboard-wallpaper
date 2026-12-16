# Keyboard Wallpaper

A live desktop wallpaper for **Windows 10/11** and **macOS 13+**. A clean keyboard outline sits on your desktop, keys light up as you press them, what you type on the desktop floats above it and fades away, and typing a keyword like `chrome` opens that app.

One small program. No browser engine, no Wallpaper Engine, no installer. It uses about 60 MB of memory and no CPU while you don't type.

> **Mac users:** jump to [macOS](#macos). Everything else below describes the Windows version.

![Idle](docs/idle.png)

| Typing on the desktop | Typing a keyword |
|---|---|
| ![Typing](docs/typing.png) | ![Keyword](docs/keyword.png) |

## Features

- **Keys light up** when you press them, anywhere in Windows, and fade out softly.
- **Typed text** floats above the keyboard and fades letter by letter, so there's never much on screen. It only appears while the desktop itself has the focus, never while you type in an app.
- **Keywords**: type `chrome`, `notes`, `files`, ... on the desktop and that app opens and comes to the front, even if it was already running or minimized. The word and its keys flash green. You can add your own.
- **European (ISO) and US (ANSI) layouts**, picked from your keyboard language.
- **Sits behind your desktop icons** like a normal wallpaper and works with multiple monitors and display scaling.
- **Pauses itself** while a game or video runs in full screen.
- Changes to the settings apply as soon as you save the file.

## Install

1. Download `keyboard-wallpaper.exe` from the [latest release](../../releases/latest).
2. Put it somewhere it can stay, for example `C:\Program Files\Keyboard Wallpaper\` or `%LOCALAPPDATA%\Programs\Keyboard Wallpaper\`.
3. Double-click it. The keyboard appears on your desktop and a small keyboard icon appears in the tray (bottom right, maybe under the `^` arrow).

Windows SmartScreen may warn you because the program isn't signed. Click **More info → Run anyway**, or build it yourself (see below).

## Tray menu

Right-click the tray icon:

| Item | What it does |
|---|---|
| Pause | Shows your normal wallpaper again until you un-pause |
| Settings… | Opens `settings.json` in Notepad (also: double-click the icon) |
| Keywords… | Opens `keywords.json` in Notepad |
| Open settings folder | Opens `%APPDATA%\Keyboard Wallpaper` |
| Start with Windows | Starts the wallpaper when you log in (tick or untick) |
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
| `textSeconds` | `1.2` | How long a letter stays before it fades |
| `textSize` | `100` | Text size in percent |
| `font` | `OCR A Extended` | Any installed font, e.g. `Bahnschrift`, `Cascadia Mono`, `Consolas` |
| `size` | `60` | Keyboard width in percent of the screen |
| `verticalPosition` | `50` | 0 = top, 100 = bottom |
| `layout` | `auto` | `auto`, `iso` (European, tall Enter) or `ansi` (US) |
| `pauseInFullscreen` | `true` | Stop drawing while a full-screen app runs |

If a value is wrong (e.g. a missing comma), the last working settings stay in use and the reason is written to `log.txt` in the same folder.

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
- `open` can be a program (`C:\\...\\app.exe`), a file, a folder, a web link, or a Store/Start-menu app as `shell:AppsFolder\\<AppID>`.
- To find an app's ID, run `Get-StartApps` in PowerShell.
- In JSON, write every `\` as `\\`.
- Keywords only work while the desktop has the focus: click an empty spot on the desktop or press `Win + D` first. Typing the same word in an app does nothing.
- A pause of 5 seconds, `Esc` or clicking elsewhere starts the word over. Backspace works.

## Remove it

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
- The typed text on screen is gone after about two seconds and is not stored.
- `log.txt` contains only start/stop messages, settings errors and which keyword opened which app.
- The keys are always passed on to Windows unchanged. Nothing is blocked or changed.
- The source code is all here, about 1,700 lines of Rust: [`src/`](src).

Some games' anti-cheat systems dislike programs that watch the keyboard. With `pauseInFullscreen` the wallpaper stops drawing during full-screen games, but the keyboard hook stays active. If a game complains, quit the wallpaper while you play.

## Troubleshooting

| Problem | Fix |
|---|---|
| Nothing appears | Look at `%APPDATA%\Keyboard Wallpaper\log.txt`. If it says "could not find the desktop window", restart Explorer (Task Manager → Windows Explorer → Restart). The wallpaper re-attaches by itself. |
| Typed text doesn't show | Click an empty spot on the desktop first. Text only shows while the desktop has the focus. |
| A keyword doesn't open anything | Check `open` in `keywords.json` (`\\` instead of `\`, correct app ID from `Get-StartApps`) and look at `log.txt`. |
| Wrong layout (Enter key shape) | Set `"layout": "iso"` or `"ansi"` in `settings.json`. |
| A different font is used | The font isn't installed. `OCR A Extended` comes with Microsoft Office; use e.g. `Bahnschrift` or `Consolas` otherwise. |
| Old wallpaper missing after a crash | Right-click the desktop → Personalize → pick your wallpaper again. |

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools (rustup offers to install them).

```powershell
git clone https://github.com/simonholzer/keyboard-wallpaper
cd keyboard-wallpaper
cargo build --release
```

The program is then at `target\release\keyboard-wallpaper.exe`.

Render the README screenshots: `keyboard-wallpaper.exe --screenshot out.png idle|typing|keyword [iso|ansi] [width height]`

## How it works

- **Drawing**: Direct2D and DirectWrite on a Direct3D 11 swap chain shown through DirectComposition. It only draws while something changes, so an idle wallpaper costs nothing.
- **Behind the icons**: the program asks Explorer to create the wallpaper layer (`WorkerW`) and places its window inside it, between the picture wallpaper and the icons. This works with the old and the new (Windows 11 24H2+) desktop structure.
- **Keys**: a low-level keyboard hook (`WH_KEYBOARD_LL`) reports key positions. Characters come from `ToUnicodeEx` with your active layout, including AltGr and dead keys (`^` + `e` = `ê`), without disturbing the app you type in.
- **Keywords** are opened through `explorer.exe`. Windows normally won't let a background program put a window in front (it only flashes in the taskbar), so for a few seconds the app looks for the window that the keyword opened or changed (for example Chrome adding a tab to a minimized window) and brings it forward.
- **Settings** are plain JSON files checked twice a second for changes.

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

Macs don't come with the font *OCR A Extended*, so the app uses **Menlo** instead. Install OCR A, or set `"font"` to any font you have, e.g. `"Andale Mono"`, `"Courier New"` or `"SF Mono"` (if installed).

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

**When does the desktop "have the focus"?** macOS has no single desktop window, so the app counts the desktop as focused after you **click an empty spot of the desktop**. It stays that way until you switch to another app, click a Finder window or use a ⌘ shortcut.

### Remove it

1. Menu bar icon → untick **Start at Login**, then **Quit Keyboard Wallpaper**.
2. Delete **Keyboard Wallpaper.app** from Applications and the folder `~/Library/Application Support/Keyboard Wallpaper`.
3. Optional: remove it from System Settings → Privacy & Security → Input Monitoring.

### Privacy on the Mac

The same rules as on Windows apply: no network connections, nothing typed is saved, text and keywords only while the desktop is focused. macOS hides keys typed in password fields (secure input) from all apps, including this one.

### Build it yourself

On a Mac with Xcode or the Xcode command line tools (`xcode-select --install`):

```bash
git clone https://github.com/simonholzer/keyboard-wallpaper
cd keyboard-wallpaper
mac/build-app.sh
```

The app is then in `mac/build/`. GitHub Actions builds it on every change to `mac/` ([workflow](.github/workflows/mac.yml)).

## License

[MIT](LICENSE)
