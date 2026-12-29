# Nexus

**Screenshots sorted automatically, by app.** Nexus is the native Rust rewrite of ReallyCrin's SnapVault for Windows. Keep monitoring on, take a snip using your usual Windows shortcut, and Nexus automatically saves the PNG inside the matching application folder in Pictures/Nexus. No manual sorting or digging through one giant folder.

![Nexus on Windows showing a selected capture, a preview, and the capture library with monitoring off.](docs/Nexus-Preview.png)

*Running Windows app with synthetic sample captures. Your library starts empty.*

## Use Nexus in the background

The main window is a compact capture panel (408 x 540 at the default logical scale). Use **Library** when you want to expand a larger collection and search it.

The installer registers Nexus to launch quietly when your Windows account signs in. It runs under your account, not as a Windows service. Starting the app at sign-in doesn't grant permission to collect clipboard images. The first launch starts paused. You can choose to start monitoring now, or separately opt in to monitoring on future background sign-ins; that second choice is off by default.

The Windows notification-area icon controls the background app:

- **Show:** open the compact window again.
- **Pause / Resume:** stop or resume monitoring. If consent is needed, use the panel to start monitoring.
- **Quit:** close Nexus and stop background activity completely. **Quit Nexus** in Settings does the same thing.
- **Hide / Close window:** hide Nexus while leaving monitoring in its current state, provided the tray icon is available. Otherwise, closing exits the app.

Under **Settings**, clear **Launch at Windows sign-in** to disable background startup. **Resume capture at sign-in** is a separate opt-in, available after monitoring has been enabled with consent. Clear this to turn automatic capture at sign-in off. Turning off Launch at Windows sign-in also clears the automatic-capture opt-in. If you change the approved capture sources, review and enable the automatic-capture option again if you still want it. If you run the portable build, you can use the same Launch at Windows sign-in setting to opt in to startup.

## Try it in 30 seconds

1. Open Nexus from Start or the notification area. Capture starts paused on a normal cold launch. Select **Start monitoring**, read what will be saved, and confirm.
2. Switch to another app, press **Win + Shift + S**, and snip something harmless. Snipping Tool must copy the result to your clipboard.
3. Return to Nexus and select your capture. Choose **Open** to use the Windows image handler, **Folder** to see its files, or **Rename** to give it a name worth searching for.
4. Choose **Pause monitoring** when you're done. Your PNGs are ordinary files; you can open them without Nexus.

### Where your screenshots go

The library lives in **Pictures/Nexus**, with folders such as:

    Pictures/Nexus/
      Paint/
      Chrome/
      Unknown app/

Nexus identifies the last external foreground application before the snip, using its executable name or a friendly name for known apps. Nexus itself and Windows snipping overlays aren't capture destinations. Document and window titles aren't collected. If the app can't be identified reliably, the capture goes into an Unknown app group. This is best-effort attribution, not recognition of what's in the image.

**Finding a capture:** open the expanded Library or press **Ctrl + F** to search filenames or app names. With the search field unfocused, use **Up/Down** to move through captures and **F2** to rename one. In the rename dialog, **Enter** saves and **Esc** cancels.

## Install or run

[Download Nexus for Windows from GitHub Releases](https://github.com/ReallyCrin/SnapVault/releases/latest).

- **Install:** Double-click `Nexus-1.0.1-x64.msi`, finish the installer, then open **Start > Nexus**. This is a per-user installation, not a service. The installation enables background launch at Windows sign-in; automatic capture is off unless you explicitly opt in via Nexus settings.
- **Try without installing:** Extract `Nexus-1.0.1-portable-x64.zip` and open `Nexus.exe`. Keep the license files with it if you share it. You don't need a development toolchain or a terminal to use either build.
- **Uninstall:** Open **Settings > Apps > Installed apps**, find Nexus, and choose **Uninstall**. Uninstall removes the installed background-launch and capture-at-sign-in settings, but preserves your screenshot files. Use File Explorer to manage the library separately.

Use the maintainer's distribution and compare downloads against its `SHA256SUMS.txt`. A checksum detects a changed copy; it is not a publisher signature. A checkout of the source does not include the installer.

To run the Rust desktop app from source, open PowerShell at the root of this checkout on Windows with the stable Rust MSVC toolchain and the Visual Studio C++ build tools installed:

```powershell
cargo run --locked --release
```

## What gets saved?

While capture is on, Nexus watches for **images** arriving on the clipboard. Copying an image in an app can save it too; it isn't limited to snips. Existing screenshot files are not imported. If you enable the optional screenshot-folder source when starting monitoring, Nexus also copies new PNG files saved to Pictures/Screenshots. It leaves the originals in place and skips files that already existed when monitoring started. Later file imports may not have enough information to identify their original app; those are labeled as unknown rather than relying on a document title. Copied text isn't saved. Nexus doesn't continuously record your screen or take over the Windows snipping shortcut.

Capture files stay in the library you use. Nexus doesn't upload them or require an account. Other software can still read your files: if your Pictures folder is backed up or shared, the library can be too. This is an organizer, not an encrypted store. Pause before copying anything sensitive. The library's local `.nexus-index` stores each capture's app name, filename, date and dimensions so it can be found again.

## Contribute

Have a snip that lands in the wrong folder, a rough keyboard interaction, or an idea for a clearer first run? See [CONTRIBUTING.md](CONTRIBUTING.md) for how to reproduce the behavior with harmless test images, make a change and propose it for review.

## License

[MIT](LICENSE), copyright 2025 Crin. Bundled fonts and dependencies retain their own licenses; see the [third-party notices](docs/THIRD-PARTY-NOTICES.txt).
