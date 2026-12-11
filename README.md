# Wallpaper Workshop Installer

Download Steam Workshop wallpapers with **DepotDownloaderMod** and install them
into **Wallpaper Engine**'s `projects/myprojects` folder.

New to the project? [INSTALL.md](INSTALL.md) walks through the prebuilt release.

The project ships two programs that share one backend and one `config.toml`:

| Binary | Purpose |
| --- | --- |
| `wallpaper-workshop-installer` | The original interactive CLI. |
| `wallpaper-workshop-gui` | A Windows desktop GUI for the same workflow. |

The GUI does **not** scrape console output or shell out to the CLI. Both
frontends call the library in `src/lib.rs` directly, so progress, cancellation,
error mapping, and installation behave the same way.

## Requirements

- Windows 10 or newer.
- Rust 1.81 or newer (for building from source).
- [DepotDownloaderMod](https://github.com/SteamAutoCracks/DepotDownloaderMod)
  (`DepotDownloaderMod.exe`). Included in the release package; source builds
  need their own copy.
- Wallpaper Engine installed through Steam.
- A Steam account that owns Wallpaper Engine. Its workshop depots are part of a
  paid app, so anonymous sessions are normally rejected with `AccessDenied`.
  Shared community accounts are covered in [Steam account](#steam-account).
- Microsoft Edge WebView2 Runtime for the embedded Workshop browser. It ships
  with current Windows 10 and 11 installs and is not bundled here.
- .NET 9 runtime (x64) for DepotDownloaderMod. The downloader included in the
  release package will not start without it.

## Steam account

DepotDownloaderMod needs an account that owns Wallpaper Engine. If you do not
own it, people post shared "free" Wallpaper Engine accounts on Instagram,
TikTok, YouTube, and Telegram (search for "wallpaper engine free account").
These accounts are not official: they change or disappear often, may ask for a
Steam Guard code, and Steam can suspend accounts used this way. Both frontends
can answer a Steam Guard code: the CLI reads it from the terminal, the GUI
shows a code dialog when the downloader asks for one. Only enter a shared
account password into Steam itself, never into a third-party page.

Working accounts - Feel free to contribute
```text
michelle5231:22vetlkasn3naks9f
```

## Build and run

From the workspace root:

```powershell
# CLI
cargo build --release --bin wallpaper-workshop-installer
cargo run --bin wallpaper-workshop-installer

# GUI (the -p selector is required from the workspace root)
cargo build --release --bin wallpaper-workshop-gui
cargo run -p wallpaper-workshop-gui --bin wallpaper-workshop-gui
```

Release binaries are written to:

```text
target\release\wallpaper-workshop-installer.exe
target\release\wallpaper-workshop-gui.exe
```

`build.bat` runs the workspace release build and copies both executables to the
repository root. The published release is built from that script, not from a
bare `cargo build`.

To keep the multi-gigabyte compiler cache on another drive, set
`CARGO_TARGET_DIR` (for example `D:\Cache\cargo-target`) in the user
environment. Cargo reuses that folder for every build, and `build.bat` copies
the executables from it when the variable is set.

Optional: build a CLI with the static C runtime for easier copying between
machines:

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release --bin wallpaper-workshop-installer
Remove-Item Env:\RUSTFLAGS
```

The GUI follows the Windows app theme by default. In **Settings → Appearance**
you can switch between **System**, **Light**, and **Dark**; the header button is
a quick Light/Dark toggle.

## Using the GUI

1. Make sure **Settings** points at `DepotDownloaderMod.exe` and Wallpaper
   Engine's `myprojects` folder. Use **Select exe...** and **Select folder...**
   to pick each path with the Windows dialog instead of typing it. **Reveal**
   shows the current target in Explorer.
2. Paste a Workshop link or numeric ID, or drag a link, URL shortcut, or text
   file anywhere onto the window. Multiple links/IDs can be pasted at once (up
   to 50). Pressing **Ctrl+V** anywhere in the window also queues a Workshop
   link from the clipboard.
3. Watch each queued card for title, ID, progress, download rate, ETA, and
   status. Cards support cancel, retry, reinstall, and **Open folder** once an
   install target exists. The queue toolbar pauses or resumes the worker,
   retries every failed item, and clears finished entries.
4. Use the collapsible **Activity** panel for color-coded logs. Filter by
   level, copy the visible log, save it to a file, or toggle auto-scroll.
5. **History** records successful and failed installs with thumbnails and day
   headers. Search by title, ID, or error text, filter by status, retry, or open
   the installed folder. Search covers the whole history; the list renders the
   newest 100 matches at a time so a long history keeps scrolling smoothly.
6. **Installed** scans `myprojects` and shows every wallpaper as a rounded tile
   with its preview, title, and folder size. Search by title or ID, sort by
   newest, name, or size, open the folder, open the Workshop page, refresh the
   list, or move a wallpaper to the Recycle Bin after a confirmation dialog.
   The scan runs in the background and thumbnails decode a few per frame, so a
   large library opens without freezing the window. The grid fits its column
   count to the window width, so every card stays visible and clickable at the
   minimum size.

The window title and the Windows taskbar button show download progress while the
queue is active, turn red after a failure, and return to normal when it empties.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open the Workshop browser. |
| `Ctrl+L` | Focus the Workshop link input. |
| `Ctrl+F` | Go to History. |
| `Ctrl+,` or `Ctrl+S` | Go to Settings. A second press saves. |
| `Ctrl+V` | Queue a Workshop link from the clipboard (when no text field has focus). |
| `Esc` | Close the top dialog: Steam Guard, delete confirmation, update, close prompt. |

**Browse** opens the Wallpaper Engine Workshop in an embedded WebView2 window
inside the app. Workshop items you open there are collected in the Browse tab
with their title and preview, each with a checkbox so you can queue one,
**Install selected**, or **Install all**. Steam's cookie banner is rejected
automatically in every locale, including builds that draw it outside a standard
dialog.

On startup the app probes the downloader executable, the .NET 9 runtime,
WebView2, and the `myprojects` folder. Results appear in **Settings > Environment
checks**, with a one-click link to the relevant download and a **Recheck**
button. Saving or reloading the configuration re-runs them.

Settings also switches the interface language between **English**, **German**,
and **Finnish**. The change applies immediately and is remembered; backend and
downloader messages stay in English.

Settings edits the same `config.toml` as the CLI. Paths must exist before saving;
saving validates both paths, including a write test on the `myprojects` folder.
Credentials are optional, but a password without a username is rejected. The
GUI saves the Steam password to Windows Credential Manager and only falls back
to plain text in `config.toml` if the credential store rejects it. When a
username is set, **Forget saved** clears the stored password from Windows
Credential Manager and from `config.toml` in one step. **Test configuration**
checks completeness and path validity; it does not perform a live Steam login.

Only one GUI instance runs per session. Launching it again focuses the open
window instead of starting a second copy. A restored window that would open
entirely off-screen is moved back onto the primary monitor.

The window size, position, theme choice, queue, and history are remembered in:

```text
%APPDATA%\wallpaper-workshop-gui\data\app.ron
```

Queue entries that were active when the app closed are restored as cancelled so
they cannot silently resume. Closing the window with active downloads asks the
worker to stop and waits briefly for cleanup. A job that has already started
installing is never force-closed: the app waits for the folder swap to finish,
so closing the window cannot leave a half-installed wallpaper behind.

## First launch

On the first run the app offers to create a **Desktop** shortcut and a
**Start menu** shortcut (the one under the Windows key). Both are checked by
default; uncheck either, then choose **Create shortcuts** or **Not now**. The
prompt appears once and the choice is remembered.

## Updates

The GUI checks the latest GitHub release on startup. When a newer version exists
a dark-overlay dialog offers **Update** and **Cancel**:

- **Update** downloads the release ZIP to a temporary folder, shows progress,
  verifies the asset's SHA256 digest when GitHub publishes one, then replaces
  the app and restarts it. Settings and history are kept. An open Workshop
  browser is closed first, because Windows locks the running executable.
- **Cancel** skips the update for this session.

The replacement retries a failed copy a few times before relaunching the current
version, and the downloaded ZIP is kept until the copy succeeds. Update folders
left by an interrupted download are cleaned from `%TEMP%` on the next start.

The install folder must be writable. If the app sits in `C:\Program Files`,
move it to a user folder or run it elevated. Debug builds skip the check unless
`WALLPAPER_WORKSHOP_FORCE_UPDATE_CHECK=1` is set.

## Run logs

The CLI appends downloader output to `out.txt` and errors to `err.txt` in the
working directory, creating both on first run. Bare progress percentages are
skipped so the logs stay readable. Both files are gitignored.

## Using the CLI

```text
wallpaper-workshop-installer [OPTIONS]

OPTIONS:
    -c, --config <PATH>      Use a specific config.toml instead of the default
    -u, --username <NAME>    Steam username (overrides config.toml)
    -p, --password <PASS>    Steam password (overrides config.toml)
    -h, --help               Print help
    -V, --version            Print the version
```

At the prompt, paste a full Workshop URL or a numeric published-file ID. Type
`exit`, `quit`, or `q` to stop. With no saved password the CLI inherits the
terminal, so DepotDownloaderMod can ask for the password and a Steam Guard code
directly. If `config.toml` has a password, the CLI sends it over stdin instead
of the command line and forwards what you type for the Steam Guard prompt.

Passing `--password` on the command line can still expose it to other local
processes. Prefer the interactive prompt or a protected `config.toml`.

## Configuration

The CLI and GUI look for `config.toml` in this order:

1. `config.toml` next to the executable.
2. Up to three parent folders of the executable (development convenience).

The current working directory is ignored. Start the CLI with `-c <PATH>` to
use a specific file.

On first run a commented template is created with an empty `myprojects_path`,
but an existing file is never overwritten. Set the path to your own Wallpaper
Engine library; relative paths inside the file are resolved from the folder that
contains `config.toml`.

```toml
# Path to DepotDownloaderMod.exe.
depot_downloader_path = "DepotDownloaderMod/DepotDownloaderMod.exe"

# Wallpaper Engine's user project directory.
myprojects_path = "<SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects"

# Optional Steam credentials. Leave commented out to be prompted by the CLI.
# username = "your_steam_username"
# password = "your_steam_password"
```

The GUI preserves comments and formatting around the fields it writes, and
validates the resolved paths before saving. Saves go to a temporary file that is
renamed over `config.toml`, so a crash during a save cannot leave a truncated
config behind.

## How an install works

1. DepotDownloaderMod is started for app `431960` with the requested Workshop
   published-file ID and a temporary staging directory.
2. Progress lines are parsed by the shared backend and surfaced as progress
   events.
3. The downloaded folder is located by its `project.json`.
4. The title is read from `project.json` for the folder name, queue card, and
   history entry.
5. The project is copied to `myprojects\<title>_<workshop-id>\`, replacing an
   existing folder with the same name. The CLI and GUI use the same name.
6. An existing installation is moved aside before the swap. If the final rename
   fails, the old folder is restored instead of being deleted.

Downloads are processed one at a time.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| `AccessDenied` or depot errors | Sign in with an account that owns Wallpaper Engine. |
| Steam Guard prompt / login failure | The GUI opens a code dialog during the download. Confirm a username and password are set in Settings, then install the item again for a fresh code. |
| "Could not open folder" | The configured or recorded path no longer exists. Fix it in Settings or History. |
| Settings will not save | Both configured paths must exist and point at the downloader executable and `myprojects` directory. |
| Wrong `config.toml` used | Start the program from the folder containing the intended file, or use `--config <PATH>` with the CLI. |
| Workshop browser is blank or white | Install or repair the Microsoft Edge WebView2 Runtime. |
| DepotDownloaderMod exits immediately | Install the .NET 9 x64 runtime, then retry. |
| Update reports a failed SHA256 check | The download was corrupted or an old release asset was replaced. Choose **Update** again; if it repeats, download the ZIP from the release page manually. |

Never commit `config.toml`; it is gitignored for that reason. The GUI stores the
Steam password in Windows Credential Manager. If the credential store is
unavailable it falls back to plain text in `config.toml`, so treat that file as
a secret either way. Both frontends feed a saved password to the downloader over
stdin, not as a command-line argument, so it does not appear in the process
list, and neither writes passwords to the activity log.

## Project layout

```text
.
├─ Cargo.toml                 # Workspace + shared library package
├─ build.bat                  # Release build used for published packages
├─ config.toml                # Shared runtime configuration
├─ .github/workflows/          # CI checks and tag-driven release packaging
├─ assets/
│  ├─ logo.png                # Window and taskbar icon source
│  └─ logo.ico                # Multi-size icon embedded in the exes
├─ src/
│  ├─ lib.rs                  # Shared backend modules
│  ├─ config.rs               # Shared config read/save/template logic
│  ├─ credentials.rs          # Windows Credential Manager password storage
│  ├─ downloader.rs           # DepotDownloaderMod process + progress/errors
│  ├─ installer.rs            # project.json discovery and installation
│  ├─ local_steam.rs          # Local Steam library diagnostics
│  └─ workshop.rs             # URL/ID parsing and validation
├─ cli/
│  ├─ Cargo.toml
│  └─ src/
│     ├─ main.rs              # CLI binary
│     └─ logging.rs           # out.txt / err.txt run logs
├─ gui/
│  ├─ Cargo.toml
│  └─ src/
│     ├─ main.rs              # eframe entry point; also hosts --workshop-browser
│     ├─ browser.rs           # Embedded WebView2 Workshop browser (child process)
│     ├─ workshop_browser.rs  # Browser child process handle and ID intake
│     ├─ installed.rs         # myprojects scan and preview thumbnails
│     ├─ app.rs               # App state, queue orchestration, persistence
│     ├─ bridge.rs            # Download worker thread, events, cancellation
│     ├─ updater.rs           # Startup update check, download, self-replace
│     ├─ shortcut.rs          # First-run Desktop and Start menu shortcuts
│     ├─ single_instance.rs   # One GUI instance; second launch focuses it
│     ├─ model.rs             # Queue/history/settings/theme model
│     ├─ errors.rs            # Friendly error mapping
│     ├─ theme.rs             # Dark/light palettes and egui style
│     └─ ui/                  # Header, tabs, cards, logs, toasts, settings
└─ DepotDownloaderMod/        # Downloader executable and its runtime files
```

## Development checks

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

GitHub Actions runs the first three checks and the release build on every push
to `main` and every pull request. Pushing a `v*` tag runs them again before
packaging and fails when any manifest version differs from the tag. The release
workflow also checks the DepotDownloaderMod archive against a pinned SHA256
before bundling it.

A release zip contains the single GUI executable, `DepotDownloaderMod/`, the
docs, and the license files. The Workshop browser is embedded in the executable,
and the bundled downloader sits next to it where first-run configuration finds
it automatically. You can also point `depot_downloader_path` at an existing
copy.

## Credits

See [CREDITS.md](CREDITS.md). If you redistribute this project or ship a
derivative, keep `LICENSE` and `CREDITS.md`, and name this project and its
author in your README or about screen.

## License

MIT. See [LICENSE](LICENSE). The release package also contains third-party
binaries under their own licenses; see [THIRD_PARTY.md](THIRD_PARTY.md).
