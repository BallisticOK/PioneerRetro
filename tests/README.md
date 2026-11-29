# Verification report — 0.1.0

Tested on Windows, 28 November 2026.

| Area | Result |
|---|---|
| Web production bundle | Built successfully |
| Edge Playwright integration | 1/1 passed |
| Edge codec playback | WAV, MP3, FLAC, OGG, AAC, M4A all played |
| Web metadata, artwork, search, seek, volume, EQ, analyser | Passed integration assertions |
| Web playlist and settings reload | Passed |
| Mobile viewport width | Passed at 390px |
| Rust release tests | 5/5 passed |
| Rust decode + seek | All six fixture formats passed |
| Actual Windows audio output | WAV playback, seek and pause passed |
| Rust scanner, artwork, DSP gain and SQLite | Unit tests passed; queue and playlist restored after closing and reopening a real on-disk database |
| Native executable launch, responsive window, screenshot and graceful shutdown | Passed |
| Native file/folder dialog selection, full playlist UI restart workflow | Not fully verified; targeted Windows message input did not open the dialogs |
| Windows installer | Built; silent install, installed binary SHA-256 match and silent uninstall passed |

Run `npm.cmd test` in `web/`, `build-local.cmd test --release -- --nocapture` in `desktop/` and `python tests/native-ui-smoke.py` from the repository root. The native smoke test requires Pillow and captures the application's window by handle, then closes its isolated test process. It does not automate all controls.

The fixtures contain generated 12-second stereo 440 Hz test tones in six encodings and a tagged MP3 with the project's original icon as embedded artwork. They contain no commercial recordings. To regenerate with FFmpeg, use `ffmpeg -f lavfi -i sine=frequency=440:duration=12 -ar 44100 -ac 2 tone.wav`, then encode into MP3, FLAC, OGG Vorbis, AAC ADTS and AAC M4A with the relevant encoder. For example, `ffmpeg -i tone.wav -c:a aac tone.m4a`. The metadata fixture uses the project icon and title `Artwork Tone`.

## Version 0.2.0 coverage

Radio catalog and country lookup tests cover Hobart, London and an ocean point, station counts, and rejection of out-of-country tuning. Browser tests exercise location permission, filtering, paging, an actual local HTTP audio fixture, clearing location and mobile EQ layout. The native receiver test uses Windows MediaPlayer to play a local HTTP audio fixture. Physical Bluetooth phone playback, actual location service permission and external radio streams require separate hardware/network verification.
