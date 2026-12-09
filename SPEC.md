# Gen Z Browser — Spec & Build Plan

Dec 9, 2026 · @Naga Shreeshyl K S

## Overview

Gen Z Browser is a personal, keyboard-first, always-full-screen macOS browser written in Rust, built to use as little memory as possible. It runs only on Naga's own Mac and is not distributed, so it can use private macOS APIs and skip code signing, auto-updates and App Store rules.

Goals, in priority order:

1. **Low memory.** Anything not in use (tabs, terminals, whole spaces) is suspended and holds no memory.
2. **Keyboard-first.** Every action has a Cmd/Ctrl shortcut. The mouse is optional.
3. **Nothing on screen but content.** No tab bar, no sidebar, no new-tab page. Tabs, settings and memory stats appear only as popups on demand.
4. **Organized by spaces.** Work, development and personal browsing live in separate spaces inside one window.
5. **A workspace, not just a browser.** Terminal tabs live beside web tabs.
6. **Fully customizable.** Shortcuts, slash commands, search engine and theme come from settings and a config file.

## Tech stack and architecture

The app is a Rust program that draws its own small interface and hands web pages to Apple's WebKit, the engine Safari uses. WebKit already ships with macOS, so the app doesn't bundle a second engine; this is the main reason it uses less memory than Chrome or Brave.

&#91;embedded content: Gen Z Browser architecture\]

The Rust app stays small and always runs. Everything heavy sits in the dashed box and exists only while its tab is in front or recently used.

| Part | Crate or API |
| --- | --- |
| macOS window, views, events | `objc2`, `objc2-app-kit`, `objc2-web-kit` (direct bindings, for full control of WebKit) |
| Command bar and popups | Native AppKit views with blur, or one shared lightweight web view for all popups |
| Ad blocking | `adblock-rust` + `WKContentRuleListStore` |
| Terminal | `portable-pty`, `alacritty_terminal`, xterm.js view |
| Memory readings | `libproc` (`proc_pid_rusage`) |
| Config and session | `serde`, `toml`, `serde_json` |
| Async work (list updates, timers) | `tokio` or the main run loop's timers |

Why direct `objc2` bindings instead of a wrapper like `wry`: the browser needs WebKit features wrappers don't expose (rule lists, per-space data stores, process IDs, extensions).

## Spaces

One window holds several spaces, and only the space in front uses memory. Switching away from a space suspends every tab in it.

| Space | Used for | Example sites |
| --- | --- | --- |
| Work | Company tools | Company CRM, voice-agent app, admin dashboards |
| Dev | Own development | GitHub, localhost, docs, terminal tabs in project folders |
| Personal | Everything else | YouTube, social, shopping |

**How a space works**

- Each space has a name, an accent colour, its own tab list and its own recently-used order.
- Each space has its own cookie and login store (a separate `WKWebsiteDataStore` with an identifier, macOS 14+). The work Google account and the personal one stay signed in at the same time, in different spaces.
- Terminal tabs belong to a space too. A new terminal in Dev can open in the projects folder by default.
- Optional per space: default search engine and extra slash commands.

**Switching**

- `Ctrl+1`, `Ctrl+2`, `Ctrl+3` jump to a space. `Cmd+Shift+S` opens a space picker popup.
- On leaving a space, every web tab in it is suspended: its web view is destroyed, and only URL, title, scroll position and a small screenshot are kept. Terminal tabs follow the rules in the Terminal tabs section.
- On entering a space, only the tab you were on reloads. The others reload when you open them.
- Spaces, their tabs and their order are saved to disk, so they survive quitting the app.

## Tabs, suspension and memory

A tab you haven't looked at for the set idle time (default 10 minutes, adjustable 5 to 60 in Settings) is suspended automatically. Any tab can also be suspended with one key.

**Suspending a tab**

- The tab's web view is destroyed, which ends its WebKit process and returns its memory to macOS.
- Kept: URL, title, favicon, scroll position, a small screenshot, and back/forward history (URLs only).
- Opening a suspended tab shows the screenshot instantly and reloads the page behind it.
- Never auto-suspended: the active tab, a tab playing audio or video, a tab with a pinned flag, and a tab whose page has unsent form text (checked with a small script before suspending).

**Memory per tab**

- Each web tab runs in its own WebKit process. The browser reads that process's ID through WebKit's private `_webProcessIdentifier` and its memory with `proc_pid_rusage` (physical footprint, the same number Activity Monitor shows).
- Numbers are close but not exact: WebKit can share one process between tabs.
- Terminal tabs show the memory of their shell and everything running under it.

**Memory popup** (`Cmd+Shift+M`)

- Lists every tab in every space, sorted by memory, with state (active, idle, suspended) and idle time.
- Keys: `S` suspends the selected tab, `Shift+S` suspends all idle tabs, `Return` opens it, `X` closes it.
- Footer shows the browser's total memory and how much suspending would free.

**High-memory alert**

- If a tab not in front goes over a set limit (default 500 MB) before its idle timer runs out, a small toast appears at the bottom corner: tab name, memory, and two actions, *Suspend* (`Cmd+Return`) and *Ignore* (`Esc`).
- *Ignore* silences that tab until it doubles its memory or you reload it.
- Limit and on/off are in Settings.

**Tab switching**

- `Ctrl+Tab` goes to the most recently used tab, not the next one in order. Holding `Ctrl` and pressing `Tab` again steps further back, like `Cmd+Tab` between apps; releasing `Ctrl` selects.
- `Cmd+E` opens the tab switcher popup: type to filter by title or URL, arrows to move, `Return` to open. Suspended tabs are marked.

## Command bar and slash shortcuts

A new tab is not a page: `Cmd+T` opens a floating squircle command bar in the middle of the screen, already focused, and you just type. `Cmd+L` opens the same bar to edit the current tab's URL.

**What typing does**

- A URL or domain (`github.com`) opens it.
- Plain text searches with the default engine (Google or DuckDuckGo, picked in Settings).
- As you type, results show from open tabs, history and bookmarks, so the bar also works as a tab and history finder.
- A `/` at the start runs a slash command.

**Slash commands** (defaults; all editable in Settings or the config file)

| Command | Opens | URL template |
| --- | --- | --- |
| `/ch <text>` | ChatGPT with the text sent | `https://chatgpt.com/?q={q}` |
| `/cl <text>` | Claude with the text sent | `https://claude.ai/new?q={q}` |
| `/g <text>` | Google search | `https://www.google.com/search?q={q}` |
| `/d <text>` | DuckDuckGo search | `https://duckduckgo.com/?q={q}` |
| `/yt <text>` | YouTube search | `https://www.youtube.com/results?search_query={q}` |
| `/gh <text>` | GitHub search | `https://github.com/search?q={q}` |
| `/t` | New terminal tab | built in |
| `/s <name>` | Switch space | built in |

- A command is a name plus a URL template where `{q}` is the URL-encoded text. Adding one takes one line, no code.
- `Return` opens in the current tab, `Cmd+Return` in a new tab.
- The AI sites must already be signed in within that space; logins are kept per space.

## Keyboard shortcuts

Every shortcut uses Cmd or Ctrl, so plain letter keys always go to the page and typing in forms never triggers a command. The browser catches its shortcuts before the page sees them (an `NSEvent` local monitor), so a website cannot steal them. All shortcuts can be remapped in Settings.

| Shortcut | Action |
| --- | --- |
| `Cmd+T` | Command bar (new tab) |
| `Cmd+L` | Command bar on the current URL |
| `Cmd+W` | Close tab |
| `Cmd+Shift+T` | Reopen last closed tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Most recently used tab / step forward again |
| `Cmd+E` | Tab switcher popup |
| `Cmd+1` … `Cmd+9` | Tab by position in the switcher |
| `Ctrl+1` … `Ctrl+9` | Switch space |
| `Cmd+Shift+S` | Space picker |
| `Cmd+;` | Link hints: every link gets a letter label; type it to click (`Shift` + label opens in a new tab) |
| `Cmd+Shift+;` | Link hints for copying a link instead of opening it |
| `Cmd+[` / `Cmd+]` | Back / forward |
| `Cmd+R` | Reload |
| `Cmd+F` | Find in page |
| `Cmd+S` | Suspend current tab (moves to the last used tab) |
| `Cmd+Shift+M` | Memory popup |
| `Cmd+Shift+C` | Copy current URL |
| `Cmd+Return` | New terminal tab |
| `Cmd+,` | Settings |
| `Cmd+K` | Command palette: every action by name, with its shortcut shown |

`Cmd+S` replaces the usual "save page", which is rarely needed in a browser. The command palette (`Cmd+K`) is how you find any action whose shortcut you forgot.

## Terminal tabs

A terminal is a normal tab in a space, opened with `Cmd+Return` or `/t`. Idle terminals are put to sleep and use no memory. A terminal that is running a program (a dev server, `ssh`, a build) is never stopped automatically, because stopping it would break that program.

**How it is built**

- Rust owns the shell: a pseudo-terminal from the `portable-pty` crate runs your login shell (`zsh`).
- Rust also keeps the terminal's screen and scrollback state (the `alacritty_terminal` crate), so the drawing part can be thrown away and rebuilt at any time.
- First version draws the terminal with xterm.js inside a web view, which is quick to build. A later milestone can switch to a native Rust renderer for even lower memory.

**Three levels of suspension**

| Level | When | What is freed | What keeps running |
| --- | --- | --- | --- |
| Hidden | As soon as you leave the tab or its space | The drawing view | Shell and every program in it; output is buffered |
| Asleep | Idle for the idle time, and only at a bare shell prompt with nothing running | Everything: the shell is closed | Nothing. Folder, scrollback and title are saved and restored when you open it |
| Frozen | Only when you press `F` in the memory popup | CPU use; macOS compresses the frozen memory over time | Nothing runs, but nothing is lost; `F` again resumes it |

- The memory popup lists terminals with the memory of everything running inside them, so a heavy dev server is easy to spot and stop (`K` kills it, after a confirm).
- Often the memory a 24/7 terminal uses comes from the programs running in it, such as Node dev servers, not the terminal app itself. This is why the popup shows per-program memory.

**Customizing**

- Font, size, colours and cursor follow the browser theme, overridable per terminal profile.
- Profiles: a profile sets the start folder, shell and environment. Each space has a default profile (Dev opens in the projects folder).
- Snippets: bind a shortcut to type a command, such as `Cmd+Shift+D` for `npm run dev`.
- Terminal-only shortcuts: split into two panes, clear, search scrollback, copy last command's output.
- `Cmd+;` link hints also work in the terminal, to open URLs printed in the output.

## Ad blocking

Ads and trackers are blocked inside WebKit's network layer, before they load, using Brave's own Rust engine.

- `adblock-rust` (the engine Brave uses) parses EasyList, EasyPrivacy and uBlock Origin filter lists.
- The same crate converts those lists into Apple's content-blocker rule format. WebKit compiles the rules once (`WKContentRuleListStore`) and applies them to every tab with almost no memory or CPU cost.
- Cosmetic filtering (hiding leftover empty ad boxes) runs as a small injected stylesheet per site.
- Lists update weekly in the background; recompiling happens only when a list changes.
- `Cmd+Shift+B` turns blocking off for the current site (saved per site). A counter in the memory popup shows how many requests were blocked.
- YouTube video ads need extra page scripts (scriptlets), because they come from the same servers as the videos. This is a later milestone and needs updating whenever YouTube changes.

## Settings and extensions

Settings open as a full-screen popup (`Cmd+,`), fully keyboard-driven, and every setting is also stored in one readable config file (`~/.config/genz/config.toml`) so it can be edited by hand or by Claude.

| Section | Settings |
| --- | --- |
| General | Default search engine (Google, DuckDuckGo or a custom URL), restore last session |
| Spaces | Add, rename, colour, reorder; default search and terminal profile per space |
| Memory | Idle time before suspend (5 to 60 min), high-memory alert limit, never-suspend sites |
| Shortcuts | Every shortcut, remappable; conflict warnings |
| Slash commands | Add, edit, delete commands (name + URL template) |
| Terminal | Profiles, snippets, font, scrollback size |
| Ad blocking | Filter lists on/off, custom rules, allowed sites |
| Extensions | Install, enable/disable, per-site access |
| Theme | Colours, fonts, corner radius, blur |
| Privacy | Clear data per space, cookies policy |

**Extensions**

- Apple added a web extension API for third-party apps (`WKWebExtensionController`) in macOS 15.4. It loads Safari web extensions, which use the same format as Chrome and Firefox extensions (Manifest V3).
- Installing means pointing Settings at an unpacked extension folder. Many Chrome extensions work with little or no change; ones that rely on Chrome-only APIs will not.
- Every extension runs in memory all the time, so the Extensions page shows each one's memory, and they can be enabled per space.
- Your own small tweaks (custom CSS or a script for one site) do not need an extension: a **user scripts** folder in Settings handles them with no extra memory.

## Theme

The look is professional black, grey and white, and it only covers the browser's own popups, since web pages fill the screen. Exact colours and fonts will be designed separately with Claude and stored as theme tokens in the config file.

- Surfaces: near-black popups with a subtle background blur over the page, thin grey borders, white text, grey secondary text.
- Shape: squircle corners (continuous curves, like macOS icons) on the command bar and every popup.
- One accent colour per space, used only for small markers (current space, selected row), never large areas.
- Motion: short fades and scale-ins (under 150 ms), turned off when macOS Reduce Motion is on.

## Recommended extra features

These fit the keyboard-first, low-memory idea. Link hints are already in the plan; the rest are suggestions to pick from.

| Feature | What it does | Effort |
| --- | --- | --- |
| Session restore | Reopens all spaces and tabs (suspended) after quitting or a crash | Small |
| Picture-in-picture | `Cmd+Shift+P` pops a video into a floating window so you can keep working | Small |
| Reader mode | `Cmd+Shift+R` strips a page to clean text in the theme | Small |
| Quick look | Hold a link-hint key to preview a link in a popup without opening a tab | Medium |
| Split view | Two tabs side by side, such as docs beside a terminal | Medium |
| AI on the page | `/ask <question>` sends the current page's text plus the question to ChatGPT or Claude | Medium |
| Downloads popup | `Cmd+Shift+J`, keyboard list of downloads; open, reveal in Finder | Small |
| Focus mode | Blocks chosen sites (YouTube) inside the Work space, or during set hours | Small |
| Clipboard history | Last 20 copied items, pasted from a popup | Small |
| Global hotkey | Brings the browser to the front from any app, straight into the command bar | Small |

## Build milestones for Claude Code

Build in this order so there is a usable browser after milestone 2, and each later step adds one feature on top. Give Claude Code this doc (saved as `SPEC.md` in the repo) and ask for one milestone at a time; test it on the Mac before moving on.

1. **Skeleton.** Rust project, full-screen borderless window, one `WKWebView` filling it, opens a fixed URL. Config file loads.
2. **Command bar and tabs.** Squircle command bar, URL vs search detection, default search engine, multiple tabs with no tab bar, `Cmd+W`, `Cmd+[`/`]`, `Cmd+R`, `Cmd+F`.
3. **Tab switcher and MRU.** `Cmd+E` popup with filtering, `Ctrl+Tab` most-recently-used switching, `Cmd+1`…`9`.
4. **Slash commands.** Templates from the config file, `/ch`, `/cl`, `/g`, `/d`, `/yt`, `/gh`.
5. **Suspension and memory.** Manual suspend, idle auto-suspend, screenshot placeholder, per-tab memory, memory popup, high-memory toast.
6. **Spaces.** Separate data stores per space, `Ctrl+1`…9, suspend-on-leave, session saved to disk.
7. **Ad blocking.** `adblock-rust` conversion, `WKContentRuleListStore`, per-site toggle, weekly list updates.
8. **Keyboard layer.** Event monitor for all shortcuts, link hints, `Cmd+K` command palette, remapping.
9. **Terminal tabs.** PTY, xterm.js view, hidden/asleep/frozen levels, profiles, snippets.
10. **Settings.** Full-screen settings popup writing to the config file.
11. **Theme.** Apply the tokens designed with Claude.
12. **Extensions and user scripts.** `WKWebExtensionController`, user scripts folder.
13. **Extras.** Picked from the recommended features.

First prompt for Claude Code: *"Read SPEC.md. Set up the Rust project and build milestone 1 only. Explain each crate and file you add, then stop so I can run it."* Asking for an explanation at each step makes the code easier to understand and change later.

## Caveats and limits

- **Memory floor.** A WebKit page still needs memory while it's open; heavy sites (YouTube, Figma, Gmail) can use 300 MB or more each. The savings come from suspending what isn't in front.
- **Suspending loses page state.** A reload means lost video position (resumes for YouTube via its URL), lost unsent form text (guarded against for auto-suspend) and a fresh session on sites with short logins.
- **Private WebKit APIs.** Reading a tab's process ID uses a private API. Fine for a personal app, but a macOS update could change it; memory figures would then fall back to a whole-browser total.
- **macOS version.** Per-space logins need macOS 14+, extensions need macOS 15.4+.
- **ChatGPT and Claude links.** The `?q=` links depend on those sites keeping that behaviour; if one changes, only that command's template needs fixing.
- **Not Chrome.** Some sites test only on Chrome; WebKit is the same engine as Safari, so anything that works in Safari works here.
- **Ongoing upkeep.** Filter lists update by themselves, but YouTube ad blocking and any private-API code need occasional fixes.
