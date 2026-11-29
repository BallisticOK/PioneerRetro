# Pioneer Retro Web

Independent browser player implemented in HTML, CSS and vanilla JavaScript. No frontend framework or server-side application is required.

## Run and build

Install Node.js and run these from this directory:

```powershell
npm.cmd ci
npm.cmd run build
python -m http.server 8080
```

Open http://localhost:8080 in a browser. On non-Windows systems use `npm` instead of `npm.cmd`. For production, extract the web ZIP into a static hosting directory, or deploy `index.html`, `css/`, `js/player.bundle.js`, `radio/` and the license notices. Serve over HTTPS for secure-context APIs. The production bundle contains the metadata parser and does not load external JavaScript at runtime.

## Usage

Use + FILES, + FOLDER or drag audio files onto the page. Select a track in the library, use the physical-looking controls to play, seek and change volume, or use the EQ, Audio, Illumination and System views. The browser folder API is used where supported; the directory input is the fallback. Audio blobs and metadata are stored in IndexedDB so the library can be reopened. Storage remains scoped to the site's origin and can be removed by browser data clearing or quota eviction. Large libraries may exceed browser storage quotas.

## Audio and compatibility

HTMLAudioElement handles playback and decoding. The Web Audio graph applies high/low-pass filters, ten peaking EQ filters, bass/treble shelves, loudness, sub-bass, stereo balance and output gain. Spectrum, waveform and VU modes use analyser data. Fader attenuates stereo output; it cannot address physical front/rear speakers independently. Playback depends on browser codec support and autoplay policies. Edge playback was verified for MP3, WAV, FLAC, AAC (ADTS), OGG (Vorbis) and M4A (AAC). Other browsers, codec profiles and files have not been exhaustively tested.

## Keyboard shortcuts

Space play/pause; left/right previous/next; up/down volume; M mute; S shuffle; R repeat; E equalizer; L library; Escape back. Text inputs retain their usual editing behavior.

## Tests

`npm.cmd test` runs the Playwright Edge test using synthetic fixtures in `../tests/fixtures`. Edge must be installed. It validates actual playback, metadata/artwork, seeking, DSP graph parameters, analyser data, playlist/settings persistence, search and mobile width. See the [test report](../tests/README.md).

## Internet tuner

Open Tuner and allow browser location. Only the detected country's Blume stations are shown and tunable. The local polygon lookup does not send exact coordinates to an app server. Clear location stops playback and removes the list. Catalog country metadata does not guarantee broadcast rights. Providers may independently restrict access. HTTPS pages can block HTTP streams; codec support and autoplay also vary. Live streams use a separate audio element and bypass the local-file EQ and spectrum analyzer. Bluetooth reception is available through the native Windows edition.
