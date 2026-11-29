use crate::{
    audio::{Dsp, Engine, FREQUENCIES},
    database::Database,
    library::{self, Playlist, Scan, Track},
    stereo,
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
const VIEWS: [&str; 16] = [
    "Now Playing",
    "All Songs",
    "Artists",
    "Albums",
    "Genres",
    "Recently Added",
    "Recently Played",
    "Playlists",
    "Favourites",
    "Queue",
    "Equalizer",
    "Audio",
    "Illumination",
    "Tuner",
    "Radio Presets",
    "Bluetooth",
];
const FOLDER_REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const BOOT_SECONDS: f32 = 3.0;
const SHUTDOWN_SECONDS: f32 = 1.3;
const PRESETS: [(&str, [f32; 10]); 5] = [
    ("Flat", [0.; 10]),
    ("Super Bass", [8., 7., 5., 2., 0., 0., 0., 1., 2., 3.]),
    ("Powerful", [5., 4., 2., 0., -1., 0., 2., 3., 4., 5.]),
    ("Natural", [2., 1., 0., 0., 0., 0., 0., 1., 2., 2.]),
    ("Vocal", [-3., -2., -1., 1., 3., 5., 4., 2., 0., -1.]),
];
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RadioShortcut {
    key: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
}
impl RadioShortcut {
    fn label(&self) -> String {
        format!(
            "{}{}{}{}",
            if self.ctrl { "Ctrl+" } else { "" },
            if self.alt { "Alt+" } else { "" },
            if self.shift { "Shift+" } else { "" },
            self.key
        )
    }
    fn from_event(key: egui::Key, modifiers: egui::Modifiers) -> Option<Self> {
        if !(modifiers.ctrl || modifiers.alt) || modifiers.mac_cmd || key == egui::Key::Escape {
            return None;
        }
        let shortcut = Self {
            key: key.name().into(),
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
        };
        shortcut.virtual_key().map(|_| shortcut)
    }
    fn virtual_key(&self) -> Option<u32> {
        let bytes = self.key.as_bytes();
        if bytes.len() == 1 && (bytes[0].is_ascii_uppercase() || bytes[0].is_ascii_digit()) {
            return Some(bytes[0] as u32);
        }
        self.key
            .strip_prefix('F')
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| (1..=24).contains(n) && *n != 12)
            .map(|n| 0x6f + n)
    }
}
enum HotkeyEvent {
    Pressed(RadioShortcut),
    Registration(Vec<RadioShortcut>),
}
struct RadioHotkeys {
    commands: std::sync::mpsc::Sender<Vec<RadioShortcut>>,
    events: Receiver<HotkeyEvent>,
    registered: Vec<RadioShortcut>,
    unavailable: Vec<RadioShortcut>,
}
impl RadioHotkeys {
    fn new(ctx: egui::Context) -> Self {
        use std::sync::mpsc;
        let (commands, changes) = mpsc::channel::<Vec<RadioShortcut>>();
        let (notifications, events) = mpsc::channel();
        std::thread::spawn(move || {
            use windows::Win32::UI::{
                Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS},
                WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
            };
            let mut active: Vec<(i32, RadioShortcut)> = Vec::new();
            let mut message = MSG::default();
            loop {
                match changes.recv_timeout(Duration::from_millis(25)) {
                    Ok(shortcuts) => {
                        for (id, _) in active.drain(..) {
                            let _ = unsafe { UnregisterHotKey(None, id) };
                        }
                        // Discard queued presses belonging to the old registration set.
                        while unsafe {
                            PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
                        }
                        .as_bool()
                        {}
                        let mut unavailable = Vec::new();
                        for (index, shortcut) in shortcuts.into_iter().enumerate() {
                            let id = index as i32 + 1;
                            let modifiers = HOT_KEY_MODIFIERS(
                                0x4000
                                    | u32::from(shortcut.alt)
                                    | (u32::from(shortcut.ctrl) << 1)
                                    | (u32::from(shortcut.shift) << 2),
                            );
                            let success = shortcut.virtual_key().is_some_and(|vk| {
                                unsafe { RegisterHotKey(None, id, modifiers, vk) }.is_ok()
                            });
                            if success {
                                active.push((id, shortcut));
                            } else {
                                unavailable.push(shortcut);
                            }
                        }
                        let _ = notifications.send(HotkeyEvent::Registration(unavailable));
                        ctx.request_repaint();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                while unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
                    .as_bool()
                {
                    if let Some((_, shortcut)) =
                        active.iter().find(|(id, _)| *id == message.wParam.0 as i32)
                    {
                        let _ = notifications.send(HotkeyEvent::Pressed(shortcut.clone()));
                        ctx.request_repaint();
                    }
                }
            }
            for (id, _) in active {
                let _ = unsafe { UnregisterHotKey(None, id) };
            }
        });
        Self {
            commands,
            events,
            registered: Vec::new(),
            unavailable: Vec::new(),
        }
    }
    fn sync(&mut self, shortcuts: Vec<RadioShortcut>) {
        if self.registered != shortcuts {
            self.registered = shortcuts.clone();
            let _ = self.commands.send(shortcuts);
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct RadioPreset {
    name: String,
    country: String,
    url: String,
    shortcut: Option<RadioShortcut>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    volume: f32,
    mute: bool,
    shuffle: bool,
    repeat: u8,
    eq: String,
    dsp: Dsp,
    lcd: [u8; 3],
    button: [u8; 3],
    brightness: f32,
    night: bool,
    stop_on_power: bool,
    visual: u8,
    source: bool,
    always_on_top: bool,
    lcd_background: [u8; 3],
    led_left: [u8; 3],
    led_right: [u8; 3],
    led_mode: u8,
    led_speed: f32,
    led_brightness: f32,
    led_enabled: bool,
    visual_color: [u8; 3],
    visual_follow_lcd: bool,
    mechanical_sounds: bool,
    radio_auto_location: bool,
    auto_update: bool,
    welcome_text: String,
    auto_demo: bool,
    demo_delay: u64,
    radio_presets: Vec<RadioPreset>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.7,
            mute: false,
            shuffle: false,
            repeat: 0,
            eq: "Flat".into(),
            dsp: Dsp::default(),
            lcd: [50, 207, 255],
            button: [240, 38, 54],
            brightness: 1.,
            night: false,
            stop_on_power: false,
            visual: 0,
            source: false,
            always_on_top: false,
            lcd_background: [2, 12, 19],
            led_left: [255, 25, 48],
            led_right: [255, 25, 48],
            led_mode: 0,
            led_speed: 1.,
            led_brightness: 0.8,
            led_enabled: true,
            visual_color: [50, 207, 255],
            visual_follow_lcd: true,
            mechanical_sounds: true,
            radio_auto_location: true,
            auto_update: true,
            welcome_text: "RETRO  /  R-06".into(),
            auto_demo: false,
            demo_delay: 60,
            radio_presets: Vec::new(),
        }
    }
}
#[derive(Clone)]
struct Disc {
    name: String,
    tracks: Vec<String>,
    art: Option<crate::disc_art::DiscArt>,
}

struct DiscChange {
    started: Instant,
    eject: bool,
    outgoing: Option<Disc>,
    incoming: Option<(Disc, usize)>,
}

impl DiscChange {
    fn phase(&self, elapsed: f32) -> (&'static str, f32) {
        const EJECT_TIME: f32 = 2.35;
        const INSERT_TIME: f32 = 2.55;
        const READ_TIME: f32 = 1.35;
        if self.eject && elapsed < EJECT_TIME {
            return ("EJECT", elapsed / EJECT_TIME);
        }
        let elapsed = elapsed - if self.eject { EJECT_TIME } else { 0. };
        if self.incoming.is_none() {
            ("DONE", 1.)
        } else if elapsed < INSERT_TIME {
            ("INSERT", elapsed / INSERT_TIME)
        } else if elapsed < INSERT_TIME + READ_TIME {
            ("READING DISC", (elapsed - INSERT_TIME) / READ_TIME)
        } else {
            ("DONE", 1.)
        }
    }
    fn display(&self) -> (&'static str, f32) {
        self.phase(self.started.elapsed().as_secs_f32())
    }
}

/// Random playback order indexed into the unchanged disc or queue.
#[derive(Default)]
struct ShuffleOrder {
    queue: Vec<String>,
    order: Vec<usize>,
}
impl ShuffleOrder {
    fn next(&mut self, queue: &[String], current: Option<usize>, step: isize, ended: bool, repeat: u8) -> Option<usize> {
        if queue.is_empty() {
            return None;
        }
        if self.queue != queue {
            self.queue = queue.to_vec();
            self.order = (0..queue.len()).collect();
            self.order.shuffle(&mut rand::thread_rng());
            if let Some(position) = self.order.iter().position(|&i| Some(i) == current) {
                self.order.swap(0, position);
            }
        }
        let Some(position) = self.order.iter().position(|&i| Some(i) == current) else {
            return self.order.first().copied();
        };
        if step < 0 && position == 0 {
            return None;
        }
        let next = position as isize + step;
        if next >= self.order.len() as isize && ended && repeat == 0 {
            return None;
        }
        Some(self.order[next.rem_euclid(self.order.len() as isize) as usize])
    }
}

pub struct App {
    db: Database,
    tracks: Vec<Track>,
    playlists: Vec<Playlist>,
    history: Vec<String>,
    favorites: Vec<String>,
    queue: Vec<String>,
    folders: Vec<PathBuf>,
    settings: Settings,
    engine: Engine,
    view: String,
    group: Option<String>,
    current: Option<String>,
    queue_index: Option<usize>,
    shuffle_order: ShuffleOrder,
    generation: u64,
    ended_generation: Option<u64>,
    power: bool,
    power_transition: Option<Instant>,
    last_activity: Instant,
    demo_started: Option<Instant>,
    update_intro: Option<(String, Instant)>,
    display_mode: usize,
    search: String,
    sort: usize,
    status: String,
    scan: Option<Receiver<Scan>>,
    auto_scan: bool,
    last_folder_scan: Instant,
    pending_imports: Vec<PathBuf>,
    folder_sync_status: String,
    scanned: usize,
    errors: usize,
    playlist_name: String,
    rename: String,
    art: Option<(String, egui::TextureHandle)>,
    playlist_art: Option<(String, Vec<String>, crate::disc_art::DiscArt)>,
    last_save: Instant,
    dirty: bool,
    tuner: crate::receiver::Tuner,
    bluetooth: crate::receiver::Bluetooth,
    radio_mode: bool,
    radio_search: String,
    radio_favorites_only: bool,
    radio_capture: Option<usize>,
    radio_hotkeys: RadioHotkeys,
    pending_radio: Option<RadioPreset>,
    bluetooth_mode: bool,
    drawer_open: bool,
    updater: crate::updater::Updater,
    window_aspect: crate::window_shape::WindowAspect,
    window_size: Option<Vec2>,
    window_size_changed: Instant,
    resize_corrected: bool,
    media_controls: Option<crate::media_controls::MediaControls>,
    media_initialized: bool,
    pinned: bool,
    disc: Option<Disc>,
    disc_change: Option<DiscChange>,
    disc_sound_phase: Option<&'static str>,
}
fn previous_release(current: &str, saved: &str, helper: Option<&str>, existing: bool) -> Option<String> {
    let current = crate::updater::version(current)?;
    let older = |value: &str| crate::updater::version(value).is_some_and(|v| v < current);
    if let Some(source) = helper.filter(|source| older(source)) {
        return Some(source.to_owned());
    }
    if older(saved) {
        return Some(saved.to_owned());
    }
    if saved.is_empty() && existing {
        return Some("unknown".into());
    }
    None
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let dirs = directories::ProjectDirs::from("", "Retro Audio", "Pioneer Retro")
            .ok_or("Local data directory unavailable")?;
        let data_dir = std::env::var_os("PIONEER_RETRO_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs.data_local_dir().to_path_buf());
        std::fs::create_dir_all(&data_dir)?;
        let existing = data_dir.join("library.sqlite").is_file();
        let db = Database::open(&data_dir.join("library.sqlite"))?;
        let last_version: String = db.load("running_version");
        let current_version = env!("CARGO_PKG_VERSION");
        let from_helper = std::env::var("PIONEER_RETRO_UPDATED_FROM").ok();
        let previous = previous_release(current_version, &last_version, from_helper.as_deref(), existing);
        let settings: Settings = db.load("settings");
        let engine = Engine::new(settings.dsp.clone());
        engine.volume(if settings.mute { 0. } else { settings.volume });
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgb(16, 17, 20);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(37, 40, 46);
        style.visuals.selection.bg_fill = Color32::from_rgb(20, 79, 105);
        cc.egui_ctx.set_style(style);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_zoom_factor(0.8);
        let tuner = crate::receiver::Tuner::new(engine.dsp.clone(), engine.spectrum.clone());
        let mut app = Self {
            tracks: db.tracks()?,
            playlists: db.load("playlists"),
            history: db.load("history"),
            favorites: db.load("favorites"),
            queue: db.load("queue"),
            folders: db.load("folders"),
            db,
            settings,
            engine,
            view: "Now Playing".into(),
            group: None,
            current: None,
            queue_index: None,
            shuffle_order: ShuffleOrder::default(),
            generation: 0,
            ended_generation: None,
            power: true,
            power_transition: Some(Instant::now()),
            last_activity: Instant::now(),
            demo_started: None,
            update_intro: previous.map(|version| (version, Instant::now())),
            display_mode: 0,
            search: String::new(),
            sort: 0,
            status: "Ready • Import files or a folder".into(),
            scan: None,
            auto_scan: false,
            last_folder_scan: Instant::now(),
            pending_imports: Vec::new(),
            folder_sync_status: "Folder discs automatically refresh every 15 seconds.".into(),
            scanned: 0,
            errors: 0,
            playlist_name: String::new(),
            rename: String::new(),
            art: None,
            playlist_art: None,
            last_save: Instant::now(),
            dirty: false,
            tuner,
            bluetooth: Default::default(),
            radio_mode: false,
            radio_search: String::new(),
            radio_favorites_only: false,
            radio_capture: None,
            radio_hotkeys: RadioHotkeys::new(cc.egui_ctx.clone()),
            pending_radio: None,
            bluetooth_mode: false,
            drawer_open: false,
            updater: Default::default(),
            window_aspect: Default::default(),
            window_size: None,
            window_size_changed: Instant::now(),
            resize_corrected: false,
            media_controls: None,
            media_initialized: false,
            pinned: false,
            disc: None,
            disc_change: None,
            disc_sound_phase: None,
        };
        app.db.save("running_version", &current_version)?;
        if app.update_intro.is_some() {
            app.engine.probe_audio();
            if app.settings.mechanical_sounds { app.engine.mechanism("STARTUP"); }
        }
        app.start_folder_refresh();
        if app.settings.radio_auto_location {
            app.tuner.detect();
        }
        Ok(app)
    }
    fn save(&mut self) {
        let result = (|| {
            self.db.save("settings", &self.settings)?;
            self.db.save("playlists", &self.playlists)?;
            self.db.save("history", &self.history)?;
            self.db.save("favorites", &self.favorites)?;
            self.db.save("queue", &self.queue)?;
            self.db.save("folders", &self.folders)
        })();
        if let Err(e) = result as rusqlite::Result<()> {
            self.status = e.to_string()
        }
        self.dirty = false;
        self.last_save = Instant::now()
    }
    fn change(&mut self) {
        self.dirty = true;
        self.engine.volume(if self.settings.mute {
            0.
        } else {
            self.settings.volume
        });
        self.tuner.volume(if self.settings.mute {
            0.
        } else {
            self.settings.volume
        });
        if let Some(relay) = &self.bluetooth.relay {
            relay.volume(if self.settings.mute {
                0.
            } else {
                self.settings.volume
            });
        }
        *self.engine.dsp.lock().unwrap() = self.settings.dsp.clone();
    }
    fn show(&mut self, v: &str) {
        if v != "Radio Presets" {
            self.radio_capture = None;
        }
        self.view = v.into();
        self.group = None;
    }
    fn start_folder_refresh(&mut self) {
        self.last_folder_scan = Instant::now();
        if self.folders.is_empty() || self.scan.is_some() {
            return;
        }
        self.auto_scan = true;
        self.scanned = 0;
        self.errors = 0;
        let known = self.tracks.iter().map(|t| t.path.clone()).collect();
        self.scan = Some(library::scan(self.folders.clone(), known));
        self.folder_sync_status = "Checking saved folders...".into();
    }
    fn sync_folder(&mut self, folder: PathBuf, paths: std::collections::HashSet<String>) {
        if !self.folders.contains(&folder) {
            return;
        }
        if !library::sync_folder_disc(&mut self.playlists, &folder, &self.tracks, &paths) {
            return;
        }
        let playlist = self
            .playlists
            .iter()
            .find(|p| p.folder.as_ref() == Some(&folder))
            .unwrap();
        if let Some(disc) = self.disc.as_mut().filter(|d| d.name == playlist.name) {
            disc.tracks = playlist.tracks.clone();
            disc.art = None;
            self.queue = disc.tracks.clone();
            self.queue_index = self
                .current
                .as_ref()
                .and_then(|p| self.queue.iter().position(|t| t == p));
        }
        if let Some(change) = &mut self.disc_change {
            if let Some((disc, index)) = &mut change.incoming {
                if disc.name == playlist.name {
                    let selected = disc.tracks.get(*index).cloned();
                    disc.tracks = playlist.tracks.clone();
                    disc.art = None;
                    *index = selected
                        .and_then(|p| disc.tracks.iter().position(|t| *t == p))
                        .unwrap_or(0);
                    if disc.tracks.is_empty() {
                        change.incoming = None;
                    }
                }
            }
        }
        self.dirty = true;
    }
    fn visible_disc(&self) -> Option<&Disc> {
        self.disc.as_ref().or_else(|| {
            self.disc_change.as_ref().and_then(|change| {
                if change.display().0 == "EJECT" { change.outgoing.as_ref() }
                else { change.incoming.as_ref().map(|(disc, _)| disc) }
            })
        })
    }
    fn loaded_disc_name(&self) -> String {
        self.visible_disc().map(|d| d.name.clone()).unwrap_or_default()
    }
    fn clear_disc(&mut self) {
        if self.disc.take().is_some() || self.disc_change.is_some() {
            self.shuffle_order = ShuffleOrder::default();
            self.disc_change = None;
            self.disc_sound_phase = None;
            self.engine.stop_mechanism();
            self.engine.stop();
            self.generation += 1;
            self.current = None;
            self.queue.clear();
            self.queue_index = None;
            self.dirty = true;
        }
    }
    fn load_disc(&mut self, name: String, tracks: Vec<String>, index: usize) {
        self.pending_radio = None;
        if tracks.get(index).is_none() {
            self.status = "Disc has no tracks".into();
            return;
        }
        self.shuffle_order = ShuffleOrder::default();
        if self
            .disc
            .as_ref()
            .is_some_and(|d| d.name == name && d.tracks == tracks)
            && self.disc_change.is_none()
        {
            self.queue_index = Some(index);
            self.play(tracks[index].clone(), true);
            self.show("Now Playing");
            return;
        }
        let eject = self.disc.is_some()
            || self
                .disc_change
                .as_ref()
                .is_some_and(|c| c.display().0 == "READING DISC");
        let outgoing = self.visible_disc().cloned();
        self.clear_disc();
        self.engine.stop();
        self.generation += 1;
        self.current = None;
        self.queue.clear();
        self.queue_index = None;
        self.tuner.stop();
        self.bluetooth.disconnect();
        self.radio_mode = false;
        self.bluetooth_mode = false;
        self.wake();
        self.disc_change = Some(DiscChange {
            started: Instant::now(),
            eject,
            outgoing,
            incoming: Some((Disc { name, tracks, art: None }, index)),
        });
        self.show("Now Playing");
        self.dirty = true;
    }
    fn eject_disc(&mut self) {
        if self.disc.is_none() && self.disc_change.is_none() {
            return;
        }
        let outgoing = self.visible_disc().cloned();
        self.clear_disc();
        self.disc_change = Some(DiscChange {
            started: Instant::now(),
            eject: true,
            outgoing,
            incoming: None,
        });
        self.status = "Ejecting disc".into();
        self.show("Now Playing");
    }
    fn disc_tick(&mut self) {
        let Some(phase) = self.disc_change.as_ref().map(|c| c.display().0) else {
            return;
        };
        if self.disc_sound_phase != Some(phase) {
            self.disc_sound_phase = Some(phase);
            if self.settings.mechanical_sounds && self.power && phase != "DONE" {
                self.engine.mechanism(phase);
            } else {
                self.engine.stop_mechanism();
            }
        }
        if phase != "DONE" {
            return;
        }
        self.disc_sound_phase = None;
        if let Some((disc, index)) = self.disc_change.take().and_then(|c| c.incoming) {
            self.queue = disc.tracks.clone();
            self.queue_index = Some(index);
            self.disc = Some(disc);
            self.play(self.queue[index].clone(), true);
        } else {
            self.status = "No disc".into();
        }
    }
    fn start_scan(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.scan.is_some() {
            self.pending_imports.extend(paths);
            self.status = "Import queued while checking folders".into();
            return;
        }
        for path in &paths {
            if path.is_dir() {
                let root = path.canonicalize().unwrap_or_else(|_| path.clone());
                if !self
                    .folders
                    .iter()
                    .any(|f| f.canonicalize().unwrap_or_else(|_| f.clone()) == root)
                {
                    self.folders.push(root);
                }
            }
        }
        self.dirty = true;
        self.auto_scan = false;
        self.scanned = 0;
        self.errors = 0;
        self.scan = Some(library::scan(paths, Default::default()));
        self.status = "Scanning…".into()
    }
    fn scan_tick(&mut self) {
        let mut done = false;
        for _ in 0..20 {
            let Some(rx) = &self.scan else { break };
            match rx.try_recv() {
                Ok(Scan::Progress(p)) => {
                    if !self.auto_scan {
                        self.status = format!("Scanning {p} • {} indexed", self.scanned)
                    }
                }
                Ok(Scan::Track(mut t)) => {
                    if let Some(existing) = self.tracks.iter().find(|e| e.path == t.path) {
                        t.added = existing.added;
                    }
                    match self.db.upsert(&t) {
                        Ok(()) => {
                            if let Some(existing) =
                                self.tracks.iter_mut().find(|e| e.path == t.path)
                            {
                                *existing = t;
                            } else {
                                self.tracks.push(t);
                            }
                            self.playlist_art = None;
                            if let Some(disc) = &mut self.disc { disc.art = None; }
                            if let Some((disc, _)) = self.disc_change.as_mut().and_then(|c| c.incoming.as_mut()) { disc.art = None; }
                            self.scanned += 1;
                        }
                        Err(e) => {
                            self.errors += 1;
                            if !self.auto_scan {
                                self.status = e.to_string();
                            }
                        }
                    }
                }
                Ok(Scan::Error(e)) => {
                    self.errors += 1;
                    if !self.auto_scan {
                        self.status = e;
                    }
                }
                Ok(Scan::FolderComplete(folder, paths)) => self.sync_folder(folder, paths),
                Ok(Scan::Done) => {
                    done = true;
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.errors += 1;
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.scan = None;
            self.last_folder_scan = Instant::now();
            self.folder_sync_status = if self.errors == 0 {
                "Folder discs up to date. Automatic refresh every 15 seconds.".into()
            } else {
                "Some files or folders were unavailable. Incomplete folders will be retried.".into()
            };
            if !self.auto_scan {
                self.status = format!(
                    "Scan complete • {} indexed • {} errors",
                    self.scanned, self.errors
                );
            }
            if !self.pending_imports.is_empty() {
                let paths = std::mem::take(&mut self.pending_imports);
                self.start_scan(paths);
            }
        } else if self.scan.is_none() && self.last_folder_scan.elapsed() >= FOLDER_REFRESH_INTERVAL
        {
            self.start_folder_refresh();
        }
    }
    fn get(&self, p: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.path == p)
    }
    fn filtered(&self) -> Vec<String> {
        let mut list: Vec<&Track> = match self.view.as_str() {
            "Favourites" => self.favorites.iter().filter_map(|p| self.get(p)).collect(),
            "Recently Played" => self.history.iter().filter_map(|p| self.get(p)).collect(),
            "Queue" => self.queue.iter().filter_map(|p| self.get(p)).collect(),
            "Playlists" => self
                .group
                .as_ref()
                .and_then(|g| self.playlists.iter().find(|p| &p.name == g))
                .map(|p| p.tracks.iter().filter_map(|x| self.get(x)).collect())
                .unwrap_or_default(),
            _ => self.tracks.iter().collect(),
        };
        let query = self.search.to_lowercase();
        list.retain(|t| {
            [&t.title, &t.artist, &t.album, &t.genre]
                .iter()
                .any(|s| s.to_lowercase().contains(&query))
        });
        if let Some(g) = &self.group {
            match self.view.as_str() {
                "Artists" => list.retain(|t| &t.artist == g),
                "Albums" => list.retain(|t| &t.album == g),
                "Genres" => list.retain(|t| &t.genre == g),
                _ => {}
            }
        }
        if !matches!(
            self.view.as_str(),
            "Queue" | "Playlists" | "Recently Played"
        ) {
            if self.view == "Recently Added" || self.sort == 3 {
                list.sort_by_key(|t| std::cmp::Reverse(t.added))
            } else {
                list.sort_by_cached_key(|t| match self.sort {
                    1 => t.artist.to_lowercase(),
                    2 => t.album.to_lowercase(),
                    _ => t.title.to_lowercase(),
                })
            }
        }
        list.into_iter().map(|t| t.path.clone()).collect()
    }
    fn play(&mut self, path: String, keep_queue: bool) {
        self.pending_radio = None;
        if self.disc_change.is_some() || !keep_queue {
            self.clear_disc();
        }
        self.bluetooth.disconnect();
        self.bluetooth_mode = false;
        self.tuner.stop();
        self.radio_mode = false;
        if !keep_queue {
            self.shuffle_order = ShuffleOrder::default();
            self.queue = self.filtered();
            if !self.queue.contains(&path) {
                self.queue.insert(0, path.clone())
            }
            self.queue_index = self.queue.iter().position(|p| p == &path)
        } else if self.queue_index.and_then(|i| self.queue.get(i)) != Some(&path) {
            self.queue_index = self.queue.iter().position(|p| p == &path)
        }
        self.wake();
        self.generation += 1;
        self.ended_generation = None;
        self.engine.load(path.clone(), self.generation);
        self.current = Some(path.clone());
        self.history.retain(|p| p != &path);
        self.history.insert(0, path.clone());
        self.history.truncate(100);
        self.status = format!(
            "Loading {}",
            self.get(&path).map(|t| t.title.as_str()).unwrap_or(&path)
        );
        self.dirty = true;
    }
    fn radio_preset_index(&self, station: &crate::receiver::Station) -> Option<usize> {
        self.settings
            .radio_presets
            .iter()
            .position(|p| p.country == station.country && p.url == station.url)
    }
    fn favorite_radio(&mut self, index: usize) {
        let Some(station) = self.tuner.stations.get(index) else {
            return;
        };
        if let Some(i) = self.radio_preset_index(station) {
            self.settings.radio_presets.remove(i);
        } else {
            self.settings.radio_presets.push(RadioPreset {
                name: station.name.clone(),
                country: station.country.clone(),
                url: station.url.clone(),
                shortcut: None,
            });
        }
        self.radio_capture = None;
        self.dirty = true;
    }
    fn tune_preset(&mut self, preset: RadioPreset) {
        if let Some(index) = self.tuner.eligible_index(&preset.country, &preset.url) {
            self.tune(index);
        } else if self.tuner.locating.is_some() {
            self.status = format!("Waiting for location before tuning {}", preset.name);
            self.pending_radio = Some(preset);
        } else {
            self.status = format!("{} unavailable in your detected country", preset.name);
        }
    }
    fn radio_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let mut handled = false;
        while let Ok(event) = self.radio_hotkeys.events.try_recv() {
            match event {
                HotkeyEvent::Registration(unavailable) => {
                    self.radio_hotkeys.unavailable = unavailable
                }
                HotkeyEvent::Pressed(shortcut) if self.radio_capture.is_none() => {
                    if let Some(preset) = self
                        .settings
                        .radio_presets
                        .iter()
                        .find(|p| p.shortcut.as_ref() == Some(&shortcut))
                        .cloned()
                    {
                        self.tune_preset(preset);
                        handled = true;
                    }
                }
                HotkeyEvent::Pressed(_) => {}
            }
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat: false,
                ..
            } = event
            else {
                continue;
            };
            if let Some(index) = self.radio_capture {
                if key == egui::Key::Escape {
                    self.radio_capture = None;
                    return true;
                }
                let Some(shortcut) = RadioShortcut::from_event(key, modifiers) else {
                    self.status =
                        "Use Ctrl/Alt + letter, number or F-key (except F12). Esc cancels.".into();
                    return true;
                };
                if self
                    .settings
                    .radio_presets
                    .iter()
                    .enumerate()
                    .any(|(i, p)| i != index && p.shortcut.as_ref() == Some(&shortcut))
                {
                    self.status = "That shortcut is already assigned.".into();
                    return true;
                }
                if let Some(p) = self.settings.radio_presets.get_mut(index) {
                    self.status = format!("{} assigned to {}", shortcut.label(), p.name);
                    p.shortcut = Some(shortcut);
                    self.dirty = true;
                }
                self.radio_capture = None;
                return true;
            }
            if !ctx.wants_keyboard_input() {
                // Fall back to focused input only if Windows rejected global registration.
                if let Some(shortcut) = RadioShortcut::from_event(key, modifiers) {
                    if self.radio_hotkeys.unavailable.contains(&shortcut) {
                        if let Some(p) = self
                            .settings
                            .radio_presets
                            .iter()
                            .find(|p| p.shortcut.as_ref() == Some(&shortcut))
                            .cloned()
                        {
                            self.tune_preset(p);
                            return true;
                        }
                    }
                }
            }
        }
        handled || self.radio_capture.is_some()
    }
    fn tune(&mut self, index: usize) {
        self.pending_radio = None;
        if !self
            .tuner
            .stations
            .get(index)
            .is_some_and(|s| self.tuner.country.as_deref() == Some(s.country.as_str()))
        {
            self.status = "Station unavailable in your detected country".into();
            return;
        }
        self.clear_disc();
        self.bluetooth.disconnect();
        self.bluetooth_mode = false;
        self.engine.stop();
        self.radio_mode = true;
        self.wake();
        self.status = match self.tuner.tune(
            index,
            if self.settings.mute {
                0.
            } else {
                self.settings.volume
            },
        ) {
            Ok(()) => "Connecting to radio…".into(),
            Err(e) => e,
        };
    }
    fn next(&mut self, step: isize, ended: bool) {
        if self.disc_change.is_some() {
            return;
        }
        if self.bluetooth_mode {
            return;
        }
        if self.radio_mode {
            if !ended {
                if let Some(i) = self.tuner.step_index(step) {
                    self.tune(i);
                }
            }
            return;
        }
        if self.queue.is_empty() && self.disc.is_none() {
            self.queue = self.tracks.iter().map(|t| t.path.clone()).collect()
        }
        if self.queue.is_empty() {
            return;
        }
        if ended && self.settings.repeat == 2 && self.queue_index.is_some() {
            if let Some(p) = self.current.clone() {
                self.play(p, true)
            }
            return;
        }
        let len = self.queue.len();
        let mut next = self
            .queue_index
            .map(|i| i as isize + step)
            .unwrap_or(if step > 0 { 0 } else { len as isize - 1 });
        if self.settings.shuffle {
            let Some(index) = self.shuffle_order.next(&self.queue, self.queue_index, step, ended, self.settings.repeat) else {
                if ended {
                    self.status = "Queue complete".into();
                }
                return;
            };
            next = index as isize;
        }
        if next < 0 || next >= len as isize {
            if ended && self.settings.repeat == 0 {
                self.status = "Queue complete".into();
                return;
            }
            next = next.rem_euclid(len as isize)
        }
        self.queue_index = Some(next as usize);
        self.play(self.queue[next as usize].clone(), true)
    }
    fn wake(&mut self) {
        if !self.power {
            self.power = true;
            self.power_transition = Some(Instant::now());
        }
    }
    fn power_progress(&self) -> Option<f32> {
        self.power_transition
            .map(|start| {
                let duration = if self.power {
                    BOOT_SECONDS
                } else {
                    SHUTDOWN_SECONDS
                };
                (start.elapsed().as_secs_f32() / duration).clamp(0., 1.)
            })
            .filter(|p| *p < 1.)
    }
    fn toggle(&mut self) {
        if self.disc_change.is_some() {
            return;
        }
        if !self.power {
            self.wake();
            return;
        }
        if self.bluetooth_mode {
            return;
        }
        if self.radio_mode {
            if self.tuner.has_player() {
                self.tuner.toggle();
            } else if let Some(i) = self.tuner.selected.or_else(|| self.tuner.step_index(1)) {
                self.tune(i);
            }
            return;
        }
        if self.current.is_some() {
            self.engine.toggle()
        } else if let Some(p) = self
            .filtered()
            .first()
            .cloned()
            .or_else(|| self.tracks.first().map(|t| t.path.clone()))
        {
            self.play(p, false)
        } else {
            self.status = "Import music to begin".into()
        }
    }
    fn fav(&mut self, p: String) {
        if self.favorites.contains(&p) {
            self.favorites.retain(|x| x != &p)
        } else {
            self.favorites.push(p)
        }
        self.dirty = true
    }
    fn action(&mut self, a: &str) {
        match a {
            "power" => {
                self.pending_radio = None;
                self.power = !self.power;
                self.power_transition = Some(Instant::now());
                if !self.power {
                    if self.disc_change.is_some() {
                        self.clear_disc();
                    }
                    self.tuner.stop();
                    self.bluetooth.disconnect();
                }
                if !self.power && self.settings.stop_on_power {
                    self.engine.stop()
                } else if !self.power {
                    self.engine.pause()
                }
            }
            "source" => {
                self.pending_radio = None;
                self.clear_disc();
                if self.bluetooth_mode {
                    self.bluetooth.disconnect();
                    self.bluetooth_mode = false;
                    self.settings.source = false;
                    self.show("Now Playing");
                } else if self.radio_mode {
                    self.tuner.stop();
                    self.radio_mode = false;
                    self.bluetooth_mode = true;
                    self.show("Bluetooth");
                } else if self.settings.source {
                    self.engine.pause();
                    self.radio_mode = true;
                    self.show("Tuner");
                } else {
                    self.settings.source = true;
                    self.show("All Songs");
                }
            }
            "display" => self.display_mode = (self.display_mode + 1) % 3,
            "band" => {
                self.settings.visual = (self.settings.visual % stereo::VISUALS.len() as u8 + 1)
                    % stereo::VISUALS.len() as u8
            }
            "play" => self.toggle(),
            "stop" => {
                self.pending_radio = None;
                if self.disc_change.is_some() {
                    self.clear_disc();
                }
                self.engine.stop();
                self.tuner.stop();
                self.bluetooth.disconnect();
            }
            "eject" => self.eject_disc(),
            "prev" => {
                if self.disc_change.is_some() {
                    return;
                }
                if self.bluetooth_mode {
                    return;
                }
                if self.radio_mode {
                    self.next(-1, false);
                } else if self.engine.snapshot().pos > 3. {
                    self.engine.seek(0.)
                } else {
                    self.next(-1, false)
                }
            }
            "next" => self.next(1, false),
            "repeat" => self.settings.repeat = (self.settings.repeat + 1) % 3,
            "shuffle" => {
                self.settings.shuffle = !self.settings.shuffle;
                self.shuffle_order = ShuffleOrder::default();
            }
            "mute" => self.settings.mute = !self.settings.mute,
            "fav" => {
                if self.radio_mode {
                    if let Some(i) = self.tuner.selected {
                        self.favorite_radio(i);
                    }
                } else if let Some(p) = self.current.clone() {
                    self.fav(p)
                }
            }
            _ => self.show(a),
        }
        self.change()
    }
    fn color(&self, rgb: [u8; 3]) -> Color32 {
        let b = self.settings.brightness * if self.settings.night { 0.55 } else { 1. };
        Color32::from_rgb(
            (rgb[0] as f32 * b) as u8,
            (rgb[1] as f32 * b) as u8,
            (rgb[2] as f32 * b) as u8,
        )
    }
    fn face(&mut self, ui: &mut egui::Ui) -> Rect {
        let snap = self.engine.snapshot();
        let transition = self.disc_change.as_ref().map(|c| c.display());
        let power_progress = self.power_progress();
        let illumination = match (self.power, power_progress) {
            (true, Some(p)) => (p * 5.).clamp(0., 1.),
            (false, Some(p)) => (1. - p).clamp(0., 1.),
            (true, None) => 1.,
            (false, None) => 0.,
        };
        let lcd = self.color(self.settings.lcd);
        let button = Color32::from(egui::lerp(
            egui::Rgba::from(Color32::from_gray(105))
                ..=egui::Rgba::from(self.color(self.settings.button)),
            illumination,
        ));
        let time = ui.input(|i| i.time) as f32;
        let playing = self.power
            && !self.settings.mute
            && ((!self.radio_mode && !self.bluetooth_mode && snap.playing)
                || (self.bluetooth_mode && self.bluetooth.relay.is_some())
                || (self.radio_mode && self.tuner.playing()));
        let visual = if playing {
            self.engine.spectrum.lock().unwrap().clone()
        } else {
            Default::default()
        };
        let intensity = if self.settings.led_enabled {
            self.settings.led_brightness
                * self.settings.brightness
                * if self.settings.night { 0.55 } else { 1. }
                * illumination
        } else {
            0.
        };
        let led = |rgb, offset| {
            stereo::light(
                rgb,
                if self.demo_started.is_some() || self.update_intro.is_some() { 2 } else { self.settings.led_mode },
                time,
                self.settings.led_speed,
                (visual.rms * 4.).min(1.),
                intensity,
                offset,
            )
        };
        let leds = [
            led(self.settings.led_left, 0.),
            led(self.settings.led_right, 0.45),
        ];
        let visual_color = if self.settings.visual_follow_lcd {
            lcd
        } else {
            self.color(self.settings.visual_color)
        };
        let frame = egui::Frame::new()
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(2.0_f32, Color32::TRANSPARENT))
            .corner_radius(7)
            .inner_margin(8);
        let mut disc_opening = None;
        let cabinet_rect =
            Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 298.));
        stereo::cabinet(ui.painter(), cabinet_rect, leds);
        frame.show(ui, |ui| {
            let w = ui.available_width();
            ui.horizontal(|ui| {
                let (trim, drag) = ui.allocate_exact_size(
                    Vec2::new((w - 112.).max(100.), 20.),
                    egui::Sense::click_and_drag(),
                );
                let p = ui.painter();
                p.rect_filled(trim, 3., Color32::from_rgb(9, 10, 13));
                p.rect_stroke(
                    trim,
                    3.,
                    Stroke::new(1_f32, Color32::from_gray(67)),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    trim.left_center() + Vec2::new(8., 0.),
                    Align2::LEFT_CENTER,
                    "RETRO   /   R-06 RGB",
                    FontId::proportional(12.),
                    Color32::from_gray(195),
                );
                p.text(
                    trim.right_center() - Vec2::new(8., 0.),
                    Align2::RIGHT_CENTER,
                    "DIGITAL AUDIO RECEIVER",
                    FontId::proportional(10.),
                    Color32::from_gray(125),
                );
                if drag.drag_started()
                    || (drag.is_pointer_button_down_on()
                        && ui.input(|i| i.pointer.primary_pressed()))
                {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                drag.on_hover_text("Drag the receiver around your desktop");
                if stereo::activated(
                    &stereo::key(
                        ui,
                        "PIN",
                        Vec2::new(38., 20.),
                        button,
                        self.settings.always_on_top,
                    )
                    .on_hover_text("Keep receiver above other windows"),
                ) {
                    self.settings.always_on_top = !self.settings.always_on_top;
                    self.dirty = true;
                }
                if stereo::activated(
                    &stereo::key(ui, "-", Vec2::new(24., 20.), button, false)
                        .on_hover_text("Minimize"),
                ) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                if stereo::activated(
                    &stereo::key(ui, "X", Vec2::new(24., 20.), button, false)
                        .on_hover_text("Close receiver"),
                ) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.add_space(3.);
            ui.horizontal(|ui| {
                let (slot, response) =
                    ui.allocate_exact_size(Vec2::new(w - 82., 36.), egui::Sense::click());
                let p = ui.painter();
                let opening = stereo::disc_slot(
                    p,
                    slot,
                    lcd,
                    self.power || power_progress.is_some(),
                    transition.is_some(),
                    self.disc.is_some(),
                );
                disc_opening = Some(opening);
                if response.on_hover_text("Open CD library").clicked() {
                    self.show("Playlists");
                }
                if stereo::activated(&stereo::key(
                    ui,
                    "EJECT",
                    Vec2::new(70., 36.),
                    button,
                    self.disc.is_some(),
                )) {
                    self.action("eject");
                }
            });
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    for (label, act) in [
                        ("PWR / OFF", "power"),
                        ("SOURCE", "source"),
                        ("DISP / SCRL", "display"),
                        ("FUNC", "Audio"),
                        ("VIS / BAND", "band"),
                        ("ESC / BACK", "Now Playing"),
                    ] {
                        if stereo::activated(&stereo::key(
                            ui,
                            label,
                            Vec2::new(86., 23.),
                            button,
                            false,
                        )) {
                            self.action(act)
                        }
                    }
                });
                let screen_w = (w - 86. - 136. - ui.spacing().item_spacing.x * 2.).max(220.);
                let (r, _) =
                    ui.allocate_exact_size(Vec2::new(screen_w, 155.), egui::Sense::hover());
                stereo::lcd_frame(
                    ui,
                    r,
                    lcd,
                    self.color(self.settings.lcd_background),
                    self.power || power_progress.is_some(),
                );
                if let Some(progress) = self.power_progress() {
                    stereo::power_display(ui.painter(), r, lcd, self.power, progress, &self.settings.welcome_text);
                } else if let Some((previous, started)) = &self.update_intro {
                    stereo::update_display(ui.painter(), r, lcd, previous, (started.elapsed().as_secs_f32() - BOOT_SECONDS).max(0.), snap.audio_ready, self.tracks.len());
                } else if let Some(started) = self.demo_started {
                    stereo::showroom_display(ui.painter(), r, lcd, started.elapsed().as_secs_f32());
                } else if self.power {
                    let p = ui.painter().with_clip_rect(r.shrink(8.));
                    let inner = r.shrink(12.);
                    let track = if self.radio_mode || self.bluetooth_mode {
                        None
                    } else {
                        self.current.as_ref().and_then(|x| self.get(x)).cloned()
                    };
                    let format = track
                        .as_ref()
                        .map(|t| format!("{}  {:.1}kHz", t.format, t.sample_rate as f32 / 1000.))
                        .unwrap_or("—".into());
                    let flags = format!(
                        "{} {} {} {}",
                        if self.bluetooth_mode {
                            "BT"
                        } else if self.radio_mode {
                            if self.tuner.playing() {
                                "LIVE"
                            } else {
                                "PAUSE"
                            }
                        } else if transition.is_some() {
                            "BUSY"
                        } else if snap.playing {
                            "PLAY"
                        } else {
                            "PAUSE"
                        },
                        if self.settings.repeat == 2 {
                            "RPT1"
                        } else if self.settings.repeat == 1 {
                            "RPT"
                        } else {
                            ""
                        },
                        if self.settings.shuffle { "RDM" } else { "" },
                        self.settings.eq
                    );
                    p.text(
                        inner.left_top(),
                        Align2::LEFT_TOP,
                        format!(
                            "{}  {}   {}",
                            if self.bluetooth_mode {
                                "BLUETOOTH"
                            } else if self.radio_mode {
                                "TUNER"
                            } else if self.disc.is_some() || transition.is_some() {
                                "CD"
                            } else if self.settings.source {
                                "LIBRARY"
                            } else {
                                "USB"
                            },
                            format,
                            flags
                        ),
                        FontId::monospace(11.),
                        lcd,
                    );
                    let clock = chrono::Local::now().format("%H:%M").to_string();
                    p.text(
                        inner.right_top(),
                        Align2::RIGHT_TOP,
                        clock,
                        FontId::monospace(10.),
                        lcd,
                    );
                    let mut text_x = inner.left();
                    if let Some(t) = &track {
                        if !t.art.is_empty() {
                            if self.art.as_ref().map(|a| &a.0) != Some(&t.path) {
                                if let Ok(im) = image::load_from_memory(&t.art) {
                                    let im = im.into_rgba8();
                                    let sz = [im.width() as usize, im.height() as usize];
                                    let tex = ui.ctx().load_texture(
                                        "artwork",
                                        egui::ColorImage::from_rgba_unmultiplied(sz, &im),
                                        egui::TextureOptions::LINEAR,
                                    );
                                    self.art = Some((t.path.clone(), tex));
                                }
                            }
                            if let Some((path, tex)) = &self.art {
                                if path == &t.path {
                                    let a = Rect::from_min_size(
                                        Pos2::new(inner.left(), inner.top() + 28.),
                                        Vec2::splat(42.),
                                    );
                                    p.image(
                                        tex.id(),
                                        a,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                        Color32::WHITE,
                                    );
                                    text_x += 49.
                                }
                            }
                        }
                    }
                    let title = if let Some((phase, _)) = transition {
                        phase.into()
                    } else if self.bluetooth_mode {
                        "PHONE AUDIO".into()
                    } else if self.radio_mode {
                        self.tuner
                            .station()
                            .map(|s| s.name.clone())
                            .unwrap_or("TUNER".into())
                    } else if let Some(t) = &track {
                        [&t.title, &t.artist, &t.album][self.display_mode].to_uppercase()
                    } else {
                        "NO TRACK".into()
                    };
                    let spec_width = screen_w * 0.37;
                    let clip = Rect::from_min_max(
                        Pos2::new(text_x, inner.top() + 20.),
                        Pos2::new(inner.right() - spec_width - 8., inner.top() + 48.),
                    );
                    let galley = p.layout_no_wrap(title, FontId::monospace(22.), lcd);
                    let over = (galley.size().x - clip.width()).max(0.);
                    let progress = (ui.input(|i| i.time) as f32 * 0.2).fract();
                    let shift = if over > 0. {
                        over * (1. - (progress * 2. - 1.).abs())
                    } else {
                        0.
                    };
                    p.with_clip_rect(clip).galley(
                        Pos2::new(text_x - shift, clip.top()),
                        galley,
                        lcd,
                    );
                    let disc_name = self.loaded_disc_name();
                    let (artist, album) = if let Some((phase, _)) = transition {
                        (
                            disc_name.as_str(),
                            match phase {
                                "EJECT" => "UNLOADING DISC",
                                "INSERT" => "LOADING DISC",
                                _ => "READING TRACK INDEX",
                            },
                        )
                    } else if self.bluetooth_mode {
                        (self.bluetooth.message.as_str(), "WINDOWS AUDIO")
                    } else if self.radio_mode {
                        (
                            self.tuner.message.as_str(),
                            self.tuner.station().map(|s| s.genre.as_str()).unwrap_or(""),
                        )
                    } else {
                        track
                            .as_ref()
                            .map(|t| (t.artist.as_str(), t.album.as_str()))
                            .unwrap_or(("IMPORT YOUR MUSIC", ""))
                    };
                    let small_clip = Rect::from_min_max(
                        Pos2::new(text_x, inner.top() + 48.),
                        Pos2::new(inner.right() - spec_width - 8., inner.top() + 82.),
                    );
                    let sp = p.with_clip_rect(small_clip);
                    sp.text(
                        Pos2::new(text_x, inner.top() + 49.),
                        Align2::LEFT_TOP,
                        artist,
                        FontId::monospace(12.),
                        lcd,
                    );
                    sp.text(
                        Pos2::new(text_x, inner.top() + 64.),
                        Align2::LEFT_TOP,
                        album,
                        FontId::monospace(12.),
                        lcd,
                    );
                    let graph = Rect::from_min_max(
                        Pos2::new(inner.right() - spec_width, inner.top() + 18.),
                        Pos2::new(inner.right(), inner.bottom() - 36.),
                    );
                    if let Some((phase, progress)) = transition {
                        stereo::disc_status(&p, graph, lcd, phase, progress, time);
                    } else {
                        stereo::visualizer(
                            &p,
                            graph,
                            &visual,
                            self.settings.visual,
                            visual_color,
                            time,
                        );
                    }
                    if ui
                        .interact(graph, ui.id().with("visual-mode"), egui::Sense::click())
                        .on_hover_text("Click to cycle visualizers")
                        .clicked()
                    {
                        self.action("band");
                    }
                    let duration = if transition.is_some() || self.radio_mode || self.bluetooth_mode
                    {
                        0.
                    } else if snap.duration > 0. {
                        snap.duration
                    } else {
                        track.as_ref().map(|t| t.duration).unwrap_or(0.)
                    };
                    let fmt = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
                    p.text(
                        Pos2::new(inner.left(), inner.bottom() - 34.),
                        Align2::LEFT_TOP,
                        if self.bluetooth_mode || self.radio_mode {
                            "LIVE SOURCE".into()
                        } else if let Some((_, progress)) = transition {
                            format!("{:02}%   CD MECHANISM", (progress * 100.) as u32)
                        } else if let Some(disc) = &self.disc {
                            format!(
                                "TRK {:02}/{:02}    {}",
                                self.queue_index.map_or(0, |i| i + 1),
                                disc.tracks.len(),
                                fmt(snap.pos)
                            )
                        } else {
                            format!(
                                "TRK {:02}     {}",
                                track
                                    .as_ref()
                                    .map(|t| if t.number > 0 {
                                        t.number
                                    } else {
                                        self.queue_index.unwrap_or(0) as u32 + 1
                                    })
                                    .unwrap_or(0),
                                fmt(snap.pos)
                            )
                        },
                        FontId::monospace(12.),
                        lcd,
                    );
                    p.text(
                        Pos2::new(inner.right(), inner.bottom() - 34.),
                        Align2::RIGHT_TOP,
                        if self.radio_mode || self.bluetooth_mode {
                            "LIVE".into()
                        } else if let Some(change) = &self.disc_change {
                            change
                                .incoming
                                .as_ref()
                                .map(|(d, _)| format!("{:02} TRACKS", d.tracks.len()))
                                .unwrap_or_default()
                        } else {
                            fmt(duration)
                        },
                        FontId::monospace(12.),
                        lcd,
                    );
                    let seek = Rect::from_min_size(
                        Pos2::new(inner.left(), inner.bottom() - 14.),
                        Vec2::new(inner.width(), 12.),
                    );
                    let sr = ui.interact(seek, ui.id().with("seek"), egui::Sense::click_and_drag());
                    p.rect_filled(seek, 3., Color32::from_black_alpha(180));
                    p.rect_stroke(
                        seek,
                        3.,
                        Stroke::new(1_f32, lcd.gamma_multiply(0.30)),
                        egui::StrokeKind::Inside,
                    );
                    let fraction = if let Some((_, progress)) = transition {
                        progress
                    } else if duration > 0. {
                        (snap.pos / duration).clamp(0., 1.)
                    } else {
                        0.
                    };
                    p.rect_filled(
                        Rect::from_min_size(
                            seek.min,
                            Vec2::new(seek.width() * fraction, seek.height()),
                        ),
                        3.,
                        lcd,
                    );
                    if (sr.clicked() || sr.drag_stopped()) && duration > 0. {
                        if let Some(pos) = sr.interact_pointer_pos() {
                            self.engine.seek(
                                ((pos.x - seek.left()) / seek.width()).clamp(0., 1.) * duration,
                            )
                        }
                    }
                }
                ui.vertical(|ui| {
                    ui.set_width(136.);
                    ui.vertical_centered(|ui| {
                        let kr = stereo::knob(
                            ui,
                            self.settings.volume,
                            if self.settings.led_enabled && illumination > 0. {
                                leds[0]
                            } else {
                                button
                            },
                        );
                        if kr.clicked() {
                            self.action("mute")
                        }
                        if kr.dragged() {
                            let d = ui.input(|i| i.pointer.delta());
                            self.settings.volume =
                                (self.settings.volume + (d.x - d.y) * 0.004).clamp(0., 1.);
                            self.settings.mute = false;
                            self.change()
                        }
                        if kr.hovered() {
                            let scroll = ui.input(|i| i.raw_scroll_delta.y);
                            if scroll != 0. {
                                self.settings.volume =
                                    (self.settings.volume + scroll.signum() * 0.03).clamp(0., 1.);
                                self.settings.mute = false;
                                self.change()
                            }
                        }
                        ui.colored_label(
                            button,
                            if self.settings.mute {
                                "MUTE".into()
                            } else {
                                format!("VOL {:02}", (self.settings.volume * 100.).round() as u32)
                            },
                        );
                    });
                    ui.horizontal(|ui| {
                        for (label, act) in if self.radio_mode {
                            [("TUNE -", "prev"), ("TUNE +", "next")]
                        } else {
                            [("◀◀", "prev"), ("▶▶", "next")]
                        } {
                            if stereo::activated(&stereo::key(
                                ui,
                                label,
                                Vec2::new(64., 22.),
                                button,
                                false,
                            )) {
                                self.action(act)
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (label, act) in [("EQ", "Equalizer"), ("RGB", "Illumination")] {
                            if stereo::activated(&stereo::key(
                                ui,
                                label,
                                Vec2::new(64., 22.),
                                button,
                                false,
                            )) {
                                self.action(act)
                            }
                        }
                    });
                });
            });
            ui.add_space(4.);
            ui.horizontal(|ui| {
                let size = Vec2::new((w - ui.spacing().item_spacing.x * 5.) / 6., 28.);
                let favorite = if self.radio_mode {
                    self.tuner
                        .station()
                        .is_some_and(|s| self.radio_preset_index(s).is_some())
                } else {
                    self.current
                        .as_ref()
                        .is_some_and(|p| self.favorites.contains(p))
                };
                for (label, act, active) in [
                    ("1  PLAY / PAUSE", "play", playing),
                    ("2  STOP", "stop", false),
                    ("3  RPT", "repeat", self.settings.repeat > 0),
                    ("4  SHUFFLE", "shuffle", self.settings.shuffle),
                    ("5  FAV", "fav", favorite),
                    if self.radio_mode {
                        ("6  PRESETS", "Radio Presets", false)
                    } else {
                        ("6  QUEUE", "Queue", false)
                    },
                ] {
                    if stereo::activated(&stereo::key(ui, label, size, button, active)) {
                        self.action(act)
                    }
                }
            });
            let (strip, response) = ui.allocate_exact_size(Vec2::new(w, 9.), egui::Sense::click());
            if let Some(progress) = power_progress {
                stereo::power_led_strip(ui.painter(), strip, leds, self.power, progress);
            } else if let Some(start) = self.demo_started.or_else(|| self.update_intro.as_ref().map(|(_, start)| *start)) {
                stereo::showroom_led_strip(ui.painter(), strip, start.elapsed().as_secs_f32(), intensity);
            } else {
                stereo::led_strip(ui.painter(), strip, leds);
            }
            if response.on_hover_text("Customize RGB lighting").clicked() {
                self.show("Illumination");
            }
            ui.horizontal(|ui| {
                ui.small("R-06   /   MOSFET DIGITAL AUDIO");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(16.);
                    ui.small("10 BAND EQ  /  RGB");
                });
            });
        });
        if let (Some(opening), Some(change)) = (disc_opening, self.disc_change.as_mut()) {
            let (phase, progress) = change.display();
            let disc = match phase {
                "EJECT" => change.outgoing.as_mut(),
                "INSERT" => change.incoming.as_mut().map(|(d, _)| d),
                _ => None,
            };
            if let Some(disc) = disc {
                let art = disc.art.get_or_insert_with(|| crate::disc_art::DiscArt::new(ui.ctx(), &disc.name, &disc.tracks, &self.tracks));
                stereo::disc_overlay(ui.ctx(), opening, phase, progress, art);
            }
        }
        cabinet_rect.shrink(1.)
    }
    fn panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for v in VIEWS.into_iter().chain(["System", "Updates"]) {
                if ui.selectable_label(self.view == v, v).clicked() {
                    self.show(v)
                }
            }
        });
        ui.separator();
        if !matches!(
            self.view.as_str(),
            "Equalizer"
                | "Audio"
                | "Illumination"
                | "System"
                | "Updates"
                | "Bluetooth"
                | "Tuner"
                | "Radio Presets"
        ) {
            ui.horizontal_wrapped(|ui| {
                if ui.button("+ FILES").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Audio", &["mp3", "wav", "flac", "aac", "ogg", "m4a"])
                        .pick_files()
                    {
                        self.start_scan(p)
                    }
                }
                if ui.button("+ FOLDER").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.start_scan(vec![p])
                    }
                }
                if ui.button("RESCAN").clicked() {
                    self.start_scan(self.folders.clone())
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(if self.view == "Tuner" {
                            "Search stations"
                        } else {
                            "Search library"
                        })
                        .desired_width(180.),
                );
                egui::ComboBox::from_id_salt("sort")
                    .selected_text(["Title", "Artist", "Album", "Added"][self.sort])
                    .show_ui(ui, |ui| {
                        for (i, v) in ["Title", "Artist", "Album", "Added"].iter().enumerate() {
                            ui.selectable_value(&mut self.sort, i, *v);
                        }
                    });
            });
            ui.separator();
        }
        match self.view.as_str() {
            "Tuner" => {
                ui.heading("Internet radio");
                ui.label("Location identifies your country on this device. Providers may independently restrict playback.");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.tuner.locating.is_none(),
                            egui::Button::new("Detect my country"),
                        )
                        .clicked()
                    {
                        self.tuner.detect();
                    }
                    if ui.button("Clear location").clicked() {
                        self.tuner.clear();
                        self.pending_radio = None;
                        self.settings.radio_auto_location = false;
                        self.dirty = true;
                    }
                    if ui.button("Windows location settings").clicked() {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg("ms-settings:privacy-location")
                            .spawn();
                    }
                });
                ui.label(format!(
                    "{}  {}",
                    self.tuner.country.as_deref().unwrap_or(""),
                    self.tuner.message
                ));
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.radio_search)
                            .hint_text("Search stations")
                            .desired_width(180.),
                    );
                    ui.checkbox(&mut self.radio_favorites_only, "Favourites only");
                    if ui.button("TUNE -").clicked() {
                        if let Some(i) = self.tuner.step_index(-1) {
                            self.tune(i);
                        }
                    }
                    if ui.button("TUNE +").clicked() {
                        if let Some(i) = self.tuner.step_index(1) {
                            self.tune(i);
                        }
                    }
                    if ui.button("Radio presets").clicked() {
                        self.show("Radio Presets");
                    }
                });
                let q = self.radio_search.to_lowercase();
                let indices: Vec<_> = self
                    .tuner
                    .stations
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| {
                        (!self.radio_favorites_only || self.radio_preset_index(s).is_some())
                            && format!("{} {}", s.name, s.genre)
                                .to_lowercase()
                                .contains(&q)
                    })
                    .map(|(i, _)| i)
                    .collect();
                ui.small(format!("{} matching stations", indices.len()));
                let mut chosen = None;
                let mut favorite = None;
                egui::ScrollArea::vertical().show_rows(ui, 26., indices.len(), |ui, range| {
                    for row in range {
                        let i = indices[row];
                        let s = &self.tuner.stations[i];
                        ui.horizontal(|ui| {
                            if ui
                                .button(if self.tuner.selected == Some(i) {
                                    "TUNED"
                                } else {
                                    "TUNE"
                                })
                                .clicked()
                            {
                                chosen = Some(i);
                            }
                            if ui
                                .selectable_label(self.radio_preset_index(s).is_some(), "FAV")
                                .clicked()
                            {
                                favorite = Some(i);
                            }
                            ui.label(&s.name);
                            ui.small(format!("{}  {}", s.codec, s.genre));
                        });
                    }
                });
                if let Some(i) = favorite {
                    self.favorite_radio(i);
                }
                if let Some(i) = chosen {
                    self.tune(i);
                }
                return;
            }
            "Radio Presets" => {
                ui.heading("Radio favourites and hotkeys");
                if ui
                    .checkbox(
                        &mut self.settings.radio_auto_location,
                        "Detect country automatically on startup",
                    )
                    .changed()
                {
                    self.dirty = true;
                    if self.settings.radio_auto_location {
                        self.tuner.detect();
                    }
                }
                ui.label("Star stations in the tuner. Assign Ctrl/Alt + letter, number or F-key to tune even when the receiver is in the background.");
                if ui.button("Browse local stations").clicked() {
                    self.show("Tuner");
                }
                if let Some(i) = self.tuner.selected {
                    if self
                        .tuner
                        .station()
                        .is_some_and(|s| self.radio_preset_index(s).is_none())
                        && ui.button("Add current station").clicked()
                    {
                        self.favorite_radio(i);
                    }
                }
                if self.settings.radio_presets.is_empty() {
                    ui.label("No saved stations yet.");
                }
                let mut remove = None;
                let mut tune = None;
                for (i, preset) in self.settings.radio_presets.iter_mut().enumerate() {
                    let eligible = self
                        .tuner
                        .eligible_index(&preset.country, &preset.url)
                        .is_some();
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(eligible, egui::Button::new("TUNE"))
                            .clicked()
                        {
                            tune = Some(preset.clone());
                        }
                        ui.strong(&preset.name);
                        ui.small(&preset.country);
                        if !eligible {
                            ui.small("Unavailable here");
                        }
                        let caption = if self.radio_capture == Some(i) {
                            "Press shortcut (Esc cancels)".into()
                        } else {
                            preset
                                .shortcut
                                .as_ref()
                                .map(|s| s.label())
                                .unwrap_or_else(|| "Set hotkey".into())
                        };
                        if ui.button(caption).clicked() {
                            self.radio_capture = Some(i);
                        }
                        if preset
                            .shortcut
                            .as_ref()
                            .is_some_and(|s| self.radio_hotkeys.unavailable.contains(s))
                        {
                            ui.small("Windows hotkey unavailable; choose another");
                        }
                        if ui.button("Clear key").clicked() {
                            preset.shortcut = None;
                            self.radio_capture = None;
                            self.dirty = true;
                        }
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.settings.radio_presets.remove(i);
                    self.radio_capture = None;
                    self.dirty = true;
                }
                if let Some(p) = tune {
                    self.tune_preset(p);
                }
                return;
            }
            "Bluetooth" => {
                egui::ScrollArea::vertical().max_height(ui.available_height().max(100.)).show(ui, |ui| {
                ui.heading("Bluetooth audio receiver");
                ui.label("Pair your phone with Windows, scan for compatible devices, then connect to receive phone audio through your PC.");
                ui.horizontal(|ui| {
                    if ui.button("Windows Bluetooth settings").clicked() {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg("ms-settings:bluetooth")
                            .spawn();
                    }
                    if ui
                        .add_enabled(
                            !self.bluetooth.busy(),
                            egui::Button::new("Scan paired devices"),
                        )
                        .clicked()
                    {
                        self.bluetooth.scan();
                    }
                    if ui
                        .add_enabled(!self.bluetooth.busy(), egui::Button::new("Disconnect"))
                        .clicked()
                    {
                        self.bluetooth.disconnect();
                    }
                });
                ui.label(&self.bluetooth.message);
                let mut selected = None;
                for (id, name) in &self.bluetooth.devices {
                    if ui
                        .add_enabled(
                            !self.bluetooth.busy(),
                            egui::Button::new(format!("Connect to {name}")),
                        )
                        .clicked()
                    {
                        selected = Some(id.clone());
                    }
                }
                if let Some(id) = selected {
                    self.pending_radio = None;
                    self.clear_disc();
                    self.engine.stop();
                    self.tuner.stop();
                    self.radio_mode = false;
                    self.bluetooth_mode = true;
                    self.bluetooth.connect(id);
                    self.wake();
                }
                ui.separator();
                ui.label("Discord / app audio relay");
                ui.small("Relays only the Bluetooth input through RETRO. Select a separate virtual output if Windows playback sounds doubled.");
                if ui.button("Refresh audio endpoints").clicked() { self.bluetooth.refresh_relay_devices(); }
                let active = self.bluetooth.relay.is_some();
                ui.add_enabled_ui(!active, |ui| {
                    egui::ComboBox::from_id_salt("bt_relay_input").selected_text(self.bluetooth.relay_input.as_deref().unwrap_or("Select phone audio input")).show_ui(ui, |ui| {
                        for name in &self.bluetooth.relay_inputs {
                            ui.selectable_value(&mut self.bluetooth.relay_input, Some(name.clone()), name);
                        }
                    });
                    egui::ComboBox::from_id_salt("bt_relay_output").selected_text(self.bluetooth.relay_output.as_deref().unwrap_or("Default Windows output")).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.bluetooth.relay_output, None, "Default Windows output");
                        for name in &self.bluetooth.relay_outputs {
                            ui.selectable_value(&mut self.bluetooth.relay_output, Some(name.clone()), name);
                        }
                    });
                });
                if active {
                    if ui.button("Stop app audio relay").clicked() { self.bluetooth.relay = None; }
                } else if ui.add_enabled(self.bluetooth.connected() && self.bluetooth.relay_input.is_some(), egui::Button::new("Start app audio relay")).clicked() {
                    let result = crate::relay::Relay::start(
                        self.bluetooth.relay_input.as_deref().unwrap(),
                        self.bluetooth.relay_output.as_deref(),
                        if self.settings.mute { 0. } else { self.settings.volume },
                        self.engine.dsp.clone(), self.engine.spectrum.clone(),
                    );
                    match result {
                        Ok(relay) => { self.bluetooth.relay = Some(relay); self.bluetooth.relay_error.clear(); }
                        Err(e) => self.bluetooth.relay_error = e,
                    }
                }
                if let Some(relay) = &self.bluetooth.relay {
                    ui.add(egui::ProgressBar::new(relay.peak()).text("Phone input level"));
                    if relay.received_samples() == 0 {
                        ui.small("Waiting for phone audio packets. Start playback on the connected phone.");
                    }
                    ui.small("Share the RETRO application in Discord with sound enabled.");
                }
                if !self.bluetooth.relay_error.is_empty() { ui.label(&self.bluetooth.relay_error); }
                ui.separator();
                });
                return;
            }
            "Equalizer" => {
                let source = if self.bluetooth_mode {
                    match &self.bluetooth.relay {
                        Some(relay) if relay.received_samples() > 0 => "Bluetooth app relay ? EQ active on relay output",
                        Some(_) => "Bluetooth relay waiting for phone audio ? Windows direct audio bypasses EQ",
                        None => "Bluetooth direct playback bypasses EQ ? start the app audio relay in Bluetooth",
                    }
                } else if self.radio_mode {
                    "Internet radio ? EQ applied to app audio"
                } else {
                    "Local playback ? EQ applied to app audio"
                };
                ui.small(source);
                ui.horizontal_wrapped(|ui| {
                    for (name, bands) in PRESETS {
                        if ui
                            .selectable_label(self.settings.eq == name, name)
                            .clicked()
                        {
                            self.settings.eq = name.into();
                            self.settings.dsp.bands = bands;
                            self.change()
                        }
                    }
                });
                ui.add_space(4.);
                let mut changed = false;
                let column =
                    ((ui.available_width() - 9. * ui.spacing().item_spacing.x) / 10.).max(32.);
                ui.horizontal(|ui| {
                    for (i, f) in FREQUENCIES.iter().enumerate() {
                        ui.allocate_ui_with_layout(
                            Vec2::new(column, 132.),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                let gain = &mut self.settings.dsp.bands[i];
                                ui.label(format!("{:+.0} dB", *gain));
                                let response = ui.add(
                                    egui::Slider::new(gain, -12.0..=12.0)
                                        .vertical()
                                        .step_by(1.)
                                        .show_value(false),
                                );
                                changed |= response.changed();
                                if response.double_clicked() {
                                    *gain = 0.;
                                    changed = true;
                                }
                                ui.small(if *f >= 1000. {
                                    format!("{}k", f / 1000.)
                                } else {
                                    format!("{f}")
                                });
                            },
                        );
                    }
                });
                if changed {
                    self.settings.eq = "Custom".into();
                    self.change();
                }
                return;
            }
            "Audio" => {
                let s = &mut self.settings.dsp;
                let mut changed = false;
                egui::Grid::new("audio").num_columns(2).show(ui, |ui| {
                    for (label, val, range) in [
                        ("Bass", &mut s.bass, -12.0..=12.0),
                        ("Treble", &mut s.treble, -12.0..=12.0),
                        ("Balance", &mut s.balance, -100.0..=100.0),
                        ("Fader (stereo attenuation)", &mut s.fader, -100.0..=100.0),
                        ("Sub bass", &mut s.sub, -12.0..=12.0),
                        ("High-pass Hz", &mut s.hp, 20.0..=500.0),
                        ("Low-pass Hz", &mut s.lp, 1000.0..=20000.0),
                    ] {
                        ui.label(label);
                        changed |= ui.add(egui::Slider::new(val, range)).changed();
                        ui.end_row();
                    }
                    changed |= ui.checkbox(&mut s.loudness, "Loudness").changed();
                });
                if changed {
                    self.change()
                }
                return;
            }
            "Illumination" => {
                ui.heading("Illumination & display");
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    for (name, l, b) in [
                        ("Ice / red", [50, 207, 255], [255, 25, 48]),
                        ("Amber", [255, 174, 50], [255, 100, 15]),
                        ("Emerald", [64, 255, 140], [40, 210, 90]),
                        ("Violet", [195, 120, 255], [235, 50, 255]),
                        ("White", [230, 240, 255], [225, 235, 255]),
                    ] {
                        if ui.button(name).clicked() {
                            self.settings.lcd = l;
                            self.settings.button = b;
                            self.settings.led_left = b;
                            self.settings.led_right = b;
                            self.settings.led_mode = 0;
                            self.settings.visual_follow_lcd = true;
                            changed = true;
                        }
                    }
                });
                ui.separator();
                egui::Grid::new("rgb-zones")
                    .num_columns(2)
                    .spacing([16., 7.])
                    .show(ui, |ui| {
                        for (label, rgb) in [
                            ("LCD foreground", &mut self.settings.lcd),
                            ("LCD background", &mut self.settings.lcd_background),
                            ("Button backlight", &mut self.settings.button),
                            ("Left LEDs / knob", &mut self.settings.led_left),
                            ("Right LEDs", &mut self.settings.led_right),
                            ("Visualizer colour", &mut self.settings.visual_color),
                        ] {
                            ui.label(label);
                            changed |= ui.color_edit_button_srgb(rgb).changed();
                            ui.end_row();
                        }
                    });
                changed |= ui
                    .checkbox(
                        &mut self.settings.visual_follow_lcd,
                        "Visualizer follows LCD colour",
                    )
                    .changed();
                changed |= ui
                    .checkbox(&mut self.settings.led_enabled, "RGB accent lighting")
                    .changed();
                ui.horizontal_wrapped(|ui| {
                    ui.label("LED effect");
                    for (i, name) in stereo::LIGHT_MODES.iter().enumerate() {
                        changed |= ui
                            .selectable_value(&mut self.settings.led_mode, i as u8, *name)
                            .changed();
                    }
                });
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.settings.led_speed, 0.2..=3.)
                            .text("Animation speed"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.settings.led_brightness, 0.0..=1.)
                            .text("LED intensity"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.settings.brightness, 0.2..=1.)
                            .text("Master brightness"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(&mut self.settings.night, "Night mode")
                    .changed();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Display animation");
                    for (i, name) in stereo::VISUALS.iter().enumerate() {
                        changed |= ui
                            .selectable_value(&mut self.settings.visual, i as u8, *name)
                            .changed();
                    }
                });
                if changed {
                    self.change();
                }
                return;
            }
            "Updates" => {
                let previous = self.settings.auto_update;
                let restart = self.updater.ui(ui, &mut self.settings.auto_update);
                if previous != self.settings.auto_update { self.dirty = true; }
                if restart {
                    self.save();
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return;
            }
            "System" => {
                if ui.button("Software update center").clicked() { self.show("Updates"); }
                if ui.button("Radio favourites and hotkeys").clicked() {
                    self.show("Radio Presets");
                }
                if ui
                    .checkbox(&mut self.settings.mechanical_sounds, "CD mechanism sounds")
                    .changed()
                {
                    if !self.settings.mechanical_sounds {
                        self.engine.stop_mechanism();
                    }
                    self.dirty = true;
                }
                if ui
                    .checkbox(&mut self.settings.stop_on_power, "Power off stops track")
                    .changed()
                {
                    self.change()
                }
                ui.separator();
                ui.label("Showroom and startup");
                ui.horizontal(|ui| {
                    ui.label("Welcome text");
                    if ui.add(egui::TextEdit::singleline(&mut self.settings.welcome_text).char_limit(24)).changed() {
                        self.dirty = true;
                    }
                });
                if ui.checkbox(&mut self.settings.auto_demo, "Automatic showroom when idle").changed() {
                    self.dirty = true;
                }
                if ui.add(egui::Slider::new(&mut self.settings.demo_delay, 15..=300).suffix(" s").text("Idle delay")).changed() {
                    self.dirty = true;
                }
                let idle = !self.engine.snapshot().playing && !self.tuner.playing()
                    && self.bluetooth.relay.is_none() && self.disc_change.is_none();
                if ui.add_enabled(self.power && idle, egui::Button::new("Start showroom demo")).clicked() {
                    self.demo_started = Some(Instant::now());
                    self.show("Now Playing");
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Visualisation");
                    for (i, v) in stereo::VISUALS.iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.settings.visual, i as u8, *v)
                            .changed()
                        {
                            self.change()
                        }
                    }
                });
                ui.label("Space play/pause • arrows track/volume • M mute • S shuffle • R repeat • E EQ • L library • Esc back");
                return;
            }
            "Now Playing" => {
                if let Some(t) = self.current.as_ref().and_then(|p| self.get(p)) {
                    ui.heading(&t.title);
                    ui.label(format!(
                        "{} • {} • {} • {} Hz • {} kbps",
                        t.artist, t.album, t.format, t.sample_rate, t.bitrate
                    ));
                } else {
                    ui.label("No track selected. Import audio to begin.");
                }
                return;
            }
            _ => {}
        }
        if matches!(self.view.as_str(), "Artists" | "Albums" | "Genres") && self.group.is_none() {
            let mut groups: Vec<_> = self
                .filtered()
                .iter()
                .filter_map(|p| self.get(p))
                .map(|t| match self.view.as_str() {
                    "Artists" => t.artist.clone(),
                    "Albums" => t.album.clone(),
                    _ => t.genre.clone(),
                })
                .collect();
            groups.sort();
            groups.dedup();
            ui.horizontal_wrapped(|ui| {
                for g in groups {
                    if ui.button(&g).clicked() {
                        self.group = Some(g)
                    }
                }
            });
            return;
        }
        if self.view == "Playlists" {
            ui.label(&self.folder_sync_status);
            if ui.button("+ Folder disc").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    self.start_scan(vec![p]);
                }
            }
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.playlist_name);
                if ui.button("Create playlist").clicked() {
                    let n = self.playlist_name.trim();
                    if !n.is_empty() && !self.playlists.iter().any(|p| p.name == n) {
                        self.playlists.push(Playlist {
                            name: n.into(),
                            tracks: vec![],
                            folder: None,
                        });
                        self.playlist_name.clear();
                        self.dirty = true
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for p in &self.playlists {
                    if ui
                        .selectable_label(
                            self.group.as_ref() == Some(&p.name),
                            format!("CD / {} ({} tracks)", p.name, p.tracks.len()),
                        )
                        .clicked()
                    {
                        self.group = Some(p.name.clone());
                        self.rename = p.name.clone()
                    }
                }
            });
            let Some(g) = self.group.clone() else { return };
            let Some(i) = self.playlists.iter().position(|p| p.name == g) else {
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.text_edit_singleline(&mut self.rename);
                if ui.button("Rename").clicked() {
                    let n = self.rename.trim();
                    if !n.is_empty() && !self.playlists.iter().any(|p| p.name == n) {
                        if let Some(disc) = self.disc.as_mut().filter(|d| d.name == g) {
                            disc.name = n.into();
                            disc.art = None;
                        }
                        if let Some((disc, _)) = self
                            .disc_change
                            .as_mut()
                            .and_then(|c| c.incoming.as_mut())
                            .filter(|(d, _)| d.name == g)
                        {
                            disc.name = n.into();
                            disc.art = None;
                        }
                        self.playlists[i].name = n.into();
                        self.group = Some(n.into());
                        self.dirty = true
                    }
                }
                if ui.button("Delete").clicked() {
                    if let Some(folder) = &self.playlists[i].folder {
                        self.folders
                            .retain(|f| f.canonicalize().unwrap_or_else(|_| f.clone()) != *folder);
                    }
                    self.playlists.remove(i);
                    self.group = None;
                    self.dirty = true;
                    return;
                }
                if ui.selectable_label(self.settings.shuffle, if self.settings.shuffle { "Shuffle: ON" } else { "Shuffle: OFF" })
                    .on_hover_text("Shuffle playback order for the inserted disc")
                    .clicked()
                {
                    self.action("shuffle");
                }
                if ui.button("Insert disc").clicked() {
                    let disc = self.playlists[i].clone();
                    let index = if self.settings.shuffle && !disc.tracks.is_empty() {
                        rand::Rng::gen_range(&mut rand::thread_rng(), 0..disc.tracks.len())
                    } else { 0 };
                    self.load_disc(disc.name, disc.tracks, index);
                }
            });
            if self.group.is_none() {
                return;
            }
            let playlist = &self.playlists[i];
            if self.playlist_art.as_ref().is_none_or(|(name, paths, _)| *name != playlist.name || *paths != playlist.tracks) {
                let art = crate::disc_art::DiscArt::new(ui.ctx(), &playlist.name, &playlist.tracks, &self.tracks);
                self.playlist_art = Some((playlist.name.clone(), playlist.tracks.clone(), art));
            }
            if let Some((_, _, art)) = &self.playlist_art {
                ui.horizontal(|ui| {
                    stereo::disc_preview(ui, art);
                    ui.vertical(|ui| {
                        ui.heading(&art.title);
                        ui.label(&art.subtitle);
                        ui.monospace(&art.details);
                        ui.small(&art.catalogue);
                    });
                });
            }

        }
        if self.view == "Queue"
            && self.disc.is_none()
            && self.disc_change.is_none()
            && ui.button("Clear queue").clicked()
        {
            self.queue.clear();
            self.queue_index = None;
            self.shuffle_order = ShuffleOrder::default();
            self.dirty = true
        }
        if self.group.is_some()
            && self.view != "Playlists"
            && ui.button("← Back to groups").clicked()
        {
            self.group = None;
            return;
        }
        let paths = self.filtered();
        if paths.is_empty() {
            ui.label("No tracks in this view");
        }
        let raw = if self.view == "Queue" {
            Some(self.queue.clone())
        } else if self.view == "Playlists" {
            self.group
                .as_ref()
                .and_then(|g| self.playlists.iter().find(|p| &p.name == g))
                .map(|p| p.tracks.clone())
        } else {
            None
        };
        let mut offset = 0;
        let indices: Vec<usize> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let idx = raw
                    .as_ref()
                    .and_then(|v| {
                        v.iter()
                            .enumerate()
                            .skip(offset)
                            .find(|(_, p)| *p == path)
                            .map(|(n, _)| n)
                    })
                    .unwrap_or(i);
                offset = idx + 1;
                idx
            })
            .collect();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 34., paths.len(), |ui, range| {
                for row in range {
                    let path = paths[row].clone();
                    let Some(t) = self.get(&path) else { continue };
                    let title = t.title.clone();
                    let artist = t.artist.clone();
                    let album = t.album.clone();
                    let details =
                        format!("{} • {} • {} • {} Hz", title, artist, album, t.sample_rate);
                    ui.push_id(row, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("▶").clicked() {
                                if self.view == "Playlists" {
                                    if let Some(name) = self.group.clone() {
                                        self.load_disc(
                                            name,
                                            raw.clone().unwrap_or_else(|| paths.clone()),
                                            indices[row],
                                        );
                                    }
                                } else if self.view == "Queue" {
                                    self.shuffle_order = ShuffleOrder::default();
                                    self.queue_index = Some(indices[row]);
                                    self.play(path.clone(), true)
                                } else {
                                    self.play(path.clone(), false)
                                }
                            }
                            if ui
                                .button(if self.favorites.contains(&path) {
                                    "★"
                                } else {
                                    "☆"
                                })
                                .clicked()
                            {
                                self.fav(path.clone())
                            }
                            if self.disc.is_none()
                                && self.disc_change.is_none()
                                && ui.button("+ Q").clicked()
                            {
                                self.queue.push(path.clone());
                                self.dirty = true
                            }
                            let color = if self.current.as_ref() == Some(&path) {
                                self.color(self.settings.lcd)
                            } else {
                                Color32::LIGHT_GRAY
                            };
                            ui.add_sized(
                                [180., 26.],
                                egui::Label::new(egui::RichText::new(title).color(color))
                                    .truncate(),
                            )
                            .on_hover_text(details);
                            ui.add_sized([130., 26.], egui::Label::new(artist).truncate());
                            ui.add_sized([130., 26.], egui::Label::new(album).truncate());
                            if !self.playlists.is_empty() && self.view != "Playlists" {
                                ui.menu_button("+ Playlist", |ui| {
                                    for p in
                                        self.playlists.iter_mut().filter(|p| p.folder.is_none())
                                    {
                                        if ui.button(&p.name).clicked() {
                                            if !p.tracks.contains(&path) {
                                                p.tracks.push(path.clone());
                                                self.dirty = true
                                            }
                                            ui.close_menu()
                                        }
                                    }
                                });
                            }
                            if matches!(self.view.as_str(), "Queue" | "Playlists") {
                                let list = if self.view == "Queue" {
                                    if self.disc.is_none() && self.disc_change.is_none() {
                                        Some(&mut self.queue)
                                    } else {
                                        None
                                    }
                                } else {
                                    self.group
                                        .as_ref()
                                        .and_then(|g| {
                                            self.playlists.iter_mut().find(|p| &p.name == g)
                                        })
                                        .filter(|p| p.folder.is_none())
                                        .map(|p| &mut p.tracks)
                                };
                                if let Some(list) = list {
                                    let i = indices[row];
                                    if list.get(i) == Some(&path) {
                                        if ui.button("↑").clicked() && i > 0 {
                                            list.swap(i, i - 1);
                                            if self.view == "Queue" {
                                                self.queue_index = self.queue_index.map(|q| {
                                                    if q == i {
                                                        i - 1
                                                    } else if q == i - 1 {
                                                        i
                                                    } else {
                                                        q
                                                    }
                                                });
                                            }
                                            self.dirty = true
                                        }
                                        if ui.button("↓").clicked() && i + 1 < list.len() {
                                            list.swap(i, i + 1);
                                            if self.view == "Queue" {
                                                self.queue_index = self.queue_index.map(|q| {
                                                    if q == i {
                                                        i + 1
                                                    } else if q == i + 1 {
                                                        i
                                                    } else {
                                                        q
                                                    }
                                                });
                                            }
                                            self.dirty = true
                                        }
                                        if ui.button("×").clicked() {
                                            list.remove(i);
                                            if self.view == "Queue" {
                                                self.queue_index = self.queue_index.and_then(|q| {
                                                    if q >= i {
                                                        q.checked_sub(1)
                                                    } else {
                                                        Some(q)
                                                    }
                                                });
                                            }
                                            self.dirty = true
                                        }
                                    }
                                }
                            }
                        });
                        ui.separator();
                    });
                }
            });
        if self.queue_index.is_some_and(|i| i >= self.queue.len()) {
            self.queue_index = None;
        }
    }
}
impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.035, 0.039, 0.05, 1.]
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // Read the actual client size before egui starts its layout pass. Only
        // change zoom when the window width changes, never in response to hover.
        let Some(rect) = input.screen_rect else { return; };
        let size = rect.size() * ctx.zoom_factor();
        if !size.is_finite() || size.x <= 0. || size.y <= 0. { return; }
        if self.window_size.is_none_or(|previous| (size - previous).length() > 0.5) {
            self.window_size = Some(size);
            self.window_size_changed = Instant::now();
            self.resize_corrected = false;
        }
        let scale = (size.x / crate::window_shape::DESIGN_WIDTH).clamp(0.6, 1.6);
        if (ctx.zoom_factor() - scale).abs() > 0.0005 {
            ctx.set_zoom_factor(scale);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        use windows::Media::{MediaPlaybackStatus, SystemMediaTransportControlsButton as Button};
        if !self.media_initialized {
            self.media_initialized = true;
            match crate::media_controls::MediaControls::new(_frame, ctx) {
                Ok(controls) => self.media_controls = Some(controls),
                Err(error) => eprintln!("Windows media controls unavailable: {error}"),
            }
        }
        let commands = self.media_controls.as_ref().map(|controls| controls.drain()).unwrap_or_default();
        for command in commands {
            if !self.power || self.bluetooth_mode || self.disc_change.is_some() { continue; }
            match command {
                Button::Play => {
                    if self.radio_mode && self.tuner.has_player() { self.tuner.set_paused(false); }
                    else if !self.radio_mode && self.current.is_some() { self.engine.resume(); }
                    else { self.toggle(); }
                }
                Button::Pause => {
                    if self.radio_mode { self.tuner.set_paused(true); }
                    else { self.engine.pause(); }
                }
                Button::Next => self.action("next"),
                Button::Previous => self.action("prev"),
                Button::Stop => self.action("stop"),
                _ => {}
            }
        }
        if self.updater.tick(self.settings.auto_update) {
            self.status = "New software available - open Updates".into();
            if self.view == "Now Playing" { self.show("Updates"); }
        }
        self.scan_tick();
        if self.power_progress().is_none() {
            self.power_transition = None;
        }
        self.disc_tick();
        self.tuner.tick();
        if self.tuner.locating.is_none() {
            if let Some(preset) = self.pending_radio.take() {
                if self
                    .settings
                    .radio_presets
                    .iter()
                    .any(|p| p.country == preset.country && p.url == preset.url)
                {
                    self.tune_preset(preset);
                }
            }
        }
        self.bluetooth.tick();
        let snap = self.engine.snapshot();
        let activity = ctx.input(|i| i.events.iter().any(|e| matches!(e,
            egui::Event::PointerMoved(_) | egui::Event::PointerButton { pressed: true, .. }
            | egui::Event::Key { pressed: true, .. } | egui::Event::MouseWheel { .. })));
        let busy = snap.playing || self.tuner.playing() || self.bluetooth.relay.is_some()
            || self.disc_change.is_some() || !self.power;
        if activity || busy {
            self.last_activity = Instant::now();
            self.demo_started = None;
        }
        if self.update_intro.as_ref().is_some_and(|(_, start)| {
            start.elapsed().as_secs_f32() >= BOOT_SECONDS + 7. || busy
                || (activity && start.elapsed().as_secs_f32() >= BOOT_SECONDS + 1.)
        }) {
            self.update_intro = None;
            self.last_activity = Instant::now();
        }
        if self.settings.auto_demo && !busy && self.view == "Now Playing"
            && self.update_intro.is_none() && self.power_transition.is_none()
            && self.demo_started.is_none()
            && self.last_activity.elapsed().as_secs() >= self.settings.demo_delay.clamp(15, 300)
        {
            self.demo_started = Some(Instant::now());
        }
        if self.disc_change.is_none()
            && !self.radio_mode
            && !self.bluetooth_mode
            && snap.generation == self.generation
        {
            if let Some(e) = snap.error {
                self.status = e
            }
            if self.power && snap.ended && self.ended_generation != Some(self.generation) {
                self.ended_generation = Some(self.generation);
                self.next(1, true)
            }
        }
        if self.dirty && self.last_save.elapsed() > Duration::from_millis(350) {
            self.save()
        }
        if !self.radio_shortcuts(ctx)
            && !ctx.wants_keyboard_input()
            && !ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command)
        {
            for (key, action) in [
                (egui::Key::P, "power"),
                (egui::Key::Space, "play"),
                (egui::Key::ArrowLeft, "prev"),
                (egui::Key::ArrowRight, "next"),
                (egui::Key::M, "mute"),
                (egui::Key::S, "shuffle"),
                (egui::Key::R, "repeat"),
                (egui::Key::E, "Equalizer"),
                (egui::Key::L, "All Songs"),
                (egui::Key::D, "Playlists"),
                (egui::Key::Escape, "Now Playing"),
            ] {
                if ctx.input(|i| i.key_pressed(key)) {
                    self.action(action)
                }
            }
            for (key, delta) in [(egui::Key::ArrowUp, 0.05), (egui::Key::ArrowDown, -0.05)] {
                if ctx.input(|i| i.key_pressed(key)) {
                    self.settings.volume = (self.settings.volume + delta).clamp(0., 1.);
                    self.change()
                }
            }
        }
        let mut cabinet = Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(9, 10, 13))
                    .inner_margin(4),
            )
            .show(ctx, |ui| {
                ui.set_width(crate::window_shape::DESIGN_WIDTH - 8.);
                cabinet = self.face(ui);
                if self.view != "Now Playing" && self.drawer_open {
                    ui.add_space(6.);
                    egui::Frame::new()
                        .fill(Color32::from_rgb(24, 26, 31))
                        .stroke(Stroke::new(1.0_f32, Color32::from_gray(65)))
                        .corner_radius(5)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_min_size(ui.available_size().max(Vec2::ZERO));
                            ui.horizontal(|ui| {
                                ui.strong(&self.view);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Close drawer").clicked() {
                                            self.show("Now Playing");
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            ui.label(egui::RichText::new(&self.status).small());
                            if self.view != "Now Playing" {
                                if matches!(
                                    self.view.as_str(),
                                    "Equalizer"
                                        | "Audio"
                                        | "Illumination"
                                        | "System"
                                        | "Updates"
                                        | "Radio Presets"
                                ) {
                                    egui::ScrollArea::vertical()
                                        .id_salt("receiver-settings")
                                        .show(ui, |ui| self.panel(ui));
                                } else {
                                    self.panel(ui);
                                }
                            }
                        });
                }
            });
        let shortcuts = if self.radio_capture.is_some() {
            Vec::new()
        } else {
            self.settings
                .radio_presets
                .iter()
                .filter_map(|p| p.shortcut.clone())
                .collect()
        };
        self.radio_hotkeys.sync(shortcuts);
        // Native sizing constrains the aspect ratio before the surface changes.
        let grip = Rect::from_min_size(cabinet.max - Vec2::splat(21.), Vec2::splat(16.));
        egui::Area::new(egui::Id::new("resize-grip"))
            .order(egui::Order::Foreground)
            .fixed_pos(grip.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(grip.size(), egui::Sense::drag());
                for offset in [4., 8., 12.] {
                    ui.painter().line_segment(
                        [
                            rect.right_bottom() - Vec2::new(offset, 2.),
                            rect.right_bottom() - Vec2::new(2., offset),
                        ],
                        Stroke::new(1_f32, Color32::from_gray(110)),
                    );
                }
                if response.drag_started() || (response.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_pressed())) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(egui::viewport::ResizeDirection::SouthEast));
                }
                response
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                    .on_hover_text("Drag to resize receiver");
            });
        let open = self.view != "Now Playing";
        self.window_aspect.update(_frame, open);
        let drawer_changed = open != self.drawer_open;
        if let Some(size) = self.window_size {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
            let scale = (size.x / crate::window_shape::DESIGN_WIDTH).clamp(0.6, 1.6);
            let desired = Vec2::new(crate::window_shape::DESIGN_WIDTH, crate::window_shape::design_height(open)) * scale;
            let settled = self.window_size_changed.elapsed() >= Duration::from_millis(180)
                && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } >= 0;
            // A programmatic resize may bypass WM_SIZING. Repair its height once
            // after the size settles instead of fighting the user's drag every frame.
            if drawer_changed || (!self.resize_corrected && settled && (size - desired).length() > 2.) {
                self.resize_corrected = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(desired / ctx.zoom_factor()));
                ctx.request_repaint();
            }
        }
        if drawer_changed {
            self.drawer_open = open;
            ctx.request_repaint();
        }
        let metadata = if !self.power || self.bluetooth_mode || self.disc_change.is_some() {
            None
        } else if self.radio_mode {
            self.tuner.station().map(|station| crate::media_controls::Metadata {
                title: station.name.clone(), artist: station.genre.clone(), album: "Internet radio".into(),
            })
        } else {
            self.current.as_ref().and_then(|path| self.get(path)).map(|track| crate::media_controls::Metadata {
                title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone(),
            })
        };
        let status = if metadata.is_none() { MediaPlaybackStatus::Closed }
            else if if self.radio_mode { self.tuner.playing() } else { self.engine.snapshot().playing } { MediaPlaybackStatus::Playing }
            else { MediaPlaybackStatus::Paused };
        if let Some(controls) = &mut self.media_controls {
            let _ = controls.sync(metadata, status);
        }
        if self.settings.always_on_top != self.pinned {
            self.pinned = self.settings.always_on_top;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pinned {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        ctx.request_repaint_after(Duration::from_millis(
            if self.disc_change.is_some() || self.power_transition.is_some() || self.demo_started.is_some() || self.update_intro.is_some() {
                16
            } else if snap.playing
                || self.bluetooth.relay.is_some()
                || self.tuner.playing()
                || (self.power
                    && (matches!(self.settings.visual, 3 | 4 | 6)
                        || (self.settings.led_enabled && self.settings.led_mode != 0)))
            {
                40
            } else {
                250
            },
        ));
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.save()
    }
}

#[cfg(test)]
mod disc_tests {
    use super::*;
    #[test]
    fn shuffle_visits_every_track_and_respects_repeat() {
        let queue: Vec<_> = (0..8).map(|i| i.to_string()).collect();
        let mut shuffle = ShuffleOrder::default();
        let mut current = 3;
        let mut visited = vec![current];
        for _ in 1..queue.len() {
            current = shuffle.next(&queue, Some(current), 1, true, 0).unwrap();
            assert!(!visited.contains(&current));
            visited.push(current);
        }
        assert_eq!(shuffle.next(&queue, Some(current), 1, true, 0), None);
        assert_eq!(shuffle.next(&queue, Some(current), -1, false, 0), Some(visited[6]));
        assert_eq!(shuffle.next(&queue, Some(current), 1, true, 1), Some(3));
        assert_eq!(shuffle.next(&queue, Some(3), -1, false, 0), None);
        let single = vec!["one".into()];
        assert_eq!(shuffle.next(&single, None, 1, false, 0), Some(0));
        assert_eq!(shuffle.next(&single, Some(0), 1, true, 0), None);
        assert_eq!(shuffle.next(&single, Some(0), 1, true, 1), Some(0));
    }
    #[test]
    fn disc_change_phases() {
        let change = DiscChange {
            started: Instant::now(),
            eject: true,
            outgoing: None,
            incoming: Some((
                Disc {
                    name: "Album".into(),
                    tracks: vec!["song.wav".into()],
                    art: None,
                },
                0,
            )),
        };
        assert_eq!(change.phase(0.4).0, "EJECT");
        assert_eq!(change.phase(2.5).0, "INSERT");
        assert_eq!(change.phase(5.1).0, "READING DISC");
        assert_eq!(change.phase(6.3).0, "DONE");
        let eject_only = DiscChange {
            incoming: None,
            ..change
        };
        assert_eq!(eject_only.phase(2.4).0, "DONE");
    }
}

#[cfg(test)]
mod radio_preset_tests {
    use super::*;
    #[test]
    fn showroom_settings_and_release_migration() {
        let settings: Settings = serde_json::from_str(r#"{"volume":0.35}"#).unwrap();
        assert_eq!(settings.volume, 0.35);
        assert_eq!(settings.welcome_text, "RETRO  /  R-06");
        assert!(!settings.auto_demo);
        assert_eq!(settings.demo_delay, 60);
        assert_eq!(previous_release("0.2.14", "", None, false), None);
        assert_eq!(previous_release("0.2.14", "", None, true).as_deref(), Some("unknown"));
        assert_eq!(previous_release("0.2.14", "0.2.13", None, true).as_deref(), Some("0.2.13"));
        assert_eq!(previous_release("0.2.14", "", Some("0.2.13"), false).as_deref(), Some("0.2.13"));
        assert_eq!(previous_release("0.2.14", "0.2.14", None, true), None);
        assert_eq!(previous_release("0.2.14", "0.2.15", None, true), None);
    }
    #[test]
    fn radio_settings_migrate_and_preserve_bindings() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.radio_auto_location);
        assert!(settings.radio_presets.is_empty());
        let shortcut = RadioShortcut::from_event(egui::Key::Num1, egui::Modifiers::CTRL).unwrap();
        assert_eq!(shortcut.virtual_key(), Some(0x31));
        assert_eq!(shortcut.label(), "Ctrl+1");
        assert!(RadioShortcut::from_event(egui::Key::Num1, egui::Modifiers::NONE).is_none());
        assert!(RadioShortcut::from_event(egui::Key::F12, egui::Modifiers::CTRL).is_none());
        settings.radio_presets.push(RadioPreset {
            name: "Test".into(),
            country: "AU".into(),
            url: "https://example.test/radio".into(),
            shortcut: Some(shortcut.clone()),
        });
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(restored.radio_presets[0].shortcut.as_ref() == Some(&shortcut));
        assert_eq!(restored.radio_presets[0].country, "AU");
    }
}
