use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::mpsc::{self, Receiver};
use windows::{
    core::{factory, HSTRING},
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Win32::{
        Foundation::{E_FAIL, HWND, RPC_E_CHANGED_MODE},
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RoInitialize, RoUninitialize,
            RO_INIT_SINGLETHREADED,
        },
    },
};

struct Apartment(bool);
impl Apartment {
    fn new() -> windows::core::Result<Self> {
        match unsafe { RoInitialize(RO_INIT_SINGLETHREADED) } {
            Ok(()) => Ok(Self(true)),
            Err(e) if e.code() == RPC_E_CHANGED_MODE => Ok(Self(false)),
            Err(e) => Err(e),
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() };
        }
    }
}

#[derive(PartialEq, Eq)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
}

pub struct MediaControls {
    controls: SystemMediaTransportControls,
    token: i64,
    commands: Receiver<Button>,
    metadata: Option<Metadata>,
    status: Option<MediaPlaybackStatus>,
    _apartment: Apartment,
}

impl MediaControls {
    pub fn new(frame: &eframe::Frame, ctx: &egui::Context) -> windows::core::Result<Self> {
        let apartment = Apartment::new()?;
        let handle = frame
            .window_handle()
            .map_err(|_| windows::core::Error::new(E_FAIL, "Native window handle unavailable"))?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err(windows::core::Error::new(
                E_FAIL,
                "Expected a Windows window handle",
            ));
        };
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(handle.hwnd.get() as *mut _)) }?;
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        let (tx, commands) = mpsc::channel();
        let ctx = ctx.clone();
        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                if tx.send(args.Button()?).is_ok() {
                    ctx.request_repaint();
                }
            }
            Ok(())
        });
        let token = controls.ButtonPressed(&handler)?;
        Ok(Self {
            controls,
            token,
            commands,
            metadata: None,
            status: None,
            _apartment: apartment,
        })
    }

    pub fn drain(&self) -> Vec<Button> {
        self.commands.try_iter().collect()
    }

    pub fn sync(
        &mut self,
        metadata: Option<Metadata>,
        status: MediaPlaybackStatus,
    ) -> windows::core::Result<()> {
        if self.metadata != metadata {
            if let Some(info) = &metadata {
                let updater = self.controls.DisplayUpdater()?;
                updater.SetType(MediaPlaybackType::Music)?;
                let music = updater.MusicProperties()?;
                music.SetTitle(&HSTRING::from(&info.title))?;
                music.SetArtist(&HSTRING::from(&info.artist))?;
                music.SetAlbumTitle(&HSTRING::from(&info.album))?;
                updater.Update()?;
                self.controls.SetIsEnabled(true)?;
            } else {
                self.controls.SetIsEnabled(false)?;
            }
            self.metadata = metadata;
        }
        if self.status != Some(status) {
            self.controls.SetPlaybackStatus(status)?;
            self.status = Some(status);
        }
        Ok(())
    }
}

impl Drop for MediaControls {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.token);
        let _ = self.controls.SetIsEnabled(false);
    }
}
