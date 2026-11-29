# Pioneer Retro

Two independent local music players inspired by early-2000s car receivers. The original RETRO R-06 faceplate uses a graphite housing, electric-blue LCD, illuminated buttons and a rotary volume control. This is an independent project and is not affiliated with Pioneer.

## Downloads and installation

- [Windows x64 installer](https://github.com/BallisticOK/PioneerRetro/releases/latest): run the installer and launch from the Start menu. No Rust installation is needed.
- [Windows x64 portable executable](https://github.com/BallisticOK/PioneerRetro/releases/latest): run directly.
- [Web static build](https://github.com/BallisticOK/PioneerRetro/releases/latest): extract and serve from a static HTTP server. See the [web guide](web/README.md).

## Screenshots

![Web equalizer and playing track](tests/screenshots/web-desktop.png)

![Native Windows receiver](tests/screenshots/native-desktop.png)

[Mobile web screenshot](tests/screenshots/web-mobile.png)

## Features

Both editions import local music, browse tracks, artists, albums and genres, manage playlists and queue, track favorites and recent listening, search and sort, play/pause/stop/seek, adjust volume and mute, shuffle and repeat, show artwork and metadata, provide ten-band EQ and additional audio effects, customize illumination and enter standby. The LCD includes clock, track info, source and live audio visualization. The web imports browser-selected files and the native edition indexes local folders.

## Architecture and source

- `web/`: vanilla HTML/CSS/JavaScript, Web Audio, IndexedDB, bundled browser-compatible music-metadata. [Web documentation](web/README.md).
- `desktop/`: native Rust egui/eframe custom-painted receiver, rodio/CPAL and Symphonia decoding, lofty metadata, bundled SQLite, rfd dialogs. [Desktop documentation](desktop/README.md).
- `shared/`: [design specification](shared/design-specification.md).
- `references/`: [hardware research](references/README.md) and [visual specification](references/visual-specification.md). Research photographs are excluded from the distributions.
- `tests/`: synthetic audio fixtures, smoke tests, screenshots and [test report](tests/README.md).
- `dist/`: local packaged release artifacts (excluded from Git; published as release assets).

## Verification and limitations

Version 0.1.0 was built and tested on Windows. Edge played MP3, WAV, FLAC, AAC, OGG and M4A fixtures. Rust decoded and sought within all six formats; actual Windows audio output was verified with WAV. Native window launch, response and graceful close were verified. The installer passed silent install/uninstall and binary hash comparison. See the edition guides and test report for coverage and remaining gaps. Browser codec support varies. Neither edition controls physical rear speakers independently on a stereo output. Windows media keys, exhaustive device switching and complete native interaction coverage remain unverified or unimplemented. The Windows binary and installer are unsigned.

## Version 0.2.0 ? radio and Bluetooth

The tuner imports 60,999 station entries from the Blume catalog across 242 country codes. Select Tuner and allow location to see stations assigned to your detected country. The country lookup runs locally. Without a known country, tuning is disabled. Country metadata is a client-side filter and does not establish broadcast rights; providers enforce their own restrictions.

The Windows Bluetooth receiver uses the system A2DP sink. Pair a phone through Windows Bluetooth settings, open Bluetooth in RETRO, scan paired devices and connect. Requires compatible Bluetooth hardware and Windows 10 version 2004 or later, or Windows 11. Local files, internet radio and the Bluetooth app audio relay use the same EQ and spectrum analyser. Windows direct Bluetooth playback bypasses the app DSP. Phone volume is controlled by the phone and Windows. Physical phone pairing and external station availability have not been verified.

The ten-band equalizer has redesigned faders and signed gain labels. Browser location needs HTTPS or localhost; some HTTP streams may be blocked on HTTPS sites, and codec compatibility varies.

Version 0.2.1 adds the Windows Bluetooth app audio relay for Discord application sharing, with selectable output and local EQ. The web edition remains at 0.2.0. See the desktop guide for setup and monitoring limitations.

Version 0.2.2 routes internet radio through the shared DSP and provides scrollable, native ten-band EQ controls with source status.

Version 0.2.3 opens as a compact borderless desktop receiver. Drag the top trim to reposition it, use PIN to keep it above other windows, and open the library or settings from the hardware-style keys. ESC / BACK collapses the drawer while playback continues.

Version 0.2.4 adds a six-mode LCD visualizer (spectrum, scope, VU, dolphins, tunnel, mixed) with low/mid/high meters and independent RGB zones. Open RGB to customize LCD foreground/background, visualizer, buttons, left/right LEDs, intensity and effects. VIS / BAND cycles the display.

Version 0.2.6 enlarges the CD slot and renders the reflective virtual disc in a foreground layer during insertion and ejection. Click the CD slot or press D to open the disc library.

Version 0.2.7 adds a machined-metal cabinet, extruded controls and perspective-projected optical disc geometry with reflective data tracks.

Version 0.2.8 defaults to a 640 x 245 transparent receiver. Drag the lower-right grip to scale the widget. CD loading and ejection feature timed mechanical sounds, configurable under System.

Version 0.2.9 automatically detects the country through Windows location services. TUNE -/+ steps through local stations. Save favourites in Tuner and assign global Ctrl/Alt shortcuts under Radio Presets; Windows-reserved or conflicting combinations are flagged. Location permission is required to tune saved stations.

Version 0.2.10 uses a native rounded Windows window region to eliminate the black backing around the receiver at compact and resized dimensions, including when the settings drawer is open.

Version 0.2.11 automatically checks saved folder discs at startup and every 15 seconds while running. Added and removed files update disc membership and the loaded disc queue; inaccessible folders retain their last complete track list. Manual playlists remain editable independently.

Version 0.2.12 adds a three-second power-on LCD and LED sequence and a 1.3-second standby animation. Press PWR / OFF or P to toggle power.

## Version 0.2.13 - Software Update Center

Open System > Software update center or Updates in the drawer. The receiver automatically checks the stable channel at startup and every six hours, displays release notes and package progress, and validates size and SHA-256 against GitHub release metadata. Download while listening, then choose Install & Restart. Portable builds replace their own executable with rollback if replacement or launch fails; installed editions use the Inno Setup package. Music library and preferences remain in local app data. Releases are unsigned; GitHub transport and release digests provide integrity checking, not independent publisher code signing.

## Publishing a new release

Push a new desktop version to main after incrementing the version in desktop/Cargo.toml and refreshing Cargo.lock with cargo check. The Windows GitHub Actions workflow tests, builds and publishes the matching portable executable, setup installer, web ZIP and SHA256SUMS. A push with an already published version still produces build artifacts. Published releases are immutable by convention. The web ZIP uses the desktop release version in its filename so all three packages remain grouped.

Run powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 to build locally. The original older binary distributions can be imported using scripts/publish-archive.ps1 after authenticating GitHub CLI as BallisticOK. Old releases are marked archival, and 0.2.8 only has a portable executable in the local archive. Historical source snapshots were unavailable.
For the initial GitHub publication, run scripts/publish-github.ps1 after GitHub CLI login. It validates the account, creates the public repository if needed, pushes main and archives existing builds. Hardware audio playback tests are run locally and skipped on headless CI runners.

## Version 0.2.14 - Retro Showroom Update

- Open System to configure the power-on welcome message, start a silent animated showroom preview, or enable automatic showroom after 15–300 seconds of inactivity. Playback or receiver input dismisses the preview.
- Select Wireframe under Visualisation for an animated frequency-reactive perspective mesh. Showroom cycles the LCD effects using synthetic preview data and synchronised RGB sweeps, without playing a track.
- The Windows receiver displays an upgrade introduction with the running version, actual audio-output initialization result, and loaded library count. When upgrading a legacy profile that did not store its last version, the previous version is shown as unknown. Subsequent updater restarts pass the exact source version. Startup sound respects the mechanical sound setting and volume.
- The web edition includes welcome text, idle showroom, and wireframe visualization for local audio. Native update installation and output-device diagnostics are Windows-only.

### Version 0.2.15 - Optical Disc Studio

The Windows disc library generates a local, deterministic printed label from playlist metadata, track count, runtime, artist, genre, year and available embedded album artwork. Compilations blend up to six distinct covers and missing artwork uses a procedural design. The playlist drawer previews the same label before insertion. The 3D insertion and ejection motion now includes perspective-correct printed graphics, a reflective hub and rim, a visible spindle hole, lacquer highlights, and synchronized mechanical audio.
