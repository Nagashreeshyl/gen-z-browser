# Progress

## Milestone 1: Skeleton

**Built**
- Cargo project `genz`, Rust 1.100.1 (2024 edition).
- `src/main.rs`: full-screen borderless window (`GenZWindow`, an NSWindow subclass that can take keyboard focus), one `WKWebView` filling it, Dock and menu bar hidden while the app is in front.
- `src/config.rs`: reads `~/.config/genz/config.toml`. A missing file gives defaults; a broken file prints a warning and gives defaults.
- `config.example.toml`: sample config.

**Tested**
- `cargo build`, `cargo clippy --all-targets`: no warnings.
- `cargo test`: 3 config tests (empty file, `home_url` read, broken TOML is an error).
- Launched the release build in the background: the process starts and stays up.
- Live checks, run together with milestone 2 (same build): screenshots with `screencapture`, keys with `osascript`.
  Page fills the screen with no title bar, Dock or menu bar; keys reach the page; Cmd+C/Cmd+V work;
  switching to Finder brings the menu bar back and switching back hides it; Cmd+Q quits;
  `home_url = "https://github.com"` opens GitHub; a broken config prints a warning and opens DuckDuckGo.

**Changes from SPEC.md**
- Added a hidden menu bar with Quit (`Cmd+Q`) and Edit (undo, redo, cut, copy, paste, select all). Without it, a borderless full-screen app can't be quit, and copy/paste never reach the web view. Milestone 8 replaces it with the real shortcut layer.

**Memory cost**
- `objc2`, `objc2-foundation`, `objc2-app-kit`, `objc2-web-kit`: thin bindings to frameworks macOS already loads; about nothing extra at run time.
- `serde`, `toml`: parse the config once at startup; a few KB.
- Release binary: 677 KB. No background tasks.

## Milestone 2: Command bar and tabs

**Built**
- `src/input.rs`: what command-bar text means. URLs and bare domains (`github.com`, `localhost:3000`, IPs) open; anything else is searched. Search text is percent-encoded.
- `src/config.rs`: new `search` setting: `"duckduckgo"` (default), `"google"`, or a custom URL with `{q}`.
- `src/browser.rs`: `Browser`, an Objective-C class written in Rust that owns:
  - tabs: a list of `WKWebView`s with no tab bar; only the visible one is in the view tree;
  - the command bar: a squircle (continuous-corner) `NSVisualEffectView` with the dark HUD blur, holding one text field.
- Shortcuts (through the hidden menu): `Cmd+T` new tab via the bar, `Cmd+L` edit the current URL, `Cmd+W` close tab, `Cmd+[`/`Cmd+]` back/forward, `Cmd+R` reload, `Cmd+F` find in page.
  - Find: `Return` goes to the next match, `Shift+Return` to the previous one, and the text turns red when there's no match. It uses WebKit's own `findString`.
- Links that open a new window (`target="_blank"`, `window.open`) open as a new tab (`WKUIDelegate`).
- Closing the last tab leaves just the command bar. There's no new-tab page, so `Esc` does nothing there.

**Tested**
- `cargo test`: 9 tests (3 config, 6 URL-vs-search: domains, full URLs, local http, plain-text search with encoding, empty input, engine templates).
- `cargo clippy --all-targets`: no warnings.
- Live, with screenshots after each step:
  - `Cmd+T` → "rust book" → `Return` opens DDG results in a new tab.
  - `Cmd+L` shows the current URL selected; typing `github.com/rust-lang` loads it in the same tab.
  - `Cmd+[` goes back, `Cmd+]` forward.
  - `Cmd+F` "Stanford" highlights the match.
  - `Cmd+W` returns to the previous tab.
  - Copy in the bar, `Esc`, paste into a new bar.
  - A `target="_blank"` link opens a new tab, and `Cmd+W` returns to the opener.
  - Closing the last tab shows only the bar; typing a domain reopens a tab.
  - `search = "google"` searches Google.

**Not tested by me**
- `Cmd+R` was sent but a reload can't be seen in a screenshot.
- `Shift+Return` (previous match) wasn't tried.

**Changes from SPEC.md**
- Shortcuts go through hidden menu items for now; milestone 8 adds the event monitor.
- Find in page reuses the command bar (placed near the top) instead of a separate find bar.
- `Cmd+W` goes to the tab before the closed one; milestone 3 changes this to most recently used.
- Command-bar results (open tabs, history, bookmarks) aren't in milestone 2's list in the spec; they come with milestone 3 and later.
- The command bar has no thin grey border yet: that needs a Core Graphics colour. It comes with the theme in milestone 11.

**Memory cost**
- `block2`, `objc2-quartz-core`: already compiled in through AppKit/WebKit; nothing new.
- All tabs share one `WKWebViewConfiguration`, so they share cookies and WebKit's network process.
- Each open tab is a live WKWebView until milestone 5 adds suspension.
- The browser process measured 26 MB with one tab (the page's WebKit process is separate). No background tasks.

## Milestone 3: Tab switcher and MRU

**Built**
- `src/tabs.rs`: pure tab logic.
  - `Mru` keeps the most-recently-used order by tab ID. IDs never change, unlike positions.
  - `filter` keeps tabs whose title or URL contains every typed word, ignoring case.
- `Cmd+E` switcher: the command bar grows a list of up to 9 rows, numbered by tab position, with `•` on the current tab.
  - Typing filters the list, `↑`/`↓` move (wrapping), `Return` opens and `Esc` closes.
  - It opens with the previous tab selected, so `Cmd+E` then `Return` flips between your last two tabs.
- `Ctrl+Tab` goes to the most recently used tab.
  - Holding `Ctrl` and pressing `Tab` again steps further back; releasing `Ctrl` selects.
  - `Ctrl+Shift+Tab` steps the other way.
  - Tabs show while you step; MRU order only changes when you release `Ctrl`.
- `Cmd+1`…`Cmd+9`: the tab at that position (the switcher's numbers).
- `Cmd+W` now goes to the most recently used tab instead of the one before it.

**Tested**
- `cargo test`: 14 tests. New ones cover MRU touch, wrap both ways, the Ctrl+Tab toggle, removal, and filtering.
- `cargo clippy --all-targets`: no warnings.
- Live, with 3 tabs (DDG, example.com, rust-lang.org) and screenshots after each step:
  - `Ctrl+Tab` → example.com; again → rust-lang.org.
  - `Ctrl` held + `Tab` `Tab` → DDG.
  - `Cmd+E` showed 3 rows with rust-lang.org preselected; typing "exa" left 1 row; `Return` → example.com.
  - `Cmd+1` → DDG; `Cmd+W` → example.com (the most recently used).
  - `Cmd+E` + `↓` `↓` wrapped to row 1; `Ctrl+Shift+Tab` → the oldest tab.

**Not tested by me**
- More than 9 tabs: the list scrolls with the selection.

**Changes from SPEC.md**
- `Ctrl+Tab` and the `Ctrl` release are caught by an `NSEvent` local monitor (the spec's milestone 8 mechanism), because a menu shortcut can't see a key being released. Other shortcuts still go through the menu until milestone 8.
- "Suspended tabs are marked" in the switcher comes with milestone 5, which adds suspension.

**Memory cost**
- No new crates. The key monitor is a closure AppKit calls per key event; it costs nothing while idle.
- The 9 switcher rows are created once and reused.

## Milestone 4: Slash commands

**Built**
- `config.rs`: the built-in commands from the spec (`/ch`, `/cl`, `/g`, `/d`, `/yt`, `/gh`).
  - A `[slash]` table in `config.toml` adds commands, changes a built-in, or removes one with `""`.
  - Adding a command is one line: `w = "https://en.wikipedia.org/w/index.php?search={q}"`.
- `input.rs`: `/name text` fills that command's template with the URL-encoded text. An unknown `/name` is searched as typed.
- `Cmd+Return` in the bar opens in a new tab. `Return` in the `Cmd+L` bar replaces the current page.
- The command bar placeholder mentions `/`.

**Tested**
- `cargo test`: 17 tests. New ones cover filling a template, extra spaces, a command with no text, an unknown command searched as text, and the config table adding, overriding and removing.
- `cargo clippy --all-targets`: no warnings.
- Live, with `config.example.toml` installed:
  - `Cmd+T` `/yt lofi beats` opened YouTube results.
  - `Cmd+L` `/gh objc2` + `Return` replaced YouTube with GitHub search in the same tab.
  - `Cmd+L` `/w Rust (programming language)` + `Cmd+Return` opened Wikipedia in a new tab (a custom command from the config).
  - `Cmd+E` then listed exactly those 3 tabs.

**Not tested by me**
- `/ch` and `/cl`: they need you signed in to ChatGPT/Claude, and the spec notes their `?q=` behaviour can change.

**Changes from SPEC.md**
- "Return opens in the current tab, Cmd+Return in a new tab" applies to the `Cmd+L` bar. From `Cmd+T` everything already opens in a new tab, because the spec defines `Cmd+T` as "new tab".
- `/t` (terminal) and `/s` (switch space) are built-ins that come with milestones 9 and 6.

**Memory cost**
- None: a small map of templates held in memory.

**Noticed for later**
- Over a white page the HUD blur turns light grey, and the white switcher text loses contrast. Milestone 11 (theme) should darken the bar's tint.

## Redesign and fixes (requested by the owner, between milestones 4 and 5)

Milestone 5 was paused: its started work is saved in `git stash` ("Milestone 5 in progress").

**Built**
- **Zoom**: `Cmd+=` / `Cmd+-` / `Cmd+0`, remembered per website in `~/.config/genz/zoom.toml` (`src/zoom.rs`). It uses Safari's zoom steps, and the new `default_zoom` setting covers sites you haven't zoomed.
- **Site compatibility**: tabs now send Safari's user agent, using the version of the Safari installed on this Mac, so sites serve what Safari gets. A bare WKWebView looks like an embedded browser, which some sites (such as Google sign-in) refuse.
- **Switching apps**: the Dock and menu bar now auto-hide instead of being hidden: they slide in at the screen edge.
- **Home page** (`src/home.rs`, `src/home.html`): pure black with nothing but your video.
  - It shows at launch and behind the command bar on every `Cmd+T`.
  - `Cmd+V` on the home page sets the video from a YouTube link, a video file, or a wallpaper page such as moewalls.com. The browser downloads that page and finds its video.
  - The choice is saved in `~/.config/genz/home-video`.
  - Its web view exists only while it's on screen.
  - With Reduce Motion on, the video shows a still frame.
- **Glass command bar and switcher**: dark system blur with a black wash (readable over white pages), hairline border, soft shadow, continuous-curve corners, and an SF Symbols icon per mode.
  - Switcher rows show the tab number, title and site, with a rounded highlight on the selected row.
- `PRODUCT.md` records the product brief for the design skills.

**Tested**
- `cargo test`: 25 tests. New ones cover YouTube/file/page link types, the moewalls-style video finder, relative URLs, safe embedding of the video in HTML, zoom steps and per-site lookup.
- `cargo clippy --all-targets`: no warnings. Hallmark `sloplint`: 0 FAIL, 4 waivers on record (pure black and glass, both pinned by the owner).
- Live:
  - The empty home page.
  - Pasting the moewalls Spider-Man link found and played its WebM, and it survived a restart.
  - Glass bar over the video.
  - GitHub zoomed out twice, saved as `github.com = 0.8`.
  - The switcher over GitHub's white page stayed readable.
  - The error pill for a non-link.
  - The Dock appeared over the browser with a real pointer.

**Not tested by me**
- A YouTube link as the home video: my test keystrokes went to another app because the owner was typing.
- `Esc` from `Cmd+T` back to the open tab.
- Synthetic pointer moves can't trigger the Dock or menu bar, so I couldn't test those automatically.

**Changes from SPEC.md**
- The spec says "no new-tab page". The owner asked for a home page with a video, so `Cmd+T` shows it behind the command bar.
- `home_url` is removed; the home page replaces it.
- Memory readings use `libc::proc_pid_rusage` instead of the `libproc` crate: it's the same system call, with no new dependency (milestone 5, stashed).

**Memory cost**
- No new crates.
- The home page is one extra WebKit page and video decoder, but only while it's on screen. A YouTube background costs the most, because it loads YouTube's player.

## Packaging: Gen Z.app and a shareable DMG

**Built**
- `assets/icon/make-icon.swift` draws the logo: a white rounded "Z" on a black glass squircle. Its output is `AppIcon.png`, 1024 px.
- `scripts/package.sh [--install]`:
  - builds a universal binary (Apple Silicon and Intel);
  - assembles `dist/Gen Z.app` with an Info.plist and the `.icns` icon;
  - signs it ad hoc;
  - makes `dist/Gen Z.dmg` with an Applications shortcut;
  - with `--install`, copies the app to /Applications.
- `dist/` is git-ignored.

**Tested**
- `lipo -info` shows x86_64 and arm64.
- `codesign --verify --deep --strict` passes.
- `hdiutil verify` passes.
- The DMG is 1.5 MB and the app 2.4 MB.
- Launching from /Applications opened the home page with the saved video.

**Not tested**
- Opening the DMG on another Mac. It's signed ad hoc, not with an Apple Developer ID, so another Mac blocks the first open.
- On macOS 15 or later, the person must try to open it once, then use System Settings → Privacy & Security → Open Anyway. (Right-click → Open works on older macOS.)
- Removing that warning needs a paid Apple Developer account for signing and notarisation.

## Batch: shortcuts, palette, bookmarks, history, import, private tabs, session, downloads, PiP, reader, global hotkey

The owner asked for these, plus picks from my recommended list.

**Built**
- `src/keys.rs`: every action in one table: id, title, method, default keys, help text.
  - The menu (which delivers shortcuts) and the ⌘K palette are built from it.
  - `[keys]` in config.toml changes any shortcut, e.g. `bookmarks = "cmd+shift+b"`; `""` turns one off.
  - Shortcuts must include Cmd or Ctrl, so web pages keep plain typing.
- **⌘K command palette**: every action by name, with its shortcut.
- **Bookmarks**: ⌘D adds or removes the current page, ⌘B lists them, Cmd+Backspace deletes one.
- **History**: ⌘Y, kept to 3000 pages.
- Typing in ⌘T or ⌘L suggests open tabs, then bookmarks, then history. Plain Return still opens what you typed; ↓ picks a suggestion.
- **Import** (palette → "Import bookmarks", `src/import.rs`):
  - Chrome, Brave, Edge, Arc and Vivaldi, all profiles merged (Chromium JSON).
  - Firefox, through macOS's own `/usr/bin/sqlite3` reading a copy of `places.sqlite`.
  - Safari, by reading its plist.
  - Any exported `.html` bookmarks file. Safari's own file is protected by macOS, so the app points you to Safari → File → Export.
- **Private tabs** (⌘⇧N):
  - Each one uses a non-persistent WebKit data store, records no history, and is never saved in the session.
  - Leaving one locks it behind a black screen. Coming back asks for Touch ID or the Mac password (LocalAuthentication); Return retries.
- **Session restore**: tabs are saved to `session.tsv` and restored unloaded. Each loads only when opened.
- **Downloads**:
  - Anything WebKit can't show, or that the server marks as an attachment, goes to ~/Downloads with a non-clobbering name (a path-traversal-safe helper with tests).
  - ⌘⇧J lists downloads: Return opens one, ⌘Return shows it in Finder.
  - A tab opened only to download is closed.
  - ⌘-click opens links in a new tab.
- **Picture in picture** (⌘⇧P) and **reader mode** (⌘⇧R, press again to go back).
- **Global hotkey** ⌃⌥Space, through Carbon `RegisterEventHotKey`. It brings Gen Z up with the command bar from any app, and pressing it again hides Gen Z.
- A glass toast pill for short confirmations.

**Tested**
- 35 `cargo test` tests, including:
  - shortcut parsing, printing and conflicts;
  - history dedupe and download naming;
  - Chromium and HTML bookmark parsing;
  - hotkey key codes.
- Live, with a throwaway HOME so none of the owner's files were touched:
  - the palette and its filtering;
  - ⌘D toast, ⌘B list and suggestions;
  - reader mode on Wikipedia, after a fix that skips info boxes;
  - import from a fake two-profile Chrome folder (3 bookmarks);
  - the private tab labelled "Private", locking, and the Touch ID sheet appearing (cancelled);
  - the global hotkey from Finder;
  - session restore after a relaunch;
  - a zip download with the blank tab closed;
  - picture-in-picture floating a video.

**Not tested by me**
- Successful Touch ID (needs the owner's finger).
- Reading real Chrome, Firefox or Safari data. macOS blocks this from my shell ("Operation not permitted"). The real app should get macOS's "access data from other apps" prompt.
- A YouTube video in picture-in-picture: the script reaches only videos in the page itself, not in embedded frames.

**Changes and private APIs**
- Picture-in-picture needs WebKit's private `_setAllowsPictureInPictureMediaPlayback:`. It's checked with `respondsToSelector:` first, so a future macOS can only disable it, not crash the app.
- Safari import falls back to the exported file, because reading Safari's own file needs Full Disk Access.

**Memory cost**
- New crates:
  - `serde_json`: used only while importing.
  - `objc2-local-authentication`: bindings only.
- History in memory: about 300 KB at most.
- The hotkey costs nothing while idle.
- Restored tabs cost nothing until opened, which saves memory compared with loading them all.

## First-launch onboarding (requested by the owner)

**Built**
- `src/welcome.html` is a seven-step tour shown over the frosted home video on first launch:
  - welcome;
  - open anything;
  - jump between tabs;
  - command palette and settings;
  - make home yours;
  - bring your bookmarks, which imports right there;
  - private tabs and the global key.
- Every keycap shows the shortcut actually set, from the keys table and config.
- Return or → goes forward, ← goes back, Esc skips. ↑/↓ choose a browser on the import step.
- Finishing or skipping writes `~/.config/genz/welcomed`. ⌘K → "Welcome tour" replays it.
- **A guarded page-to-app bridge**, which Settings will reuse:
  - Only our own pages get the `genz` message handler, on their own configuration.
  - Messages count only from the main frame at `https://app.genz.local`.
  - Those pages can't navigate anywhere else: links open in a normal tab instead.
  - The handler is removed when the page closes.

**Tested**
- Hallmark sloplint: 0 FAIL.
- Impeccable contrast warnings fixed by raising the faint grey to #8e8e93.
- Live with a throwaway HOME:
  - the tour appears on first launch;
  - steps advance and keycaps render (⌘E, ⌃⇥, ⌘1, ⇧⌘N, ⌃⌥Space);
  - importing from the tour said "Imported 3 bookmarks";
  - Esc closed the tour and the flag file was written.

**Memory cost**
- The tour's web view and its blur exist only while it's on screen, and are destroyed when it closes.

## Settings (⌘,)

**Built**
- `src/settings.html` opens full screen over frosted glass, on the same guarded bridge as the tour.
- Sections:
  - **Guide**: the command bar, slash commands, every shortcut with its help, the global key, home video and app switching. Built from the keys table, so it's always current.
  - **Shortcuts**: click a keycap and press new keys; it's recorded natively through the key monitor. Off and Reset buttons, "Same as …" warnings when two actions share keys, and the global hotkey too. Changes apply at once: the menu is rebuilt and the hotkey re-registered.
  - **General**: search engine (DuckDuckGo, Google, or custom with `{q}`), default page size, remove home video, replay the tour.
  - **Bookmarks**: import buttons, the list, delete.
  - **Privacy**: clear history and clear website data, each needing a second click.
- Settings writes `config.toml` with `toml_edit`, so hand-written comments and settings survive.

**Tested**
- `cargo test`: 36 tests; the new one checks that edits keep comments and that `[keys]` set and reset work.
- Live:
  - every section rendered;
  - ⌘⇧E recorded for Switch tab, then pressing ⌘⇧E opened the switcher;
  - Reset removed the setting;
  - the search engine changed while the comment was kept;
  - clear history with two clicks.

**Memory cost**
- `toml_edit` runs only when saving.
- The page's web view exists only while Settings is open.

## Ad blocking

**Built**
- `src/adblock.rs` and `src/blocklist.txt` block about 85 ad and tracker domains when another site loads them.
- It uses WebKit's own content blocker (WKContentRuleListStore). WebKit compiles the list once and caches it on disk, keyed by a hash of the list.
- Normal tabs, private tabs and our own pages all get it.
- Turn it on or off in Settings → Privacy, or with `adblock = false` in config.toml.

**Tested**
- A unit test builds the rule JSON and checks that dots are escaped.
- The app launches with no compile errors logged.

**Not tested**
- Seeing a specific ad blocked on a live site.

**Changes from the plan**
- EasyList through adblock-rust was dropped for now: a big dependency plus weekly downloads goes against the low-memory goal.
- Per-site allow-listing isn't built yet.

**Memory cost**
- Zero Rust code runs per request.
- Blocked ads never download, so this saves memory.

## Owner's test round: ⌘T toggle, suggestions, YouTube ads, menu bar, split screen, quick sign-in, password manager

The owner tested the installed app and asked for these. ⌘, did nothing in it only because /Applications still had the build from before Settings existed; it's rebuilt now.

**Built**
- **⌘T toggles**: pressed again while the new-tab bar is open, it closes the bar.
- **Google suggestions** in the ⌘T and ⌘L bar, listed below your tabs, bookmarks and history. Answers for text you've since changed are dropped. Private tabs never send what you type.
- **YouTube ads**:
  - `src/youtube.js` mutes and skips in-video ads, then restores sound and speed.
  - Content rules hide YouTube's sponsored cards and banners, and block its ad request paths.
- **Menu bar stays visible**: the window fills the space below it, and only the Dock auto-hides. The menus are now one per group (Gen Z, Edit, Tabs, Page, Saved).
- **Split screen**:
  - ⌥→ or ⌥← moves the page to one half. The empty half shows your open tabs; pick one, or type an address to open a new page there.
  - Once split, ⌥←/⌥→ or a click moves between sides, and ⌥↑ returns to one page.
  - Shortcuts may now be Option plus an arrow or F-key, never Option plus a letter (that types characters).
- **Quick sign-in (⌘⇧L)**: pick a saved login for this site, or one of your sign-up accounts (Settings → Passwords). `src/fill.js` fills the email and every password field, then submits, or focuses the first empty required field instead.
- **Password manager** (`src/passwords.rs`, `src/capture.js`):
  - When you sign in on an https page, Gen Z asks "Save password?".
  - Logins are saved as Keychain Internet passwords and filled by ⌘⇧L.
  - Settings lists them and can remove them.
  - The capture script runs in WebKit's separate client world. Its message handler is registered for that world only, so page scripts can't post fake logins.
  - Private tabs aren't captured.
  - Passwords are never filled on plain http pages, except localhost for your own dev sites.

**Tested**
- `cargo test`: 40 tests. New ones cover the Option-arrow rule, Google's suggestion format, the YouTube rules, email checks, and login site matching; the last one caught a www/uppercase bug.
- Live, with `GENZ_DIR` (a new test-only override) keeping all app files in a throwaway folder:
  - suggestions for "dilhaa";
  - ⌘T closing the bar;
  - the menu bar staying visible;
  - split screen with the picker on the empty half;
  - a local test sign-in page: the save prompt appeared, the login went to the real Keychain, and ⌘⇧L filled and submitted it;
  - adding and removing an account in Settings, checking the Keychain each time. Both test items were removed and confirmed gone with `security find-…`;
  - a YouTube video playing with no ad or sponsored card.

**Not done or limits**
- Apple's **Passwords app** (iCloud Keychain) can only be written by apps signed with a paid Apple Developer account and the keychain-sharing entitlement. Gen Z is ad-hoc signed, so its logins live in the Mac's login Keychain (visible in Keychain Access) and don't sync to iPhone.
- After each rebuild, macOS may ask once to let Gen Z read a password, because ad-hoc signatures change with every build.
- The YouTube skipper depends on YouTube's class names and may need updating when YouTube changes them.

**Memory cost**
- `security-framework` and `-sys` are thin bindings to the system Keychain library, which run only on save or fill.
- The suggestion requests are small JSON fetches, one per keystroke.
- The YouTube check runs 4 times a second, on YouTube only.

## v1.0.1: Safari zip import, smoother YouTube ad skipping

- **Safari import:** Safari's export (File → Export → Browsing Data) is a .zip. `import::file_text` reads `Bookmarks.html` from inside it with macOS's `/usr/bin/unzip -p` (no new crate, no files written). Picking "Safari" when macOS blocks its plist now opens the file picker for that zip. Tested with `cargo test` (a zip built in the test) and live: the picker, then "Imported 2 bookmarks".
- **YouTube ads:** `youtube.js` covers the player with the video's thumbnail and a "Skipping ad" label while `.ad-showing` is set, mutes and skips the ad, and lifts the cover once the real video is playing. A MutationObserver on the player's class reacts at once; a 100 ms interval is the backup. I also tried removing the ad list from YouTube's video data; YouTube then stalled every video on a spinner, so I removed that approach.
- **Couldn't test:** YouTube doesn't serve an ad every time, so in the final run no ad came; all three test videos started within about 2 seconds.
- **Memory:** one small script on YouTube pages only; no new dependency.

## v1.1.0: Spaces and terminal tabs

**Spaces**
- Three spaces: Personal, Work and Dev. Each has its own tab list, MRU order and current tab, kept in an `Away` struct while the space isn't in front. All existing tab code (the switcher, ⌘1–9, Ctrl+Tab, closing tabs) works unchanged on the space in front.
- Each space has its own cookie and login store: a copy of the shared tab configuration with `WKWebsiteDataStore::dataStoreForIdentifier` (macOS 14+; on macOS 13 the spaces share logins). Personal keeps the default store, so existing logins stay there.
- Leaving a space destroys its web views; only address and title are kept. Coming back reloads only the tab you were on.
- Each space's tabs are saved in their own file: `session.tsv` for Personal (so old sessions open there), then `session-1.tsv` and `session-2.tsv`; `space` holds the space in front.
- Shortcuts: Ctrl+1/2/3, ⌘⇧S for the picker, and `/s <name>` in the bar. "Clear website data" now clears all three stores.
- Tested live: switching, the picker, and the switcher only listing the front space's tabs. A cookie set on httpbin.org in Personal was absent in Work, and sessions were saved per space.

**Terminal tabs**
- `terminal.rs`: `portable-pty` runs the login shell on a pseudo-terminal. A reader thread buffers output and wakes the main thread with `performSelectorOnMainThread` (no timers, so idle costs no CPU). The last 1 MB of output is kept to redraw a terminal whose view was closed.
- xterm.js 6 and its fit add-on (MIT) are bundled into the page (`src/term/`), so nothing loads from the network. Keys go to Rust over a `genzTerm` handler that only the terminal configuration has, and only pages at `terminal.genz.local` in a terminal tab are listened to. Terminal pages can't navigate or open windows.
- Ctrl+\` or `/t` opens one; in Dev it starts in ~/projects. A terminal is saved in the session as `genz-terminal:<folder>` and reopens there with a fresh shell.
- Tested: `cargo test` runs a real shell and reads its output. Live: pwd, ls, colours, vim (Escape works), Ctrl+C, output that arrived while on another tab and in another space, and ⌘W ends the shell.

**Changes from SPEC.md**
- The spaces are ordered Personal, Work, Dev (the spec lists Work first) so that existing tabs land in space 1. Per-space accent colours, search engines and slash commands are not built.
- Terminal: no `alacritty_terminal`. Replaying the saved output into a new xterm.js view rebuilds the screen with much less code. The Asleep and Frozen levels, profiles, snippets and per-program memory aren't built; they belong with the memory popup (Milestone 5, still stashed). The terminal's current folder isn't tracked, so a restored terminal opens in the folder it started in.
- Option+←/→/↑ stay split-screen keys, so they don't reach the shell (word jumps there need Esc+B/F).

**Memory**
- Spaces: less than before, since a space you leave closes all its pages.
- `portable-pty`: small, with no background work. Each terminal costs one reader thread plus one WebKit page for xterm.js (about 30–50 MB while it's on screen in this space). The binary grows by about 0.5 MB for xterm.js.

## v1.2.0: memory, link hints, pinned tabs, space colours

- **Memory (Milestone 5, restored from the stash):** `memory.rs` reads each WebKit process's footprint with `proc_pid_rusage` (the process ID comes from WebKit's private `_webProcessIdentifier`, behind a respondsToSelector check). A terminal's memory is its shell plus everything under it, found with one `ps` call. A 60-second NSTimer puts tabs to sleep once they've been idle for the set time (5–60 min, default 10), after `BUSY_CHECK_JS` confirms no video is playing and no form text is unsent. Pinned tabs, sites in `never_suspend` and terminals running a program stay awake. Over the limit, a toast warns once until the tab's memory doubles.
- **⌘⇧M popup:** all spaces' tabs by memory. Return puts a tab to sleep, ⌘Return opens it (switching space if needed), ⌘⌫ closes it, and the first row sleeps all background tabs.
- **Link hints (`hints.js`):** labels drawn in a closed shadow root; keydown is captured while they're up. Copy mode uses ⌘⌥; instead of the spec's ⌘⇧;, because Shift turns ; into : and the menu shortcut wouldn't match.
- **⌘⇧C** copies the address; **⌘⇧T** reopens the last of up to 20 closed tabs (never private ones).
- **Pinned tabs (⌘⌥P):** kept together at the front of the tab list, so ⌘1… and the switcher list them first. The session header is now "current pinned"; old files still read.
- **Space colours:** a 2-point line at the top and the bar icon in the space's accent (Work blue, Dev green, Personal none).
- **Bugs fixed:** a new tab now records its address when it starts loading. Before this, a tab that went to sleep or changed space before its first load finished was left blank. The navigation-response handler no longer crashes when WebKit gives it no response.
- **Tested:** unit tests for the process family, alert rules, idle clamp, session header and whole-number config. Live tests: tabs slept after a short idle time (via `GENZ_IDLE_SECONDS`, test-only), a terminal running `sleep 300` stayed awake, a sleeping tab woke with its page, hints, copy (the clipboard was restored afterwards), reopen, pin, the Work colour, and the Settings rows.
- **Test safety:** the test helper now refuses to type unless the test copy of Gen Z is running and in front. Earlier, a crash had sent test keystrokes into another app.
- **Not built (spec):** screenshot previews of sleeping tabs, and back/forward history kept across sleep. ⌘S isn't bound to "Put tab to sleep" (it's in the palette and ⌘⇧M), because sites like Google Docs use ⌘S.
- **Memory:** one timer firing once a minute. `libc` is already compiled in through other crates.

## v1.3 (in progress): passwords, Google Meet, YouTube

- **Password file (`vault.rs`):** logins and quick-sign-in accounts now live in one encrypted file, `passwords.vault` (ChaCha20-Poly1305, a random nonce per save, written to a temp file then renamed). The Keychain holds only the file's key. Why: the Keychain only skips its prompt for "the same app", which needs an Apple-issued signature. A self-made signing certificate (made in `~/.genz-signing` and used by `package.sh`) was tested and still prompted after a rebuild. With one key item, an update asks once, not once per password. A key that can't be read (Deny) is never replaced, so the file isn't lost. Passwords from older versions are read from the Keychain one last time when first used, then moved into the file. Tests use `GENZ_TEST_KEY`, so they never touch the real Keychain. New crate `chacha20poly1305`: about 100 KB of code, and it only runs while reading or saving a password.
- **Filling:** `fill.js` now runs through `callAsyncJavaScript`, with the email and password passed as arguments. It handles two-step sign-ins: on the same page it waits up to 10 s for the password box; if a new page loads, the app fills again there (`pending_fill`, set up before the script runs, because WebKit drops the script's answer when the page changes). It looks inside shadow DOM, finds "Next/Continue/Sign in" buttons and falls back to Return. No save-password offer appears for 30 s after Gen Z's own fill. Tested on local pages: one form, a same-page two-step and a new-page two-step all signed in.
- **Google Meet:** the camera and microphone usage text is in Info.plist, and there's a WKUIDelegate media-permission handler. The bar asks once per site per launch, and Esc means no. Tested: the packaged app brings up macOS's camera/microphone question. I didn't answer it, so the "site allowed" path wasn't tested live. `getDisplayMedia` (screen sharing) exists in the page; actually sharing a screen wasn't tested.
- **YouTube:** the empty black cell in the home grid where an ad was hidden is now hidden too (`:has()` CSS in youtube.js). Tested on the real home page.
- **WebCrypto master key:** WebKit keeps one key per app ("Gen Z WebCrypto Master Key") that protects encryption keys sites store in IndexedDB (WhatsApp Web does this). Because the Keychain didn't recognise each new build, WebKit's own read of that key asked again after every update, and again on every read when you clicked Allow instead of Always Allow. Gen Z now supplies the key itself through WebKit's private `_webCryptoMasterKeyForWebView:` delegate methods (sync and completion-handler versions; WebKit only calls them if they exist). The key lives in the password file. The first time, the old Keychain key is copied in (base64-decoded) so sites stay signed in. Tested: a page stored a non-extractable AES key in IndexedDB and read it back, the delegate was called, and WebKit made no Keychain item. Not tested: copying the user's real old key (that read would have prompted on their screen).
- **Spaces you make (`spaces.rs`):** spaces now come from `spaces.tsv` (number, name, store ID, colour) instead of a fixed list; the first three keep their 1.1 store IDs, so logins carry over. In the space picker (⌘⇧S), typing a name that isn't a space adds "Create space “name”". A new space gets its own WKWebsiteDataStore (a new UUID) and the first unused colour. ⌘⌫ twice deletes a space with its tabs, saved session and cookie store (`removeDataStoreForIdentifier`, macOS 14). Personal and the space you're in can't be deleted. Session files are named by the space's number, which never changes, so deleting one can't mix up the others' tabs. Ctrl+1/2/3 go to the first three spaces.
- **Space badge:** a small glass pill in the bottom-right corner with the space's name in its colour. Clicking it opens the space picker, and the click doesn't reach the page. It can cover a page's own bottom-right corner (Meet's chat button sits there); not added: an option to hide it.
- Tested live: the badge showed, a click opened the picker, "Study" was created (orange line and badge), and ⌘⌫ twice deleted it, with spaces.tsv back to three lines. Unit test: the spaces file round-trips, and new spaces get the next number and an unused colour.
- **Password import:** Settings → Passwords → "Import passwords (.csv or Safari .zip)…". Reads Apple's Passwords app export (Title,URL,Username,Password,…), Google Password Manager's (name,url,username,password,…), or Safari's File → Export → Browsing Data .zip (its Passwords.csv, read with `unzip -p`, never written to disk). It finds columns by their header and has its own small CSV parser (quotes, commas and line breaks inside fields, the byte-order mark). Rows with no http(s) address (Android apps) or no password are skipped. Everything is saved with one read and one write of the password file. After importing, it tells you to move the export to the Bin, because it's unencrypted. Tested: a unit test for both formats and the edge cases; live, a fake Apple export through the file picker gave 2 new, then 2 updated on a second import, and no password appears in plain text in the file.
- **Bookmark import from Chrome, Edge, Brave and others:** macOS (15+) blocks apps from reading other apps' folders in Application Support, so these imports failed with a vague "macOS didn't allow it". Now, when the folder can't be read, Gen Z opens the Open window at the browser's main bookmarks file (`Default/Bookmarks`; Firefox: its Profiles folder), already selected. A file you choose there may be read, so one click on Open imports it. A picked file is read by what it holds: JSON = Chromium, `places.sqlite` = Firefox, otherwise HTML or Safari's .zip. Browsers whose folder only holds leftovers (no "Local State") no longer show a button. Tested live with the user's real Edge: the window opened on Bookmarks, and Open imported 116 bookmarks into a throwaway folder, since deleted. Unit test for reading a picked Chromium file. Not tested: Chrome and Brave (same code path), Firefox (not installed). Only the main ("Default") profile is preselected; you can pick another profile's file in the window.

## v1.4.0: extensions, uBlock Origin Lite instead of Gen Z's blocker

- **Why:** YouTube showed its "Ad blockers violate YouTube's Terms of Service" wall and held videos. Gen Z's own blocker (a domain list plus `youtube.js`, which covered the player and fast-forwarded ads) was easy for YouTube to detect. uBlock Origin Lite (uBOL) removes ad data before YouTube's player reads it, the way Brave and uBlock do, and its filter lists are kept current by its authors.
- **Extensions (`extensions.rs`):** WebKit's own web-extension support (WKWebExtension / WKWebExtensionContext / WKWebExtensionController, macOS 15.4+, the same engine Safari's extensions use). One controller is set on every web view setup, private tabs included. Each extension gets every permission it asks for (you installed it on purpose), a fixed storage id and a fixed `webkit-extension://<name>/` address, so its settings and pages stay put across launches. On macOS older than 15.4 (`objc2::available!`) all of this is skipped.
- **Tabs and window for extensions:** two small classes, `GenZExtensionWindow` and `GenZExtensionTab`, tell extensions about Gen Z's window and pages (`didOpenTab`, `didActivateTab`, `didCloseTab`, focus on app activate/resign). They were needed: uBOL hides page ads by asking WebKit to insert CSS into "the sender's tab", which failed until pages were known tabs (YouTube's sponsored sidebar card stayed visible). A tab holds its page weakly, so a page Gen Z closes or puts to sleep disappears for extensions too. uBOL also re-enables its lists on the first window focus change (WebKit bug 300236), so focus is sent 2 s after its background page loads.
- **Where uBOL comes from:** `package.sh` downloads one pinned release (2026.1218.1630) of uBOL's official Safari .zip from GitHub, checks its SHA-256, and puts it in Contents/Resources unchanged. Once a week a background thread asks GitHub's release API for the latest release, downloads the `.safari.zip` (only from `github.com/uBlockOrigin/uBOL-home/releases/download/`), keeps it only if `unzip -l` shows a manifest, and the newest copy (bundled or downloaded) loads at the next launch. It uses the system `curl`, so no web library is compiled in. Other extensions (.zip or a folder with manifest.json) in `~/.config/genz/extensions/` load too; ⌘K → Extensions → "Add extension…" copies a .zip there.
- **Removed:** `adblock.rs`, `blocklist.txt`, `youtube.js`. The `adblock` setting (Settings → Privacy) now loads or unloads uBOL.
- **Tested:** a local page fetched googletagservices.com and google-analytics.com: both reached without uBOL, both blocked with it (dev build and the packaged app's bundled copy). A one-rule test extension blocked its domain. On YouTube (signed out), Despacito played with no ad, the sponsored sidebar card was hidden once tabs were wired up, and the home grid had no ad cells. The Verge showed empty "Advertisement" slots. uBOL's dashboard opened from ⌘K → Extensions (Optimal mode, its 3 default lists enabled). The weekly updater fetched 2026.1218.1630 on its own into an empty profile, and skipped the download when the bundled copy was already the latest. Unit test: the newest uBOL file wins, and only GitHub download links are accepted.
- **Not tested:** the YouTube "ad blockers" wall itself (it appears for signed-in accounts; I used no account). uBOL's YouTube scripts are registered for youtube.com (`hasInjectedContentForURL` was true), but whether they clear that wall needs your account. "Add extension…" through the Open window (my test clicks don't land in the app, so I couldn't choose a file). uBOL's toolbar popup: Gen Z has no toolbar, so the popup (per-site on/off) isn't shown; its dashboard has the same settings.
- **Memory:** the main process settles about 30 MB higher with uBOL (54 MB vs 24 MB on the home page, measured with `footprint` 2–3 minutes after launch), and no extra page process stayed running (its background page sleeps when idle). While loading its lists, WebKit briefly used about 200 MB more in Gen Z's process and the allocator kept it after freeing it (94% of it unused). So `memory::give_back_freed()` now calls macOS's `malloc_zone_pressure_relief` once a minute in the existing memory timer; that brought 243 MB down to 54 MB. The weekly update check is one short `curl` run. The app grows by 9 MB (the uBOL .zip); the DMG is 12 MB.
- **Changes from SPEC.md:** the spec's built-in content blocker is replaced by uBOL, by the user's request.
