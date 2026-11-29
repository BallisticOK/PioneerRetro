use rodio::{source::SeekError, Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::BufReader,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
pub const FREQUENCIES: [f32; 10] = [
    31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Dsp {
    pub bands: [f32; 10],
    pub bass: f32,
    pub treble: f32,
    pub balance: f32,
    pub fader: f32,
    pub sub: f32,
    pub hp: f32,
    pub lp: f32,
    pub loudness: bool,
}
impl Default for Dsp {
    fn default() -> Self {
        Self {
            bands: [0.; 10],
            bass: 0.,
            treble: 0.,
            balance: 0.,
            fader: 0.,
            sub: 0.,
            hp: 20.,
            lp: 20000.,
            loudness: false,
        }
    }
}
#[derive(Clone, Default)]
pub struct Snapshot {
    pub pos: f32,
    pub duration: f32,
    pub playing: bool,
    pub ended: bool,
    pub error: Option<String>,
    pub generation: u64,
    pub audio_ready: Option<bool>,
}
enum Command {
    Load(String, u64),
    Toggle,
    Resume,
    Pause,
    Stop,
    Seek(f32),
    Volume(f32),
    ProbeAudio,
    Mechanism(&'static str),
    StopMechanism,
    Exit,
}
#[derive(Clone)]
pub struct Visual {
    pub bars: [f32; 20],
    pub wave: [f32; 64],
    pub rms: f32,
}
impl Default for Visual {
    fn default() -> Self {
        Self {
            bars: [0.; 20],
            wave: [0.; 64],
            rms: 0.,
        }
    }
}
pub struct Engine {
    tx: mpsc::Sender<Command>,
    pub state: Arc<Mutex<Snapshot>>,
    pub dsp: Arc<Mutex<Dsp>>,
    pub spectrum: Arc<Mutex<Visual>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Engine {
    pub fn new(dsp: Dsp) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let spectrum = Arc::new(Mutex::new(Visual::default()));
        let dsp = Arc::new(Mutex::new(dsp));
        let (s, d, a) = (state.clone(), dsp.clone(), spectrum.clone());
        let thread = std::thread::spawn(move || worker(rx, s, d, a));
        Self {
            tx,
            state,
            dsp,
            spectrum,
            thread: Some(thread),
        }
    }
    pub fn load(&self, path: String, generation: u64) {
        let _ = self.tx.send(Command::Load(path, generation));
    }
    pub fn toggle(&self) {
        let _ = self.tx.send(Command::Toggle);
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }
    pub fn resume(&self) {
        let _ = self.tx.send(Command::Resume);
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
    pub fn seek(&self, pos: f32) {
        let _ = self.tx.send(Command::Seek(pos));
    }
    pub fn volume(&self, v: f32) {
        let _ = self.tx.send(Command::Volume(v));
    }
    pub fn probe_audio(&self) {
        let _ = self.tx.send(Command::ProbeAudio);
    }
    pub fn mechanism(&self, phase: &'static str) {
        let _ = self.tx.send(Command::Mechanism(phase));
    }
    pub fn stop_mechanism(&self) {
        let _ = self.tx.send(Command::StopMechanism);
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Exit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn worker(
    rx: mpsc::Receiver<Command>,
    state: Arc<Mutex<Snapshot>>,
    dsp: Arc<Mutex<Dsp>>,
    spectrum: Arc<Mutex<Visual>>,
) {
    let mut output: Option<(OutputStream, OutputStreamHandle)> = None;
    let mut sink: Option<Sink> = None;
    let mut mechanism: Option<Sink> = None;
    let mut volume = 0.7;
    let mut generation = 0;
    let mut duration = 0.;
    let mut armed = false;
    let mut path = String::new();
    loop {
        let cmd = rx.recv_timeout(Duration::from_millis(30));
        let loading = matches!(&cmd, Ok(Command::Load(..)));
        let mut error = None;
        match cmd {
            Ok(Command::Exit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Load(p, g)) => {
                generation = g;
                path = p;
                duration = 0.;
                armed = false;
                sink = None;
                match make_sink(&mut output, &path, volume, dsp.clone(), spectrum.clone()) {
                    Ok((new, len)) => {
                        sink = Some(new);
                        duration = len;
                        armed = true
                    }
                    Err(e) => error = Some(e),
                }
            }
            Ok(command @ (Command::Toggle | Command::Resume)) => {
                if sink.as_ref().is_none_or(|s| s.empty()) && !path.is_empty() {
                    match make_sink(&mut output, &path, volume, dsp.clone(), spectrum.clone()) {
                        Ok((new, len)) => {
                            sink = Some(new);
                            duration = len;
                            armed = true
                        }
                        Err(e) => error = Some(e),
                    }
                } else if let Some(s) = &sink {
                    if s.is_paused() || matches!(command, Command::Resume) {
                        s.play();
                        armed = true
                    } else {
                        s.pause()
                    }
                }
            }
            Ok(Command::Pause) => {
                if let Some(s) = &sink {
                    s.pause()
                }
            }
            Ok(Command::Stop) => {
                if let Some(s) = &sink {
                    s.pause();
                    armed = false;
                    if let Err(e) = s.try_seek(Duration::ZERO) {
                        error = Some(e.to_string())
                    }
                }
            }
            Ok(Command::Seek(p)) => {
                if let Some(s) = &sink {
                    if let Err(e) = s.try_seek(Duration::from_secs_f32(p.max(0.))) {
                        error = Some(e.to_string())
                    }
                }
            }
            Ok(Command::Volume(v)) => {
                volume = v;
                if let Some(s) = &mechanism {
                    s.set_volume(v * 0.55);
                }
                if let Some(s) = &sink {
                    s.set_volume(v)
                }
            }
            Ok(Command::ProbeAudio) => {
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                state.lock().unwrap().audio_ready = Some(output.is_some());
            }
            Ok(Command::Mechanism(phase)) => {
                mechanism = None;
                if output.is_none() {
                    output = OutputStream::try_default().ok();
                }
                if let Some((_, handle)) = &output {
                    if let Ok(effect) = Sink::try_new(handle) {
                        effect.set_volume(volume * 0.55);
                        effect.append(mechanism_sound(phase));
                        mechanism = Some(effect);
                    }
                }
            }
            Ok(Command::StopMechanism) => mechanism = None,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let mut snap = state.lock().unwrap();
        snap.generation = generation;
        snap.duration = duration;
        if let Some(s) = &sink {
            snap.pos = s.get_pos().as_secs_f32();
            snap.playing = !s.is_paused() && !s.empty();
            if s.empty() && armed {
                snap.ended = true;
                armed = false
            } else if !s.empty() {
                snap.ended = false
            }
        } else {
            snap.playing = false;
            snap.pos = 0.;
            snap.ended = false
        }
        if let Some(e) = error {
            snap.error = Some(e)
        } else if loading || snap.playing {
            snap.error = None
        }
    }
}
// Original synthesized mechanical effects, mixed through the receiver's own audio stream.
fn mechanism_sound(phase: &str) -> rodio::buffer::SamplesBuffer<f32> {
    const RATE: u32 = 44_100;
    let duration: f32 = match phase {
        "EJECT" => 2.35,
        "INSERT" => 2.55,
        _ => 1.35,
    };
    let envelope = |t: f32, start: f32, end: f32, edge: f32| {
        ((t - start) / edge).clamp(0., 1.) * ((end - t) / edge).clamp(0., 1.)
    };
    let mut seed = 0x8a71_38c5u32;
    let mut filtered = 0.;
    let mut angle = 0.;
    let sample_count = (duration * RATE as f32).round() as usize;
    let mut samples = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let t = i as f32 / RATE as f32;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (seed >> 8) as f32 / 8_388_608. - 1.;
        filtered += (noise - filtered) * 0.13;
        let click = |at: f32| {
            let d = t - at;
            if d >= 0. && d < 0.075 {
                (-d * 95.).exp() * (noise * 0.48 + (d * 2_100.).sin() * 0.28)
            } else {
                0.
            }
        };
        let sample = match phase {
            "INSERT" | "EJECT" => {
                let (begin, end, latch) = if phase == "INSERT" {
                    (0.98, 2.35, 2.36)
                } else {
                    (0.08, 1.40, 0.08)
                };
                let motor = envelope(t, begin, end, 0.12);
                let speed = 92. + motor * 80.;
                angle += std::f32::consts::TAU * speed / RATE as f32;
                let gears = angle.sin() * 0.12
                    + (angle * 5.1).sin() * 0.055
                    + (angle * 11.7).sin() * 0.02
                    + filtered * 0.36;
                motor * gears
                    + click(latch) * 0.65
                    + click(if phase == "INSERT" { 0.98 } else { 1.40 }) * 0.45
            }
            _ => {
                let spin = envelope(t, 0.04, 1.32, 0.20);
                angle += std::f32::consts::TAU * (75. + 310. * (t / 0.9).min(1.)) / RATE as f32;
                spin * (angle.sin() * 0.085 + (angle * 3.2).sin() * 0.025 + filtered * 0.16)
                    + click(0.46) * 0.26
                    + click(0.67) * 0.20
                    + click(1.05) * 0.18
            }
        };
        samples.push(sample.clamp(-0.8, 0.8));
    }
    rodio::buffer::SamplesBuffer::new(1, RATE, samples)
}

fn make_sink(
    output: &mut Option<(OutputStream, OutputStreamHandle)>,
    path: &str,
    volume: f32,
    dsp: Arc<Mutex<Dsp>>,
    spectrum: Arc<Mutex<Visual>>,
) -> Result<(Sink, f32), String> {
    if output.is_none() {
        *output = Some(OutputStream::try_default().map_err(|e| e.to_string())?)
    }
    let decoder = FileDecoder::open(path)?;
    let duration = decoder
        .total_duration()
        .map(|v| v.as_secs_f32())
        .unwrap_or(0.);
    let sink = Sink::try_new(&output.as_ref().unwrap().1).map_err(|e| e.to_string())?;
    sink.set_volume(volume);
    sink.append(Effects::new(
        decoder.convert_samples::<f32>(),
        dsp,
        spectrum,
    ));
    Ok((sink, duration))
}
fn open_decoder(path: &str) -> Result<Box<dyn Source<Item = i16> + Send>, String> {
    if std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m4a"))
    {
        return Ok(Box::new(Mp4Decoder::open(path)?));
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    std::panic::catch_unwind(|| Decoder::new(BufReader::new(file)))
        .map_err(|_| "Decoder could not initialize this file".to_string())?
        .map(|d| Box::new(d) as Box<dyn Source<Item = i16> + Send>)
        .map_err(|e| e.to_string())
}
// A real File MediaSource provides its length, including MP4 files with the
// metadata atom after the audio data. Rodio 0.20's generic reader loses it.
struct Mp4Decoder {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track: u32,
    rate: u32,
    channels: u16,
    duration: Option<Duration>,
    samples: Vec<i16>,
    offset: usize,
}
impl Mp4Decoder {
    fn open(path: &str) -> Result<Self, String> {
        use symphonia::core::{
            codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream,
            meta::MetadataOptions, probe::Hint,
        };
        let file = File::open(path).map_err(|e| e.to_string())?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("m4a");
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| e.to_string())?;
        let track = probed.format.default_track().ok_or("No audio track")?;
        let params = &track.codec_params;
        let decoder = symphonia::default::get_codecs()
            .make(params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        let duration = params.time_base.zip(params.n_frames).map(|(base, n)| {
            let t = base.calc_time(n);
            Duration::from_secs_f64(t.seconds as f64 + t.frac)
        });
        let mut out = Self {
            track: track.id,
            rate: params.sample_rate.unwrap_or(44100),
            channels: params.channels.map(|c| c.count() as u16).unwrap_or(2),
            duration,
            format: probed.format,
            decoder,
            samples: Vec::new(),
            offset: 0,
        };
        if !out.fill() {
            return Err("No decodable audio samples".into());
        }
        Ok(out)
    }
    fn fill(&mut self) -> bool {
        use symphonia::core::audio::SampleBuffer;
        for _ in 0..128 {
            let Ok(packet) = self.format.next_packet() else {
                return false;
            };
            if packet.track_id() != self.track {
                continue;
            }
            let Ok(decoded) = self.decoder.decode(&packet) else {
                continue;
            };
            self.rate = decoded.spec().rate;
            self.channels = decoded.spec().channels.count() as u16;
            let mut buffer = SampleBuffer::<i16>::new(decoded.capacity() as u64, *decoded.spec());
            buffer.copy_interleaved_ref(decoded);
            self.samples.clear();
            self.samples.extend_from_slice(buffer.samples());
            self.offset = 0;
            if !self.samples.is_empty() {
                return true;
            }
        }
        false
    }
}
impl Iterator for Mp4Decoder {
    type Item = i16;
    fn next(&mut self) -> Option<i16> {
        if self.offset >= self.samples.len() && !self.fill() {
            return None;
        }
        let value = self.samples[self.offset];
        self.offset += 1;
        Some(value)
    }
}
impl Source for Mp4Decoder {
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.samples.len() - self.offset)
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        use symphonia::core::{
            formats::{SeekMode, SeekTo},
            units::Time,
        };
        self.format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(pos.as_secs(), pos.subsec_nanos() as f64 / 1e9),
                    track_id: Some(self.track),
                },
            )
            .map_err(|_| SeekError::NotSupported {
                underlying_source: "Mp4Decoder",
            })?;
        self.decoder.reset();
        self.samples.clear();
        self.offset = 0;
        Ok(())
    }
}
// Some containers lack a usable seek table. Reopen and decode forward as a
// fallback, preserving the same Sink and transport position.
struct FileDecoder {
    path: String,
    decoder: Box<dyn Source<Item = i16> + Send>,
    duration: Option<Duration>,
}
impl FileDecoder {
    fn open(path: &str) -> Result<Self, String> {
        let decoder = open_decoder(path)?;
        let duration = decoder.total_duration().or_else(|| {
            let seconds = crate::library::metadata(std::path::Path::new(path)).duration;
            (seconds.is_finite() && seconds > 0.).then(|| Duration::from_secs_f32(seconds))
        });
        Ok(Self {
            path: path.into(),
            decoder,
            duration,
        })
    }
}
impl Iterator for FileDecoder {
    type Item = i16;
    fn next(&mut self) -> Option<i16> {
        self.decoder.next()
    }
}
impl Source for FileDecoder {
    fn current_frame_len(&self) -> Option<usize> {
        self.decoder.current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.decoder.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.decoder.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        if self.decoder.try_seek(pos).is_ok() {
            return Ok(());
        }
        let mut fresh = open_decoder(&self.path).map_err(|_| SeekError::NotSupported {
            underlying_source: "FileDecoder",
        })?;
        let samples =
            (pos.as_secs_f64() * fresh.sample_rate() as f64) as usize * fresh.channels() as usize;
        if samples > 0 {
            let _ = fresh.nth(samples - 1);
        }
        self.decoder = fresh;
        Ok(())
    }
}
#[derive(Clone, Copy, Default)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Filter {
    fn coeff(&mut self, kind: u8, f: f32, gain: f32, rate: f32) {
        let w = 2. * std::f32::consts::PI * f.min(rate * 0.45) / rate;
        let (c, s) = (w.cos(), w.sin());
        let alpha = s / 2.;
        let a = 10f32.powf(gain / 40.);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            1 => (
                (1. + c) / 2.,
                -(1. + c),
                (1. + c) / 2.,
                1. + alpha,
                -2. * c,
                1. - alpha,
            ),
            2 => (
                (1. - c) / 2.,
                1. - c,
                (1. - c) / 2.,
                1. + alpha,
                -2. * c,
                1. - alpha,
            ),
            _ => (
                1. + alpha * a,
                -2. * c,
                1. - alpha * a,
                1. + alpha / a,
                -2. * c,
                1. - alpha / a,
            ),
        };
        self.b = [b0 / a0, b1 / a0, b2 / a0];
        self.a = [a1 / a0, a2 / a0]
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
pub(crate) struct Effects<S> {
    source: S,
    shared: Arc<Mutex<Dsp>>,
    spectrum: Arc<Mutex<Visual>>,
    settings: Dsp,
    filters: Vec<[Filter; 17]>,
    channel: usize,
    count: usize,
    rate: f32,
    channels: usize,
    block: [f32; 1024],
    window: [f32; 1024],
    coefficients: [f32; 20],
    fill: usize,
}
impl<S: Source<Item = f32>> Effects<S> {
    pub(crate) fn new(source: S, shared: Arc<Mutex<Dsp>>, spectrum: Arc<Mutex<Visual>>) -> Self {
        let rate = source.sample_rate() as f32;
        let channels = source.channels() as usize;
        let settings = shared.lock().unwrap().clone();
        let mut s = Self {
            source,
            shared,
            spectrum,
            settings,
            filters: vec![[Filter::default(); 17]; channels],
            channel: 0,
            count: 0,
            rate,
            channels,
            block: [0.; 1024],
            window: std::array::from_fn(|j| {
                0.5 - 0.5 * (2. * std::f32::consts::PI * j as f32 / 1023.).cos()
            }),
            coefficients: std::array::from_fn(|i| {
                let f = 40. * 400f32.powf(i as f32 / 19.);
                let k = (f * 1024. / rate).round().clamp(1., 511.);
                2. * (2. * std::f32::consts::PI * k / 1024.).cos()
            }),
            fill: 0,
        };
        s.update();
        s
    }
    fn update(&mut self) {
        let s = &self.settings;
        for bank in &mut self.filters {
            for (i, f) in FREQUENCIES.iter().enumerate() {
                bank[i].coeff(0, *f, s.bands[i], self.rate)
            }
            bank[10].coeff(0, 100., s.bass, self.rate);
            bank[11].coeff(0, 6000., s.treble, self.rate);
            bank[12].coeff(0, 50., s.sub, self.rate);
            bank[13].coeff(0, 130., if s.loudness { 4. } else { 0. }, self.rate);
            bank[14].coeff(0, 5000., if s.loudness { 2. } else { 0. }, self.rate);
            bank[15].coeff(1, s.hp, 0., self.rate);
            bank[16].coeff(2, s.lp, 0., self.rate)
        }
    }
    fn analyse(&self) {
        let mut bars = [0.; 20];
        for (i, v) in bars.iter_mut().enumerate() {
            let coeff = self.coefficients[i];
            let (mut s1, mut s2) = (0., 0.);
            for (j, x) in self.block.iter().enumerate() {
                let window = self.window[j];
                let s = x * window + coeff * s1 - s2;
                s2 = s1;
                s1 = s;
            }
            *v = ((s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.).sqrt() / 256.)
                .sqrt()
                .min(1.);
        }
        if let Ok(mut target) = self.spectrum.try_lock() {
            target.bars = bars;
            target.wave = std::array::from_fn(|i| self.block[i * 16]);
            target.rms = (self.block.iter().map(|x| x * x).sum::<f32>() / 1024.).sqrt();
        }
    }
}
impl<S: Source<Item = f32>> Iterator for Effects<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let mut x = self.source.next()?;
        if self.count % 512 == 0 {
            let new = self.shared.try_lock().ok().map(|v| v.clone());
            if let Some(new) = new.filter(|v| *v != self.settings) {
                self.settings = new;
                self.update()
            }
        }
        self.count += 1;
        for f in &mut self.filters[self.channel] {
            x = f.run(x)
        }
        let s = &self.settings;
        let balance = if self.channels == 2 {
            if self.channel == 0 {
                1. - s.balance.max(0.) / 100.
            } else {
                1. + s.balance.min(0.) / 100.
            }
        } else {
            1.
        };
        x = (x * balance * (1. - s.fader.abs() / 200.) * 0.55).clamp(-1., 1.);
        if self.channel == 0 {
            self.block[self.fill] = x;
            self.fill += 1;
            if self.fill == 1024 {
                self.analyse();
                self.fill = 0
            }
        }
        self.channel = (self.channel + 1) % self.channels;
        Some(x)
    }
}
impl<S: Source<Item = f32>> Source for Effects<S> {
    fn current_frame_len(&self) -> Option<usize> {
        self.source.current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.source.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.source.try_seek(pos)?;
        for bank in &mut self.filters {
            for f in bank {
                f.z = [0.; 2]
            }
        }
        self.channel = 0;
        self.fill = 0;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_eq_adjusts_stereo_output() {
        let dsp = Arc::new(Mutex::new(Dsp::default()));
        let visual = Arc::new(Mutex::new(Visual::default()));
        let samples: Vec<f32> = (0..48000 * 3)
            .flat_map(|i| {
                let sample = 0.08 * (i as f32 * std::f32::consts::TAU * 1000. / 48000.).sin();
                [sample, sample]
            })
            .collect();
        let mut source = Effects::new(
            rodio::buffer::SamplesBuffer::new(2, 48000, samples),
            dsp.clone(),
            visual,
        );
        let measure = |source: &mut Effects<_>| {
            source.by_ref().take(16000).for_each(drop);
            let samples: Vec<_> = source.by_ref().take(8000).collect();
            assert!(samples
                .chunks_exact(2)
                .all(|pair| (pair[0] - pair[1]).abs() < 1e-6));
            (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt()
        };
        let flat = measure(&mut source);
        dsp.lock().unwrap().bands[5] = -12.;
        let cut = measure(&mut source);
        dsp.lock().unwrap().bands[5] = 12.;
        let boost = measure(&mut source);
        assert!(cut < flat * 0.3, "flat={flat}, cut={cut}");
        assert!(boost > flat * 3.5, "flat={flat}, boost={boost}");
    }
    #[test]
    fn gain_changes() {
        let mut f = Filter::default();
        f.coeff(0, 1000., 8., 48000.);
        let mut sum = 0.;
        for i in 0..4800 {
            let x = (i as f32 * 2. * std::f32::consts::PI * 1000. / 48000.).sin();
            let y = f.run(x);
            if i > 1000 {
                sum += y * y
            }
        }
        assert!(sum > 8000.)
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;
    fn fixture(ext: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(format!("tone.{ext}"))
    }
    #[test]
    fn decode_formats_and_seek() {
        for ext in ["wav", "mp3", "flac", "ogg", "aac", "m4a"] {
            let mut decoder = FileDecoder::open(&fixture(ext).to_string_lossy())
                .unwrap_or_else(|e| panic!("{ext}: {e}"));
            assert!(
                decoder.by_ref().take(4096).any(|x| x.abs() > 0),
                "{ext}: silence"
            );
            let seek = decoder.try_seek(Duration::from_secs(3));
            println!("{ext}: decode OK, seek {seek:?}");
            assert!(seek.is_ok(), "{ext}: {seek:?}");
            assert!(decoder.take(4096).any(|x| x.abs() > 0));
        }
    }
    #[test]
    fn real_output_and_transport() {
        let engine = Engine::new(Dsp::default());
        engine.volume(0.01);
        engine.load(fixture("wav").to_string_lossy().into_owned(), 1);
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        loop {
            let s = engine.snapshot();
            if let Some(e) = s.error {
                panic!("audio output: {e}")
            }
            if s.playing && s.pos > 0.1 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "playback did not advance"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        engine.seek(3.);
        std::thread::sleep(Duration::from_millis(350));
        assert!(engine.snapshot().pos >= 3.);
        engine.pause();
        std::thread::sleep(Duration::from_millis(150));
        assert!(!engine.snapshot().playing);
    }
}

#[cfg(test)]
mod mechanism_tests {
    use super::*;

    #[test]
    fn mechanical_effects_have_distinct_bounded_waveforms() {
        for (phase, duration) in [("EJECT", 2.35_f32), ("INSERT", 2.55), ("READING DISC", 1.35)] {
            let effect = mechanism_sound(phase);
            assert_eq!(effect.channels(), 1);
            assert_eq!(effect.sample_rate(), 44_100);
            let samples: Vec<f32> = effect.collect();
            assert_eq!(samples.len(), (duration * 44_100.).round() as usize);
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 0.8));
            assert!(samples.iter().any(|s| s.abs() > 0.1));
            assert!(samples.first().unwrap().abs() < 0.001);
            assert!(samples.last().unwrap().abs() < 0.001);
        }
    }
}
