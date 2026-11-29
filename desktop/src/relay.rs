use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, Sink, Source};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::audio::{Dsp, Effects, Visual};

pub fn is_phone_input(name: &str) -> bool {
    name.to_ascii_lowercase().contains("a2dp snk")
}

// The A2DP sink is a hidden Windows capture endpoint: MMDevice enumeration
// omits it even though GetDevice can open it by its endpoint ID.
fn phone_endpoints() -> Result<Vec<(String, String)>, String> {
    let root = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture")
        .map_err(|e| e.to_string())?;
    let mut inputs = Vec::new();
    for id in root.keys().map_err(|e| e.to_string())? {
        let Ok(key) = root.open(&id) else { continue };
        if key.get_u32("DeviceState").ok() != Some(1) {
            continue;
        }
        let Ok(properties) = key.open("Properties") else {
            continue;
        };
        let driver = properties.get_string("{a8b865dd-2e3d-4094-ad97-e593a70c75d6},6");
        if !driver.is_ok_and(|s| s.eq_ignore_ascii_case("BthA2dpSnk")) {
            continue;
        }
        let Ok(name) = properties.get_string("{b3f8fa53-0004-438e-9003-51a46e139bfc},6") else {
            continue;
        };
        if is_phone_input(&name) {
            inputs.push((name, format!("{{0.0.1.00000000}}.{id}")));
        }
    }
    Ok(inputs)
}

pub fn endpoints() -> Result<(Vec<String>, Vec<String>), String> {
    let host = cpal::default_host();
    let mut inputs: Vec<_> = phone_endpoints()?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let mut outputs: Vec<_> = host
        .output_devices()
        .map_err(|e| e.to_string())?
        .filter_map(|d| d.name().ok())
        .collect();
    inputs.sort();
    inputs.dedup();
    outputs.sort();
    outputs.dedup();
    Ok((inputs, outputs))
}

pub(crate) struct Buffer {
    samples: VecDeque<f32>,
    capacity: usize,
    channels: usize,
    peak: f32,
    received: u64,
}

impl Buffer {
    pub(crate) fn new(rate: u32, channels: u16) -> Arc<Mutex<Self>> {
        let capacity = rate as usize / 4 * channels as usize;
        Arc::new(Mutex::new(Self {
            samples: VecDeque::with_capacity(capacity),
            capacity,
            channels: channels as usize,
            peak: 0.,
            received: 0,
        }))
    }
    pub(crate) fn received(&self) -> u64 {
        self.received
    }
    pub(crate) fn clear(&mut self) {
        self.samples.clear();
    }
    pub(crate) fn push<T: cpal::Sample>(&mut self, data: &[T])
    where
        f32: cpal::FromSample<T>,
    {
        let data = &data[..data.len() / self.channels * self.channels];
        self.received += data.len() as u64;
        let skip = data.len().saturating_sub(self.capacity);
        let data = &data[skip..];
        let overflow = (self.samples.len() + data.len()).saturating_sub(self.capacity);
        let drop = overflow.div_ceil(self.channels) * self.channels;
        for _ in 0..drop.min(self.samples.len()) {
            self.samples.pop_front();
        }
        let mut peak = 0.0_f32;
        for &value in data {
            let sample = cpal::Sample::to_sample::<f32>(value);
            let sample = if sample.is_finite() {
                sample.clamp(-1., 1.)
            } else {
                0.
            };
            peak = peak.max(sample.abs());
            self.samples.push_back(sample);
        }
        self.peak = peak.max(self.peak * 0.95);
    }
}

pub(crate) struct LiveSource {
    buffer: Arc<Mutex<Buffer>>,
    rate: u32,
    channels: u16,
    frame: Vec<f32>,
    index: usize,
    started: bool,
}

impl LiveSource {
    pub(crate) fn new(buffer: Arc<Mutex<Buffer>>, rate: u32, channels: u16) -> Self {
        Self {
            buffer,
            rate,
            channels,
            frame: vec![0.; channels as usize],
            index: 0,
            started: false,
        }
    }
}
impl Iterator for LiveSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.index == 0 {
            let mut buffer = self.buffer.lock().unwrap();
            let channels = self.channels as usize;
            // Build a small cushion before playback and rebuffer after underruns.
            if !self.started && buffer.samples.len() >= self.rate as usize * channels / 20 {
                self.started = true;
            }
            if self.started && buffer.samples.len() >= channels {
                for v in &mut self.frame {
                    *v = buffer.samples.pop_front().unwrap();
                }
            } else {
                self.started = false;
                self.frame.fill(0.);
            }
        }
        let value = self.frame[self.index];
        self.index = (self.index + 1) % self.channels as usize;
        Some(value)
    }
}

impl Source for LiveSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Capture {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

type CaptureReady = (Arc<Mutex<Buffer>>, u32, u16);

fn capture_phone(
    id: String,
    stop: Arc<AtomicBool>,
    ready: &mpsc::SyncSender<Result<CaptureReady, String>>,
) -> Result<(), String> {
    use windows::{
        core::{GUID, HSTRING},
        Win32::{
            Media::Audio::{
                IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
                AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, WAVEFORMATEXTENSIBLE,
            },
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
                COINIT_MULTITHREADED,
            },
        },
    };
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    struct MixFormat(*mut windows::Win32::Media::Audio::WAVEFORMATEX);
    impl Drop for MixFormat {
        fn drop(&mut self) {
            unsafe { CoTaskMemFree(Some(self.0.cast())) }
        }
    }

    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let _com = Com;
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("Audio endpoint enumeration: {e}"))?;
        let device = enumerator
            .GetDevice(&HSTRING::from(id))
            .map_err(|e| format!("Bluetooth endpoint: {e}"))?;
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Bluetooth capture activation: {e}"))?;
        let format = MixFormat(
            client
                .GetMixFormat()
                .map_err(|e| format!("Bluetooth mix format: {e}"))?,
        );
        if format.0.is_null() {
            return Err("Bluetooth mix format is missing.".into());
        }
        let info = *format.0;
        let channels = info.nChannels;
        let rate = info.nSamplesPerSec;
        let bits = info.wBitsPerSample;
        let align = info.nBlockAlign;
        let tag = if info.wFormatTag == 0xfffe && info.cbSize >= 22 {
            let subtype = (*format.0.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat;
            if subtype == GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71) {
                3
            } else if subtype == GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71) {
                1
            } else {
                0
            }
        } else {
            info.wFormatTag
        };
        if channels == 0
            || rate == 0
            || align as usize != channels as usize * (bits as usize / 8)
            || !matches!((tag, bits), (3, 32) | (1, 16) | (1, 32))
        {
            return Err("Unsupported Bluetooth capture format.".into());
        }
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format.0, None)
            .map_err(|e| format!("Bluetooth capture initialization: {e}"))?;
        let capture: IAudioCaptureClient = client
            .GetService()
            .map_err(|e| format!("Bluetooth capture service: {e}"))?;
        let buffer = Buffer::new(rate, channels);
        client
            .Start()
            .map_err(|e| format!("Bluetooth capture start: {e}"))?;
        let result = (|| -> Result<(), String> {
            ready
                .send(Ok((buffer.clone(), rate, channels)))
                .map_err(|e| e.to_string())?;
            let mut silence = Vec::<f32>::new();
            while !stop.load(Ordering::Acquire) {
                while capture.GetNextPacketSize().map_err(|e| e.to_string())? > 0 {
                    let mut data = std::ptr::null_mut();
                    let mut frames = 0;
                    let mut flags = 0;
                    capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .map_err(|e| e.to_string())?;
                    let count = frames as usize * channels as usize;
                    if let Ok(mut b) = buffer.lock() {
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                            silence.resize(count, 0.);
                            b.push(&silence[..count]);
                        } else if count > 0 {
                            match (tag, bits) {
                                (3, 32) => {
                                    b.push(std::slice::from_raw_parts(data.cast::<f32>(), count))
                                }
                                (1, 16) => {
                                    b.push(std::slice::from_raw_parts(data.cast::<i16>(), count))
                                }
                                (1, 32) => {
                                    b.push(std::slice::from_raw_parts(data.cast::<i32>(), count))
                                }
                                _ => unreachable!(),
                            }
                        }
                    }
                    capture.ReleaseBuffer(frames).map_err(|e| e.to_string())?;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        })();
        let _ = client.Stop();
        result
    }
}

pub struct Relay {
    sink: Sink,
    _input: Capture,
    _output: OutputStream,
    buffer: Arc<Mutex<Buffer>>,
    error: Arc<Mutex<Option<String>>>,
}

impl Relay {
    pub fn start(
        input: &str,
        output: Option<&str>,
        volume: f32,
        dsp: Arc<Mutex<Dsp>>,
        visual: Arc<Mutex<Visual>>,
    ) -> Result<Self, String> {
        if !is_phone_input(input) {
            return Err("Select a Bluetooth A2DP input.".into());
        }
        let host = cpal::default_host();
        let matching: Vec<_> = phone_endpoints()?
            .into_iter()
            .filter(|(name, _)| name == input)
            .collect();
        if matching.len() != 1 {
            return Err("Bluetooth input is unavailable or ambiguous.".into());
        }
        let id = matching[0].1.clone();
        let error = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        let worker_stop = stop.clone();
        let worker_error = error.clone();
        let worker = thread::spawn(move || {
            if let Err(e) = capture_phone(id, worker_stop, &tx) {
                let _ = tx.try_send(Err(e.clone()));
                if let Ok(mut target) = worker_error.lock() {
                    *target = Some(e);
                }
            }
        });
        let input_stream = Capture {
            stop,
            worker: Some(worker),
        };
        let (buffer, rate, channels) = rx.recv().map_err(|e| e.to_string())??;
        let (output_stream, handle) = if let Some(name) = output {
            let device = host
                .output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().ok().as_deref() == Some(name))
                .ok_or("Selected output is unavailable.")?;
            OutputStream::try_from_device(&device)
        } else {
            OutputStream::try_default()
        }
        .map_err(|e| e.to_string())?;
        let sink = Sink::try_new(&handle).map_err(|e| e.to_string())?;
        sink.set_volume(volume);
        sink.append(Effects::new(
            LiveSource::new(buffer.clone(), rate, channels),
            dsp,
            visual,
        ));
        Ok(Self {
            sink,
            _input: input_stream,
            _output: output_stream,
            buffer,
            error,
        })
    }

    pub fn volume(&self, value: f32) {
        self.sink.set_volume(value);
    }
    pub fn peak(&self) -> f32 {
        self.buffer
            .lock()
            .map(|b| if b.samples.is_empty() { 0. } else { b.peak })
            .unwrap_or(0.)
    }
    pub fn received_samples(&self) -> u64 {
        self.buffer.lock().map(|b| b.received).unwrap_or(0)
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a connected Bluetooth A2DP phone"]
    fn connected_phone_relay() {
        use windows::{
            Devices::Enumeration::DeviceInformation,
            Media::Audio::{AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus},
        };
        let (inputs, _) = endpoints().expect("enumerate audio endpoints");
        assert_eq!(inputs.len(), 1, "expected one dedicated phone input");
        let name = inputs[0].trim_end_matches(" A2DP SNK");
        let list = DeviceInformation::FindAllAsyncAqsFilter(
            &AudioPlaybackConnection::GetDeviceSelector().unwrap(),
        )
        .unwrap()
        .join()
        .unwrap();
        let matches: Vec<_> = (0..list.Size().unwrap())
            .filter_map(|i| list.GetAt(i).ok())
            .filter(|d| {
                d.Name()
                    .is_ok_and(|n| n.to_string().eq_ignore_ascii_case(name))
            })
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "expected one paired phone matching endpoint"
        );
        let connection =
            AudioPlaybackConnection::TryCreateFromId(&matches[0].Id().unwrap()).unwrap();
        struct CloseConnection(AudioPlaybackConnection);
        impl Drop for CloseConnection {
            fn drop(&mut self) {
                let _ = self.0.Close();
            }
        }
        let connection = CloseConnection(connection);
        connection.0.StartAsync().unwrap().join().unwrap();
        let status = connection
            .0
            .OpenAsync()
            .unwrap()
            .join()
            .unwrap()
            .Status()
            .unwrap();
        assert_eq!(status, AudioPlaybackConnectionOpenResultStatus::Success);
        println!("Paired phone connection opened");
        let relay = Relay::start(
            &inputs[0],
            None,
            0.,
            Arc::new(Mutex::new(Dsp::default())),
            Arc::new(Mutex::new(Visual::default())),
        )
        .expect("open muted relay");
        let mut peak = 0.0_f32;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(100));
            peak = peak.max(relay.peak());
            assert!(relay.error().is_none(), "{:?}", relay.error());
        }
        let received = relay.received_samples();
        println!("A2DP capture delivered {received} samples; maximum signal level {peak:.4}");
        assert!(received > 0, "No input audio callbacks");
    }

    #[test]
    fn only_a2dp_input_and_frame_aligned_buffer() {
        assert!(is_phone_input("Microphone (Phone A2DP SNK)"));
        assert!(!is_phone_input("Microphone (Headset)"));
        let mut buffer = Buffer {
            samples: VecDeque::new(),
            capacity: 4,
            channels: 2,
            peak: 0.,
            received: 0,
        };
        buffer.push(&[0.1_f32, 0.2, 0.3, 0.4]);
        buffer.push(&[0.5_f32, 0.6]);
        assert_eq!(
            buffer.samples.into_iter().collect::<Vec<_>>(),
            vec![0.3, 0.4, 0.5, 0.6]
        );
    }
}
