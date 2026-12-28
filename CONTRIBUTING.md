# Contributing to Nexus

A good change makes an everyday screenshot easier to find, without making capture less predictable. You don't need to design a new feature to help.

## Pick something useful

- **App attribution:** Try a Windows app you actually use. Snip a synthetic shape, switch back, and check its group. If the group is wrong, note which app was focused when the snip began and when it reached the clipboard.
- **Keyboard and display:** Start paused, enable capture, find an image, rename it and return to the library without a mouse. Try a narrow window or enlarged display scale. Report the first control you could not reach or read.
- **Image handling:** Use a generated color swatch or a transparent PNG. Check that it saves, opens correctly and isn't duplicated by a single clipboard update. Add a focused regression test if you find an issue.
- **First-run guide:** Try the README from a fresh checkout. A correction to a broken step is more useful than a cosmetic rewrite.

These are places to look, not assertions that the app is broken. Check existing issues and pull requests before starting. For large design or architecture changes, discuss the problem first.

## A useful bug report

Tell us your Windows version, your Nexus version or source revision, and whether you ran the MSI, standalone executable or Rust source. Include the smallest set of steps that produces the problem, and what you expected instead. For a UI issue, include display scale and whether you used a keyboard, mouse or assistive technology.

Use **synthetic images**. Replace real window titles, file paths, names and account details before posting. Don't attach a real clipboard dump, screenshot collection or user database.

## Develop and test on Windows

1. Create a branch from the revision you're changing. Use the [source setup](README.md#install-or-run) in your checkout.
2. Make one focused change. Don't move or modify existing user screenshots to test the app; use a test account or an isolated library and purpose-made fixtures.
3. Run the test suite (see [the Windows test guide](docs/QA.md)). Then try the affected workflow through the actual app. Automation that uses a mocked clipboard doesn't establish that Windows snips work.
4. Explain what you changed, why, which checks you ran and any remaining limits. For UI changes, include before/after images **of only the app window**, using made-up sample captures.
5. Open the pull request against the project. Small, independently useful changes are easiest to review. Please don't split a change into trivial PRs for credit.

## Design and privacy boundaries

- Let people see when capture is on, and make it easy to pause. Don't import a clipboard item that was already present before capture started.
- Save only images the user intended Nexus to collect. Keep the scope clear if a proposal changes what is monitored. Don't add telemetry, an account, network uploads or auto-start behavior as a side effect of another feature.
- Use a plain-text label as well as color for state. Keep the main actions reachable by keyboard, and preserve focus after opening and closing a dialog.
- Keep capture files out of install directories, source control, logs and test results. Never overwrite a different capture when renaming.
- Use assets and code you can redistribute. Preserve the existing [MIT license](LICENSE) and any third-party notices.
