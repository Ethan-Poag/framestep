# Updates, installer and release process (v0.1.3)

## What the user sees
* **At start-up** FrameStep quietly asks GitHub for the latest release (`https://api.github.com/repos/Ethan-Poag/framestep/releases/latest`, 6 s timeout, in a background thread). **At most once per 24 h** (`last_update_check` in settings). Offline, rate limited, 404 (no release yet) or garbage: **silent**.
  Switch it off in **Settings > General > Updates**. **Help > Check for updates...** checks right away, ignores "skip" and always answers ("newest version" or "could not check, try later").
* A newer release (semver; `0.1.2-test < 0.1.2 < 0.1.3`) opens **"FrameStep vX is available"** with the release notes.
  * **Windows**: *Update now* / *Later* / *Skip this version*. "Update now" downloads `FrameStep-Setup-vX.exe`, verifies its **SHA-256** against `FrameStep-Setup-vX.exe.sha256` (a mismatch, a missing or invalid checksum file = the file is deleted, nothing is installed, the user sees a plain message), saves settings, starts the installer **silently** (`/S /UPDATE=<pid> /RELAUNCH=1`) and closes. The installer waits for FrameStep to exit, replaces the program files (keeping one backup of the previous version in `<install dir>\previous\`), and starts the new FrameStep. Screenshots, `.framestep` folders, exports and settings are never touched (they are not in the install folder).
  * **Linux** (source builds): the same dialog with a copyable command instead of *Update now*: `cd "<repo>" && git pull && cargo build --release && install -m755 target/release/framestep ~/.local/bin/framestep` - `<repo>` is detected from the build (the folder the binary was built from, if it still exists), otherwise a placeholder.
* *Skip this version* hides the automatic prompt for that version only; a newer one prompts again.

## Installer (Windows)
* `FrameStep-Setup-vX.exe` is an NSIS installer (`installer/framestep.nsi`): per-user (`RequestExecutionLevel user`, no admin/UAC) into `%LOCALAPPDATA%\Programs\FrameStep`, framestep.exe + all FFmpeg DLLs, Start Menu and desktop shortcuts with the whale icon, an Add/Remove Programs entry (HKCU) with an uninstaller, branded welcome page, **"Launch FrameStep"** on the finish page. Two clicks: Install, Finish.
* **Uninstall** removes only the program files, shortcuts and registry entries. **It never deletes** `.framestep` project folders, exports, videos, or the settings in `%APPDATA%\FrameStep` (the uninstall page says so).
* Silent options: `/S` (silent), `/UPDATE=<pid>` (wait for that process to exit first), `/RELAUNCH=1` (start FrameStep when done).

## Building the release assets
```
scripts/fetch_nsis.sh            # once: installs makensis user-locally ($HOME/tools/nsis, no root)
scripts/build_installer.sh       # builds the Windows exe (framestep-win-build + bundle), the installer, the portable zip and the .sha256 files in dist/
scripts/test_installer_wine.sh   # install / launch / reinstall (backup) / uninstall under wine, checks files, shortcuts, registry and that user data survives
scripts/test_update_wine.sh      # fake local feed: framestep.exe as "0.1.2-test" finds v0.1.3, downloads + verifies the installer, installs it silently, relaunches
```
Assets produced (names matter - the updater relies on them):

| file | purpose |
|---|---|
| `FrameStep-Setup-v0.1.3.exe` + `.exe.sha256` | installer (what "Update now" downloads) |
| `FrameStep-Windows-v0.1.3.zip` + `.zip.sha256` | portable zip (framestep.exe + DLLs + README) for people who do not want to install |

`.sha256` files are `sha256sum` output (`<hash>  <file name>`); the updater takes the first token.

## Release process (done by the maintainer; the build scripts never publish anything)
1. Bump `version` in `Cargo.toml` and `assets/windows/framestep.rc`; commit; `git push origin main`.
2. `scripts/build_installer.sh` -> `dist/`. Optionally `scripts/test_installer_wine.sh`.
3. Create tag **`v0.1.3`** and a GitHub release (not a draft, not a pre-release - the `releases/latest` endpoint ignores both) whose notes are the "What's new" text shown in the update dialog.
4. Attach the four files above with exactly those names.
5. Existing installs see the update within a day (or via Help > Check for updates).

## Testing hooks
`FRAMESTEP_UPDATE_FEED=<url>` replaces the GitHub URL, `FRAMESTEP_CURRENT_VERSION=<semver>` pretends to be another version (both used by `tests/update_flow.rs` and the wine scripts). Unit tests: semver ordering incl. pre-releases, once-a-day rule, release-JSON asset matching, checksum parsing/verification (mismatch deletes the file); `tests/update_flow.rs` runs a fake HTTP release server: newer / up to date / 404 / garbage / 403 / offline, verified download with progress, wrong hash, invalid checksum file, missing checksum asset, unreachable asset, and the app flow (manual check, skip, once-a-day, disabled auto-check, silent failures, failed download keeps the app running).
