use crate::{
    audio::{Dsp, Effects, Visual},
    relay::{Buffer, LiveSource},
};
use rodio::{OutputStream, Sink};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use windows::{
    core::{IInspectable, Interface, HSTRING},
    Foundation::{TypedEventHandler, Uri},
    Media::{
        Audio::{
            AudioDeviceNodeCreationStatus, AudioGraph, AudioGraphCreationStatus,
            AudioGraphSettings, AudioGraphUnrecoverableErrorOccurredEventArgs,
            MediaSourceAudioInputNode, MediaSourceAudioInputNodeCreationStatus,
        },
        AudioBufferAccessMode,
        Core::MediaSource,
        MediaProperties::{AudioEncodingProperties, MediaEncodingSubtypes},
        Render::AudioRenderCategory,
    },
    Win32::System::WinRT::{
        IMemoryBufferByteAccess, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
    },
};

struct State {
    stop: AtomicBool,
    paused: AtomicBool,
    playing: AtomicBool,
    volume: Mutex<f32>,
    error: Mutex<Option<String>>,
}

pub struct Radio {
    state: Arc<State>,
}

impl Radio {
    pub fn start(
        url: String,
        volume: f32,
        dsp: Arc<Mutex<Dsp>>,
        visual: Arc<Mutex<Visual>>,
    ) -> Self {
        let state = Arc::new(State {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            volume: Mutex::new(volume),
            error: Mutex::new(None),
        });
        let worker = state.clone();
        std::thread::spawn(move || {
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let result = match initialized {
                Ok(()) => {
                    let result = play(&url, &worker, dsp, visual);
                    unsafe { RoUninitialize() };
                    result
                }
                Err(e) => Err(e.to_string()),
            };
            worker.playing.store(false, Ordering::Release);
            if let Err(error) = result {
                *worker.error.lock().unwrap() = Some(error);
            }
        });
        Self { state }
    }
    pub fn volume(&self, volume: f32) {
        *self.state.volume.lock().unwrap() = volume;
    }
    pub fn playing(&self) -> bool {
        self.state.playing.load(Ordering::Acquire) && !self.paused()
    }
    pub fn paused(&self) -> bool {
        self.state.paused.load(Ordering::Acquire)
    }
    pub fn toggle(&self) {
        self.state.paused.fetch_xor(true, Ordering::AcqRel);
    }
    pub fn set_paused(&self, paused: bool) {
        self.state.paused.store(paused, Ordering::Release);
    }
    pub fn error(&self) -> Option<String> {
        self.state.error.lock().unwrap().clone()
    }
}
impl Drop for Radio {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Release);
    }
}

fn play(
    url: &str,
    state: &Arc<State>,
    dsp: Arc<Mutex<Dsp>>,
    visual: Arc<Mutex<Visual>>,
) -> Result<(), String> {
    let run = || -> windows::core::Result<()> {
        let settings = AudioGraphSettings::Create(AudioRenderCategory::Media)?;
        let format = AudioEncodingProperties::CreatePcm(48000, 2, 32)?;
        format.SetSubtype(&MediaEncodingSubtypes::Float()?)?;
        settings.SetEncodingProperties(&format)?;
        let result = AudioGraph::CreateAsync(&settings)?.join()?;
        if result.Status()? != AudioGraphCreationStatus::Success {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80004005u32 as i32),
                format!("Audio graph creation: {:?}", result.Status()?),
            ));
        }
        let graph = result.Graph()?;
        let media = MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(url))?)?;
        let result = graph.CreateMediaSourceAudioInputNodeAsync(&media)?.join()?;
        if state.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        if result.Status()? != MediaSourceAudioInputNodeCreationStatus::Success {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80004005u32 as i32),
                format!("Radio input creation: {:?}", result.Status()?),
            ));
        }
        let input = result.Node()?;
        let output = graph.CreateFrameOutputNodeWithFormat(&format)?;
        let actual = output.EncodingProperties()?;
        let rate = actual.SampleRate()?;
        let channels = actual.ChannelCount()? as u16;
        if actual.Subtype()? != MediaEncodingSubtypes::Float()?
            || actual.BitsPerSample()? != 32
            || channels == 0
            || rate == 0
        {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80004005u32 as i32),
                "Unsupported radio PCM format",
            ));
        }
        // A device node supplies the real-time hardware clock. The zero-gain
        // connection prevents unprocessed audio from reaching the speakers.
        let clock_result = graph.CreateDeviceOutputNodeAsync()?.join()?;
        if clock_result.Status()? != AudioDeviceNodeCreationStatus::Success {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80004005u32 as i32),
                "Radio clock output unavailable",
            ));
        }
        let clock = clock_result.DeviceOutputNode()?;
        input.AddOutgoingConnectionWithGain(&clock, 0.)?;
        input.AddOutgoingConnection(&output)?;
        input.SetOutgoingGain(1.)?;
        input.SetConsumeInput(true)?;
        input.Start()?;
        output.Start()?;
        let buffer = Buffer::new(rate, channels);
        let capture = buffer.clone();
        let callback_state = state.clone();
        let token = graph.QuantumProcessed(&TypedEventHandler::<AudioGraph, IInspectable>::new(
            move |_, _| {
                if callback_state.stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                let copy = || -> windows::core::Result<()> {
                    let frame = output.GetFrame()?;
                    let data = frame.LockBuffer(AudioBufferAccessMode::Read)?;
                    let length = data.Length()? as usize;
                    let reference = data.CreateReference()?;
                    let access: IMemoryBufferByteAccess = reference.cast()?;
                    let mut ptr = std::ptr::null_mut();
                    let mut capacity = 0;
                    unsafe {
                        access.GetBuffer(&mut ptr, &mut capacity)?;
                        if length > 0
                            && length <= capacity as usize
                            && length % 4 == 0
                            && !ptr.is_null()
                            && ptr.cast::<f32>().is_aligned()
                        {
                            capture
                                .lock()
                                .unwrap()
                                .push(std::slice::from_raw_parts(ptr.cast::<f32>(), length / 4));
                        }
                    }
                    Ok(())
                };
                if let Err(e) = copy() {
                    *callback_state.error.lock().unwrap() = Some(e.to_string());
                }
                Ok(())
            },
        ))?;
        let completed = Arc::new(AtomicBool::new(false));
        let ended = completed.clone();
        let complete_token = input.MediaSourceCompleted(&TypedEventHandler::<
            MediaSourceAudioInputNode,
            IInspectable,
        >::new(move |_, _| {
            ended.store(true, Ordering::Release);
            Ok(())
        }))?;
        let failed = state.clone();
        let error_token = graph.UnrecoverableErrorOccurred(&TypedEventHandler::<
            AudioGraph,
            AudioGraphUnrecoverableErrorOccurredEventArgs,
        >::new(move |_, _| {
            *failed.error.lock().unwrap() = Some("Windows audio graph stopped unexpectedly".into());
            Ok(())
        }))?;
        let playback = (|| -> Result<(), String> {
            let (_stream, handle) = OutputStream::try_default().map_err(|e| e.to_string())?;
            let sink = Sink::try_new(&handle).map_err(|e| e.to_string())?;
            sink.set_volume(*state.volume.lock().unwrap());
            sink.append(Effects::new(
                LiveSource::new(buffer.clone(), rate, channels),
                dsp,
                visual,
            ));
            let mut paused = state.paused.load(Ordering::Acquire);
            if paused {
                sink.pause();
            } else {
                graph.Start().map_err(|e| e.to_string())?;
            }
            while !state.stop.load(Ordering::Acquire) {
                if let Some(error) = state.error.lock().unwrap().clone() {
                    return Err(error);
                }
                if completed.load(Ordering::Acquire) {
                    return Err("Radio stream ended".into());
                }
                let want_pause = state.paused.load(Ordering::Acquire);
                if want_pause != paused {
                    paused = want_pause;
                    if paused {
                        graph.Stop().map_err(|e| e.to_string())?;
                        sink.pause();
                        buffer.lock().unwrap().clear();
                    } else {
                        graph.Start().map_err(|e| e.to_string())?;
                        sink.play();
                    }
                }
                sink.set_volume(*state.volume.lock().unwrap());
                state.playing.store(
                    buffer.lock().unwrap().received() > 0 && !paused,
                    Ordering::Release,
                );
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(())
        })();
        let _ = graph.Stop();
        let _ = graph.RemoveQuantumProcessed(token);
        let _ = graph.RemoveUnrecoverableErrorOccurred(error_token);
        let _ = input.RemoveMediaSourceCompleted(complete_token);
        playback
            .map_err(|e| windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), e))
    };
    run().map_err(|e| e.to_string())
}
