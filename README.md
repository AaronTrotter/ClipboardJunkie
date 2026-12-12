# ClipboardJunkie

A clipboard history for Windows and macOS that never forgets. Every copy is saved to a history on disk, so it is still there after a restart, and you can paste any of it again.

- **Ctrl+C / Ctrl+V** (Cmd+C / Cmd+V on a Mac) work exactly as before. **Ctrl+Shift+V** still pastes plain text in the apps that support it.
- **Ctrl+Alt+V** (**Ctrl+Cmd+V** on a Mac) opens the chooser by the mouse: type to search, arrows to move, **Enter** pastes into the window you were in.
- **Ctrl+Alt+Shift+V** (**Ctrl+Cmd+Shift+V**) opens the chooser in plain-text mode: whatever you pick is pasted without formatting.
- **Left click** the tray icon (menu bar icon on a Mac) for the chooser; **right click** for Open history, Pause saving copies, Settings, Open data folder, Rebuild and install (Windows), Start with Windows (Start at login) and Quit.

<p align="center"><img src="docs/images/chooser.png" width="420" alt="The chooser: a list of recent copies with text, a picture, files and a sensitive item held for 5 minutes"></p>

Built with Rust and Tauri 2. The pages are plain HTML, CSS and JavaScript in `ui/`, with no build step. It runs on Windows 10 and 11 (the Win32 clipboard API) and macOS 11 or later (NSPasteboard). See [macOS](#macos) for what differs there.

## Download

Get the latest build from [Releases](https://github.com/AaronTrotter/ClipboardJunkie/releases/latest):

- **Windows 10 and 11:** `ClipboardJunkie_<version>_x64-setup.exe`. It installs for your account only, no admin needed. The installer is not code-signed, so SmartScreen may warn about an unknown publisher: choose More info, then Run anyway.
- **macOS 11 or later** (Apple silicon and Intel): `ClipboardJunkie_<version>_universal.dmg`. Drag the app to Applications. It is not notarized, so the first time, right click it and choose Open (on macOS 15, open it once, then allow it under System Settings > Privacy & Security).

## The chooser

<p align="center"><img src="docs/images/chooser-search.png" width="380" alt="Searching the history for 1042 finds the copied files, an email and a spreadsheet row"></p>

| Keys | Action |
|---|---|
| Enter | Paste the selected item |
| Shift+Enter | Paste it as plain text |
| Ctrl+Enter (Cmd+Return) | Only put it on the clipboard |
| Alt+1 to Alt+9 (Option+1 to 9) | Paste that row straight away |
| Del (Cmd+Backspace) | Remove it from the history |
| Ctrl+P (Cmd+P) | Pin it (pinned items are never pruned) |
| Tab / Shift+Tab | All, Text, Images, Files, Pinned |
| Esc | Clear the search, then close |

Text, rich text (HTML and RTF), pictures and copied files are all kept. Copying something that is already in the history moves it back to the top instead of adding a duplicate.

## Sensitive copies

A copy counts as sensitive when:

- the app that made it marks it private (KeePass, 1Password, Bitwarden and most password managers do, using the formats Windows' own clipboard history respects), or
- its text looks like a secret: private keys, AWS, GitHub, Anthropic, OpenAI, Slack, Stripe and Google keys, JSON web tokens, URLs with a password in them, `password=...` lines, card numbers that pass the Luhn check, and single words that look like generated passwords.

<p align="center"><img src="docs/images/sensitive.png" width="380" alt="The question shown for a sensitive copy: Keep 5 min, Keep forever or Don't save"></p>

By default a small question appears in the corner: **Keep 5 min**, **Keep forever** or **Don't save**. Until you answer, the copy is held in memory only and never written to disk. With no answer it is kept for a few minutes (changeable). A temporary item disappears when its time is up, and the clipboard is emptied too if it still holds it. Sensitive items show masked in the chooser; Show reveals one.

## Settings

<p align="center"><img src="docs/images/settings.png" width="380" alt="The settings window with history statistics and the history and sensitive copy options"></p>

Settings (tray menu, or the button in the chooser) cover: how many items to keep (default: all of them, forever), forgetting by age, the space allowed for pictures (default 2 GB, oldest pictures go first), the largest single copy, what to do with sensitive copies, apps whose copies are never saved, both shortcuts, whether picking pastes, and Start with Windows (Start at login).

Files, in `%APPDATA%\com.shadertech.clipboardjunkie\` on Windows and `~/Library/Application Support/com.shadertech.clipboardjunkie/` on a Mac:

- `history.db`: the history (SQLite). It is not encrypted, like any file in your profile; sensitive copies only land here if you choose Keep forever.
- `settings.json`: the settings.

## macOS

- Pasting into the app you came from needs **Accessibility** access. The first time you pick an item, ClipboardJunkie opens System Settings > Privacy & Security > Accessibility; turn it on there. Until then a pick only puts the item on the clipboard, so Cmd+V still works.
- macOS sends no message when something is copied, so ClipboardJunkie checks the pasteboard four times a second, as other Mac clipboard tools do.
- Password managers mark copies with the [nspasteboard.org](http://nspasteboard.org) concealed and transient types; those count as marked private.
- A copy is credited to the app in front when it was made. "Never save copies from these apps" takes program names such as `KeePassXC` or `1Password`.
- It lives in the menu bar, with no Dock icon.

## Build and run

### Windows

You need [Rust](https://rustup.rs) (stable, MSVC toolchain) and the Visual Studio C++ build tools. WebView2 ships with Windows 10 and 11.

```powershell
cd src-tauri
cargo build --release
```

That gives `src-tauri\target\release\clipboardjunkie.exe`. For an installer, run `npx @tauri-apps/cli build` in `src-tauri` (NSIS, per-user).

[`scripts/rebuild.cmd`](scripts/rebuild.cmd) builds, installs the exe to `%LOCALAPPDATA%\Programs\ClipboardJunkie` and restarts it. A copy built from a source folder that is still on the PC also offers this as **Rebuild and install** in the tray menu and Settings.

### macOS

You need [Rust](https://rustup.rs) and the Xcode command line tools (`xcode-select --install`).

```sh
cd src-tauri
npx @tauri-apps/cli@2 build
```

That gives `src-tauri/target/release/bundle/macos/ClipboardJunkie.app` and a `.dmg` next to it. Drag the app to Applications. The build is only ad-hoc signed, so the first time, right click the app and choose Open.

## Development

```powershell
cd src-tauri
cargo fmt --check
cargo clippy --all-targets
cargo test
```

The tests cover secret detection, the history store and picture conversion. The same checks run on Windows and macOS on every push (`.github/workflows/ci.yml`).

The pictures in this README are the real pages in `ui/` with a made-up history: `python scripts/make-screenshots.py` (needs Pillow and Microsoft Edge) fakes the app's commands with `scripts/screenshots/mock-tauri.js` and redraws `docs/images/`.

The icon is drawn by [`scripts/make-icon.py`](scripts/make-icon.py) (needs Pillow). Then `npx @tauri-apps/cli@2 icon src-tauri/icons/source.png -o src-tauri/icons` makes every size.

## Releasing

1. Set the new version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, and commit.
2. Tag it and push the tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. [`.github/workflows/release.yml`](.github/workflows/release.yml) checks the tag matches both versions, builds the Windows installer and the universal Mac app, and puts them in a draft release.
4. Check the draft on GitHub and publish it.

## Licence

MIT, see [LICENSE](LICENSE).
