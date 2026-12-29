# Release verification

Nexus is a Windows screenshot library. Run these checks on the revision that will actually ship. A successful compilation is not a substitute for testing capture or running the packaged program.

## Automated checks

From the project root:

    cargo test --locked
    cargo test --locked --test release_contract
    cargo run --locked -- --self-test
    cargo run --locked -- --ui-smoke
    cargo run --locked -- --open-image-smoke
    cargo build --locked --release
    powershell -NoProfile -File .\packaging\test-tray.ps1


The release-contract integration suite uses generated PNGs, simulated clipboard sequence numbers, and new temporary directories. It does not inspect the system clipboard or capture the desktop. The suite covers startup and pause baselines, duplicate notifications, repeat intentional captures, safe app-based grouping, collision-resistant writes, malformed images, out-of-library records, and non-destructive rename behavior.

## Interactive Windows smoke test

Use a new Windows test user or disposable VM, with only synthetic images. Do not test with personal clipboard content or a real screenshot collection. For distribution, repeat on the extracted release executable in a clean Windows environment without Rust installed.

| Check | Expected result |
|---|---|
| Launch with a synthetic image already on the clipboard | Monitoring starts off. Existing images aren't imported on startup or when monitoring is first enabled. The status and destination are clear. |
| Enable capture, then copy a small test image from Paint | One local PNG appears, with dimensions and a usable preview. The folder/group names the application, not a private document title. |
| Take region snips in Paint and another application with Win+Shift+S | Exactly one image per snip appears automatically in distinct app-named folders under Pictures/Nexus. If the last external foreground app is reliably identified, it determines the executable/friendly app group. Nexus and Windows snip overlays are not destinations. A canceled snip creates no capture. |
| Take a snip when no reliable external foreground app is identifiable | Capture still saves under Unknown app; it is never labeled using a document or private window title. |
| Enable the optional Windows screenshot-folder import | Only new, complete top-level PNGs are copied. Files present before enabling or made while paused are skipped. Originals stay where Windows saved them; no recursion or importing the Nexus library itself. If a later file import cannot resolve the original application, it appears in the unknown-app group. |
| Copy a second image, then text or a file list | Only the image produces a capture. Text and file paths never become records. |
| Copy the same picture twice on purpose | One capture per new clipboard event, not one per timer tick; separate intentional copies are preserved. |
| Pause, copy a test image, then resume | No old/paused image appears. A new copy made *after* resume is captured. |
| Rename a capture; try the name of another capture | Valid rename keeps file bytes intact. A collision doesn't overwrite either image. Path separators, reserved device names, and blank names fail safely. |
| Open image and containing folder | Correct entries open in the default Windows handlers. No separate shell command accepts or executes the filename. |
| Restart, inspect library and settings, quit | Captures remain accessible. Closing the window hides to the tray, if available; **Quit Nexus** stops capture and exits. No system Pictures/Screenshots files are moved or deleted. |
| Tray lifecycle and repeat launch | With the synthetic `--tray-demo` fixture, Close hides, Show restores, and Quit exits. Standard launch opens the existing window instead of creating a second capture worker. |
| Windows startup and capture consent | Installed launch-at-sign-in is enabled by default. Background monitoring starts only if separately authorized; invalid or absent consent is paused. Uninstall removes startup and consent values, preserving the capture library. |
| Look at a narrow window, then high-DPI Windows | Text and primary actions remain visible and usable. Scroll if needed; resize doesn't drop current selection. |
| With keyboard only, select, rename and cancel | Visible focus, logical tab order, Enter confirms intended action, Escape cancels. Test Narrator and Windows high-contrast separately before claiming support. |
| Check the release archive and application identity | Archive has the expected executable and license. Window title/icon, readme and visible controls say Nexus. If the release isn't Authenticode-signed, don't disable Windows security protections to run it. |

Record Windows version, binary hash, start/finish state, failures, and which checks were automated versus observed. Never include personal screen contents, titles, paths, or clipboard values in public bug reports.
