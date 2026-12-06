<img src="assets/app.png" width="60" height="60" alt="">

# Meme Soundboard

Play clips through your microphone in games and voice chat. Meme Soundboard is written in Rust for Windows 11 and Linux. It keeps your library on your computer and lets you preview clips through headphones.

**[Windows 11 x64](https://github.com/a-nahvi/meme-soundboard/releases/latest/download/MemeSoundboard-Setup-x64.exe)** · **[Linux x86-64](https://github.com/a-nahvi/meme-soundboard/releases/latest/download/meme-soundboard-linux-x64.tar.gz)** · [Release notes](https://github.com/a-nahvi/meme-soundboard/releases) · [Report a bug](https://github.com/a-nahvi/meme-soundboard/issues/new/choose)

[![Windows checks](https://github.com/a-nahvi/meme-soundboard/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/a-nahvi/meme-soundboard/actions/workflows/windows.yml) [![Linux checks](https://github.com/a-nahvi/meme-soundboard/actions/workflows/linux.yml/badge.svg?branch=main)](https://github.com/a-nahvi/meme-soundboard/actions/workflows/linux.yml)

## Install

### Windows

Run the Windows installer. The default location is `%LOCALAPPDATA%\Programs\Meme Soundboard`.

### Linux

The x86-64 package targets Ubuntu 22.04 and compatible newer desktop distributions with glibc 2.35 or later. It runs on X11 and Wayland. Close to tray uses the desktop's StatusNotifierItem support. Background shortcuts on Wayland use the desktop's XDG Global Shortcuts portal. [Portal documentation](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)

Extract the archive into a writable folder and run `./meme-soundboard` for portable use. To add the app to the desktop launcher for your account, run `./install.sh` from the extracted folder. The script installs it under `${XDG_DATA_HOME:-$HOME/.local/share}/meme-soundboard`.

For Wayland shortcuts, run `./install.sh` to register the desktop entry, then approve your shortcuts in the desktop dialog. **Settings → Shortcuts** shows the number of shortcuts your desktop registered. On Wayland sessions without a working Global Shortcuts portal, saved shortcuts work while the Soundboard window has focus.

A graphical desktop normally provides EGL or GLX, Mesa or a GPU driver, ALSA, and a D-Bus session. Install `curl` for updates, `xdg-utils` to open folders, and the XDG Desktop Portal and a desktop backend for file selection. Install `pactl` (`pulseaudio-utils` on Ubuntu) and run PipeWire with its PulseAudio compatibility service or PulseAudio for the virtual microphone.

## Quick start

Open **Library** and select **Import audio**, or use the folder button and drop your clips there. Select **Play** for the current route or the headphones icon for local preview. To send every clip directly to speakers or headphones, enable **Local playback only** in **Audio devices**.

### Send clips to voice chat

1. On Windows, select **Install Soundboard Microphone** during setup or use an existing virtual audio device such as VB-CABLE. The optional setup installs the original Virtual Audio Cable Lite package for personal, noncommercial use. On Linux, select **Set up Soundboard Microphone** in **Audio devices**. [Virtual Audio Cable](https://vac.muzychenko.net/en/download.htm) · [PipeWire virtual source](https://pipewire.pages.freedesktop.org/pipewire/page_pulse_module_remap_source.html)
2. In **Audio devices**, select your physical microphone and headphones, turn off **Local playback only**, and choose the virtual cable as **Voice output**. Refresh the device list if you just installed it.
3. In the game or chat app, choose the corresponding recording device. With VAC Lite it is typically **Line 1 (Virtual Audio Cable)**. On Linux it appears as **Soundboard Microphone**.
4. Use **Send test to chat** and the destination app’s microphone test to confirm the route.

For destinations using voice activity, clips can play while you talk. For destinations using Push-to-Talk, hold their talk key while the clip plays.

## Library and controls

- Import MP3, WAV, Ogg Vorbis, FLAC, and M4A/AAC files up to 24 MiB and two minutes each. The library detects files added to the clips folder.
- Assign global shortcuts to individual clips. Set a separate Stop shortcut in **Shortcuts**. The default is `Ctrl+Alt+0`.
- Seek from the progress bar. Use **Trim** to preview and save a range, then use **Revert** to restore full playback. The original audio stays in the library.
- Use **Mix** to set separate clip and microphone levels and configure the optional microphone gate.
- Keep Soundboard in the tray for shortcuts while you play. **Appearance** controls Close to tray and the System, Light, and Dark themes.
- Choose **Language** in **Appearance** to switch between English (left to right) and Persian (right to left). The change applies immediately and is saved in your settings.

## Updates and saved data

The app checks for updates at launch and every 24 hours while running. **Updates** lets you turn automatic checks off, check now, or review the available version. Each platform uses its own manifest from the latest public GitHub Release and downloads the package pinned to the advertised version. The app verifies the file size and SHA-256 before applying the update. [GitHub release downloads](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)

Windows Setup closes the running copy from the selected folder and updates it in place. On Linux, the app replaces the executable and uses it after you quit and reopen Soundboard. The `data` folder beside the executable holds clips, saved trims, favorites, shortcuts, settings, and diagnostics.

## Build on Windows

Install the stable Rust MSVC toolchain, Visual Studio Build Tools with **Desktop development with C++**, and the Windows SDK.

```powershell
cargo run --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

To build the installer with Inno Setup, run the following command. It creates `MemeSoundboard-Setup-x64.exe` and `meme-soundboard-update.json` in `dist`.

```powershell
.\build-installer.ps1 -Iscc "C:\path\to\ISCC.exe"
```

## Build on Linux

Install stable Rust, a C compiler, `pkg-config`, ALSA development headers, and Python 3 for packaging. On Ubuntu, the native build dependencies are `build-essential pkg-config libasound2-dev libxkbcommon-dev`.

```bash
cargo run --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bash build-linux.sh
```

The packaging command writes `meme-soundboard-linux-x64.tar.gz` and `meme-soundboard-linux-update.json` in `dist`.

Builds use the public Releases of their GitHub `origin` as their update source. Source archives default to this project’s repository. Set `MEME_SOUNDBOARD_GITHUB_REPOSITORY` to an `owner/repository` pair to override it.

<details>
<summary>Build with Iconly</summary>

The official Windows and Linux packages embed the same static Iconly artwork. With a licensed Iconly Local library and Python with Pillow, generate the atlas and index in the local `assets/iconly` directory.

```powershell
python .\tools\prepare-iconly-atlas.py "C:\path\to\iconly-local\library"
cargo run --locked --features local-iconly
.\build-installer.ps1 -WithIconly -Iscc "C:\path\to\ISCC.exe"
```

```bash
python3 tools/prepare-iconly-atlas.py /path/to/iconly-local/library
bash build-linux.sh --with-iconly
```

</details>

## Publish a release

GitHub Releases is the sole publication channel for new versions.

1. Set the version in `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, and `installer.iss`. Build the Windows installer with `-WithIconly` and the Linux package with `--with-iconly`. Test launch, audio, and in-place updates on both platforms.
2. Push the release commit to `main`. Keep the licensed Iconly source local and the generated atlas in the ignored `assets/iconly/` directory.
3. Create a draft GitHub Release for that commit using a `v`-prefixed tag. Attach the Windows installer and Linux archive with their respective update manifests. Publish the stable release as latest once the four assets are ready.
4. Verify that earlier releases find the version in **Updates**. Check the size and SHA-256 of both public downloads against the manifests.

## Support and license

For audio or shortcut issues, include the app and OS versions, playback mode, reproduction steps, and relevant lines from `soundboard.log` in the `data` folder. On Linux, include the desktop session type and audio server. [Report an issue](https://github.com/a-nahvi/meme-soundboard/issues/new/choose)

The project source code is licensed under [MIT](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for the bundled driver and icon licenses.
