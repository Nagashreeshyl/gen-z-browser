<div align="center">

<img src="assets/readme/logo.png" width="128" alt="Gen Z app icon: a white Z on a black rounded square">

# Gen Z Browser

**A browser for the Mac that shows nothing but the page.**

[![Release](https://img.shields.io/github/v/release/Nagashreeshyl/gen-z-browser?label=release&color=555)](https://github.com/Nagashreeshyl/gen-z-browser/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-13%2B-black?logo=apple)](#install)
[![Rust](https://img.shields.io/badge/built%20with-Rust-555?logo=rust)](#build-it-yourself)
[![License: MIT](https://img.shields.io/badge/license-MIT-555)](LICENSE)

<img src="assets/screenshots/home.jpg" width="900" alt="Gen Z's command bar with search suggestions, floating over a video playing on the home page">

<br>

[![Download Gen Z for macOS](https://img.shields.io/badge/Download-Gen%20Z%20for%20macOS-black?style=for-the-badge&logo=apple)](https://github.com/Nagashreeshyl/gen-z-browser/releases/latest/download/Gen-Z.dmg)

<sub>Version 1.4.0 · Universal (Apple silicon and Intel) · About 12 MB</sub>

</div>

## Install

1. Download **[Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/latest/download/Gen-Z.dmg)**.
2. Open it and drag **Gen Z** into **Applications**.
3. The first time, right-click **Gen Z** in Applications and choose **Open**, then **Open** again.

   Gen Z isn't signed with a paid Apple Developer account, so macOS asks once. If it still refuses, open **System Settings → Privacy & Security** and click **Open Anyway**, or run:

   ```bash
   xattr -dr com.apple.quarantine "/Applications/Gen Z.app"
   ```

A short tour shows you around on first launch.

## Everything from the keyboard

There's no toolbar and no tab bar. Press a key, type, press Return.

| Keys | What it does |
| --- | --- |
| ⌘T | Search or open an address in a new tab (press again to close) |
| ⌘L | Change the current address |
| ⌘E | Search your open tabs |
| ⌃Tab | Flip back to your last tab |
| ⌘K | Command palette: every action, by name |
| ⌥→ ⌥← | Split screen, and move between the two sides |
| ⌃1 ⌃2 ⌃3 | Your first three spaces (⌘⇧S lists them and makes new ones) |
| ⌃` | New terminal tab |
| ⌘; | Link hints: click any link by typing its letters |
| ⌘⇧M | Memory: every tab's memory, and put tabs to sleep |
| ⌘⇧T | Reopen the tab you just closed |
| ⌘D, ⌘B | Bookmark this page, search bookmarks |
| ⌘⇧N | Private tab that locks with Touch ID |
| ⌘⇧L | Sign in with a saved password |
| ⌃⌥Space | Bring Gen Z up from any app |
| ⌘, | Settings, with the full guide |

You can change every shortcut in **Settings → Shortcuts**.

<img src="assets/screenshots/palette.jpg" width="900" alt="The command palette filtered to the three split screen actions and their Option-arrow shortcuts">

## Two pages side by side

Press ⌥→ and the page moves to one half. The other half lists your open tabs: pick one, or type an address to open a new page there.

<img src="assets/screenshots/splitpick.jpg" width="900" alt="Split screen: the Rust website on the left, and a list of open tabs on the empty right half">

<img src="assets/screenshots/split.jpg" width="900" alt="Split screen with the Rust website on the left and its Wikipedia article on the right">

## What's inside

- **Spaces.** Personal, Work and Dev to start, and any you create with ⌘⇧S. Each has its own tabs, logins and colour, so your accounts stay signed in side by side; the corner shows which one you're in. A space you're not in uses no memory.
- **Terminal tabs.** Your own shell in a tab, beside your web pages: ⌃` or `/t`. It keeps running while you're elsewhere.
- **Your home is a video.** Copy a YouTube link, a video file or a wallpaper page, then press ⌘V on the home page.
- **Search as you type** with Google suggestions, plus your own tabs, bookmarks and history. Slash commands search sites directly: `/yt lofi`, `/gh rust`, `/ch question`.
- **Passwords, encrypted.** Sign in once and Gen Z offers to save the password; ⌘⇧L fills it next time, even on two-step sign-ins. Bring yours over from Safari or Google in Settings → Passwords. Add the emails you sign up with, and one key fills a whole sign-up form.
- **uBlock Origin Lite built in.** Ads and trackers blocked on every site, YouTube included, with uBlock's own lists, updated weekly. ⌘K → Extensions opens its settings or adds another Safari web extension (macOS 15.4+).
- **Private tabs** keep no history or cookies, and lock behind Touch ID when you switch away.
- **Bring your bookmarks** from Chrome, Brave, Edge, Arc, Vivaldi, Firefox, Safari (its exported .zip) or any exported file.
- **Tabs that sleep.** A tab you haven't looked at for 10 minutes gives its memory back and wakes when you open it. ⌘⇧M shows what every tab and terminal is using.
- **Small on memory.** It uses the WebKit already on your Mac, restored tabs load only when you open them, and the home video stops when you leave it.
- Downloads (⌘⇧J), reader mode (⌘⇧R), picture in picture (⌘⇧P), zoom remembered for each site, and the session restored on launch.

<img src="assets/screenshots/settings.jpg" width="900" alt="Settings open on the Shortcuts section, where each action's keys can be recorded again">

## Every version

| Version | Released | Download |
| --- | --- | --- |
| **1.4.0** | 21 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.4.0/Gen-Z.dmg) |
| 1.3.1 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.3.1/Gen-Z.dmg) |
| 1.3.0 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.3.0/Gen-Z.dmg) |
| 1.2.0 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.2.0/Gen-Z.dmg) |
| 1.1.0 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.1.0/Gen-Z.dmg) |
| 1.0.1 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.0.1/Gen-Z.dmg) |
| 1.0.0 | 9 December 2026 | [Gen-Z.dmg](https://github.com/Nagashreeshyl/gen-z-browser/releases/download/v1.0.0/Gen-Z.dmg) |

What changed in each version is in the [changelog](CHANGELOG.md) and on the [Releases page](https://github.com/Nagashreeshyl/gen-z-browser/releases).

## Build it yourself

You need [Rust](https://rustup.rs) and the Xcode command line tools.

```bash
git clone https://github.com/Nagashreeshyl/gen-z-browser.git
cd gen-z-browser
cargo run --release
```

`scripts/package.sh` builds the universal app and the DMG into `dist/`, and `--install` also copies the app to Applications. Settings live in `~/.config/genz/`; see [config.example.toml](config.example.toml).

## Privacy

- Gen Z has no accounts and no analytics, and it sends nothing about you anywhere.
- What you type in the command bar goes to Google only to get suggestions, and never from a private tab.
- Passwords stay on your Mac, in an encrypted file whose key is in your Keychain.

## License

[MIT](LICENSE) © 2026 Naga Shreeshyl K S. Terminal tabs use [xterm.js](https://xtermjs.org) (MIT). The app ships [uBlock Origin Lite](https://github.com/uBlockOrigin/uBOL-home) by Raymond Hill and contributors, unchanged, as a separate program under the [GPL-3.0](https://www.gnu.org/licenses/gpl-3.0.html); its source is at that link. The video in the screenshots is *Big Buck Bunny* © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
