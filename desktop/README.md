# Pioneer Retro Desktop

Independent native Windows x64 music player. The GUI is custom-painted egui/eframe with a native OpenGL renderer. Rust handles all UI, audio and persistence. No embedded browser or web frontend is used.

## Install or build

Use `../dist/PioneerRetro-Setup-0.2.8-x64.exe` or the portable executable. Installation is per-user and optionally creates a desktop shortcut. No Rust toolchain is needed to run. Internet radio requires network access. Windows requires a functioning audio endpoint and graphics driver supporting the native OpenGL renderer. The installer is unsigned.

To build from source, install Rust stable MSVC, Visual Studio C++ Build Tools and Windows SDK. Run from the desktop directory in an x64 Developer Command Prompt:

```cmd
cargo build --release
cargo test --release -- --nocapture
```

On a machine using the standard VS 2022 Build Tools path, `build-local.cmd build --release` also configures the developer environment. The executable is `target/release/pioneer-retro.exe`. Build the installer with Inno Setup 6 using `installer/PioneerRetro.iss` (the release binary must exist). It writes to `../dist/`.

## Architecture

- `src/main.rs`: startup, icon, native window.
- `src/app.rs`: controls, library views, playback orchestration and settings.
- `src/stereo.rs`: custom receiver buttons, dial and recessed LCD drawing.
- `src/audio.rs`: worker-based playback, rodio/CPAL default Windows audio output, format decoders, per-channel DSP, spectrum/waveform/VU analysis and seeking.
- `src/library.rs`: background directory indexing, lofty metadata and embedded artwork extraction.
- `src/database.rs`: bundled SQLite track metadata, artwork and serialized preferences/playlists/queue.

Use + FILES or + FOLDER to import, RESCAN to refresh known folders, and the library/playlist views to select music. Audio files stay in their original locations. Settings and library are kept under the local application data directory, in `Retro Audio/Pioneer Retro` as resolved by the directories crate. `PIONEER_RETRO_DATA_DIR` optionally overrides this location for testing or a separate profile. Missing paths can fail playback; rescan/import the new location as needed. Uninstall does not intentionally remove the user's library data.

## Audio and limitations

WAV, MP3, FLAC, OGG Vorbis, AAC and AAC-in-M4A decoding and seeking passed fixture tests. A WAV file played through the actual Windows output. Other codec profiles, unusual metadata and all hardware combinations have not been tested. The default Windows playback device is used; dedicated output selection/hot-switching is not implemented. Some formats may require decode-forward fallback seeking, which can be slower on long recordings. Fader adjusts stereo gain rather than independent front/rear output. Global media keys are not implemented. Native file/folder dialog selection and every individual UI workflow have not been fully verified. The on-disk SQLite playlist and queue reopen test passed. Keyboard shortcuts match the web edition; shortcut customization is not implemented.

See [tests](../tests/README.md) for the verification matrix.

## Tuner and Bluetooth

Select Tuner, click Detect my country and allow Windows location access. Search the imported Blume country catalog and select a station. Clear location stops playback and removes the local list. The country filter is local and based on catalog metadata; broadcast providers may enforce additional restrictions.

For Bluetooth reception, pair the phone using Windows Bluetooth settings. In RETRO, open Bluetooth, scan paired devices and connect to the phone. Windows supplies the A2DP receiver using AudioPlaybackConnection. Requires Windows 10 2004+ or Windows 11 and compatible hardware. Switch sources or disconnect to close the receiver. Phone and Windows control Bluetooth volume. Internet radio and the Bluetooth app relay use the same DSP and visualization as local files. Windows direct Bluetooth audio bypasses the app DSP. Physical phone audio and OS location permission have not been tested end-to-end.

World boundary data is distributed under the license included with the installer and available in the source tree at web/radio/WORLD-ATLAS-LICENSE.txt.

## Bluetooth app audio relay (0.2.1)

After connecting a paired phone in the Bluetooth view, select its A2DP SNK input, choose an output and start the app audio relay. The meter shows the captured signal. This opens an audio stream in Pioneer Retro itself so app-sharing tools can capture the app's playback. The relay also applies the receiver's local EQ, volume and spectrum visualization. It only enumerates dedicated A2DP SNK inputs, never regular microphone inputs or desktop loopback. The relay stops on disconnect, power-off, or switching to another audio source.

Windows may continue its own direct monitoring; if audio sounds doubled, select an unused, unmonitored virtual output (e.g. VB-CABLE) for the relay while listening through Windows' original route. Share the Pioneer Retro window with audio enabled in Discord. Discord capture behavior and the virtual output's routing depend on the PC's configuration. Do not select a cable used by your microphone or other active audio routes. The app does not change Windows default devices or system monitoring settings.

Version 0.2.2 routes internet radio through the shared DSP and provides scrollable, native ten-band EQ controls with source status.

Version 0.2.3 opens as a compact borderless desktop receiver. Drag the top trim to reposition it, use PIN to keep it above other windows, and open the library or settings from the hardware-style keys. ESC / BACK collapses the drawer while playback continues.

Version 0.2.4 adds a six-mode LCD visualizer (spectrum, scope, VU, dolphins, tunnel, mixed) with low/mid/high meters and independent RGB zones. Open RGB to customize LCD foreground/background, visualizer, buttons, left/right LEDs, intensity and effects. VIS / BAND cycles the display.

Version 0.2.6 enlarges the CD slot and renders the reflective virtual disc in a foreground layer during insertion and ejection. Click the CD slot or press D to open the disc library.

Version 0.2.7 adds a machined-metal cabinet, extruded controls and perspective-projected optical disc geometry with reflective data tracks.

Version 0.2.8 defaults to a 640 x 245 transparent receiver. Drag the lower-right grip to scale the widget. CD loading and ejection feature timed mechanical sounds, configurable under System.
