# Nexus

**Find a screenshot by the app you took it in.** Nexus is the native Rust rewrite of ReallyCrin's SnapVault for Windows. Use the Windows snipping shortcut you already know; Nexus saves the image as a PNG in an app-named folder. No more opening a dozen thumbnails to find the right one.

![Nexus on Windows showing a selected capture, a preview, and the capture library with monitoring off.](docs/Nexus-Preview.png)

*Running Windows app with synthetic sample captures. Your library starts empty.*

## Try it in 30 seconds

1. Open Nexus. It starts paused. Select **Start monitoring**, read what will be saved, and confirm.
2. Switch to another app, press **Win + Shift + S**, and snip something harmless. Snipping Tool must copy the result to your clipboard.
3. Return to Nexus and select your capture. Choose **Open image**, **Open folder**, or **Rename** to give it a name worth searching for.
4. Choose **Pause monitoring** when you're done. Your PNGs are ordinary files; you can open them without Nexus.

By default the library lives in **Pictures/Nexus**. Images are grouped by application, not by a document's title. If the foreground app changes during a capture, the label may be approximate.

**Finding a capture:** press **Ctrl + F** to search filenames or app names. With the search field unfocused, use **Up/Down** to move through captures and **F2** to rename one. In the rename dialog, **Enter** saves and **Esc** cancels.

## Install or run

- **Install:** Double-click `Nexus-1.0.0-x64.msi`, finish the installer, then open **Start > Nexus**. This is a per-user installation, not a service.
- **Try without installing:** Extract `Nexus-1.0.0-portable-x64.zip` and open `Nexus.exe`. Keep the license files with it if you share it. You don't need a development toolchain or a terminal to use either build.
- **Uninstall:** Open **Settings > Apps > Installed apps**, find Nexus, and choose **Uninstall**. Use File Explorer to manage your screenshot library separately.

Use the maintainer's distribution and compare downloads against its `SHA256SUMS.txt`. A checksum detects a changed copy; it is not a publisher signature. A checkout of the source does not include the installer.

To run the Rust desktop app from source, open PowerShell at the root of this checkout on Windows with the stable Rust MSVC toolchain and the Visual Studio C++ build tools installed:

```powershell
cargo run --locked --release
```

## What gets saved?

While capture is on, Nexus watches for **images** arriving on the clipboard. Copying an image in an app can save it too; it isn't limited to snips. Existing screenshot files and file-only captures aren't imported. Copied text isn't saved. Nexus doesn't continuously record your screen or take over the Windows snipping shortcut.

Capture files stay in the library you use. Nexus doesn't upload them or require an account. Other software can still read your files: if your Pictures folder is backed up or shared, the library can be too. This is an organizer, not an encrypted store. Pause before copying anything sensitive. The library's local .nexus-index stores each capture's app name, filename, date and dimensions so it can be found again.

## Contribute

Have a snip that lands in the wrong folder, a rough keyboard interaction, or an idea for a clearer first run? See [CONTRIBUTING.md](CONTRIBUTING.md) for how to reproduce the behavior with harmless test images, make a change and propose it for review.

## License

[MIT](LICENSE), copyright 2025 Crin. Bundled fonts and dependencies retain their own licenses; see the [third-party notices](docs/THIRD-PARTY-NOTICES.txt).
