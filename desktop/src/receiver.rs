use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver},
};
use windows::{
    core::HSTRING,
    Devices::{Enumeration::DeviceInformation, Geolocation::Geolocator},
    Foundation::TimeSpan,
    Media::Audio::{
        AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus,
        AudioPlaybackConnectionState,
    },
};

#[derive(Clone, Deserialize)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub country: String,
    pub genre: String,
    pub codec: String,
}
type Outlines = BTreeMap<String, Vec<Vec<Vec<[f64; 2]>>>>;
fn inside_ring(ring: &[[f64; 2]], lat: f64, lon: f64) -> bool {
    let mut inside = false;
    if ring.is_empty() {
        return false;
    }
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let [x, y] = ring[i];
        let [u, v] = ring[j];
        if (y > lat) != (v > lat) && lon < (u - x) * (lat - y) / (v - y) + x {
            inside = !inside;
        }
        j = i;
    }
    inside
}
fn country_at(lat: f64, lon: f64) -> Option<String> {
    let map: Outlines = serde_json::from_str(include_str!("../../web/radio/outlines.json")).ok()?;
    let contains = |lat, lon| -> Vec<String> {
        map.iter()
            .filter(|(_, polygons)| {
                polygons.iter().any(|rings| {
                    !rings.is_empty()
                        && inside_ring(&rings[0], lat, lon)
                        && !rings[1..].iter().any(|r| inside_ring(r, lat, lon))
                })
            })
            .map(|(code, _)| code.clone())
            .collect()
    };
    let exact = contains(lat, lon);
    if exact.len() == 1 {
        return exact.into_iter().next();
    }
    if !exact.is_empty() {
        return None;
    }
    let d = 0.09;
    let dx = d / lat.to_radians().cos().max(0.2);
    let nearby: std::collections::BTreeSet<_> = [
        (d, 0.),
        (-d, 0.),
        (0., dx),
        (0., -dx),
        (d, dx),
        (d, -dx),
        (-d, dx),
        (-d, -dx),
    ]
    .into_iter()
    .flat_map(|(y, x)| contains(lat + y, lon + x))
    .collect();
    if nearby.len() == 1 {
        nearby.into_iter().next()
    } else {
        None
    }
}
fn locate() -> Result<String, String> {
    let get = || -> windows::core::Result<(f64, f64)> {
        let geo = Geolocator::new()?;
        let pos = geo
            .GetGeopositionAsyncWithAgeAndTimeout(
                TimeSpan { Duration: 0 },
                TimeSpan {
                    Duration: 150_000_000,
                },
            )?
            .join()?;
        let point = pos.Coordinate()?.Point()?.Position()?;
        Ok((point.Latitude, point.Longitude))
    };
    let (lat, lon) = get().map_err(|e| {
        format!("Windows location unavailable: {e}. Enable Location in Windows Settings.")
    })?;
    country_at(lat, lon).ok_or_else(|| "Could not determine your country.".into())
}
fn background<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let initialized = unsafe {
            windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            )
        };
        let result = match initialized {
            Ok(()) => f(),
            Err(ref e) => Err(e.to_string()),
        };
        let _ = tx.send(result);
        if initialized.is_ok() {
            unsafe { windows::Win32::System::WinRT::RoUninitialize() };
        }
    });
    rx
}
pub struct Tuner {
    pub country: Option<String>,
    pub stations: Vec<Station>,
    pub selected: Option<usize>,
    pub message: String,
    pub locating: Option<Receiver<Result<String, String>>>,
    player: Option<crate::radio::Radio>,
    dsp: std::sync::Arc<std::sync::Mutex<crate::audio::Dsp>>,
    visual: std::sync::Arc<std::sync::Mutex<crate::audio::Visual>>,
}
impl Default for Tuner {
    fn default() -> Self {
        Self {
            country: None,
            stations: vec![],
            selected: None,
            message: "Allow location to discover local stations.".into(),
            locating: None,
            player: None,
            dsp: Default::default(),
            visual: Default::default(),
        }
    }
}
impl Tuner {
    pub fn new(
        dsp: std::sync::Arc<std::sync::Mutex<crate::audio::Dsp>>,
        visual: std::sync::Arc<std::sync::Mutex<crate::audio::Visual>>,
    ) -> Self {
        let mut tuner = Self::default();
        tuner.dsp = dsp;
        tuner.visual = visual;
        tuner
    }

    pub fn detect(&mut self) {
        self.clear();
        self.message = "Detecting country using Windows location…".into();
        self.locating = Some(background(locate));
    }
    pub fn clear(&mut self) {
        self.stop();
        self.country = None;
        self.stations.clear();
        self.locating = None;
        self.message = "Location cleared.".into();
    }
    pub fn tick(&mut self) {
        if let Some(result) = self.locating.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.locating = None;
            match result {
                Ok(code) => {
                    let mut catalog: BTreeMap<String, Vec<Station>> =
                        serde_json::from_str(include_str!("../../shared/radio-catalog.json"))
                            .unwrap_or_default();
                    self.stations = catalog.remove(&code).unwrap_or_default();
                    self.stations.retain(|s| s.country == code);
                    self.message = format!("{} local stations", self.stations.len());
                    self.country = Some(code);
                }
                Err(e) => self.message = e,
            }
        }
        if let Some(p) = &self.player {
            if let Some(error) = p.error() {
                self.player = None;
                self.message = format!("Stream unavailable: {error}");
                return;
            }
            self.message = if p.paused() {
                "Paused"
            } else if p.playing() {
                "Live"
            } else {
                "Connecting / buffering?"
            }
            .into();
        }
    }
    pub fn station(&self) -> Option<&Station> {
        self.selected.and_then(|i| self.stations.get(i))
    }
    pub fn eligible_index(&self, country: &str, url: &str) -> Option<usize> {
        if self.country.as_deref() != Some(country) {
            return None;
        }
        self.stations
            .iter()
            .position(|s| s.country == country && s.url == url)
    }
    pub fn step_index(&self, step: isize) -> Option<usize> {
        let len = self.stations.len();
        if len == 0 {
            return None;
        }
        Some(
            self.selected
                .map(|i| (i as isize + step).rem_euclid(len as isize) as usize)
                .unwrap_or(if step < 0 { len - 1 } else { 0 }),
        )
    }
    pub fn has_player(&self) -> bool {
        self.player.is_some()
    }
    pub fn tune(&mut self, index: usize, volume: f32) -> Result<(), String> {
        let s = self
            .stations
            .get(index)
            .filter(|s| self.country.as_deref() == Some(s.country.as_str()))
            .ok_or("Station outside your detected country")?
            .clone();
        self.stop();
        self.player = Some(crate::radio::Radio::start(
            s.url,
            volume,
            self.dsp.clone(),
            self.visual.clone(),
        ));
        self.selected = Some(index);
        self.message = "Connecting?".into();
        Ok(())
    }
    pub fn volume(&self, v: f32) {
        if let Some(p) = &self.player {
            p.volume(v);
        }
    }
    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing())
    }
    pub fn toggle(&self) {
        if let Some(p) = &self.player {
            p.toggle();
        }
    }
    pub fn set_paused(&self, paused: bool) {
        if let Some(p) = &self.player {
            p.set_paused(paused);
        }
    }
    pub fn stop(&mut self) {
        self.player = None;
        self.selected = None;
        self.message = if self.country.is_some() {
            "Radio stopped."
        } else {
            "Allow location to discover local stations."
        }
        .into();
    }
}
impl Drop for Tuner {
    fn drop(&mut self) {
        self.stop();
    }
}

type Device = (String, String);
enum BluetoothResult {
    Devices(Vec<Device>),
    Connected(AudioPlaybackConnection),
}
pub struct Bluetooth {
    pub devices: Vec<Device>,
    pub relay: Option<crate::relay::Relay>,
    pub relay_error: String,
    pub relay_inputs: Vec<String>,
    pub relay_outputs: Vec<String>,
    pub relay_input: Option<String>,
    pub relay_output: Option<String>,
    pub message: String,
    pending: Option<Receiver<Result<BluetoothResult, String>>>,
    connection: Option<AudioPlaybackConnection>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Default for Bluetooth {
    fn default() -> Self {
        Self {
            devices: vec![],
            relay: None,
            relay_error: String::new(),
            relay_inputs: vec![],
            relay_outputs: vec![],
            relay_input: None,
            relay_output: None,
            message: "Pair your phone in Windows Bluetooth settings, then scan.".into(),
            pending: None,
            connection: None,
            cancelled: Default::default(),
        }
    }
}
impl Bluetooth {
    pub fn connected(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|c| c.State().ok() == Some(AudioPlaybackConnectionState::Opened))
    }
    pub fn refresh_relay_devices(&mut self) {
        match crate::relay::endpoints() {
            Ok((inputs, outputs)) => {
                self.relay_inputs = inputs;
                self.relay_outputs = outputs;
                if !self
                    .relay_input
                    .as_ref()
                    .is_some_and(|n| self.relay_inputs.contains(n))
                {
                    self.relay_input = if self.relay_inputs.len() == 1 {
                        self.relay_inputs.first().cloned()
                    } else {
                        None
                    };
                }
                if !self
                    .relay_output
                    .as_ref()
                    .is_some_and(|n| self.relay_outputs.contains(n))
                {
                    self.relay_output = None;
                }
                self.relay_error.clear();
            }
            Err(e) => self.relay_error = e,
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn scan(&mut self) {
        if self.busy() {
            return;
        }
        self.message = "Scanning paired audio devices…".into();
        self.pending = Some(background(|| {
            let list = DeviceInformation::FindAllAsyncAqsFilter(
                &AudioPlaybackConnection::GetDeviceSelector().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|e| e.to_string())?;
            let mut devices = vec![];
            for i in 0..list.Size().map_err(|e| e.to_string())? {
                let d = list.GetAt(i).map_err(|e| e.to_string())?;
                devices.push((
                    d.Id().map_err(|e| e.to_string())?.to_string(),
                    d.Name().map_err(|e| e.to_string())?.to_string(),
                ));
            }
            Ok(BluetoothResult::Devices(devices))
        }));
    }
    pub fn connect(&mut self, id: String) {
        if self.busy() {
            return;
        }
        self.disconnect();
        self.message = "Opening Bluetooth audio receiver…".into();
        self.cancelled = Default::default();
        let cancelled = self.cancelled.clone();
        self.pending = Some(background(move || {
            let open = || -> windows::core::Result<AudioPlaybackConnection> {
                let c = AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(id))?;
                c.StartAsync()?.join()?;
                let result = c.OpenAsync()?.join()?;
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                    let _ = c.Close();
                    return Err(windows::core::Error::new(
                        windows::core::HRESULT(0x80004004u32 as i32),
                        "Connection cancelled",
                    ));
                }
                if result.Status()? != AudioPlaybackConnectionOpenResultStatus::Success {
                    let _ = c.Close();
                    return Err(windows::core::Error::new(
                        windows::core::HRESULT(0x80004005u32 as i32),
                        format!("Bluetooth open: {:?}", result.Status()?),
                    ));
                }
                Ok(c)
            };
            open()
                .map(BluetoothResult::Connected)
                .map_err(|e| e.to_string())
        }));
    }
    pub fn tick(&mut self) {
        if let Some(result) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.pending = None;
            match result {
                Ok(BluetoothResult::Devices(d)) => {
                    self.devices = d;
                    self.message = format!("{} compatible paired devices", self.devices.len());
                }
                Ok(BluetoothResult::Connected(c)) => {
                    if self.cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        let _ = c.Close();
                    } else {
                        self.connection = Some(c);
                        self.refresh_relay_devices();
                        self.message = "Receiver connected. Play audio on your phone.".into();
                    }
                }
                Err(e) => self.message = e,
            }
        }
        if let Some(error) = self.relay.as_ref().and_then(|r| r.error()) {
            self.relay = None;
            self.relay_error = error;
        }
        if let Some(c) = &self.connection {
            match c.State() {
                Ok(AudioPlaybackConnectionState::Opened) => {
                    self.message = "Bluetooth receiver connected. Play audio on your phone.".into();
                }
                _ => self.disconnect(),
            }
        }
    }
    pub fn disconnect(&mut self) {
        self.relay = None;
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(c) = self.connection.take() {
            let _ = c.Close();
        }
        self.message = "Receiver disconnected.".into();
    }
}
impl Drop for Bluetooth {
    fn drop(&mut self) {
        self.disconnect();
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn location() {
        assert_eq!(super::country_at(-42.88, 147.33).as_deref(), Some("AU"));
        assert_eq!(super::country_at(51.5, -0.12).as_deref(), Some("GB"));
        assert_eq!(super::country_at(0., -140.), None);
        let catalog: std::collections::BTreeMap<String, Vec<super::Station>> =
            serde_json::from_str(include_str!("../../shared/radio-catalog.json")).unwrap();
        assert_eq!(catalog.values().map(Vec::len).sum::<usize>(), 60999);
        assert_eq!(catalog["AU"].len(), 1811);
        assert!(catalog
            .iter()
            .all(|(country, stations)| stations.iter().all(|s| &s.country == country)));
        let mut tuner = super::Tuner::default();
        tuner.stations = catalog["AU"].clone();
        assert!(tuner.tune(0, 0.).is_err());
        tuner.country = Some("GB".into());
        assert!(tuner.tune(0, 0.).is_err());
    }
    #[test]
    fn station_navigation_and_preset_region() {
        use super::{Station, Tuner};
        let mut tuner = Tuner::default();
        assert_eq!(tuner.step_index(1), None);
        tuner.country = Some("AU".into());
        tuner.stations = (0..3)
            .map(|i| Station {
                name: format!("Station {i}"),
                url: format!("https://example.test/{i}"),
                country: "AU".into(),
                genre: String::new(),
                codec: String::new(),
            })
            .collect();
        assert_eq!(tuner.step_index(1), Some(0));
        assert_eq!(tuner.step_index(-1), Some(2));
        tuner.selected = Some(0);
        assert_eq!(tuner.step_index(-1), Some(2));
        tuner.selected = Some(2);
        assert_eq!(tuner.step_index(1), Some(0));
        assert_eq!(
            tuner.eligible_index("AU", "https://example.test/1"),
            Some(1)
        );
        assert_eq!(tuner.eligible_index("GB", "https://example.test/1"), None);
        tuner.clear();
        assert_eq!(tuner.eligible_index("AU", "https://example.test/1"), None);
    }

    #[test]
    fn native_radio_http_playback() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::atomic::{AtomicBool, Ordering},
            sync::Arc,
            time::{Duration, Instant},
        };
        use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { RoUninitialize() };
            }
        }
        let _apartment = Apartment;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let server = std::thread::spawn(move || {
            let wav = include_bytes!("../../tests/fixtures/tone.wav");
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let _ = socket.set_read_timeout(Some(Duration::from_secs(1)));
                        let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
                        let mut request = [0u8; 4096];
                        if let Ok(n) = socket.read(&mut request) {
                            let request = String::from_utf8_lossy(&request[..n]);
                            let range = request.lines().find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("range: bytes=")
                                    .and_then(|x| x.split('-').next())
                                    .and_then(|x| x.parse::<usize>().ok())
                            });
                            let start = range.unwrap_or(0).min(wav.len() - 1);
                            let status = if range.is_some() {
                                "206 Partial Content"
                            } else {
                                "200 OK"
                            };
                            let content_range = if range.is_some() {
                                format!(
                                    "Content-Range: bytes {}-{}/{}\r\n",
                                    start,
                                    wav.len() - 1,
                                    wav.len()
                                )
                            } else {
                                String::new()
                            };
                            let _=write!(socket,"HTTP/1.1 {status}\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n{content_range}Connection: close\r\n\r\n",wav.len()-start);
                            if !request.starts_with("HEAD") {
                                let _ = socket.write_all(&wav[start..]);
                            }
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        let mut tuner = super::Tuner::default();
        tuner.country = Some("AU".into());
        tuner.stations.push(super::Station {
            name: "QA radio".into(),
            url: format!("http://{address}/tone.wav"),
            country: "AU".into(),
            genre: "Test".into(),
            codec: "WAV".into(),
        });
        let result = tuner.tune(0, 0.);
        let start = Instant::now();
        while result.is_ok() && !tuner.playing() && start.elapsed() < Duration::from_secs(12) {
            tuner.tick();
            if tuner.station().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let playing = tuner.playing();
        let message = tuner.message.clone();
        // The sink is muted, but the analyser receives the actual filtered PCM.
        let measure = |tuner: &super::Tuner| {
            std::thread::sleep(Duration::from_millis(350));
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut peak = 0.0_f32;
            while Instant::now() < deadline {
                peak = peak.max(tuner.visual.lock().unwrap().rms);
                std::thread::sleep(Duration::from_millis(30));
            }
            peak
        };
        let flat = measure(&tuner);
        tuner.dsp.lock().unwrap().bands[4] = -12.;
        let cut = measure(&tuner);
        tuner.dsp.lock().unwrap().bands[4] = 12.;
        let boost = measure(&tuner);
        tuner.stop();
        stopped.store(true, Ordering::Relaxed);
        server.join().unwrap();
        assert!(
            result.is_ok() && playing,
            "WinRT radio: {result:?}, {message}"
        );
        println!("Radio EQ RMS flat={flat:.5}, cut={cut:.5}, boost={boost:.5}");
        assert!(flat > 0.005, "Radio did not deliver audible PCM: {flat}");
        assert!(
            cut < flat * 0.5 && boost > flat * 2.,
            "Radio EQ did not affect PCM"
        );
    }
}
