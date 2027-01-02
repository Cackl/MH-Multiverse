# CHANGELOG
---
<br>

# Version 1.10.1 Release

## What's Changed

### Servers
- Remote profiles can have a File list link, currently just in Tahiti's `approved-files.json` format. The Profile card then names any Jarvis, plugin or UI (`.gfx`) files that are missing or different from the server's, with a button to its download page.
  - Multiverse only compares the files. It never downloads or installs them.
- The Manifest link moved from the Profile card to Edit Server, next to the File list link. Links you already have saved in profiles are kept.
- Server Links can include the file list with `&files=...`. Pasting one into an existing profile in Edit Server keeps its email and password.

### Launch
- For servers with a Manifest or File list link, Launch asks first when your files don't match the server's list, or when `Calligraphy.sip` or `mu_cdata.sip` aren't the game's originals.
- If you install or update Jarvis by hand with Multiverse open, the Profile card now notices when you switch back to the launcher.
- The game now starts in its own folder instead of Multiverse's, the same as when you open it from a normal shortcut.

### Jarvis
- Updating Jarvis now warns that servers can refuse a version they haven't approved.

<br>

---
# Version 1.10.0 Release

## What's Changed

### Jarvis
- Install, update or uninstall [Jarvis](https://github.com/Crypto137/Jarvis), Crypto137's client mod, under Game installs in `Settings > Marvel Heroes Omega`. It can also be installed and updated from the Get Started page.
  - Nothing downloads until you confirm. The download must match GitHub's sha256, and the build for your client is picked for you.
  - A `dinput8.dll` that isn't Jarvis is never replaced or removed.
  - Updating replaces any Jarvis you have with Crypto137's, including one that came from a server, so you're prompted beforehand.
- With Jarvis installed, each server profile can use a patch pak from the game's `Data/Game`, or one you add. Local servers use their own `patch.sip`.
- Servers can share a manifest link for their patch pak, on its own or in a Server Link. Launch then offers the new pak when yours is out of date.
- Launch stops and says why when a server needs Jarvis and yours is missing or won't work. This covers manifest links, and local servers with `ValidateClientPakFiles` or `AllowedJarvisVersions` set in Config.

### Launch
- Launch asks before starting the game when a DLL that isn't part of the game is new or has changed. This covers `dinput8.dll`, `Plugins/`, and DLLs beside the game or its web helper.
  - DLLs you already have are asked about once. Jarvis, when installed by Multiverse, is allowed by default.
- A new Profile card shows the account, game install, Jarvis and patch pak.
- Get Started is now one simplified checklist: Game, Jarvis (optional), Join a server and Host your own server.
- The process to Set Up a local server has been reworked in a new modal, and replaces the separate MHServerEmu and game data steps from the old Get Started checklist.
  - Use an MHServerEmu you have, or for 1.52 download the latest release from GitHub into an empty or new folder.
  - A downloaded release can use Account Database or Single Player JSON storage.
  - It copies the game data, makes the profile, and in-game account in one go.
  - The account can come from an `!account download` backup.

### Settings
- Linked Versions is now Game Installs. Each one shows its full game version, Jarvis, local server and the profiles that use it, with a "Copy from the game" button when the server is missing Calligraphy / mu_cdata.sip.
- Folder buttons on each game install open its game and MHServerEmu folders for convenience.

### Nightly updates
- Nightly updates must now match the sha256 GitHub lists for them. If they don't, or GitHub can't be reached, nothing is installed.
- The Updates page names nightly.link as the source, and downloads only use HTTPS.

### Bug fixes
- In a narrow window, the Launch bar and Get Started are no longer cut off by the right edge.

### Note
- If you use the Overlay, press Re-trust once in `Settings > Integrations` after updating as Trust now covers every DLL in the Overlay's folder. Until then the game launches without the Overlay.

<br>

---
# Version 1.9.0 Release

## What's Changed

### Config
- A search box finds settings on every page and lets you edit them in the results. Ctrl+F jumps to it.
- Pages with unsaved changes show an amber dot in the sidebar.
- Save errors name the group of each field, so the two Port fields can be told apart.
- Reset to Defaults greys out when nothing has changed, and skips the Infinity settings on 1.48.

### Add Server
- Pasting a website, SiteConfig URL or Server Link into Host / IP fills in the host and Use HTTPS. A Server Link also fills in an empty Name, and the client version if a matching one is linked.
  - Server owners can share a Server Link for players to paste: `mhmultiverse://add-server?name=...&host=...&https=1&version=...`
- Host / IP has a paste button, and password fields have a show password button.

### Settings and appearance
- The app no longer acts like a web page: no reload, print, find bar, Edge right-click menu, autofill, spellcheck or highlighting labels. Keyboard copy, cut and paste still work.
- `Settings > Marvel Heroes Omega` launch options are grouped like Config, with descriptions in the ? next to each name.
- Custom resolution is used when both Width and Height are filled in. It no longer has its own switch.
- Switches no longer show On or Off text.
- New Gamma theme, a stronger Phoenix accent, and the Server page uses the shared grid background. Slate was removed and falls back to the default theme.

### Bug fixes
- A saved password that can't be read asks you to enter it again in Edit Server, instead of showing a decryption error.
- Backup names that point outside the server's Backups folder are refused.
- With 1.52 and 1.53 both installed, the app tells them apart when the game runs as administrator.
- Scrolling over a focused number field no longer changes its value.
- Console suggestions no longer wrap, and Tab completes a command picked with the arrow keys. Copying the console gives one line per entry.

<br>

---
# Version 1.8.1 Release

## What's Changed

### Server and game exe checks
- Multiverse didn't check the exes you picked when there was only one client and one server to set. The Linked Versions feature adds more places to pick the wrong one, so every exe picker now checks.
- Choosing an exe without `MHServerEmu.dll` next to it as the server exe is now refused, in Get Started and in `Settings > Marvel Heroes Omega`.
  - Previously, choosing the game client here let 'Copy from client' put the game data files inside the client's own folder, which caused the game to fail to load with `Verify failed: locale`.
- Choosing MHServerEmu as the game exe is now refused as well.
- 'Start Server' and 'Copy from client' also refuse a server exe saved before this update that isn't MHServerEmu. The right one can be selected for the corresponding Version in `Settings > Marvel Heroes Omega`.

<br>

---
# Version 1.8.0 Release

## Breaking Changes
- Nightly updates now replace hand edits to stock files such as `Config.ini`. Your copy is saved in a pre-update backup. Settings changed in Multiverse are in `ConfigOverride.ini`, which updates never touch.

## What's Changed

### Auto-login
- The auto-login password is masked in the game's launch logs, at startup and when the game closes.
- The Use HTTPS tooltip now says it only affects the dashboard link.

### Nightly updates and backups
- Updates keep the nightly's own files. Your Targets go into the pre-update backup instead of being copied back over the new install, so upstream fixes reach every file.
  - Edited files the update replaced are listed afterwards, with `Use My Copies` to put them back.
  - Files you switched on or off stay that way, listed as Kept Off and Kept On.
- Roll Back Update puts the previous build back from the pre-update backup.
- Restore Files lets you pick which of a backup's files to restore. Each restore first saves what it overwrites.
- Player Accounts replaces Account Store and saves the account database and the JSON save, whichever exist. Existing selections switch over. Achievements is no longer a target.
- New installs back up ConfigOverride.ini, Player Accounts and Live Tuning by default.
- Keep automatic (default 10, 0 keeps all) deletes the oldest pre-update and pre-restore backups, but manual backups are always kept.

### Restoring from a backup
- Restoring into a local profile on an Account.db server first copies the account database to the server's Data folder, so the restore can be undone.
- A backup with a different email or player name shows a warning and Restore Anyway instead of blocking. The account keeps its own name, email and password.
- Picking a backup from another game version, or for a server with no account database yet, is flagged straight away.
- Stop Server in the From Backup tab stops a running server without leaving the dialog.
- Server Name is optional and defaults to the player name.
- If the backup's email is already on the server, the message names the profile to restore from.
- On JSON-storage servers, From Backup shows in Add Server only when that version has no local profile yet. Otherwise restore from the profile's Edit.

### Other Changes
- Updates with breaking changes now ask before installing, starting with the update after 1.8.0.
- The game counts as running only when it's the linked install, so a 1.52 client started from Steam no longer shows as running with 1.53 linked, and the reverse.
- Stopping the server now logs Apache stopped. Apache start and stop lines carry the `[MH Multiverse]` prefix.
- `Server stopped` and `Apache stopped` messages show in green like `Server started`.
- `Config > Multiverse` now looks like the other Config pages.

### Note
- (Edge Case) If you swap back to an older version of Multiverse after taking this update, Player Accounts will be skipped in backups without a message. Ticking Account Store again will get it to back up `Account.db`.

<br>

---
# Version 1.7.2 Release

## Breaking Changes
- The Overlay needs to be trusted again once. Until you press Trust in `Settings > Integrations`, Inject on Launch and Inject now are refused.

## What's Changed

### Overlay
- The Overlay is now loaded by its own injector, `MhInject.exe`, instead of by MH Multiverse.
  - This stops Windows Defender from falsely flagging *MH Multiverse* when it injects (1.7.1 was quarantined). It also takes the memory-writing code out of MH Multiverse and uses the same loading path as the Overlay's own launcher.
- Trust now also covers `MhInject.exe` and the files it runs from.
- The injector needs the .NET 8 Runtime, which the Overlay's own launcher also uses.
- Injection is refused while a second game client with the same name is running, since the injector picks the game by name.
- A failed Inject on Launch turns the Overlay chip beside Launch amber until the game closes, with the reason in its tooltip. Inject now results show only on the Overlay card.

<br>

---
# Version 1.7.1 Release

## Breaking Changes
- Starting the server now also starts Apache. This is on by default, also for existing configs. Turn it off in `Config > Multiverse > Server start` if you host the web side another way.

## What's Changed

### Server profiles
- Pair a server profile with a linked version in Add Server or Edit Server. New profiles pair with the active version. Profiles created prior to this update continue to use whichever version is active.
- Launch on a paired profile switches to its version before starting the game, so moving between 1.48 and 1.52 profiles launches the right client automatically.
- Tick "Start the server on Launch" on a local profile to automatically start the server before the game.
- If a launch needs a version switch while the server is running, a note beside Launch asks you to stop the server first.

<br>

---
# Version 1.7.0 Release

## What's Changed

### Linked versions
- Link 1.48, 1.52 and 1.53 clients and servers in Settings and switch from the new dropdown in the title bar. The switch is locked while the server, game or an update runs, and asks about unsaved edits first.
- Get Started shows whether the client and server versions match and can copy missing game data (`Calligraphy.sip`, `mu_cdata.sip`) from the client.
- Each version shows only the settings it supports. 1.48 and 1.53 clients always launch without Steam and never load the Overlay.
- Nightly Update picks the build for the server's version, using upstream's new per-version builds.

### Data tab Simple views
- Each Data tab opens in a Simple view. Turn on Advanced for the full editors.
- Server Rates (Live Tuning): sliders for XP, loot, vendors and rules.
- Events: set each event to On schedule, Off or Always on, or make your own.
- Store: change prices, hide items, run sales and add items.
- Patches: a switch per patch pack, plus Multiverse tweaks for hero cooldowns, and summon caps (experimental).
- Every prototype picker shows names from the game client, with ranked search.

### Advanced editors
- Live Tuning: on/off switches in a grouped sidebar replace the card grid, files open in the page, and settings explain themselves on hover.
- Store: on/off switches per catalog file, New catalog file, Revert to stock and Reload Store.
- Patches: a rebuilt New Entry editor with Start from recipes, and names for prototype paths and IDs.
- Events now match the other Data tabs.
- Stock files you switched on or off stay that way through server updates.

### Config
- Regrouped pages, an All settings page, descriptions from Config.ini and a reset per setting.
- Reset to Defaults resets only the open page and can be reverted.
- Ports, IPs and numbers the server can't read are refused.

### Server and updates
- Closing the window stops the server gracefully. Stop waits for the server to exit and shows a fatal error instead of a clean stop.
- Apache failures and exits show on the Rail.
- Updates make a backup first, put the server's files back if an install fails, and can be cancelled. Backups and restores are refused while the server runs.
- The player card shows the server's reply and reads bans correctly.

### Display and themes
- New High Contrast theme. HC Blue is now Slate.
- The Theme page is now Display, and has a new text size setting and theme previews.
- Addressed some Light theme colours.

### Bug fixes
- Editors won't save over files they couldn't read, and keep edits unsaved when a save fails.
- Values the server would reject or skip are caught on save, such as huge event durations, negative store prices and out-of-range tuning or patch values.
- A second launch is refused while the game runs, and the Overlay is rechecked before each launch.
- Adding an account from a backup checks the server's email, player name and password rules.

<br>

---
# Version 1.6.1 Release

## What's Changed

### Data tab editors & Bug fixes
- A Store save no longer wipes a `*MODIFIED.json` file that can't be read (for example after a hand edit). The app now refuses to save, leaves the file and its `.bak` alone, and names the file in the error. Files starting with a UTF-8 BOM, and prices or prototype GUIDs above the old number limits, now load.
- A schedule with an empty week (`null` in its Events list) now loads. Empty slots show as "(empty slot)" and are saved as `""`.
- Events and schedule files are now written atomically, with a `.bak` copy of the previous file.

<br>

---
# Version 1.6.0 Release

## What's Changed

### Get Started
- With no servers set up, the Launch page shows a Get Started checklist: link the game and MHServerEmu, start the Server and Apache, add a local profile, and review the launch options. The `?` button in the Servers header brings it back.
- Clearer launch problems: a warning if the game executable isn't `MarvelHeroesOmega.exe`, a tooltip on the Launch button while none is set, and red Rail dots (with the error as tooltip) when the Server or Apache fails to start.

### Add Server and local accounts
- Add and Edit Server now have Remote, Local and From Backup tabs. Local profiles always use localhost.
- With SQLite persistence (Account.db), saving a Local profile keeps the server account in step: it creates a missing account (admin by default, starting the server if needed), offers to set the password if it differs, and leaves the server alone if it already matches. A line under Email says which will happen, and "Save profile anyway" is always offered on an error.
- With JSON persistence, the Local tab explains the single built-in account and fills in its login.
- A second profile for the same account is refused, and a new server is selected straight away.
- Passwords in account commands are masked in the Server console, and the console suggests your local profiles' emails.

### Restoring backups
- From Backup now works with JSON persistence: the backup replaces the server's save as an admin account and sets the player name in Config. A copy of the previous save is kept in the Data folder (up to the JSON DB's Max Backups), and a local profile is only added if you don't have one.
- Account.db import and restore now honour a custom `[SQLiteDBManager] FileName` and no longer create an empty Account.db before the server's first start.

### Server updates
- The Updates card shows the installed MHServerEmu build and won't reinstall it, falls back to yesterday's nightly if today's isn't out yet, and can't run twice at once.

### Data editors
- Leaving a tab or closing an editor with unsaved changes now asks first, and Save & Close now closes the Tuning and Store editors.
- Tuning and Patch files are written atomically, with a `.bak` copy of the previous file.
- Fixed Tuning value parsing, duplicate adds and prototype search hints, and blank Store Source names.

### Themes and tooltips
- Every theme now meets WCAG contrast targets (text 4.5:1, borders 3:1), the smallest text is 10px, and tints and glows follow each theme's own colours.
- All tooltips use the app's style, appear after a short hover delay or on keyboard focus, and show above modals.
- Modals, search boxes and buttons share one style across the Data tab.

### Bug fixes
- The Server console Lock button now stops auto-scrolling.
- Small Launch page fixes: matching Username and Password box heights, the dashboard port read after the config loads, and no stray quotes in the "Select a server" prompt.

<br>

---
# Version 1.5.2 Release

## What's Changed

### MarvelHeroesOmega Overlay Integration Improvements - Cont.
- The Overlay label on the Launch page is now a button. Click it to jump to Settings -> Integrations with the Overlay card open.
- New "Inject now" button on the Overlay card, next to the Inject on Launch toggle. It loads the overlay into a running game when Inject on Launch is off. The game must have been launched by Multiverse, and the overlay must be trusted.
- When an overlay update is found, a new "Overlay Folder" button next to "Release page" opens your linked overlay folder. For now, updating from within Multiverse is deferred.

<br>

---
# Version 1.5.1 Release

## What's Changed

### MarvelHeroesOmega Overlay Integration Improvements
- The Overlay Log now shows all events the Overlay does: terminals, difficulty, mission completion and deaths (with a recent-damage table), and loot rows.
- Items and killers are now named from the client's Calligraphy data, so all item types and agents resolve to names.
- Multiverse reconnects to the overlay while the game is running if its connection drops, instead of ending the log.
- New "Check for update" button on the Overlay card. It compares your installed overlay with the latest public release and links to the release page. It never downloads or installs anything.
- New "Omega Gear" toggle on the Overlay card. It enables the Omega features in the loot filter.
- Changing the overlay's settings (Terminals, DPS, Omega gear, Debug Logging) now requires a trusted overlay. They are read-only otherwise.

### Bug fixes
- The server and game executable tooltips now show the full path, wrapped to fit.

<br>

---
# Version 1.5.0 Release

## What's Changed

### Integrations - MarvelHeroes Overlay
- New **Integrations** page in Settings
- The MarvelHeroes Overlay card can be used to link your copy of [wmascent/Bandit's](https://github.com/wmascent) Overlay mod folder and Trust it. Multiverse stores a hash of the overlay's files, and any change (including the overlay updating itself) blocks use until you trust it again. Multiverse doesn't come with or modify the overlay.
- Optional Inject on launch: when it's on and the overlay is trusted, Multiverse loads the overlay into the game right after launching it. The files are checked again just before injecting, and a failure never stops the game from starting.
- Turn the overlay's terminals, DPS and debug-log flags on and off from the card, and see a log of the items its loot filter hides.
- The Launch page shows an Overlay label next to the Launch button when inject on launch is on. It turns amber if the overlay's files have changed or gone missing.

### Import server profiles from Bifrost and the Overlay launcher
- New **Import Server Profiles** card under Settings -> Integrations. It reads Bifrost's `Bifrost.ServerList.json` and `Bifrost.LaunchConfig.json`, and the overlay launcher's `launcher-settings.json`. Use Detect to scan expected locations, or Browse to find a file, then review a preview before anything is saved.
- Existing profiles are matched by host and email, host and name, or host only, and you can include or exclude each server by hand.
- Saved logins are imported encrypted. Note: if using auto-login, Marvel Heroes Omega's own launch logs include the passwords in plaintext.  

### Steam launch mode
- For copies of the game from Steam, server switching and auto-login now works. Previously, with "No Steam" off, the client restarted itself through Steam and dropped the launch arguments, so it ignored the selected server and your login.
- The No Steam toggle is now Steam Mode (on means launch via Steam). Multiverse now always sends exactly one launch mode: `-steam -nosolidstate` with Steam Mode on, or `-robocopy -nosteam` with it off.
- The Robocopy toggle is gone because of that. If you had Robocopy off, launches now include `-robocopy` as the standalone mode.

### Launch Options
- New Additional Arguments field for extra launch arguments, separated by spaces.
- Launch Options are reordered by how often they matter, with Auto Login and Steam Mode first and Patched Client last.
- Auto Login and Enable Client Log now note that MHO records your password in plain text in its `Launch.log` (in `Documents\My Games\Marvel Heroes\MarvelGame\Logs`), along with the previous launches' backups. Bifrost had a similar warning that Multiverse now displays.

### Security
- Updated the TLS libraries behind the update check (`rustls`, `rustls-webpki`, `webpki-roots`) and the `zip` library used to extract updates, to clear published security advisories.

### Bug fixes
- No more white flash while the app window loads.

<br>

---
# Version 1.4.1 Release

## What's Changed

### Bug fixes

Credit to [lordunborn](https://github.com/lordunborn) for identifying some issues in their own fork of MH Multiverse, this version addresses them in mine.
- Patch editor no longer corrupts large IDs.
  - PrototypeId, PrototypeDataRef, PrototypeGuid and LocaleStringId values above 2^53 were silently rounded when a patch was saved (e.g. `9227248631086787379` became `9227248631086787000`), so the patch pointed at the wrong prototype. IDs are now kept exact end to end. If you saved patches with an earlier version, re-add any entries whose Value ends in several zeros.
- Apache no longer left running if MH Multiverse crashes or is force-closed. It shuts down with the app, so the next "Start Apache" doesn't fail on a port that's already in use.
- Events panel no longer hangs on "Loading…" when two schedule rules share a name. Saving one of them also no longer overwrites the other, and "Merge defaults" now adds a missing default rule even when another rule has the same name.
- The tuning file scan can no longer hangs if a folder in LiveTuning loops back to a parent folder.

<br>

---
# Version 1.4.0 Release

## What's Changed

### Update checking and self-update flow for MH Multiverse

- On launch and from Settings → About, the app checks GitHub Releases for a newer version (vX.Y.Z). It shows a badge and the release notes, with a warning for any if any updates introduce a breaking change (something I'll be avoiding as much as possible).
- Install downloads the exe or MSI plus its .sig, verifies the minisign signature, then swaps the exe or runs msiexec.
- Update installations are blocked while the server emulator is running.

<br>

---
# Version 1.3.3 Release

## What's Changed

### Account Restore Fixes (Very High)
- Restoring a backup onto an existing profile always failed with "Target account not found" - account IDs were getting silently corrupted on the way from the backend to the app. Restore is reliable again. (This turned out to be the same root cause as the SKU precision)
- Restoring also left orphaned avatars, team-ups, and items behind instead of fully replacing them. A restored profile's data is now cleanly and completely replaced

### Player Moderation Fix (High)
- Ban and whitelist status could show incorrectly for a player with more than one account flag set (e.g. banned and whitelisted at the same time), displaying them as neither. Status should now show correctly regardless of other flags

### Stability & Reliability
- Pointing at a corrupt or partially-downloaded `Calligraphy.sip` file can no longer crash prototype search in Live Tuning, Patches, and Store
- The shutdown countdown no longer disappears when switching tabs mid-countdown - it stays visible and cancellable from anywhere in the app
- In the App, Config, Tuning, and Ops panels, a setting that fails to save no longer shows as saved when an update actually failed
- A number of smaller consistency and reliability fixes across the Tuning, Store, and Config panels - as well as the app more generally

<br>

---
# Version 1.3.1 Release

## What's Changed

### Store Catalog Editor: SKU ID Precision Fix
- Fixed `SkuId` values above `Number.MAX_SAFE_INTEGER` getting silently rounded when passed to the frontend, which could cause saves and deletes to miss the original entry or write back the wrong SKU
- `SkuId` now crosses through Rust and JS as a decimal string, matching the existing handling for item prototype IDs and Calligraphy prototype IDs/GUIDs

<br>

---
# Version 1.3.0 Release

## What's Changed

### Add Server: Account Import
- Add Server is now tabbed: Manual (the existing host/email/password form) alongside a new Import Account tab
- Import Account creates a new local account from an `!account download` JSON export and its server profile in a single step
- Backup files are auto-discovered from the `Download/` folder next to the Marvel Heroes Omega executable linked in Settings and shown as a quick-select list, alongside a manual file upload option
- Player name, email, and password can be overridden before import; email/player name conflicts against existing accounts are checked as soon as a file is selected, before the Add button is even enabled

### Edit Server: Restore Backup
- Editing a local server profile now has a Restore Backup tab, for overwriting that account's progress from a newer `!account download` JSON export
- Restore never touches the account's email, player name, password, user level, or moderation flags

<br>

---
# Version 1.2.2 Release

## What's Changed

### Offline Patch Support Bugfix & Console Enhancements
- Introduced a new `Patched Client` toggle under Settings > Launch Options. The flag is used by `launcher.rs`, which should now pass in the correct siteconfigurl argument (with `/Dashboard/SiteConfig.xml` instead of just `SiteConfig.xml` after `localhost`)
- Added Port pre-check
  - New block in `start_server` function utilises `TcpListener::connect` to probe the Config/ConfigOverride specified Webfrontend port
  - If the port is in use, raises a Fatal log message with description
- Log messages for server and apache starts update to match style of regular MHServerEmu entries
- Log filter now defaults to threshold mode, e.g Info shows Warn, Error etc. Can be switched back via a new setting in Config.

### Other
- Added button in Events page to open the LiveTuning folder directly, for parity with the other pages under Data.
- Changed generated bundle folder name to `MH-Multiverse-Bundles`, but this will be revisted later for patched client configurations to ensure the files can be read properly
- Created CHANGELOG.md under `docs/`, and moved ARCHITECTURE.md there.

<br>

---
# Version 1.2.1 Release

## What's Changed

### Server Profile Improvements
- Fixed a class of bugs where user-entered schemes (http://) or path suffixes in the host field would corrupt the game's siteconfigurl on launch and/or cause a mismatch with the Dashboard links. Host names are now normalised to prevent issues and reduce server setup confusion
- Added a Local toggle to the server modal — local servers derive the correct port and dashboard path from Config.ini automatically at launch time rather than requiring manual host entry
- Added a Use HTTPS toggle for remote servers

### Server Modal & Launch Panel UX
- Added tooltips to new/edit Server modal to help guide setup
- Added a Home button to the launch bar for remote servers, linking to the server's root URL alongside the existing Dashboard button
- Dashboard URL now reads DashboardUrlPath from Config.ini rather than hardcoding /Dashboard/
- Server card and detail view now display "Local Server" instead of a blank or incorrect host string for local profiles

<br>

---
# Version 1.2.0 Release

## What's Changed

### Events Overhaul
- New tab in Data: "Events"
- `EventPanel`, `EventRuleEditorModal` and `EventDefinitionEditorModal` components created for managing the new Events system
- Events page's side panel shows a break down of active/inactive scheduling rules, which can be clicked on to open a detailed view
- Events dashboard shows "Active Now" events, and a full list of Event definitions from the JSON files under `LiveTuning/Events/`
- Updates to rules and event definitions are saved to `EventsOverride.json` and `EventsScheduleOverride.json`. Buttons are available to either reset the files to default, or if MHServerEmu updates contain new events in `Events.json`, merge the changes instead.

### Player Management
- New PlayersPanel and PlayerCard components created
- Searchable list of logged in players added to the Server tab, and accessible via a "Players" button
- PlayerCard shows basic user information retrieved from `Account.db`, and provides quick access to moderation commands like kick, ban, whitelist and set user account level

### Other
- Added two new themes with better contrast until a full sweep of the UI is conducted

<br>

---
# Version 1.0.0 Release

There was a growing list of enhancements I wanted to get to before the v1.0.0 release, but given the included features so far and my best efforts to eliminate bugs, I thought it'd be best to share with the community first. I'll be getting straight back to the updates after this!

---

## Overview

### Game Launching
- Multi-server profile management with per-server credentials
- Encrypted password storage via OS keychain (Windows Credential Manager)
- Auto-login support - email and password passed as command-line arguments
- Configurable launch flags: skip startup movies, skip motion comics, no sound, client logging, custom resolution, robocopy, no-Steam mode

### Local Server Management
- Start and stop MHServerEmu with stdout/stderr log streaming to an in-app console
- Structured log parsing (timestamp, level, category, message) with level-based colouring and filtering
- Interactive command input with autocomplete drawn from the MHServerEmu command list
- Timed shutdown with configurable delay and broadcast message
- Independent Apache start/stop for players running in offline mode without the reverse proxy
- Windows Job Object integration - child processes are killed automatically if MH Multiverse crashes or is force-closed

### Server Configuration (INI Editor)
- Visual editor for MHServerEmu's `Config.ini` / `ConfigOverride.ini` with grouped sections, tooltips, and type-appropriate controls (toggles, dropdowns, numeric inputs)
- Diff-only saving - only values that differ from `Config.ini` defaults are written to `ConfigOverride.ini`
- Per-section reset to defaults
- Currently displays a subset of the full `Config.ini` options for simplicity, though more may be added in future

### Live Tuning Editor
- Scan, create, edit, and toggle `LiveTuningData*.json` files in `Data/Game/LiveTuning`
- Enable/disable tuning files via `OFF_` filename prefix convention
- Tag-based organisation (Core, Event, Custom) with favourites pinning
- Category-aware setting enum validation (Global, World Entity, Power, Region, Loot, etc.)
- Prototype path picker backed by Calligraphy.sip for prototype-scoped tuning entries

### Data Patching Editor
- Scan, create, edit, and toggle `PatchData*.json` files in `Data/Game/Patches`
- Enable/disable patch files by moving between `Patches/` and `Patches/Off/`
- Per-entry enable/disable, prototype path, field path, value type, and value editing
- Prototype picker and value type dropdown matching MHServerEmu's supported patch value types

### MTX Store Catalog Editor
- Load, create, edit, and delete catalog entries across `Catalog*.json` files in `Data/Game/MTXStore`
- Non-destructive editing - saves always write to `*MODIFIED.json` sidecar files; base catalog files are never modified
- Automatic `.bak` snapshots before every write
- Prototype item picker with display name resolution (embedded + custom override maps)
- Type and modifier assignment matching MHServerEmu's catalog type system
- Bundle HTML page generation for in-game store display, with customisable CSS

### Server Updates & Backups
- One-click update from MHServerEmu nightly builds (download, extract, install)
- Configurable backup targets (INI files, LiveTuning directory, account database, full Data directory)
- Automatic pre-update backup with post-update restore of user-modified files
- Manual backup creation, restore, and deletion with manifest tracking

### Application Settings
- Game and server executable path configuration with file browser
- Five colour themes

### Calligraphy.sip Integration
- Binary pak reader for `Calligraphy.sip` - parses blueprint and prototype directory records
- Prototype search by path and display name, filtered by category/blueprint
- Runtime prototype ID and GUID resolution for tuning, patching, and store editors
- Cached per server executable path, automatically rebuilds when the server changes

---