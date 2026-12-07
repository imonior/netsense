# Changelog

All notable changes to NetSense are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project adheres to
[Semantic Versioning](https://semver.org/).

## [2.1.5] - 2026-12-07

### Fixed

- **macOS printer names in the 3B candidate list now match System Settings on any display language.** `lpstat -l -p` translates every label through Apple's gettext catalog — even `LC_ALL=C` still prints `打印机_10_20_20_30闲置…` / `描述：` on a Chinese-language Mac, so the English keyword parser found no printers and the editor fell back to the raw CUPS queue name (`_10_20_20_30`). The macOS path now builds the list from `lpstat -l -e` URIs (queue names; the `ipp://localhost/printers/` marker filters DNS-SD destinations) and takes the human name from `system_profiler SPPrintersDataType -json`, whose keys are fixed English while values may be Chinese, Japanese, Korean or any other language. Queue names and display names are paired first on the exact device URI shared by both sources, then on a normalized ASCII name key; a colliding or failed match falls back to the queue name, so the write target is never guessed. This also covers queues whose names carry a suffix the display name lacks (`HP_Smart_Tank_510_series` vs `HP Smart Tank 510`). The default marker also accepts a fullwidth colon. (`src-tauri/src/platform.rs`, `src-tauri/src/platform/macos.rs`, `DEVELOPMENT.md`)

## [2.1.3] - 2026-12-07

### Changed

- **Manual apply now pins the applied configuration until it is explicitly released.** A tray/editor `apply_profile` used to hand control straight back to automatic evaluation: a non-matching profile applied its ELSE branch, then the fallback (or the next evaluation) overwrote it, so the click looked non-persistent. A committed apply now enters a manual takeover alongside "Set DHCP": automatic evaluation, fallback, health monitoring and persistent workers stay suspended, and the tray banner names the pinned profile and branch. Failed or rolled-back applies are never pinned. `resume_automation` and `probe_network` release the pin; probing reuses the same apply chain but deliberately does not pin, and "Set DHCP" replaces the pin with the DHCP takeover. A network-fingerprint change still never releases a takeover. (`frontend/popup.html`, `src-tauri/src/engine.rs`)

## [2.1.2] - 2026-11-30

### Changed

- **"Set DHCP" is now a manual takeover that only an explicit action releases.** Previously a change to the network fingerprint (SSID / gateway MAC / BSSID / primary interface / interface set / tunnel set) automatically resumed automation — exactly the instability that makes a user reach for DHCP in the first place. Automation, health monitoring, persistent workers and the fallback now stay suspended until the user presses "Resume automatic detection", probes the network, or applies a profile. The tray panel shows a persistent banner with a one-click resume button, and the engine view exposes `automation_held` so the panel never has to guess. A committed manual apply releases the takeover; probing releases it on entry (even if the probe ends in a conflict or an unreadable identity). A network-fingerprint change alone never releases it — the set of tunnels is part of that fingerprint, and IP changes make VPN tunnels reconnect, which would otherwise cancel the takeover. (`frontend/popup.html`, `src-tauri/src/engine.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/main.rs`)

### Added

- **Quick Switch rows now carry a Disable / Enable button.** `set_profile_enabled` flips only that Profile's `enabled` flag, validates the whole config, saves it and wakes the engine; a disabled Profile never matches and the fallback still takes over on zero match. Two new commands and six new i18n keys ship in all five languages, bringing the table to 76 commands and 756 keys. (`frontend/popup.html`, `src-tauri/src/ipc.rs`, `src-tauri/src/i18n/`)

## [2.1.1] - 2026-11-23

### Added

- **The Settings page can now open the default script folder directly.** The button beside "Choose folder" reuses the existing `sett.open_folder` label and calls `open_script_folder`. The backend resolves `script_dir` or the default `<config>/scripts`, creates the folder if needed, and opens it with the system file manager — the path shown in Settings and the folder actually opened therefore come from the same resolver, even after a manual config edit or a restore. (`frontend/settings.html`, `src-tauri/src/ipc.rs`, `src-tauri/src/main.rs`)

## [2.1.0] - 2026-11-23

### Added

- **The automation editor now calls a script a script, and can browse or create one in place.** The action row formerly labelled Path now reads Script (`editor.action_path`): it only ever held a script file. The field's browse button calls `pick_script` to open the native file picker, and the new Script button opens an editor whose content is written by `save_script` into the folder chosen via `get_script_folder` / `set_script_folder`. That folder defaults to `<config>/scripts`; `script_dir` stays unset until the user picks one. Saving a new script registers its absolute path in `config.allowed_scripts` immediately, so the file just written can run without a second whitelist edit. (`frontend/editor.html`, `frontend/settings.html`, `src-tauri/src/ipc.rs`, `src-tauri/src/i18n/`)
- **Choosing a script in the automation editor now warns when that script cannot run, and can grant just that one path on the spot.** Picking a script used to only copy its path into the field; the engine then refused it at evaluation time, so the configuration looked saved while the action silently never fired. The picker now asks the backend `is_script_trusted` before filling the field. An untrusted path opens a confirmation explaining that the script will be refused until allowed; only an explicit allow calls `trust_script`, which registers that single path in `config.allowed_scripts` and fills the canonical path back into the editor. Cancelling leaves the field unchanged. Two new commands and five new i18n keys ship in all five languages, bringing the table to 750 keys. (`src-tauri/src/ipc.rs`, `frontend/editor.html`, `src-tauri/src/i18n/`)

## [2.0.2] - 2026-11-19

### Added

- **The automation editor now opens on the profile that is actually in effect.** Previously the first profile in the file was selected regardless of which one the engine reported as live, so the other three columns showed a configuration that was not running. The editor now waits for the engine view and selects the active (or fallback) profile automatically — the same state as if the user had clicked that row — so conditions, network and actions are filled in without a click. A profile the user picked by hand is never overridden by later status broadcasts. A regression case in `scripts/editor-smoke.mjs` pins both the automatic choice and the fact that a manual pick survives broadcasts. (`frontend/editor.html`, `scripts/editor-smoke.mjs`)

### Fixed

- **The public-IP readout shows its location again in the Chinese interface.** The `myip.ipip.net` endpoint actually returns "当前 IP：…  来自于：…" (lái zì yú), but the parser only recognized the reversed "自来于" (zì lái yú); the IP was read while the location stayed empty, leaving a bare address in Settings. Both word orders are now accepted, and a unit test pins the real response shape. (`src-tauri/src/ipc.rs`)
- **The log window uses aligned columns and stays responsive on long files.** The plain text block is replaced by time / level / category / message columns, with levels colored in their own column and search hits highlighted in place. Log lines are parsed once per file read and cached, rows reuse their DOM nodes instead of rebuilding the whole subtree on each keystroke, consecutive filter changes are coalesced into a single frame, and layout is contained to the log body — so filtering thousands of lines stays responsive. (`frontend/logs.html`)
- **Update-path addresses are no longer cut off in the narrow Settings window.** Each path row became a grid: the address wraps instead of being ellipsized, the "follow system" row puts the detected proxy address on a second line, and timing has its own right-aligned column with the full text on hover. (`frontend/settings.html`)
- **Large windows get a readable type scale without crowding the tray.** The editor and log windows use a larger body size and headings, while the tray, Settings and result popup keep their compact text. Four radius tiers plus a pill, four surface-matched shadow tiers, named line-height roles and tabular numerals are now shared scale tokens enforced by `scripts/validate.py` and documented in `DEVELOPMENT.md` and `frontend/README.md`. (`frontend/theme.css`, `frontend/editor.html`, `frontend/logs.html`, `scripts/validate.py`, `DEVELOPMENT.md`, `frontend/README.md`)

## [2.0.1] - 2026-11-18

### Added

- **Public-IP lookup is now a switch, and the "follow system" path shows the proxy address actually in use.** The Settings → proxy pane has a "Look up my public IP" toggle (on by default): turning it off sends no egress lookup at all, so the public IP is no longer disclosed to a third party, and the readout becomes a labeled "off" state instead of a silent dash. The "Follow system" path now queries the OS proxy once when the pane opens and displays the real address it would use (or an explicit "no system proxy"), so the row reports what it actually follows rather than leaving the user to guess. The egress lookup also picks its provider by UI language — the Chinese-language endpoint is tried first for Chinese interfaces, so the location text matches the interface. One new Tauri command (`set_public_ip_lookup`) and five new i18n keys ship in all five languages, bringing the table to 726 keys. (`src-tauri/src/ipc.rs`, `src-tauri/src/appconfig.rs`, `src-tauri/src/main.rs`, `frontend/settings.html`, `src-tauri/src/i18n/`)
- **The Settings → proxy pane is visually aligned with WireGuard Plus.** Update-path choices are now capsule rows with a green ring on the selected one, monospace addresses that no longer wrap into the timing column, and a compact × to remove a custom path instead of a wordy button. The speed-test button moved up to the section heading, the manual-add fields are a single tight inline row, and the long hints were shortened so all five paths and the add row fit the 480×600 window. The Settings, tray menu, applied-result popup, editor and log windows now share one set of scale tokens (font stacks, type scale, 8pt spacing, row heights, motion), button and scrollbar baselines, so the five windows read as one app. (`frontend/settings.html`, `frontend/theme.css`, `frontend/{popup,applied,editor,logs}.html`)

### Fixed

- **The applied-result popup no longer drops 3B results on slower Macs.** The popup used to wait for SSID sampling — 1.6–3.4 s on macOS 15.7.7 through the `system_profiler` fallback — before creating its state, so every `netsense://evaluation` arriving in that window was discarded and the popup showed 3A but never 3B. A targeted resend of the same result payload also reset already-received 3B results to empty. State is now created synchronously (the network card refreshes when sampling finishes), evaluations arriving before the first result are buffered, and a same-round resend keeps the 3B results already on screen. A regression case in `scripts/applied-render.mjs` pins both scenarios. (`frontend/applied.html`, `scripts/applied-render.mjs`)
- **Newly revealed mirror paths are now speed-tested.** When the public-IP lookup identified a mainland network, the preset mirror rows appeared after the first timing pass had already run, so they sat in the list with no measurement and the user could not tell which was fastest. A region change now triggers a fresh scan, and a rescan is queued when the list changes mid-scan instead of being dropped. (`frontend/settings.html`)

## [2.0.0] - 2026-11-18

### Fixed

- **DNS is now shown in every network summary even when empty, using a dash placeholder.** The status-tray menu, the applied-result popup, and the current-network column of the automation editor all hid the DNS row entirely when no DNS servers were configured. The DNS row is now always rendered, with a dash for an empty value, so the absence of DNS is explicit rather than ambiguous. (`frontend/netinfo.js`, `frontend/editor.html`)
- **The current-network column in the automation editor now updates live when the underlying network changes.** The editor polls the system every three seconds, but the merge order let a stale engine snapshot carried by a broadcast overwrite the freshly sampled status, so a Wi-Fi or wired switch appeared not to refresh while the window stayed open. The merge now lets the live sample win, so IP, DNS and SSID follow the new network. (`frontend/editor.html`)
- **Applying a static address no longer fails spuriously when the IP cannot be read back for an instant.** The macOS read-back verification sampled IPv4 through `ipconfig getifaddr` alone, with no fallback; right after a manual address is written the interface can briefly report no address, so all three samples came back empty and the apply was wrongly judged failed and rolled back — replaying the snapshot's static routes each time, which made the route count climb. Read-back now falls back to the `ifconfig` inet snapshot (the same source netmask and interface enumeration already use), with a unit test pinning the contract. (`src-tauri/src/platform/macos.rs`)

## [1.9.9] - 2026-11-10

### Fixed

- **The applied-result popup no longer shows a stale "Unknown" SSID after an in-app upgrade.** The popup rendered the SSID from the status snapshot taken at window init, which was empty on a fresh launch, so the success popup showed "Unknown" even though the system SSID was known. It now re-samples the network (`get_status` with `needs_bssid`) each time it receives a `netsense://applied` event and renders the freshly sampled SSID, eliminating the one-beat-late display. (`frontend/applied.html`)
- **The Settings window default width is narrowed and the saved geometry is migrated without discarding the user's layout.** The default width was reduced from 600 to 480 (and `minWidth` from 540 to 440) so it no longer overflows on smaller screens. Because the window already remembers its last size and position, a one-time `geom_ver` migration now corrects only the stale default width (600 → 480) on upgrade and leaves any saved position or custom size untouched — it no longer force-resets the saved geometry. (`src-tauri/src/appconfig.rs`, `src-tauri/tauri.conf.json`, `src-tauri/src/ipc.rs`)

## [1.9.8] - 2026-11-07

### Fixed

- **Tray-menu Probe now applies the fallback profile when no profile matches, and reports incomplete identity reads correctly.** Previously a manual Probe only logged "no profile matches" and never applied the fallback config, so a network with no matching profile kept whatever it had instead of switching to the fallback. Probe now reuses the same decide → apply → fallback chain as the automatic loop. It also distinguishes an unreadable identity: when the SSID / gateway MAC / BSSID cannot be fully sampled (for example Wi-Fi is dozing), Probe keeps the current configuration and shows "network identity could not be fully read; no comparison was performed" instead of falsely reporting a match result. One new i18n key (`notify.probe_unread`) ships in all five languages, bringing the table to 726 keys. (`src-tauri/src/engine.rs`)
- **The Settings window now remembers its position and size between sessions.** The Settings window is borderless, so closing it only runs the `close_settings` IPC command (never the native close path); its geometry was therefore never saved. `close_settings` now records the window geometry before hiding, and the window restores to the last size and position on the next open (converged to the work area). The default window width was also narrowed from 720 to 600 so it no longer overflows on smaller screens. (`src-tauri/src/ipc.rs`, `src-tauri/src/popup.rs`, `src-tauri/src/main.rs`, `src-tauri/tauri.conf.json`)

## [1.9.7] - 2026-11-04

### Fixed

- **Status-tray menu and settings window regressions from 1.9.6.** The settings window (`frontend/settings.html`) bottom bar (branding footer + Close button) is now a real bottom bar again: in 1.9.6 it was accidentally placed inside the horizontal flex container and rendered as a third column, while it should sit flush at the bottom of the window with the scrolling content above it. The About version number is now glued directly to its `Version` label, with the update-state pill (green when up to date / red when a newer version exists) following right after. Opening the settings window also triggers a silent background update check that fills the About card automatically, so clicking "Check now" is no longer required.
- **Persistent upgrade reminder in the tray menu.** When a newer version is available, the tray single-click menu (`frontend/popup.html`) now shows a persistent "Update available" banner at the top on every open. Previously this was a one-shot modal gated by a per-session flag. The banner offers "Update now" (opens the update modal) and "Release page".

## [1.9.6] - 2026-11-04

### Fixed

- **macOS UI polish for the status-tray menu, the applied-result popup, and the settings window.** The shared network-info renderer (`frontend/netinfo.js`, used by both the tray single-click menu and the applied popup) no longer shows a bare red `-` when an IPv6 address has not been obtained yet: with a mode configured but the address still absent it now shows the configured mode label (Automatic / Manual / Link-local), reserving the red warning for `manual` (explicit static config that failed to apply). The settings window (`frontend/settings.html`) gains a real bottom bar so the branding footer and the Close button sit on their own row and never overlap scrolling content; the Privilege channel row now wraps its long value instead of overlapping the label; the proxy current-IP block shows the IP and its geolocation on a full-width line; the About version number is left-aligned next to its label and colored green when up to date / red when a newer version exists; and the four links (GitHub / Release notes / Report an issue / License) now sit on one row. The author handle in the branding footer is corrected to `@imonior`.

## [1.9.5] - 2026-11-03

### Fixed

- **Windows in-app upgrade can no longer silently relaunch into the old build.** The relaunch helper only checked that an executable existed and launched it; but during a per-machine silent upgrade the running (locked) `NetSense.exe` cannot be overwritten by NSIS, so the file on disk stayed at the previous version while our helper started it — the user saw "restarting" yet got the unchanged app. `relaunch()` now resolves the installed exe (current dir, then the known `Program Files` locations) and reads its `FileVersion`; if it does not match `CARGO_PKG_VERSION` (ignoring the NSIS build number), it returns an error instead of launching the stale binary, and the frontend shows a "restart your computer" warning with a Retry button rather than a fake success. (`src-tauri/src/update.rs`, `frontend/popup.html`, `src-tauri/src/ipc.rs`)

### Added

- **Three new i18n keys for the Windows relaunch-stale path.** `popup.update_stale` (download finished but the installed app is still the old version — tells the user to reboot or click Restart now), `upd.exe_not_found`, and `upd.exe_stale` ship in all five languages, bringing the table to `726` keys. The frontend no longer swallows a relaunch failure: a failed `relaunch_app` now surfaces the real reason instead of claiming success. (`frontend/popup.html`, `src-tauri/src/i18n/`)

## [1.9.4] - 2026-11-03

### Fixed

- **macOS in-app upgrade now truly relaunches into the new version.** The relaunch helper's open branch wrongly sent every non-root console user through `launchctl asuser`, which cannot obtain a GUI session outside a root context and fails silently (its stdout/stderr go to `/dev/null`) — so the upgrade finished, the modal said "restarting", but nothing opened. The branch now launches with `open -n` directly for the logged-in user and reserves `launchctl asuser` for the genuine root-elevated case only. (`src-tauri/src/update.rs`, `frontend/popup.html`)
- **The applied-result popup no longer shows a bare `-` for the profile on a fallback match.** The top card read the payload's profile field, which is null when no profile matched and the fallback config was applied; the bottom "Applied profile" row already showed the localized fallback label. Both now render the same value: the profile name when one matched, otherwise the localized `popup.applied_fallback` label. (`frontend/applied.html`)

### Added

- **A "Restart now" button in the update-success popup.** Auto-relaunch can still be defeated on some setups (e.g. a process killed but the new instance never launching); the button calls `relaunch_app` once more so the user is never stuck on a dead modal. Two new i18n keys ship in all five languages, bringing the table to `726` keys. (`frontend/popup.html`, `src-tauri/src/i18n/`)

## [1.9.3] - 2026-11-01

### Added

- **The log viewer gains a category dimension that crosses with the level filter.** Log lines are classified into five categories (Network / Automation / Update / Config / App) at write time by the module that produced them: the four logging wrappers carry `#[track_caller]` and map the caller's source file to a layer, so none of the 100+ call sites had to change. The line format gains a category tag after the level (`[INFO] [net]`); old lines and the panic line, which carry no tag, fall back to App under filtering — the same rule the backend applies to anything outside the other four layers, so "All" always equals the union of the five filters. The viewer adds a category button row that stacks with the level and substring filters. (`src-tauri/src/log.rs`, `frontend/logs.html`, `src-tauri/src/i18n/`)
- **The settings window's About page is redesigned in the WireGuard Plus style.** Part one: the app icon on the left with four lines aligned to its height — name, tagline, version plus check status (green = up to date, red = a newer version was found online), and a "Check now" button with the time of the last check. Part two: a detailed introduction. Part three: four red links (GitHub / Release notes / Report an issue / License) pointing at the repository pages. The window's Close button moves to the bottom-right corner in red, and a branding footer sits bottom-left: `Develop by @//imonior/ ©2026 NetSense`, the author handle being a red link to `github.com/imonior`. (`frontend/settings.html`, `frontend/icon.png`)
- **The About page now remembers when the last update check ran.** Every `check_update` completion records an in-process timestamp; the About page echoes it via `get_app_settings` the moment the window opens, and the tray's silent startup check goes through the same command, so the value is already there. (`src-tauri/src/ipc.rs`, `src-tauri/src/state.rs`)

### Changed

- **The settings window's "Updates" section is renamed "Proxy".** What the section holds was always the network-egress choice (proxy modes, mirrors, speed tests, manual entries); the "Check for Updates" button and its result area move wholesale into the About page — status, progress bar and the "Update Now / Release Page" buttons all live there now, one place to read it all. (`frontend/settings.html`)

### Fixed

- **The macOS in-app upgrade now actually restarts into the new version.** The v1.9.1/1.9.2 install script guessed the old process by bundle path via `pgrep`; a path/case mismatch left the old instance alive, LaunchServices judged the app "already running" and `open` did nothing — new bytes on disk, old version in memory, while the UI claimed "restarting". The install script now only places the new bundle and never touches processes; a new `relaunch_app` command hands "kill the old instance by its exact PID → poll `kill -0` until it is fully gone → relaunch with `open -n` as the console user" to a helper script in its own process group, called by the frontend after `run_update` succeeds. The wait closes the race with the single-instance plugin (the new instance could otherwise forward its args to the dying old one and exit). Linux keeps the manual-restart hint as a fallback (its package manager self-relaunches). (`src-tauri/src/update.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/main.rs`, `frontend/popup.html`, `frontend/settings.html`)

- **The automation editor no longer blocks the first screen on `get_status` on Windows or macOS.** `get_status` feeds only the status bar, badges and engine view (not the form itself), yet it sat on the second-frame critical path of `loadAllInner` alongside the enumeration — so its cost (a full PowerShell launch chain on Windows, a `system_profiler` probe in the macOS fallback) stalled those widgets for seconds after the form had already painted. It is now pulled off the critical path into a background `loadStatus()` (same shape as the already-deferred `get_installed_apps`): the form paints after the cheap config/language/theme trio, the enumeration fills the SSID/interface/printer candidates on the next frame, and the status snapshot refreshes once `get_status` returns. A failed fetch is treated as "none" and retried on the next engine broadcast, instead of failing the whole window. (`frontend/editor.html`)

- **The Windows in-app upgrade now relaunches into the new version automatically.** The silent NSIS/MSI installer only drops the files and does not start the program, while `install_windows` returned without restarting and `relaunch_app` was a no-op on Windows — so after an upgrade the old process was gone and nothing started it, leaving the user to launch the desktop shortcut by hand. `relaunch()` now spawns a detached PowerShell helper (own process group, detached from the parent) that first confirms the new exe is in place, then kills this exact process by PID, then launches the new exe from the install dir. Killing before launching avoids the single-instance plugin forwarding the new instance to the dying old one. (`src-tauri/src/update.rs`, `frontend/popup.html`)

- **The tray menu and the editor's condition panel no longer break because of a rejected `get_status` call.** `get_status` required a `needs_bssid` argument, and the IPC key's exact casing is decided by the build-time macro; when the running binary and the frontend disagreed on that casing (stale incremental builds being the usual cause), the whole `get_status` call was rejected with "missing required key", which emptied the tray's network info (applied profile, interface, VPN, Quick Switch all shown as `-`) and stopped the editor's condition panel from rendering. The argument is now optional with a default, so the call can never be rejected — at worst it skips BSSID/RSSI sampling. (`src-tauri/src/ipc.rs`, affects `frontend/popup.html`, `frontend/editor.html`, `frontend/applied.html`)

## [1.9.2] - 2026-11-01

### Fixed

- **The macOS in-app upgrade can no longer uninstall the app without reinstalling it.** The installer script removed the old bundle (`rm -rf`) *before* copying the new one and relied on `set -e`, so whenever `ditto` failed for any reason (which on the previous build was also triggered by the still-running old process, since the kill step missed the uppercase `NetSense` binary) the script aborted with the old app already deleted and the new one never copied — leaving the user with nothing installed. The script now stages the new bundle into a temp dir, verifies it is a complete `.app`, and only then removes the old install and moves the verified copy into place; a missing or broken new bundle bails out *before* touching the installed app, so a failed upgrade can never delete it. The kill loop also excludes the installer's own PID. (`src-tauri/src/update.rs`)

- **The automation editor opens instantly again on macOS.** Its open-screen `get_status` unconditionally spawned `system_profiler SPAirPortDataType`, which on macOS 15.6+ takes 1–4 s and only supplies RSSI (never displayed) and BSSID (used solely by the engine fingerprint). `get_status` now takes a `needs_bssid` flag: the editor and panel pass `false` and skip that call, while the engine fingerprint path still passes `true` for the full sample. The editor's SSID readout is unaffected — it comes from the `netsense://status` broadcast and the `get_interfaces` primary fallback, neither of which depends on `system_profiler`. (`frontend/editor.html`, `frontend/popup.html`, `frontend/applied.html`, `src-tauri/src/platform/macos.rs`, `src-tauri/src/platform.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/conditions/identity.rs`, `src-tauri/src/state.rs`, `src-tauri/src/network/mod.rs`, `src-tauri/src/network/readback.rs`)

## [1.9.1] - 2026-10-31

### Fixed

- **The result popup's "current network" card now shows the real MAC address and subnet mask.** `refreshPrimary()` compared `get_interfaces`'s return against `Array.isArray`, but the IPC command returns a **JSON string**, not a parsed array — so the primary interface was always `null` and both fields fell back to `—` (the tray panel worked only because it parses the string first). The popup now parses the string before matching the array. Separately, the macOS `read_status` netmask fallback that `list_interfaces` gained in v1.9.0 was missing on this path, so that secondary source also returned `None`; `read_status` now parses the `ifconfig` hexadecimal mask too. (`frontend/applied.html`, `src-tauri/src/platform/macos.rs`)
- **The MAC address shown is now the one actually seen on the network.** It used to come from `networksetup`'s factory `Ethernet Address`, which on macOS Wi‑Fi private-addressing is not the address peers observe. `IfaceSnap` gained a `mac` field parsed from `ifconfig`'s `ether` line, and `list_interfaces` now prefers that; the factory address is still used as a fallback when an interface has no link-layer address. (`src-tauri/src/platform/macos.rs`)
- **The macOS in-app upgrade no longer leaves every window blank.** The installer script killed the old app with `killall netsense` (lowercase), but `tauri.conf.json`'s `productName` is `NetSense` and the binary is therefore named `NetSense` — `killall` is case-sensitive, so the old process was never terminated and `open` only raised the already-running, post-upgrade (window-stripped) instance to the front. The script now kills by the real bundle path via `pgrep -f '<target>/Contents/MacOS/'` + `kill -9` (independent of the binary's letter case), with `killall -I netsense` as a backstop, and it verifies after install that the quarantine `xattr` is gone, the installed `CFBundleShortVersionString` matches, and a self `codesign` check passes — each step echoed to the app log. A unit test (`darwin_install_script_is_valid_shell_and_kills_by_path`) asserts the generated script is valid shell and kills by path. (`src-tauri/src/update.rs`)

## [1.9.0] - 2026-10-31

### Added

- **The Settings → About page now credits the author and links the project's GitHub page.** The card used to show only the platform and the version. It now lists the author (`imonior`) and a `github.com/imonior/netsense` link that opens in the system browser via the existing `open_url` command (with `preventDefault` so the WebView never navigates away on its own). Two new i18n keys (`sett.author`, `sett.github`) ship in all five languages, bringing the table to 726 keys. (`frontend/settings.html`, `src-tauri/src/i18n/`)
- **Every window now reports to the backend once its page has finished initializing.** All five windows call the new `frontend_ready` command (with their window label) at the end of init, and the backend logs `frontend ready: <win>`. A blank-window report can now be bisected from the log alone: ready lines present means the scripts ran and the failure is in the rendering layer; no ready lines at all means the WebView never executed them. The smoke test's first-paint command contract pins the heartbeat in place. (`frontend/*.html`, `ipc.rs`, `main.rs`, `scripts/editor-smoke.mjs`)
- **The in-app upgrade's installation steps are now audited in the app log — including on success.** The macOS installer script echoes each step (removing the old bundle, copying the new one, relaunching as the logged-in user), and `install_macos` writes the script output to the log even when everything succeeds; previously the success path logged nothing at all, so a broken upgrade left a single verification line to investigate. (`src-tauri/src/update.rs`)

### Fixed

- **The tray panel's Interface row is filled again.** A v1.8.9 regression: when the card markup moved into the page and its rendering was handed to the shared `NetInfo.fill` helper, the row kept the id `v-iface` while the helper looks up `#v-interface` — a silent mismatch, so the row had sat at `—` ever since v1.8.9. The id is aligned now, and the smoke test gained a regression group that extracts the helper's row-id table from `netinfo.js` and asserts every `id="v-<id>"` exists in the page markup, so this class of silent mismatch can no longer ship. (`frontend/popup.html`, `scripts/editor-smoke.mjs`)
- **The subnet mask resolves on macOS even when `ipconfig getoption` has no answer.** `list_interfaces` relied on a single source, `ipconfig getoption <dev> subnet_mask`, which reads the DHCP lease/config store and comes up empty on some interfaces. The `ifconfig` snapshot now also parses the hexadecimal netmask from the `inet` line (`netmask 0xffffff00` → `255.255.255.0`) as the fallback — every interface that has an IPv4 address carries a mask in `ifconfig`, so the field can no longer stay empty. (`src-tauri/src/platform/macos.rs`)

## [1.8.10] - 2026-10-31

### Fixed

- **The tray panel's "current network" card no longer freezes on `-`.** It used to be filled only from the `netsense://status` broadcast and the window's `focus` event, and the backend emits that broadcast only when the engine re-evaluates or the network actually changes — so on a steady network the card was left showing the last sample it ever received. When the network was not yet ready at first paint, that sample was the placeholder `-`, and there it stayed. The panel now polls `get_status` and `get_interfaces` every 3 seconds and repaints only the network card, the interface list and the public-IP line (the quick-switch buttons are never rebuilt, so a tick can't swallow a click in progress). The backend caches both reads for 2 seconds, so the polling costs essentially nothing. (`frontend/popup.html`)
- **The automation editor's "current network" cell (top strip, third column) updates live now.** It depended on the same stale broadcast as the tray card, so it lagged and never caught up after the first paint. The editor now polls `get_status` / `get_interfaces` on the same 3-second cadence and repaints only the top strip — never the form, the draft or the focus — keeping `statusSnap` and `view.snapshot` in lock-step so the merged source can't pin an old value over the new sample. (`frontend/editor.html`)

## [1.8.9] - 2026-10-30

### Fixed

- **The tray panel title always shows the version number now.** The panel filled its version from `get_app_settings`, a command that must read the config, log, backup and trusted-script directories before it can answer; any platform-specific failure along that walk was swallowed by the page's `.catch`, leaving the title blank — which is exactly what v1.8.8 shipped on Windows. The version is compiled into the binary (`CARGO_PKG_VERSION`), so it now comes from a dedicated `get_app_version` command that cannot depend on the filesystem: "which build am I looking at" is answerable from the moment the panel opens. (`ipc.rs`, `main.rs`, `frontend/popup.html`)
- **The ✅/❌ verdicts in the result popup's list can no longer be pushed out of view.** The mark used to live inside the value span, so a long label or value pressed it against the panel edge and clipped it first — the one piece of the row that must never be lost. The mark is now its own fixed column on the right, while the label and the value each shrink with their own ellipsis. (`frontend/applied.html`)
- **The result popup's "current network" card is translated like the rest of that window now.** v1.8.8 made the popup reuse the tray's card renderer, but the shared renderer wrote English fallback labels with a `data-i18n` attribute and relied on the host page to translate them afterwards — and the result popup runs no translation pass of its own, so its eleven card labels ("Applied profile", "Interface", "MAC", …) stayed English in every other language. The renderer now translates the labels in place, so both windows show the same language-correct card. (`frontend/netinfo.js`)
- **A profile that is currently in effect can no longer disappear from the tray's Quick Switch list.** Profiles unchecked from the quick switch area are filtered out of the panel — right when switching *to* them, wrong when such a profile is the one currently in effect: it was then absent from the list entirely, so the panel had no row for the live configuration and no way back to it after switching away, short of opening the editor. The active profile is now always present, pinned at the top with its green "current" highlight. (`frontend/popup.html`)

### Changed

- **The settings window is reorganized around a left-hand navigation** with three sections — General, Updates and About — after the same layout as WireGuard Plus. The runtime options that were scattered across cards (privilege channel, silent apply, DNS fallback, the applied-popup toggle) are grouped into a single Behavior card, and the window is wider (720×600) to fit the rail. No control changed its behavior or its stored key. (`frontend/settings.html`, `tauri.conf.json`, `i18n`)
- **The update-path speed test now tells you how each row did, not just how fast.** The backend returns success and a readable error alongside the milliseconds, each row colors itself green or red and shows the failure reason, the button and every row show a "probing…" state while the test runs instead of a silent gray-out, and the test now runs once automatically when the settings window opens. The two older speed-test commands keep their JSON shape unchanged. (`ipc.rs`, `frontend/settings.html`, `i18n`)

## [1.8.8] - 2026-10-29

### Fixed

- **The result popup no longer stays stuck on its placeholder line: its window was missing from the capability list, so every event subscription inside it was refused.** Tauri v2 grants permissions per capability and per window, and `applied` was never added to `capabilities/default.json` when the standalone result window was introduced in `v1.8.6` — so that one window ran with an empty ACL. What hid the failure is that application commands are *not* ACL-checked on a local origin (only plugin commands are), so `get_strings`, `get_last_applied` and `close_applied` all answered normally and the window looked alive, while `event.listen` — a `core:event` plugin command — was rejected: `netsense://applied` never reached the page, and the window was raised showing nothing but the placeholder it had drawn at startup. Both the automatic path and the manual apply were affected, on every platform. `applied` is now registered next to the other four windows, and `scripts/validate.py` now fails when a window declared in `tauri.conf.json` is covered by no capability. (`src-tauri/capabilities/default.json`, `scripts/validate.py`, `DEVELOPMENT.md`)

## [1.8.7] - 2026-10-28

### Fixed

- **The result popup can no longer come up empty — it was able to appear as a black panel holding nothing but a placeholder line, with no way to close it.** The window is created at startup, but its page finishes loading a moment later, and the engine's very first pass runs right at startup: that first `netsense://applied` broadcast was sent before the page had registered its listener and was simply lost, so the window was then raised with nothing to show — and since it is borderless and always on top, there was no close button and no way out at all. The payload is now kept in the app state (`AppState::last_applied`): raising the window re-sends it to that one window, and the page also asks for it as soon as it has loaded (`get_last_applied`), so what you see no longer depends on load timing. A round with nothing cached no longer raises the window at all, and the empty state now carries a Close button (Escape closes it too) instead of being a dead end. (`engine.rs`, `state.rs`, `ipc.rs`, `frontend/applied.html`)
- **Status sampling no longer stalls the UI and the automation round on macOS.** The expensive `system_profiler` call (1–4s on macOS 15.6+, where the CLI SSID/RSSI sources are redacted) was being re-run on essentially every 2s sample: its 2s cache window was the same length as the sample interval, so the cache expired the instant the next read arrived and the cost was paid over and over. The window is now 30s, amortizing that one call to roughly once per 30s and letting the status read, the interface list and the post-apply read-back share it. The independent subprocess reads inside the status snapshot are also run concurrently with `std::thread::scope` instead of back-to-back, so the serial wait collapses to the single slowest call (~0.45s, dominated by `arp -n` for the gateway MAC) rather than ~0.6s of stacked waits. The editor and the "apply then wait for the round to finish" path both open noticeably faster. (`platform/macos.rs`)
- **The editor no longer fires five separate IPC calls on open.** The four enumerations it needs — known networks, interfaces, adapters and printers — are now fetched by one `get_editor_enumerations` command that samples them concurrently with `std::thread::scope`, so on Windows the several PowerShell cold starts overlap instead of stacking; the deferred `get_installed_apps` still runs afterwards, off the critical path. Windows' `list_adapters` also goes through a short TTL cache now (`cached_adapters` in `platform/windows.rs`), so a refresh landing within the same couple of seconds as an editor open reuses one sample instead of spawning PowerShell twice — the window is deliberately short, so it does **not** make a later open free (see the warm-up entry below). (`ipc.rs`, `platform/windows.rs`, `frontend/editor.html`)
- **The macOS SSID chain is shorter on new systems without giving up the fallback older ones still have.** The `networksetup` step is now version-gated — on macOS 15.0+ it always returns the "not associated" failure string (~25ms) and adds nothing over `ipconfig` plus `system_profiler`, so it is skipped there; on ≤ 14.3, where the command still returns a real SSID, it stays in the chain as a fallback — and since it only runs when CoreWLAN misses, keeping it costs nothing in the common case, while cutting it outright would have removed a source those systems can actually use. `read_status` also no longer spawns `system_profiler_info()` twice — the call is made once now and shared by both the SSID and the RSSI/BSSID reads. And `sanitize_ssid` now NFC-normalizes the raw bytes and collapses internal whitespace (via the `unicode-normalization` crate) before the existing reject rules, so mojibake and double-spaced SSIDs no longer slip through. (`platform/macos.rs`)
- **The post-apply read-back no longer waits an unbounded settle.** The wait between attempts is now capped at 400 / 800 / 1200 ms (previously an unbounded repeated settle), and `READBACK_ATTEMPTS` is 3 instead of 4. The comparison still checks the entire requested record — `check()` over `want` — so no changed field can be skipped just because the wait got shorter. (`network/mod.rs`)
- **The three editor dropdowns — installed apps, printers, known networks — are warmed up in the background at startup.** They have to stay complete: a dropdown missing an entry reads as "the app did not scan properly", so they were *not* moved off the first paint (that would just show them empty until they arrive). Instead NetSense samples them on a background thread right after launch, so by the time the settings window is opened they already sit inside the 120-second cache window and the editor hits the cache. The sample is taken while holding the cache lock, so a warm-up that races the first open shares one sample instead of spawning PowerShell twice. (`main.rs`, `platform.rs`)
- **A failed enumeration no longer re-scans on every editor open.** Empty results were previously never cached, so when a scan failed — the Windows apps script not starting, the printer CIM query failing — every later open paid the whole cost again (5–15 seconds for installed apps on Windows) and still came back empty. An empty result is now cached for a short 30-second backoff, while non-empty results keep the 120-second window: long enough to stop back-to-back re-scans, short enough that a genuinely empty machine or a script that recovered is not reported as "nothing installed" for two minutes. (`platform.rs`)
- **On Windows the installed-app list is both faster and more complete.** Every shortcut used to cost an extra read of the target executable's version resource (`Get-Item … .VersionInfo.FileDescription`) purely to obtain a display name — hundreds of shortcuts meant hundreds of random disk reads, and that was the bulk of this scan's 5–15 seconds; the name now comes from the shortcut itself (`BaseName`), which is also the name you see in the Start menu and on the desktop. The scan now also covers the current user's Desktop and the public Desktop alongside the two Start Menu roots, and accepts `.bat` and `.cmd` targets as well as `.exe` — matching what the file picker (`pick_app`) already accepts, since until now you could hand-pick a `.bat` that the dropdown would never list. Microsoft Store apps are still not listed: they have no `.lnk` and no directly launchable path, so listing them would add entries that do nothing when chosen. (`platform/windows.rs`)
- **The result popup's title now says what the popup actually reports, and the rows that identify the network lead the list.** The window is raised after a matching network is found **and** the whole round has run — network settings **and** the configured actions — so a title naming only "network configuration" understated what it covers; all three titles now name both halves (`Profile applied: Network setting and Actions`, and the same shape for the not-applied and rolled-back cases). The System group (profile, SSID, interface) also moved from the bottom to the top: it answers "which network was this?", which has to be answered before any value below it means anything. (`engine.rs`, `i18n`)

## [1.8.6] - 2026-10-27

### Fixed

- **The "configuration applied" popup is now a standalone, always-on-top window that you see no matter which window you were looking at.** Previously it was tied to the tray panel (which opens without focus and sits at the screen edge) or, in the last build, to the editor — so on *both* the manual and the automatic path the result was firing but easy to miss. It is now its own window (`applied.html`, label `applied`): it floats on top, is created without taking focus (no input or mouse hijack), and is independent of the editor, tray panel, settings and logs. `emit_applied` raises it through `show_applied`; the `show_applied_popup` setting still gates it entirely (off → only a toast). (`engine.rs`, `popup.rs`, `frontend/applied.html`, `tauri.conf.json`, `ipc.rs`)
- **The result popup no longer shows raw translation keys, and it now appears only after the whole automation round has finished.** The per-row labels of the grouped list were rendered verbatim, so a row could read `popup.dns` instead of "DNS"; labels are now resolved through the dictionary. The window itself used to be raised the moment the network part of a round finished, while the one-shot actions were still running on their own thread — the network list appeared first and the action results trickled in afterwards. Since the popup is meant to answer "what did this automation do", it now waits for the one-shot actions to finish and then shows the action verdicts and the network configuration together; a round whose network apply failed, or that has no enabled action, still shows immediately — there is nothing to wait for. (`frontend/applied.html`, `engine.rs`, `state.rs`)
- **The tray panel's IPv6 section now follows the configured mode, and the applied profile name is highlighted.** When the effective configuration sets IPv6 to off, the panel shows "Off" instead of pretending to report live values (the prefix and gateway rows fold away); in the other three modes (automatic / manual / link-local) the address, prefix and gateway rows are all shown, and a value the configuration asks for but the system does not report shows as a red em dash instead of the neutral gray one. The profile name at the top is green while a configuration is in effect without errors. The mode comes from the configuration itself (carried in the status broadcast), so the panel and the editor always speak the same setting. (`state.rs`, `frontend/popup.html`)
- **The editor's "current network" card copies values instead of offering a "use" button.** The button was meant to drop a value into the condition editor, but IP address, subnet mask, gateway and DNS have no matching condition type — on exactly the rows it sat on it could never do anything. It is gone; address-like rows (IPv4, mask, gateway, the three IPv6 fields, DNS) now carry a "copy" button that puts the value on the clipboard. (`frontend/editor.html`, `i18n`)
- **On Windows, double-clicking the tray icon no longer opens the automation window and then the tray panel.** A Windows double-click reaches the app as three events — click-up, double-click (raised on the *second press*), click-up — so the trailing click-up arrived after the double-click had already opened the automation window and scheduled a fresh "toggle the panel" run of its own; the panel popped up half a second later. The trailing click-up is now recognized and swallowed. (`tray.rs`)

### Added

- **A setting to turn the "configuration applied" popup on or off.** It lives in Settings → Runtime, defaults to on, and gates both the automatic and manual apply paths: off means only the toast is shown. The preference is stored in `settings.json` and applies immediately. (`appconfig.rs`, `ipc.rs`, `settings.html`, `i18n`)
- **The log viewer now has level grading and filter buttons.** A level filter (All / Error / Warning / Info / Debug) combines with the existing substring filter, so a noisy Debug log can be narrowed to just the errors you care about. The backend already gates which level is *written to disk* (Settings → Runtime → Log level); the viewer filter is display-side only and narrows what is already in the file. (`logs.html`, `i18n`)
- **Network logs are more detailed.** Every apply now logs the full intended target — mode, IP/subnet, gateway, DNS, IPv6 mode and routes — right before it writes, so "what did NetSense set" is the first line to read instead of something to reconstruct from read-back. Each platform also logs which adapter it resolved to, at Debug level; the per-route and per-read-back detail already existed at Debug. (`network/mod.rs`, `platform/macos.rs`, `platform/windows.rs`, `platform/linux.rs`, `i18n`)

## [1.8.5] - 2026-10-24

### Added

- **Every write to the network is now logged and announced.** A change list names the parameters this round actually wrote — addressing mode, IP address, subnet mask, gateway, DNS, IPv6 mode, static routes added or removed — and it appears both in the log and as a toast, in the same words. The paths that change the network outside the normal apply (switching to DHCP, the health-monitor fallback, the degrade after a failed apply) are announced too, because those are the ones nobody can predict: on macOS switching to DHCP also hands DNS back to automatic, which is a real clearing of the name servers you configured. DNS stays three-valued throughout: absent means "not touched", an empty string means "actually cleared", a value means "written to these servers" — collapsing the first into the second would raise a false alarm on every round, and a user who has learned to ignore the alarm stops seeing the real one. When nothing was changed (the system already matched the desired configuration, so the apply is skipped), no notice is raised at all. A change that was rolled back is announced as such — the parameters it touched are still listed, but the wording says they did not stick, so a notice never claims a configuration that is no longer in effect. (`network/mod.rs`, `engine.rs`, `i18n`)
- **IPv6 gained a fourth mode: "Link-local only".** An interface can now be left on `fe80::/64` alone — no global address, no IPv6 default route — which is what a network that only needs local discovery wants, and what the previous three modes (automatic, manual, off) could not express. Each platform maps it to its own primitive: `networksetup -setv6linklocal` on macOS, `ipv6.method=link-local` on Linux (NetworkManager), and on Windows an enabled `ms_tcpip6` binding with router discovery, managed address configuration, other stateful configuration and DHCPv6 all turned off. It is also a legal target for a rollback, because unlike `manual` it needs no address to restore. (`config/model.rs`, `network/mod.rs`, `network/readback.rs`, `platform.rs`, `platform/macos.rs`, `platform/windows.rs`, `platform/linux.rs`, `scripts/netsense-priv.sh`, `i18n`)

- **The "configuration applied" popup now reports what the actions did, not just the network.** It covered the network settings only, so the other half of an automation — the one-shot actions (launch an app, make a printer the default, run a script) and the persistent actions (keep a VPN or a WireGuard tunnel up) — was nowhere to be seen: the popup said "configuration applied" while the printer it was supposed to set silently did not. Both now appear in an Actions group: the one-shot actions one row each with ✅ or ❌ and, on failure, the error that action reported; the persistent actions one row each with their current state. The five states are not collapsed into one red-or-green mark, because "already satisfied, nothing to do" and "restore failed" are different answers, and a user who sees the second would otherwise go looking for a tunnel that was never broken. A one-shot action still running shows as running rather than being hidden — the question at that moment is whether it started at all. The results arrive after the popup does, since the actions run on their own thread, so the popup listens for them and fills them in as they come. (`popup.html`, `i18n`)

### Changed

- **IPv6 and DNS no longer offer "leave unchanged".** The two are separate settings, independent of IPv4 addressing and of each other: DHCP governs only the address, subnet mask and gateway, while DNS is either handed back to the network — any existing name servers are cleared first, whoever set them — or set to the servers you type. A "leave it alone" option only made that decision ambiguous: "not configured" and "cleared" are two different instructions on every platform, and folding them into one item left a user unable to tell which one had been asked for. A configuration that stored the removed value now opens as automatic / auto. (`editor.html`, `i18n`)
- **The DNS fallback field now suggests `1.1.1.1, 8.8.8.8`.** The placeholder was `192.168.1.1, 1.1.1.1`, and the first entry reads like "your router's resolver" — which is exactly the server that tends to be unreachable in the situation the fallback exists for (a static address with no name server handed down at all). The suggestion is still only a placeholder: the fallback ships disabled and with no resolver of its own, and the servers you type are the ones that get applied. (`settings.html`, `i18n`)
- **The "configuration applied" popup now reports the final state, not the plan.** It used to restate the profile's own addressing mode, address, mask, gateway and DNS — the request, not the outcome — so a round whose writes were rolled back, or whose DNS had to be rescued by the fallback servers, looked exactly like a clean apply. It now reports what the round actually wrote to the system as a grouped list — IPv4, IPv6, DNS and the system identity — with one row per parameter, the value on the right and a ✅ or ❌ beside it, under a title that states the overall verdict. A failed apply pops up too, with the same list: the parameters it attempted are shown as not in effect and the reason is given, because "nothing happened" and "it tried and was undone" are different answers to "why is my network like this". When the snapshot restore itself failed, the per-row detail is left blank rather than claiming a rollback that may not have happened — at that point the live system may sit half-old-half-new, and only the red error line and the title say so. A re-apply after you edit a profile pops up as well, which it did not before: the failure is recorded and that settings-plus-network combination is then blocked, so it surfaces once rather than on every round. (`engine.rs`, `network/mod.rs`, `popup.html`, `i18n`)
- **The 3A / 3B1 / 3B2 labels are gone.** They read as sequence numbers in a pipeline, which they never were — the three cards are roles, not steps. The editor and every log line now call them Network configuration, One-shot actions and Persistent actions. (`i18n`)

### Fixed

- **A rollback no longer clears the name servers.** When an apply failed and the network had to be restored, the pre-apply snapshot was replayed verbatim — including an empty DNS, which on macOS means "this interface has no *manual* name servers" (`networksetup -getdnsservers` answers `There aren't any DNS Servers set on …` for a DHCP interface, and the DNS it actually uses is handed down by DHCP). Replaying that empty value produced a real clearing instruction (`networksetup -setdnsservers <svc> Empty`), so the rollback wiped both the DHCP-supplied resolvers and the ones the user had configured — the system was left with no name server at all and could not get them back. A snapshot without name servers now leaves DNS untouched during rollback, and a snapshot that carries them restores them unchanged. (`platform.rs`)
- **A rollback that falls back to DHCP no longer clears the name servers either.** The fix above covered only the branch where the snapshot carried a complete IPv4 address. The other branch — the one taken when the interface had not leased an address yet, which is exactly what `DHCP was expected to have leased an IPv4 address, but there is none` reports — called `set_dhcp()`, and every platform's `set_dhcp()` also hands DNS back to automatic (on macOS, `-setdnsservers <svc> Empty`). That branch is now the same rule as the other one: cut over to DHCP without touching DNS, and restore the name servers only when the snapshot actually carries them. (`platform.rs`)
- **A rollback is now reported, not just logged.** Rolling back is itself a real write to the system — it writes the address, mask, gateway and DNS back — yet it only ever produced one log line, so "what changed my network" had no answer for the write most likely to be the answer. A rollback now reports what it wrote back: the log records it as its own line, and the toast names both halves — what the failed apply had touched, and what the rollback restored. The two share one toast because the toast is a single slot: sent separately, the second would silently replace the first. (`network/mod.rs`, `engine.rs`, `platform.rs`, `i18n`)
- **The asset picker no longer depends on the architecture of the machine running the test.** The picker derived its platform from `cfg!(target_arch)`, so which installer it selected depended on where the test ran; on the `linux-arm64` build leg the checksum-manifest regression test failed because that leg looks for an arm64 package while the fixture only listed an amd64 one — the first arm64 leg to run took the release down with it. The platform is now a parameter, so every build leg runs the same input. (`ipc.rs`)
## [1.8.4] - 2026-10-24

### Fixed

- **In-app update no longer reports "no installable package for this platform" when `SHA256SUMS` is temporarily unreachable.** On a restricted network the pre-check fetched `SHA256SUMS` over a direct connection; after all retries failed, the picker discarded the already-selected installer, so `install_verdict` reported "no installable package" even though the correct installer existed. The picker now keeps the preferred installer whenever the manifest is absent or does not list it, and the accurate `no_sums` / `sums_unreachable` states are reported instead. `fetch_sums` also retries through the update mirror after the direct attempt fails, matching the real install path. The security boundary is unchanged: the real gate is `Ed25519` verification after download, so a mirrored fake manifest cannot pass. (`ipc.rs`)

## [1.8.3] - 2026-10-24

### Added

- **A popup now shows what automation just applied.** On first connecting to a network or after the network changes, a successful automated apply pops up the panel with the applied profile (or the fallback) and the current network information — SSID, interface, gateway, IP and DNS. Polling that changes nothing pops nothing: the notice follows only an automation-triggered apply, never a no-op round. (`engine.rs`, `popup.rs`, `popup.html`, `i18n`)
- **The log level is now configurable.** The Logs card in Settings gained a four-way selector — errors only / warnings and errors / standard / debug — that takes effect immediately, no restart. Standard records every network change, every evaluation round and every applied action; debug adds the per-profile evaluation results, every apply step and the reason behind each skip. (`log.rs`, `appconfig.rs`, `ipc.rs`, `settings.html`)

### Changed

- **The tray panel's network card no longer hides missing fields.** Every row is always rendered; a field that could not be read shows an em dash instead of the row disappearing, so "not read" is distinguishable from "genuinely empty" while troubleshooting. (`popup.html`)
- **Switching profiles with unsaved edits now asks first.** Picking another profile (or creating a new one) used to discard the draft silently; a confirmation now guards the switch. (`editor.html`)
- **Logging now covers every detection and every execution action.** Standard records every network change (including which network it changed from and to), every due evaluation round and every applied action; debug adds the per-profile match results, each route and read-back step, and every skip reason. Sampling and idle rounds are deliberately silent — repeating them would only drown the log, and silence is the correct expression of "nothing was due". (`engine.rs`, `network/mod.rs`)

### Fixed

- **A failed rollback is no longer swallowed silently.** When `apply_3a` fails at any step, restoring the pre-apply snapshot used to end in `.ok()`; a restore that itself failed left the system half-changed with nothing in the log. Success is now recorded as a warning and failure as an error. (`network/mod.rs`)

## [1.8.2] - 2026-10-24

### Fixed

- **32-bit x86 Windows no longer reports "no installable package for this platform" while matching installers exist.** The in-app update's architecture detection had no branch for 32-bit x86 and fell through to the literal token `"other"` — a string no release asset name contains — so 32-bit users were told their platform had no installer even though every release ships `_x86-setup.exe` and `_x86_en-US.msi`. The token is now `x86`, matched against that naming, while `x86_64` and `amd64` names are explicitly refused: a 64-bit installer cannot run on a 32-bit system, so it is better to find nothing than to find the wrong package. (`ipc.rs`)

## [1.8.1] - 2026-10-23

### Fixed

- **On Windows, "Follow system" no longer leaves the download leg off the system proxy.** `system_proxy()` used to return `None` on Windows, and `curl` does not read WinINET there, so checking for updates (which goes through PowerShell) followed the system proxy while the installer download quietly went direct. The static "manual setup" proxy is now read from `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` (`ProxyEnable` + `ProxyServer`) and handed to `curl`, chosen in the order https → http → socks. The two automatic configurations (PAC via `AutoConfigURL`, `AutoDetect`) cannot be resolved without evaluating JavaScript, so they remain a known boundary — the same decision as the macOS side: rather no proxy than a guessed one. (`netproxy.rs`)
- **"Preset mirrors show only in mainland China" no longer silently never triggers on English-locale endpoints.** `mark_mainland` judged by whether the location string began with the Chinese country name, but `api.ip.sb` and friends return English country names (`China`, not the Chinese one), so `is_mainland` was always false on those legs. The ISO country code `CN` is now preferred (which naturally excludes Hong Kong, China / Macao, China / Taiwan, China), with the Chinese-prefix check kept as the fallback for the plain-text endpoint. (`ipc.rs`)
- **The public-IP probe no longer degrades to "address but no location" so easily.** The probe chain grew from 3 to 5 endpoints: `ipapi.co` and `ipwho.is` were added ahead of `api.ipify` (both carry an ISO country code), so four geolocation endpoints now fall back in order and the IP-only service stays last. The probe timeout is tightened to 3s, keeping the worst-case wait for an all-down chain the same as before. (`ipc.rs`)

## [1.8.0] - 2026-10-23

### Fixed

- **Windows no longer prompts for authorization repeatedly.** The elevated apply path was chosen from whether the helper channel reported `Direct` (already connected), which made it bypass the helper and spawn a fresh `-Verb RunAs` for every batch even while the helper was alive — that was the real root cause of the repeated UAC prompts. Apply now always uses the elevated helper when reachable, and falls back to a per-batch UAC only when the helper genuinely cannot be reached. (`windows.rs`, `win_helper.rs`)
- **First-boot settings load is no longer slow on Windows.** `is_admin()` spawned a PowerShell probe on every settings open and every apply; it now caches the result for the session. (`windows.rs`)
- **Admin machines no longer pop a UAC on every restart or app reopen.** A logon-time, highest-privilege scheduled task (`schtasks /Create /SC ONLOGON /RL HIGHEST`) now launches the elevated helper, so the always-on privilege channel is ready at login and the 15-second helper spawn poll no longer delays first paint. On standard-user / non-elevatable machines the task cannot register, and the helper gracefully falls back to per-batch UAC (unchanged behavior). (`win_helper.rs`, `platform.rs`)
- **Standard-user / non-elevatable Windows no longer triggers a UAC or a 15-second stall on a config-already-satisfied boot.** `apply_3a` now diffs the live system against the desired config *before* any elevated apply; a read needs no privilege, so when the system already matches, the apply (and its UAC / helper poll) is skipped entirely. A real mismatch (e.g. a non-persistent route lost after reboot) still applies as before. (`network/mod.rs`)
- **A user-added proxy no longer disappears from the Update path list after reloading settings.** It was applied but not re-rendered; the manual proxy is now persisted and shown as a deletable row. (`settings.html`)

### Changed

- **Preset update mirrors are shown only when the egress IP is in mainland China, and the list is reduced to the two highest-value mirrors** (`gh-proxy.com`, `ghfast.top`). Custom mirrors remain deletable and addable everywhere. The mainland decision is computed backend-side (`is_mainland`, derived from the geolocation string) so no Chinese literal lives in the frontend. (`appconfig.rs`, `ipc.rs`, `settings.html`)
- **The Update path speed test now measures the real download through each path's own choice.** Each row is probed against the exact URL it would use to upgrade (`releases/latest/download/SHA256SUMS`, mirror-prefixed when a mirror is selected) through that row's own proxy/mirror combination, so the latency shown is the actual upgrade cost for that path. (`ipc.rs`)

## [1.7.1] - 2026-10-16

### Fixed

- **In-app update no longer fails verification with "netsense-1.7.0-amd64.exe not in SHA256SUMS".** The update picker preferred an installer whose name was absent from the release `SHA256SUMS`, so the download succeeded but the fail-closed checksum step rejected it — even though a manually installed copy verified fine. The picker is now checksum-aware: among the installable candidates it prefers the one actually listed in `SHA256SUMS`, so a renamed or mis-listed installer no longer blocks the upgrade. A CI reverse gate now fails the build if any Release asset is missing from `SHA256SUMS`, catching this class of release accident before shipping. (`ipc.rs`, `build.yml`)
- **Tray double-click opens the automation editor again.** A single click toggles the panel, and the second click of a double-click used to land on a panel row and apply that rule. The click is now debounced: a lone click toggles the panel only after a 500 ms double-click window; a double-click opens the automation editor directly and never opens the panel. (`tray.rs`)
- **Elevated changes no longer prompt twice on every launch.** Two authorization prompts appeared at startup (the NetSense prompt and a PowerShell prompt) because the elevated helper channel had already expired. The helper now stays alive for roughly a login session (~12 hours) instead of 30 minutes, and a diagnostic probe reports whether the channel survived, so a single authorization after install is enough. (`win_helper.rs`, `i18n`)
- **The automation editor opens without the multi-second blank delay.** Enumerating installed apps on Windows (scanning the Start Menu and resolving `.lnk` shortcuts through COM) took 5–15 s and blocked first paint. The app list is now fetched in the background after the form is drawn, so the editor appears immediately and the launch-app candidates fill in a moment later. (`editor.html`)
- **Window position and size are remembered across launches.** The main, settings, and log windows now persist their geometry and restore it on open, clamped to the usable work area. (`appconfig.rs`, `popup.rs`)

### Changed

- **The Settings "Update proxy" and "Updates" sections are merged into one Updates card**, and the in-app update now shows a progress bar that matches the tray popup. (`settings.html`, `settings.css`)

## [1.7.0] - 2026-10-16

### Added

- **Settings shows your current public IP and its location, and speed-tests the update channels.**
  The proxy card displays the exit IP and where it is (refreshed when the settings window opens,
  when the proxy mode changes, and after saving); the direct connection and every preset mirror are
  probed on open and the latency is shown next to the choice. Preset mirrors can be deleted — the
  app remembers which presets were hidden (they ship with the version) and offers a one-click
  restore. (`ipc.rs`, `appconfig.rs`, `settings.html`)

### Fixed

- **Read-back verification now covers static routes and the IPv6 mode.** 3A previously judged a
  profile's routes only by the command's exit code, while `netsh` / `route` / `ip route` all return
  0 when a route already exists — so a route that silently never landed passed as "applied". The
  read-back now compares every route against the live routing table (destination normalized to
  CIDR, so macOS's compressed `10/8` notation matches `10.0.0.0/8`; the gateway must match;
  `metric` is not compared because macOS does not report it) and the configured IPv6 mode
  (`off` / `automatic` / `manual`). A routing table that cannot be read is not treated as a
  mismatch, and neither is an unreadable IPv6 mode (Windows reports nothing once the IPv6 binding
  is disabled). (`network/readback.rs`, `network/mod.rs`)
- **A cleared DNS list is now read back as an explicit "none".** All three platforms used to
  report "no name servers" as *unreadable* (`None`), which made the `manual` + "automatic DNS"
  branch of the read-back — the one failure the DNS fallback exists to rescue — unable to fire.
  They now report `Some("")` when the query succeeds and the list is genuinely empty, so
  `apply_3a` rolls back (or applies the opt-in fallback) instead of leaving a host whose IP and
  gateway work but whose DNS does not. (`platform/macos.rs`, `platform/windows.rs`,
  `platform/linux.rs`, `platform/linux_nm.rs`)
- **Windows verifies that clearing DNS to DHCP actually cleared it.** `netsh … source=dhcp`
  returns 1 when the interface is already on DHCP, so the exit code proved nothing; the command
  now also reads back the interface's static `NameServer` registry value and fails if anything is
  still pinned there. (`platform/windows.rs`)
- **macOS rollback restores the IPv6 mode again.** `networksetup -getinfo` reports
  `IPv6: Automatic` / `Off` capitalized, while the snapshot restore matched the lowercase
  canonical values — so a failed 3A apply never put the IPv6 mode back. The read path now
  normalizes to the same lowercase set the other two platforms use. (`platform/macos.rs`)

## [1.6.4] - 2026-10-10

### Fixed

- **VPN card `Routes` row is right-aligned again.** The 1.6.3 wrap change left it left-aligned, which broke the visual alignment with the IPv4 / Gateway rows above it. A long route still wraps instead of being clipped mid-route — only the alignment changed. (`popup.html`)

## [1.6.3] - 2026-10-10

### Fixed

- **Tray icon double-click now opens the automation config.** On Windows the tray panel only called `show()` + `set_focus()`; if the window was never shown or was minimized it stayed hidden, so the double-click looked dead. It now calls `unminimize()` first, so the panel reliably comes to the front. (`popup.rs`)
- **VPN / WireGuard Plus routes are no longer truncated.** The tray popup rendered route prefixes with `text-overflow: ellipsis` and a `max-width`, cutting longer route lists to `...`. The route value now wraps, so all prefixes (already capped at three + "N more") are shown. (`popup.html`)
- **Windows app picker resolves Start-Menu shortcuts to real executables.** The automation "launch app" list enumerated `.lnk` files by their menu name and exposed the raw `.lnk` path, with many `uninstall` shortcuts mixed in. Each entry is now resolved through COM to its real `.exe` target, shown by a friendly name (the exe's `FileDescription`, falling back to its file name) with the exe path as the tooltip. (`windows.rs`)
- **A "silent execution" toggle sets up the password-free channel.** In Settings you can now enable silent execution; the first apply still prompts once, after which the password-free channel (Windows helper / macOS `sudoers` / Linux `sudo`) is kept, so subsequent saves and applies no longer ask for confirmation. (`set_silent_execution`, `settings.html`)

## [1.6.2] - 2026-10-08

### Fixed

- **DNS "specify" mode is now selectable and editable.** In the network editor the DNS tri-state dropdown
  (keep / system / specify) jumped back to "system" the moment you picked "specify", because an empty
  "specify" value and "system" mapped to the same empty `dns` field. The selected mode is now remembered
  separately until you actually type servers, so "specify" stays chosen and its input box is usable.
- **Clash / Clash Verge tunnels are now attributed by name.** A bare `utun` created by Clash's tun (e.g.
  `utun1024`, with the `198.18.0.0/15` fake-IP pool) was shown only as the generic "VPN" label. It is now
  recognized by that fake-IP range — the same address-based evidence used for Tailscale — and labelled
  "Clash" instead of falling back to "VPN".
- **Fallback log no longer overstates what it applied.** The zero-match fallback log said "applied the
  fallback network settings" even when only the one-shot / persistent actions ran (no network change). It
  now reads "applied the fallback settings".
- **Fallback is now shown as the active profile in the UI.** When the zero-match fallback is applied, the
  engine state (decision = NoActiveProfile) previously hid it from every panel: the status strip read
  "No profile", the profile list marked nothing active, and the "What it runs" cell hid the fallback's
  launched actions. The engine view now reports `fallback_active`, so the editor shows "Fallback" as the
  active profile with a live highlight, and the tray popup shows it as the applied profile.
- **Manual tunnel-name overrides.** Editor → Tunnel names lets you map a bare tunnel interface
  (e.g. `utun1024`) to a display name (e.g. "Clash Verge"); it overrides auto-detection and shows on the
  VPN card.

## [1.6.1] - 2026-10-07

### Fixed

- **Public / egress IP now reliably displays.** The tray panel's public-IP row used a single third-party
  endpoint with a short timeout and hid the whole row on any failure, so on networks where that host was
  blocked or slow the row disappeared and looked like the feature was missing. It now probes four
  endpoints in turn (first plausible reply wins) and keeps the row visible, showing a placeholder when
  none succeed. (`get_public_ip` gained the endpoint chain behind 1.6.0's tray-panel addition.)

## [1.6.0] - 2026-10-07

### Added

- **A target-interface selector in the automation editor.** Each branch's network config now has a
  "Target interface" dropdown (Primary by default, plus Wi-Fi / Ethernet when the machine actually has
  them). The options come from the same system-aware interface list the condition matcher uses, so a
  branch can address a specific interface, not only the primary one. (`NetworkTarget` entered the config
  model in 1.5.0; this release exposes it through the editor and i18n.)
- **Public / egress IP in the tray panel.** The current-network card now shows the machine's public
  (exit) IP, probed on demand through the system proxy with a short timeout. It is display-only — never
  persisted and never used for condition matching.

### Fixed

- **Local-network IPv6 ordering.** The current-network panel now lists IPv6 as
  address → prefix → gateway → DNS (previously address → gateway → prefix).
- **VPN card shows routes only.** The VPN section now lists its routes (a route's next hop) and drops the
  separate "Gateway" rows, matching the Interface / Address / Route / VPN / Egress model where a gateway
  is just a route's next hop.
- **Matched-condition status no longer lags.** Condition match badges now recompute on every
  network-status and engine-evaluation broadcast, so the green "matched" markers refresh as the network
  changes instead of only after a condition is edited by hand.

### Changed

- i18n: added `popup.public_ip` and `editor.target_*` keys; removed the now-unused `popup.default_egress`.
  The backend gained a `get_public_ip` IPC command.

## [1.5.0] - 2026-10-07

### Added

- **ARM64 Linux builds.** CI now builds seven targets (was six): the x64 DEB is joined by a native
  `linux-arm64` DEB, built on an ARM runner rather than cross-compiled. Both keep a portable archive.
- **A configuration schema migration framework.** `config.json` can be carried forward to a newer schema
  instead of being rejected as unreadable, so an upgrade no longer turns a working automation file into a
  load error.
- **A branch can name the interface it applies to.** The configuration model gained `NetworkTarget`
  (`Primary` / `Wifi` / `Ethernet`) per branch, and every platform layer honours it when applying — until
  now the primary interface was the only thing a branch could ever address.
- **More health-probe modes.** A health check can probe over **TCP** and **DNS**, not only ICMP and HTTP, so
  a network that blocks echo requests can still be monitored through the service it actually exists for.
- **IPv6 settings are validated semantically.** An IPv6 configuration that cannot be applied is reported as
  a configuration problem with the field named, instead of failing later at apply time.
- **Conflicting static routes are detected.** Two routes that share a destination but name different
  gateways are reported as a conflict rather than applied in the order they happen to be listed.
- **The engine now has an end-to-end integration test.** A test-only `engine-mock` feature swaps the
  compile-time platform implementation for a recording mock, so one pass of the real engine loop —
  snapshot, decision, 3A apply, fallback — runs in CI without touching a network interface.

### Fixed

- **A failed apply rolls back instead of half-applying.** Applying a branch is transactional: the previous
  state is snapshotted first, and a failure at apply, at route setup, or at read-back verification restores
  it — including the routes already present on that interface, which are not ours to remove. Recovery used
  to be a blanket fall back to automatic configuration, which dropped a working static address and its DNS
  servers and could strip routes belonging to something else.
- **Health fallback has a cooldown.** A network that keeps failing its probe no longer re-triggers the
  fallback on every single round.
- **Persistent actions on an ELSE branch are rejected, not warned.** An ELSE branch is what runs when a
  Profile does *not* match, so a persistent action there would start a worker with no Profile to belong to;
  the configuration is now refused with a clear error.
- **Repository hygiene.** The clippy `-D warnings` blockers that were failing CI are cleared, and stray
  `.backup` files left behind by an earlier refactor are removed.

### Changed

- **Configuration is saved durably.** `config.json` and `settings.json` are written to a temporary file,
  flushed with `fsync` and then renamed into place, so a crash or power loss can no longer leave a
  half-written file. Before each overwrite the current file is rotated into a timestamped backup and the
  five most recent are kept.
- **`ARCHITECTURE.md` is now the single source of truth** for the architecture — module boundaries, the
  engine state machine, the 3A transaction and the platform abstraction layer. `DEVELOPMENT.md` covers
  building, running and testing, and the READMEs describe the product; stale statements claiming rollback
  was not implemented were corrected.

## [1.0.7] - 2026-10-04

### Added

- **More platforms and a portable build.** CI now builds six targets (was four) and attaches a portable archive to every release:
  - Windows: added **ARM64** (`aarch64-pc-windows-msvc`) and **32-bit x86** (`i686-pc-windows-msvc`); x64 keeps NSIS + MSI.
  - Linux: x64 DEB (unchanged).
  - macOS: Apple Silicon + Intel DMG (unchanged).
  - **Portable**: each target also ships a `NetSense_<label>_portable.zip` — extract and run `NetSense.app` / `netsense` / `netsense.exe` directly, no installer; it uses the same per-user config dir.

### Fixed

- **A polling pass can no longer dismantle a working network.** A sample that had not read the network
  identity its configured conditions ask for — SSID, gateway MAC or BSSID — used to be taken at face value
  as "not one Profile matches", and a zero match runs the fallback: a static address became DHCP-assigned
  and the configured DNS servers were cleared to automatic, while the UI showed nobody doing it. The check
  is now derived from the configuration rather than fixed: a Profile whose only condition is an SSID is not
  decided by a sample that read a gateway MAC and no SSID, which is exactly the shape of a Wi-Fi adapter
  that has just dropped and come back — macOS has one SSID source (CoreWLAN; the CLI reads are blacked out on
  Sequoia) and the ARP entry for the *previous* gateway tends to outlive it. An uncorroborated zero match
  leaves the Active profile, its health monitor and the fallback untouched; rounds that keep failing to
  decide count up to two (≈4 s at the 2 s cadence) and the fallback then works as before, so a genuinely
  unreadable network still lands somewhere, and a wired network with no SSID to report is never held up.
  Conditions that are disabled — and disabled Profiles — ask for nothing. Polling also waits out
  `change_delay_secs` when the fingerprint has just changed, so it can no longer jump ahead of the settle
  window the event path already respects.

- **The editor no longer offers "DHCP-provided DNS" where it cannot happen.** A branch that pins a static
  IPv4 address has no DHCP client to ask for nameservers, so `dns: ""` on that branch never meant
  "automatic" — it meant "no resolver at all". `Config::validate()` now rejects that combination and
  names the branch and the field, and the DNS select **hides** its **DHCP-provided** entry whenever that
  branch's Configuration Type is **Manual (Static)**, so there is no ambiguity about what will be delivered.
  A DHCP branch keeps the option: there, clearing the servers really is the state the platform displays as
  automatic.

- **macOS: "clear the DNS servers" now reaches the network service, and a refused operation says why.** The
  passwordless channel sends one line per operation with `|` between the fields, and a POSIX shell split
  drops a **trailing empty field** — `setdns|Wi-Fi|` (an empty server list) therefore arrived as two
  arguments and failed its argument count, while the wrapper aborted the rest of the batch with a discarded
  stderr: the log recorded a failure with no reason, and the operations that had already run stayed applied.
  Clearing DNS is now its own subcommand, and a refused line is reported as the line plus the reason before
  the batch stops there — the remaining operations are ordered on the assumption the earlier one landed.

- **Linux: the status query no longer panics.** The native netlink reader resolved its answer channel with `tokio::sync::oneshot::Receiver::blocking_recv()` inside an async Tauri command, which violates the tokio contract and panicked on every status read. The channel is now a `std::sync::mpsc` receiver polled with `recv_timeout`, and the worker is guarded by `tokio::time::timeout` so a half-dead connection cannot hang the whole read path.
- **Linux: network enumeration now compiles and runs.** `list_interfaces` failed to compile because the refactored `device_ip` returns `Option<DeviceIp>` (left unwrapped) and the sibling module `linux_nm` was referenced without an import. Both are fixed, so the Linux backend actually builds instead of being silently excluded by `cfg(linux)`.
- **macOS: gateway MAC resolves for OUIs that drop leading zeros.** `arp -n` prints `0:50:56:c0:0:8` instead of `00:50:56:c0:00:08`, and the old whole-line padding could not restore the first byte fused with the preceding IP text. A new `extract_mac_loose` (cfg-agnostic, unit-tested) restores the canonical MAC, so VMware / Huawei OUIs are matched again.
- **Linux: DNS server addresses were decoded with reversed octets on little-endian hosts.** The `Nameservers` (`au`) bus `guint32` *is* the `in_addr` (its bytes are the network-order octets), so it must be read with `Ipv4Addr::from(n.to_ne_bytes())`. The earlier `Ipv4Addr::from(n)` change (big-endian) reversed the four bytes on x86_64 / ARM and was reverted. Covered by a unit test that derives the bus value from the address octets the way glibc `inet_pton` / socket2 do, so CI on real glibc is the judge.
- **macOS: a failed privileged operation is now observable.** The bootstrap op chain joined with `;` (run all regardless) masked the first failure behind the last command's exit status; it now joins with `&&` and stops at the first failure. The installer prefix `;` is intentionally left unchanged.
- **Settings: saving global options no longer wipes the fallback or script whitelist.** When the payload omitted the `fallback` (or `allowed_scripts`) field, it was defaulted to null/empty and silently cleared. Missing keys now preserve the existing value, consistent across both fields.

## [1.0.6] - 2026-10-02

### Added

- **A WireGuard tunnel is now credited to the software behind it.** Every wireguard-go tunnel used
  to be labelled "WireGuard", because the only thing an unprivileged process can see — the control
  socket upstream keeps at `/var/run/wireguard/<dev>.sock` — says what the device *is*, not which
  app opened it. The passwordless privileged channel gains one read-only query for the process
  holding that socket, and the card shows the application its executable path belongs to. The query
  writes nothing and takes one argument, validated as an interface name (`[A-Za-z0-9]{1,16}`)
  before the filesystem is touched, and it exits without an answer when there is no socket or no
  holder, because no answer beats a guessed one. The app never asks unless the channel is already
  installed, and caches each device's answer — the absence of one included — for 30 seconds, so the
  two-second network refresh never puts a root subprocess behind every repaint. The channel now
  counts as installed only when the script on disk is byte-for-byte the one this build shipped,
  since an older copy has no such query at all; the cost is that the first configuration apply
  after an upgrade that changed the wrapper shows a single authorization prompt, the same one a
  fresh install shows, and every apply after that stays passwordless.
- **The zero-match fallback has its own 3B actions.** The fallback — what NetSense does when no
  profile matches the network it is on — used to hold nothing but a network configuration. It now
  carries the same two action lists a profile carries: a one-shot list that runs once when the
  fallback is entered, and a persistent list whose workers stay up for as long as nothing matches
  and are stopped before a matching profile's own workers start. Applying any profile's
  configuration invalidates that memory, so a fallback that already ran at startup still runs when
  the machine moves to a network where nothing matches. The editor shows it as one section with the
  two lists and no THEN/ELSE split: an else needs something to fall back from, and this *is* that
  case.

### Fixed

- **macOS: a tunnel is no longer named after whichever VPN session happens to be connected.** When
  exactly one tunnel was up and exactly one VPN session was connected, that session was credited
  with the tunnel — unless its own network service reported a different address. Clients that never
  report an address made that counter-proof unable to fire, and in the field this labelled a
  foreign WireGuard tunnel "Tailscale"; a specific wrong name is worse than a generic one, because
  the persistent "keep connected" action adopts whatever the card says as its target. Attribution
  now requires evidence bound to the interface — an address one of the services reports for this
  tunnel, or the process holding its control socket — the socket alone names the implementation, and
  anything unclaimed keeps the generic VPN label.
- **Saved-network candidates are sorted, and the popup opens where there is room.** The list followed
  the order the system reports networks in, which is roughly association history and reads as
  random; it is now sorted by name. Its direction was decided by comparing the input's bottom edge
  with the bottom edge of the *expanded* list — a difference that is always negative, so every popup
  opened upward and the first entries of a list near the top of a column were clipped out of sight.
  The choice is now made from the room above and below the input inside the scrollable area it sits
  in, taking the roomier side when neither fits a full column, and the list's own height is capped to
  that side so the rest stays reachable by its scrollbar.
- **The status strip's second cell says what it shows.** Its English heading read "Why it matched",
  which promises a rationale, while the cell lists the condition values the active profile matched
  on. It reads "What is matched" now. The other four languages already named the conditions, so this
  is a wording fix in the English dictionary.
- **One flaky handshake no longer fails the update check, and a failure says why.** "This update
  cannot be verified: SHA256SUMS could not be downloaded" was the whole report of a single
  interrupted TLS handshake: the fetch was tried once, and the reason was discarded. It is now tried
  up to three times with a short wait between attempts, each attempt gets 15 seconds rather than 10
  (the one fetch that succeeded in the field took 8.7), every retried attempt is logged, and the
  final failure is logged with the error behind it. The retry sits in the app rather than in
  `curl --retry`, which does not retry SSL errors and only learned `--retry-all-errors` after the
  version Windows 10 ships. The same fetch serves the version check, the pre-click verdict and the
  pre-install verification, so all three inherit it.

## [1.0.5] - 2026-10-01

### Added

- **The launch-program target is a combo box: installed programs, a file picker, or typing.** The
  caret at the field's right edge opens the programs installed on this machine — macOS scans its four
  standard application locations for `.app` bundles, Windows reads the Start menu's shortcuts, Linux
  takes `Type=Application` `.desktop` entries with the name picked for the interface language.
  Picking one writes its path; next to it, **Browse…** opens the system's own file dialog for the
  portable single-file programs no menu knows about (on Linux the picker needs zenity or kdialog —
  when neither is installed the error says so and typing stays available). All three entries write
  the same field, and typing stays primary: when the list is empty (a clean machine, a failed
  enumeration), the input and Browse are still there. Only programs with a registered launch intent
  are listed — not a sweep of bare executables.

### Changed

- **Windows: every SSID shown is the one that is on the air.** The current-network SSID now comes
  from `netsh wlan show interfaces`' association state, attributed per adapter MAC so several Wi-Fi
  adapters never cross names; when that read fails it falls back to the WLAN profile file on disk and
  then to the profile name. The saved-network candidates carry the real name too, from the profile
  XML that stores what the network calls itself. The old source was the NLA network name: whenever
  the network signature changes (driver reload, gateway change, a VPN), Windows mints a new object
  and disambiguates it with ` 2`, ` 3` — a profile name on *this* machine, not the network's name,
  while three machines have to be looking at the same network. **This changes what a stored
  condition means**: one saved on Windows earlier against a name with ` 2` no longer matches — pick
  it again from the dropdown.
- **The tray panel's VPN section answers "installed, and connected?"** Clients that are installed but
  not connected get a card with a Status row (Connected / Not connected): macOS lists them from
  `scutil --nc list`'s VPN sessions, Linux from NetworkManager connections that are not active (on
  Windows the disconnected virtual adapters were already listed). A card with no address is a fact,
  not a failed collection. Live tunnels keep their attributed app, and macOS's attribution is one
  notch stricter: the lone-connected-session shortcut now needs a counter-proof — if that session's
  own service reports an address, and it is not this tunnel's, the tunnel is not credited to it. An
  unnamed VPN keeps the generic label; a specific wrong name would be adopted by the persistent
  "keep connected" action as its target.
- **The editor's condition badges follow your typing.** Every form edit re-evaluates the three-state
  badges against the engine's existing snapshot, without waiting for the engine's sampling beat and
  the per-Profile `change_delay_secs` debounce (5 seconds by default, eight and up worst case). It
  calls the same backend evaluation function, so no second matching rule exists; what is engine-only
  stays engine-only — ACTIVE / CONFLICT / ERROR badges and the green ring still arrive by broadcast,
  and the preview only fills in "this is actually matching right now".
- **The editor paints its form first, waiting on three cheap reads only.** Config, language and
  palette — none of which spawns a subprocess — land together for the first frame; the six external
  reads (saved networks, interfaces, adapters, printers, installed apps, status) go out concurrently
  and fill the status strip, badges and candidates as they arrive. They used to sit on the
  first-paint path, and the price was their *sum* — the multi-second blank seen on Windows.
- **Reordering is the ↑ / ↓ buttons only.** Dragging did not work in practice, so the drag code is
  gone and a card's header is a title again. The arrows still move the same array, and the
  THEN/ELSE, one-shot/persistent boundaries stay enforced by the controls themselves.
- **The SSID condition's input and its candidates are one combo box**: the candidates open under a
  caret at the input's right edge and fold away after a pick. The input remains the only control
  that writes config.
- **All four windows share one scale and one palette — and this time it is computed.** Radii collapse
  to three steps (control / container / badge and toast) and shadows to two (modal / popover); the
  windows had measured seven distinct radii, the same role rounding differently per window. Five
  dark-mode pairs sat below 4.5:1 and were fixed — white on the primary and on the warning button,
  the neutral badge, the "off" badge, and the off tone on a raised row — and `scripts/validate.py`
  now computes every listed text/background pair in both themes, so the rule is a check instead of a
  comment. Among the edges fixed along the way: the popup's toast sits above the confirm dialog, long
  errors truncate instead of being cut off on both sides, narrow rows in the log and settings windows
  wrap instead of squeezing buttons out of view, disabled buttons look disabled, a profile the
  engine has not reported on yet shows no empty pill, and a candidate popover near the bottom edge
  flips upward.

### Fixed

- **Linux: `launch_app` on a missing target reports an error instead of a fake success.** Every path
  used to be handed to `xdg-open` and the child's exit code was never read, so a mistyped path was
  recorded as a success and the badge went green for a program that never started. Executables and
  bare program names are spawned directly now (PATH resolves the name, a miss is an error);
  `.desktop` entries, documents and URLs still go to `xdg-open`; a path that is not on this machine
  is an error naming that path.

## [1.0.4] - 2026-09-29

### Changed

- **3B actions run in the order they are listed; the `priority` field is gone.** A one-shot list executes
  top to bottom, one action at a time — the next starts once the current one has finished or timed out,
  and a failure still never blocks the actions below it. A persistent list's order decides which worker
  starts first; after that they run independently. The editor changes that order two ways, and both move
  the same array: drag a card's header onto another card, or use the ↑ / ↓ buttons in it. A drag stays
  inside one branch and one kind of list — putting a one-shot action into the persistent list, or a THEN
  card onto the ELSE branch, decides *who executes it*, which is not a question of position. The
  pre-apply confirmation list now numbers the actions instead of grouping them. A config file that still
  carries `priority` loads as before; the field is simply no longer read.
- **The automation editor opens in one concurrent batch.** Its six initial reads each shell out (saved
  Wi-Fi networks, interfaces in use, installed adapters, printers, the current status, the config), and
  awaiting them one after another priced the window at their *sum* — the multi-second blank it had. Only
  the status read is fatal now: it carries the language, the palette and the address rows.
- **A status broadcast no longer starts a subprocess.** The address, netmask, gateway, DNS and signal in
  the editor's "current network" cell come from the broadcast itself, which the engine refreshes every
  pass. The two facts only `get_interfaces` can supply — the interface label and that NIC's own MAC —
  move with the connected interface and association, so that cell is refetched on the **identity
  fingerprint** instead of on every event (one engine pass emits two).
- **The SSID condition is a text field with the saved networks beside it.** Hidden networks and an
  environment you have not joined twice must be configurable in advance, so typing is the primary
  control and the dropdown only copies a name into the field. Clearing the field clears the condition —
  previously an emptied select could store an empty string, which then compares against a network whose
  SSID really is empty.
- **A printer label always keeps a subject.** When CUPS fills a queue's description with the queue name —
  what it does for every newly created queue — the old rule dropped the description and left only the
  location, so a list of printers read as a list of room numbers. It is now `CanonG3860 · XSMS`.
- **macOS credits a VPN adapter to an app only on evidence about *that* interface**: the network service
  reporting the tunnel's IPv4, or the single connected session when exactly one tunnel is up. The
  installed-but-disconnected client that sits in the service list used to win every unclaimed tunnel,
  which is a specific-looking wrong answer; now an unclaimed one shows the generic VPN label instead.
- **The editor's "current network" summary no longer appends a VPN tunnel row.** A tunnel is an adapter,
  not a network you are connected to, and no condition can key on it. The tray panel still lists tunnels.

### Fixed

- **The ACTIVE badge appears seconds earlier after you join a network.** The SSID watcher woke the engine
  but the sampling beat still decided when the new SSID entered the snapshot, and each Profile's change
  delay counts from *that* pass — so the wait was the delay you configured plus our own queue. A wake
  from the SSID watcher now forces one unconditional resample and re-evaluation; the change delay itself
  is untouched (it is flap protection, per Profile, editable in the editor's condition layer).
- **Windows: the update dialog is no longer garbled and checksums verify again.** The PowerShell leg read
  `Invoke-WebRequest`'s `.Content`: for `SHA256SUMS` that is a byte array, which printed as one decimal
  per line, and for text it re-encoded into the console code page (CP936 on zh-CN Windows) while we
  decoded UTF-8. The raw response bytes are passed through now. Separately, one line in the manifest
  that had no whitespace used to abandon the whole file, and the error then claimed the asset "is not
  listed" — unreadable lines are skipped, an asset that is genuinely absent is still refused.
- **macOS and Linux find their installer again.** Asset matching is decided by extension first, because
  the shipped file names carry no OS token at all (an aarch64 dmg, an amd64 deb); the check
  also no longer falls back to a package for a different architecture, which used to look like success
  and then not install. The choice is a pure function now, so all three platforms' rules are covered by
  `cargo test` on whichever host runs it.
- **`<html lang>` follows the language switch.** The editor asked the backend for it on every repaint and
  never on the broadcast that announces a new language, so the attribute kept the language the window
  opened with; screen readers and CJK glyph selection read that attribute.

## [1.0.3] - 2026-09-28

### Added

- **Tray popup: an "Automation" button, and the running version in the title.** The automation
  editor used to be reachable only from the software-settings window, and "which build is this"
  needed that window too
- **Double-click the tray icon opens the automation editor** (the popup closes first); a single
  click still opens and closes the popup
- **Settings: "Follow system" language, which is also what a first run does.** The system's own UI
  language is read once at startup — AppleLanguages on macOS, the user interface language on
  Windows, LANGUAGE / LC_ALL / LANG on Linux — and a language NetSense has no dictionary for still
  ends up in English. Picking a language from the list pins it
- **Settings: the software settings file gets its own "Open folder" button.** It opens the directory
  settings.json lives in — usually the same folder the automation config button opens, but not
  always: a config read from next to the executable is a different place
- **Editor: "Any adapter" as an interface condition value.** It holds as soon as one ordinary NIC
  is in use, so a profile no longer has to name a card the dock may take away
- **Settings: export and restore a backup.** One JSON file holds the automation config, the
  software config and the scripts in the trusted folder. A restore parses it and runs `validate()`
  before touching the disk, and writes the files it replaces into that same folder first
- **Settings: an exit choice for update traffic.** The update check and the installer download are
  the only two requests this app makes, and each can now go direct, follow the operating system's own
  proxy, or use one address you type in. "Follow system" is asked at the moment of the request rather
  than cached, and goes direct when it finds nothing; "Direct" sends an explicit no-proxy flag, so a
  proxy left behind in the environment is bypassed too. A typed address counts only as
  scheme://host[:port] in one of the six forms curl acts on, and one it cannot recognise is stored as
  direct — never as "follow system"
- **Settings: an Updates card.** It runs the same three commands the panel's update modal runs and shows the same
  verdict, so "can this update be installed here" has exactly one answer. The window never checks on its
  own - prompting once per session stays the panel's job
- **A light color scheme, and a switch for it: Follow system / Light / Dark.** The four windows now read
  one palette file (`theme.css`) — dark on `:root`, light on `html[data-theme="light"]` — and each window's
  own variables are only aliases of it, so no name in the markup had to change. Light is not dark inverted:
  chips and status badges take another ladder on a bright background (a pale one under dark text), and every
  piece of text was checked against the background it sits on. "Follow system" is resolved by the backend
  rather than by CSS — `ui_prefers_dark` asks the operating system once, and the answer travels on the
  `netsense://status` every window already listens to, so the four change together. `set_theme` stores the
  choice (`system` / `light` / `dark`) in settings.json — the choice, never the resolved value, which would
  start lying the moment the system flips on its own — and `get_theme` answers for a window just opened

### Changed

- **macOS: one authorization, then none.** On a machine with no passwordless channel, the first
  configuration change installs it inside the very dialog that change already had to raise: the prompt
  that used to repeat for every apply now writes the allow-list wrapper and its sudoers rule, and every
  later apply the allow-list can express goes through `sudo -n` without asking. When the channel cannot
  be staged (no usable temporary path, a login name that does not fit a sudoers token), that change is
  applied exactly as it was before. Settings → Runtime hands the access back (**Remove password-free
  changes**); the next apply asks once more and sets it up again
- **The tray popup scrolls as one panel.** Each section used to scroll inside itself, so the wheel
  moved only whatever the cursor was over
- **Windows and Linux: the popup is placed within the monitor's work area,** so it no longer covers
  the taskbar
- **The editor's current-network block follows every status broadcast,** adapter details included.
  It was read once when the window opened, so an address applied a moment later still showed up as
  the old one, and match states lagged until the window was reopened
- **Settings: the allowed-scripts card says what it guards.** It names the two trusted places,
  prints the real path of the scripts folder, and states that the backend re-checks every run_script
  — engine-fired or applied by hand — since a config file you import must not run anything alone
- **The current-network block lost its "Network Hardware" row:** it repeated interfaces the rows
  above already name. VPN tunnels keep their own row
- **One dark palette across all four windows.** The automation editor sat on its own colour set, so
  one app looked like two of them: panels, borders, text, buttons and status chips now read from a
  single palette, and every window tells the operating system it is dark — so a native dropdown
  list, scrollbar or checkbox no longer drops a light rectangle into a dark window. Placeholder text
  and the keyboard focus ring are visible in every window now, too

### Fixed

- **Editor: the interface dropdown lists the adapters this machine carries, not only the ones with
  a cable in them** — unplugged, it offered a single entry. The empty "—" choice, which could never
  be saved, is now a real placeholder plus "Any adapter"
- **macOS: the SSID dropdown lists the networks this system has saved.** The command that reads
  them wants a device name (en0) rather than a network service name ("Wi-Fi") and was being handed
  the latter, so the list came back empty
- **Windows: a machine that cannot use the resident elevation helper no longer pays for the attempt.**
  Reaching for that helper costs a UAC prompt of its own, so a channel that never answers used to be
  re-tried — and re-prompted — at every apply, with a fallback nobody could explain. Two failed batches
  now close the channel for the rest of the session, and the first one records in the log what it hit
- **Windows: the elevation helper's pipe can now be reached by the app that spawned it.** The helper
  runs elevated, and a named pipe inherits its creator's integrity level, so the *non-elevated* GUI of
  that same user — the account the pipe's own DACL had just admitted — was refused write access to it.
  The authorization was spent, the pipe was listening, and the batch still went the long way round, one
  prompt per apply. The pipe now carries an explicit Medium label: level with the app, still out of
  reach for a sandboxed process. This is the failure that matches "UAC every apply" on a machine where
  the helper does come up; the log line above names any other one

## [1.0.2] - 2026-09-26

### Added

- **macOS Wi-Fi SSID via CoreWLAN.** macOS 15.6+ redacts the SSID from every CLI NetSense used to
  read it (`networksetup` / `ipconfig` / `system_profiler`), so the current network showed as
  unknown. NetSense now asks CoreWLAN directly, requesting Location permission once (Profiles do
  need the network name); until that is granted the old CLI fallback chain still runs, so nothing
  gets worse
- **Windows: UAC now asked once per app run** for network config. The first apply elevates a
  resident helper — the same executable, re-launched once via UAC, taking batches over an
  owner-only named pipe that only accepts work from that very executable. Declining the prompt, or
  losing the helper, falls back to the previous per-batch prompt; elevated **user scripts** keep
  asking every run on purpose

### Changed

- The elevated batch path now returns the real command error text (e.g. what `netsh` complained)
  instead of just a bare exit code

### Fixed

- **Windows printer list: a queue's Location no longer masquerades as its name.** While parsing
  `Win32_Printer` rows, an empty Comment column was dropped and the Location shifted up into the
  description slot — a front-desk queue could be displayed as just its location. Rows are now
  taken by column position

## [1.0.1] - 2026-09-26

### Changed

- **Editor current-network block** now displays full NIC details matching the tray popup (Interface → SSID → Signal → MAC → IPv4 → Netmask → Gateway → IPv6 → DNS)
- **SSID picker** converted from datalist to real `<select>` with manual entry option for hidden networks
- **Interface picker** shows human-readable labels (e.g., "en0 (Wi-Fi)") instead of bare device names
- **Printer picker** converted from datalist to real `<select>` with human-readable labels, excluding auto-discovered queues
- Removed unused i18n keys `editor.nic_gateway_mac`, `editor.printer_manual`; added `editor.ssid_manual`, `editor.printer_placeholder`

## [1.0.0] - 2026-09-23

A tray-resident network Profile manager for macOS, Windows and Linux: networks are matched by
identity rather than by interface name.

### Added

- **Profile model.** A Profile is `enabled` + `quick` + `detection` + `rules` + `THEN` + `ELSE`. Rules are
  OR-ed; the enabled Conditions inside one Rule are AND-ed. Condition kinds: `wifi_ssid`,
  `gateway_mac`, `bssid`, `network_interface`. Every Condition, Rule and action carries its own
  `enabled` flag and reports a live state.
- **Engine.** Exactly one Active Profile: 1 match activates it, 2+ matches is a **Conflict**
  (reported, nothing applied), 0 matches applies the global `fallback`. Matching failures
  (Conflict) and execution failures (Error) are separate states; re-evaluation is driven by an
  identity fingerprint that also notices gateway and interface-set changes.
- **3A network configuration as one barrier.** IPv4 / netmask / gateway / DNS / IPv6 and static
  routes, followed by verification: read the system back and compare, optionally with an
  ICMP/HTTP health probe that reverts to DHCP on sustained failure. A 3A failure blocks 3B.
- **3B1 one-shot actions** (`launch_app`, `run_script`, `set_default_printer`) in `priority` batches — lower first, equal
  priorities concurrent, batches sequential, a failure in one batch not blocking the next. They run
  off the engine thread under a per-action timeout, and every run leaves a structured per-action
  trace that the editor and the panel render as live status. Script paths are restricted by an
  allow-list, with a relative path resolved against the configuration directory before it is
  checked; elevated scripts always go through the system authorization dialog, one prompt per
  action. Setting the default printer addresses the printer **by name** (the editor lists the
  system's printers, marking the current default) and writes only the *current user's* default —
  `lpoptions` on macOS / Linux, the per-user CIM method on Windows — so a network switch never
  raises an authorization prompt.
- **3B2 persistent actions** (`periodic_script`, `keep_wireguard_connected`, `keep_vpn_connected`) hold a
  desired state instead of repeating a command: one worker per enabled action, started with the Active
  Profile's THEN branch and stopped before any new configuration is applied. Each check answers
  `satisfied`, `repaired` or `faulted` — a tunnel that is already up issues no command at all — and the
  editor and the panel show that per-action state. A worker never raises an authorization prompt: a
  tunnel that needs more privilege reports an error rather than asking again every interval.
- **Per-Profile detection strategy**: `network_events`, `polling_only`, or both, with its own
  change delay so a transient reconnect does not thrash the adapter.
- **Tray popup panel** with live status, every active interface, VPN tunnels, one-click Profile
  switching with match badges, settings, logs, DHCP/probe actions and the updater.
- **Two configuration files, split by what they change**: `config.json` holds the automation model
  (profiles, conditions, actions) the editor writes; `settings.json` holds how the application itself
  behaves (interface language, log retention) and is edited in its own window. Launch at login belongs
  to neither file - it is asked of the operating system each time that window opens, because a copy
  stored here would be a second truth free to disagree with the system.
- **Configuration editor** for the whole model, rendering the engine's verdicts in place, with a
  conflict dialog, a three-state DNS control, and a manual
  apply that first lists the 3A target and the batches it is about to run.
- **Platform abstraction layer** implementing reads, writes, interface enumeration and elevation on
  macOS (`networksetup` / `ipconfig` / `arp` / `system_profiler`), Windows (PowerShell CIM + `netsh`)
  and Linux (`nmcli` / `ip`), with passwordless channels where available and the system
  authorization dialog as fallback.
- **Online upgrade**: release check, native install and relaunch, streaming progress to the panel —
  asset download with SHA256 verification, or `brew upgrade --cask` for a Homebrew install.
- **Five interface languages** (en / zh / zh-TW / ja / ko), English by default, with key-parity and
  placeholder validation, switched in the settings window — every window, the tray tooltip and the
  native error dialogs draw from that one dictionary. Daily-rotating local logs whose retention
  days are configured there too; GitHub Actions matrix build producing
  installers for all four targets from one tag.

### Known gaps

- Reconnecting tunnels (`scutil --nc`, `rasdial`, `wireguard.exe`, `nmcli`) is exercised only by unit
  tests and by the CI compile of each platform: like the rest of the platform layer it still needs one
  real-device pass per OS, and on macOS some VPN configurations only accept `scutil --nc start` after
  the user has connected once by hand.
- Applying a configuration has no rollback beyond the blanket DHCP fallback: a 3A that lands but
  then fails its health probe reverts to automatic configuration rather than restoring the
  previous working settings.
