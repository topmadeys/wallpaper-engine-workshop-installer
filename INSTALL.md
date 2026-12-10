# Installation guide

This guide covers the prebuilt Windows release. The download contains one
application executable and the downloader it depends on. Keep them together.

## What is in the release

```text
wallpaper-workshop-gui.exe     The application (Workshop browser is embedded)
DepotDownloaderMod\            Required Steam downloader and its libraries
INSTALL.md                     This guide
README.md                      Feature and configuration reference
LICENSE                        Project license (MIT)
THIRD_PARTY.md                 Third-party licenses
CREDITS.md                     Attribution
```

No `config.toml` is included in the release. On first run the app creates
one next to the EXE using the local folder you choose; it never contains another
machine's paths.

The first run also asks whether to create a **Desktop** shortcut and a
**Start menu** shortcut. Uncheck either one, then choose **Create shortcuts** or
**Not now**. The prompt is shown once.

## Requirements

- Windows 10 or newer, 64-bit.
- Microsoft Edge WebView2 Runtime. It is preinstalled on current Windows
  versions; if the Workshop browser stays blank, install it from
  <https://developer.microsoft.com/microsoft-edge/webview2/>.
- .NET 9 runtime, x64:
  <https://dotnet.microsoft.com/download/dotnet/9.0>. DepotDownloaderMod is a
  .NET 9 application and will not start without it.
- Wallpaper Engine installed through Steam.
- A Steam account that owns Wallpaper Engine. Workshop depot keys are part of
  the paid app, so anonymous sessions normally fail with `AccessDenied`.

## Step 1: Extract the release

1. Download `wallpaper-workshop-v*.zip` from the Releases page.
2. Right-click the ZIP, choose **Extract All**, and pick a writable folder such
   as `D:\Tools\WallpaperWorkshop`.
3. Do **not** run the executable from inside the ZIP preview and do not move the
   EXE away from the `DepotDownloaderMod` folder. The first-run configuration
   looks for `DepotDownloaderMod\DepotDownloaderMod.exe` next to the EXE.

If Windows SmartScreen appears, choose **More info -> Run anyway** after
verifying that the file came from this project's Releases page.

## Step 2: Open Settings

1. Start `wallpaper-workshop-gui.exe`.
2. Click the **Settings** button in the top-right corner of the header.
3. Set **DepotDownloaderMod executable** with **Select exe...**, or leave the
   prefilled value:

   ```text
   DepotDownloaderMod/DepotDownloaderMod.exe
   ```

   This relative path is resolved from the folder containing `config.toml`,
   which is the same folder as the EXE on a fresh install. A green check means
   the file was found.

4. Set **Wallpaper Engine myprojects folder** with **Select folder...**. In
   Steam:

   **Library -> Wallpaper Engine -> gear icon -> Manage -> Browse local files**

   Then open:

   ```text
   projects\myprojects
   ```

   Example:

   ```text
   <SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects
   ```

5. Click **Test configuration**, then **Save settings**.

The shared configuration file is `config.toml` next to the EXE. Creating or
changing it by hand works too; the GUI keeps the file's comments intact.

## Step 3: Add the Steam account

1. In **Settings -> Steam account**, enter the Steam username and password of an
   account that owns Wallpaper Engine.
2. Click **Save settings**. The password is stored in Windows Credential Manager
   when available and is not written to `config.toml`.
3. A password alone is rejected; enter a username too. An empty password keeps
   an already stored password.

The GUI sends the password to DepotDownloaderMod over stdin, not as a command
line argument, so it does not appear in the process list.

## Step 4: Install a wallpaper

1. Open the **Browse** tab and click a Workshop item, or paste a Workshop link
   or numeric ID into the input field on the **Queue** tab.
2. Press **Add** / **Install** to queue it.
3. Watch the queue card. The first download may pause while Steam asks for a
   Steam Guard code.

### Steam Guard codes

When Steam requires a code, the GUI opens a **Steam Guard** dialog:

- **Mobile authenticator:** enter the current 5-character code and click
  **Submit code**, or press Enter.
- **Email code:** enter the code from the Steam email.
- **Mobile approval:** if Steam only asks you to approve the sign-in in the
  Steam app, approve it there; no code entry is needed.

The dialog closes after submission. If Steam rejects the code, the download
fails and the queue card shows the reason; install the item again to get a new
code prompt. Codes expire quickly, so enter them as soon as the dialog opens.

## Step 5: Use the wallpaper

1. Wait for the queue card to report **Installed**.
2. Open Wallpaper Engine. The wallpaper appears under **Installed** or
   **Local files**; if it does not, click the refresh button.
3. Apply it as usual.
4. The app's **Installed** tab lists everything in `myprojects` as preview
   tiles. Each tile has **Open**, **Page**, and **Delete**; Delete asks for
   confirmation first.

Files are installed as:

```text
<myprojects>\<wallpaper title>_<workshop id>\
```

The CLI installs to the same name, so either frontend can refresh the item.

## Updating the app

The app checks GitHub for a newer release when it starts. If one exists, a
dialog appears with **Update** and **Cancel**. **Update** downloads the release
into a temporary folder, replaces the app files, and restarts it; **Cancel**
keeps the current version until the next launch. The folder containing the EXE
must be writable, so avoid `C:\Program Files` unless you run the app elevated.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| `DepotDownloaderMod.exe` not found | Keep the `DepotDownloaderMod` folder next to the EXE, or point **DepotDownloaderMod executable** at the correct full path. |
| DepotDownloaderMod closes immediately | Install the .NET 9 x64 runtime, then retry. |
| Blank or white Workshop browser | Install or repair Microsoft Edge WebView2 Runtime. |
| `AccessDenied` / depot key errors | The signed-in account does not own Wallpaper Engine. Use an account that does, or buy the app. Family sharing normally does not grant workshop depot keys. |
| Steam Guard dialog does not appear | Open **Settings -> Test configuration** and confirm a username and password are set. Without a password the GUI cannot answer the login prompt. |
| Steam Guard code rejected | Codes expire. Install the item again and enter the newly requested code. |
| Settings will not save | Both paths must exist. `myprojects` must be writable. |
| Wrong `config.toml` used | The app uses `config.toml` next to the EXE, then a short ancestor search. The working directory is ignored. Use the CLI `--config <PATH>` for a specific file. |
| "Could not open folder" | The path moved or the drive letter changed. Fix it in Settings or History. |

## Uninstall

1. Close the application.
2. Delete the extracted release folder.
3. Optionally remove the Steam password stored under Windows Credential Manager
   for the Steam username, and delete `config.toml` if you made one outside the
   release folder.

Uninstalling does not remove wallpapers already copied into Wallpaper Engine's
`myprojects` folder.

## Related files

- Feature reference and configuration: [README.md](README.md)
- Licenses: [LICENSE](LICENSE), [THIRD_PARTY.md](THIRD_PARTY.md)
- Attribution: [CREDITS.md](CREDITS.md)
