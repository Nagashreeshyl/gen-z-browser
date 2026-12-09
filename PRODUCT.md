# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

Note: the closest schema value. The app is native macOS (Rust + AppKit + WKWebView). Its own chrome (command bar, switcher, popups) is AppKit; the home page is local HTML rendered in WebKit. Follow macOS conventions (Cmd shortcuts, Reduce Motion, system blur materials).

## Stack

Existing codebase: Rust with `objc2` bindings to AppKit and WebKit; no web framework. The home page is one self-contained HTML/CSS/JS string compiled into the binary.

## Users

One person, the developer who owns it (Naga), on their own Mac. They browse all day for work (company tools), development (GitHub, localhost, docs) and personal use (YouTube, social). They are keyboard-first, often switching to other apps such as Claude and Antigravity, and they care about memory use.

## Product Purpose

A personal, always-full-screen, keyboard-first macOS browser that uses as little memory as possible. Nothing is on screen but content; tabs, settings and stats appear only as popups on demand. It succeeds when it replaces Chrome/Brave day to day: every site that works in Safari works here, it stays light, and it feels calm and premium to look at.

## Positioning

A browser with no browser chrome at all: a floating command bar instead of tabs and an address bar, keyboard for everything, and suspension of whatever isn't in front. The home page is a living wallpaper (a looping video the owner chose) instead of a grid of shortcuts.

## Operating Context

- Full-screen on a 2560×1600 Retina MacBook display (1280×800 points); the Dock and menu bar must stay reachable by moving the pointer to the screen edge.
- Constant switching between this browser and other apps (Cmd+Tab, Dock).
- The home page appears at launch and behind the command bar on every new tab (Cmd+T).
- Home page shows nothing but the chosen video. The owner sets it by pasting a link: a YouTube link, a direct video file (.mp4/.webm/.mov), or a wallpaper page such as moewalls.com (the browser extracts the page's video).
- Zoom (Cmd+= / Cmd+- / Cmd+0) is remembered per website across restarts.

## Capabilities and Constraints

- See SPEC.md for the full feature plan and milestone order. Milestones 1–4 are done.
- Memory is the top priority. Heavy things (web views, the home video) exist only while on screen.
- Sites must see a Safari user agent so they serve the same page Safari gets.
- The home page's message channel to the app is only available on the home page, never to websites.

## Brand Commitments

- Name: Gen Z Browser.
- Binding visual constraints from the owner: Apple-style, neat glassmorphism; strictly black, white and grey (the spec allows one small accent per space later, never large areas); squircle corners; motion under 150 ms and off with Reduce Motion.

## Evidence on Hand

- No logo or other brand assets exist. Don't invent any.

## Product Principles

1. Content first: the browser's own UI appears only when called and gets out of the way immediately.
2. Light by default: nothing heavy exists unless it is on screen.
3. Keyboard first, mouse optional; never trap the user. Other apps, the Dock and the menu bar are always one move away.
4. Native feel: behave like a well-made Mac app, not a web page in a window.

## Accessibility & Inclusion

Respect macOS Reduce Motion (the home video pauses to a still frame; popups don't animate) and Increase Contrast; text in popups must stay legible over any page behind the glass.
