# Gen Z Browser: working rules

The full spec is in SPEC.md. Read it before any work. Progress so far is in PROGRESS.md.

The user is still learning Rust and learns by understanding, not by copying code.

1. Run every terminal command yourself: installs (rustup, cargo, brew), builds, tests, clippy, git. Don't ask the user to run anything you can run.
2. Test the app yourself before calling a milestone done:
   - Launch it in the background, wait for it to load, then take a screenshot with `screencapture -x /tmp/genz-test.png` and look at the image to check the result.
   - Simulate keys and typing with `osascript` (System Events keystroke). If macOS blocks this, tell the user once exactly which app needs Accessibility permission in System Settings, then continue.
   - Always quit the app after testing (`pkill` it) so the screen comes back.
   - Write small automated tests (`cargo test`) for logic that doesn't need the screen, such as config parsing, URL vs search detection, slash commands and MRU tab order.
3. When a milestone builds cleanly, passes clippy with no warnings, passes all tests and passes your own screenshot checks, commit it to git and go straight on to the next milestone in SPEC.md. Don't wait for the user.
4. Keep PROGRESS.md. After each milestone, add: what you built, what you tested and how, anything you couldn't test yourself, and any change from SPEC.md and why.
5. Only stop and ask the user when:
   - you need a password, a permission or a decision only they can make;
   - something in SPEC.md can't be done as written;
   - a test fails 3 times in a row and you can't find the cause.
6. Keep explaining as you go: in code comments, explain every new crate, macOS/WebKit API and `unsafe` block in plain words, so the user can learn from the code later.
7. Low memory stays the top goal. Note the memory cost of every new dependency or background task in PROGRESS.md.
