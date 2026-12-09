# Changelog

Every version is on the [Releases page](https://github.com/Nagashreeshyl/gen-z-browser/releases), each with its own `Gen-Z.dmg`.

## v1.0.1 (9 December 2026)

- Safari bookmarks import: Safari's export (File → Export → Browsing Data) is a .zip, and Gen Z now reads the bookmarks straight from it.
- Choosing Safari in the import list opens the file picker for that export when macOS keeps Safari's own file private.
- YouTube ads: the moment an ad starts, the player is covered with your video's thumbnail and "Skipping ad" while the ad is skipped, so the ad no longer flashes and the black loading screen is hidden.

## v1.0.0 (9 December 2026)

The first release.

- Full-screen, keyboard-first browsing on Apple's WebKit (the engine Safari uses). The menu bar stays visible.
- A home page that plays any video you paste: YouTube, a video file or a wallpaper page.
- Command bar (⌘T, ⌘L) with your tabs, bookmarks and history, plus Google suggestions. ⌘T again closes it.
- Slash commands such as `/yt`, `/gh` and `/ch`, and your own in `config.toml`.
- Tab switcher (⌘E), Ctrl+Tab between your last tabs, ⌘1 to ⌘9.
- Split screen: ⌥→ or ⌥← shows your open tabs on the empty side, so you can pick one or type an address.
- Command palette (⌘K) with every action and its shortcut.
- Bookmarks (⌘D, ⌘B), history (⌘Y), and bookmark import from Chrome, Brave, Edge, Arc, Vivaldi, Firefox, Safari or an HTML file.
- Private tabs (⌘⇧N) that lock with Touch ID when you leave them.
- Password manager: saves logins to your Mac's Keychain, and ⌘⇧L signs you in.
- Ad and tracker blocking, including YouTube video ads.
- Downloads (⌘⇧J), reader mode (⌘⇧R), picture in picture (⌘⇧P), and per-site zoom.
- A global key, ⌃⌥Space, that brings Gen Z up from any app.
- Sessions restore on launch, with tabs loading only when you open them.
- Settings (⌘,) with a guide, a shortcut editor, search engine, bookmarks, passwords and privacy.
- A welcome tour on first launch.
