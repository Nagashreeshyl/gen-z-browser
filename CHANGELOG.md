# Changelog

Every version is on the [Releases page](https://github.com/Nagashreeshyl/gen-z-browser/releases), each with its own `Gen-Z.dmg`.

## v1.4.0 (21 December 2026)

- **uBlock Origin Lite is built in.** It replaces Gen Z's own ad blocker and YouTube ad skipper. YouTube videos start with no ad and no "Skipping ad" cover, sponsored cards are hidden, and sites get uBlock's full filter lists. It updates itself from uBlock's GitHub once a week.
- **Extensions.** ⌘K → Extensions lists them: Return opens one's settings (uBlock's dashboard), and "Add extension…" adds a Safari web extension (.zip). Needs macOS 15.4 or later; older Macs run Gen Z without extensions.
- Settings → Privacy → Block ads turns uBlock Origin Lite on or off.
- Gen Z now hands memory it has freed back to macOS once a minute.

## v1.3.1 (9 December 2026)

- **Import passwords** from Safari or Apple's Passwords app (File → Export All Passwords, or Safari's File → Export → Browsing Data with Passwords ticked) and from Google Password Manager (passwords.google.com → Settings → Export passwords). Settings → Passwords → Import passwords. Delete the exported file afterwards: it isn't encrypted.
- **Bookmark import from Chrome, Edge and Brave works again.** macOS protects other browsers' folders, so Gen Z now opens their bookmarks file in an Open window, already selected: click Open.
- Browsers that are no longer installed don't show an import button.

## v1.3.0 (9 December 2026)

- **Make your own spaces.** ⌘⇧S, type a new name and pick "Create space". Each new space gets its own tabs, its own logins and its own colour. ⌘⌫ twice deletes one.
- **Space name in the corner.** The bottom-right shows the space you're in, in its colour. Click it to switch.
- **Video calls.** Google Meet and other calls can use your camera and microphone. macOS asks once for Gen Z, then Gen Z asks once per site.
- **Far fewer Keychain prompts.** Saved passwords now live in one encrypted file whose key is in the Keychain, so an update asks once instead of once per password. Gen Z also hands WebKit its encryption key, which stops the repeating "Gen Z WebCrypto Master Key" prompt on WhatsApp Web. Older saved passwords move over the first time you use them.
- **Better sign-in (⌘⇧L).** Handles sites that ask for your email, then the password on the next screen (Google, Microsoft and others).
- **Memory popup:** Return now puts the selected tab to sleep; ⌘Return opens it.
- **YouTube:** no more empty black box on the home page where an ad was hidden, and the ad cover now says the video starts in a few seconds.
- Fixed: Esc or a click outside now always closes the bar, even when a page like Meet took the keyboard focus.

## v1.2.0 (9 December 2026)

- **Memory popup (⌘⇧M).** Every tab and terminal in every space with its memory, heaviest first. Return puts one to sleep, ⌘Return opens it, ⌘⌫ closes it, and the first row puts every background tab to sleep at once.
- **Auto-sleep.** A background tab you haven't looked at for 10 minutes goes to sleep and gives its memory back; it reloads when you open it. Tabs playing video, tabs with unsent form text, pinned tabs and terminals running a program stay awake. Change the time in Settings → General.
- **Heavy-tab warning.** A short message when a background tab passes 500 MB (or the limit you pick in Settings).
- **Link hints (⌘;).** Every link and button on screen gets letters; type them to click. Shift opens a link in a new tab, and ⌘⌥; copies a link instead.
- **Copy page address (⌘⇧C)** and **reopen closed tab (⌘⇧T)**.
- **Pinned tabs (⌘⌥P).** First in the switcher and never put to sleep, in each space.
- **Space colours.** Work shows a thin blue line at the top and Dev a green one, so you always know where you are.
- Fixed: a tab that went to sleep or changed space before its page finished loading lost its address.
- Fixed: a rare crash when a page closed while loading.

## v1.1.0 (9 December 2026)

- **Spaces.** Personal, Work and Dev, each with its own tabs and its own logins, so two accounts of one site can be signed in at once. Ctrl+1, Ctrl+2 and Ctrl+3 switch spaces, ⌘⇧S opens a space picker, and `/s work` in the command bar works too. When you leave a space, its pages close and give their memory back; the tab you were on reloads when you return.
- **Terminal tabs.** Ctrl+` (or `/t`) opens your shell in a tab, next to your web pages. In the Dev space it starts in ~/projects. A terminal keeps running when you switch to another tab or space, and ⌘W ends it.
- "Clear website data" in Settings now clears every space.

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
