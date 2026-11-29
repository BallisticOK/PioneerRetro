#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod audio;
mod database;
mod disc_art;
mod library;
mod window_shape;
mod radio;
mod receiver;
mod relay;
mod stereo;
mod updater;
use eframe::egui;
fn main() -> eframe::Result {
    if updater::handle_helper() { return Ok(()); }
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("embedded icon")
        .into_rgba8();
    let (width, height) = icon.dimensions();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640., 245.])
            .with_min_inner_size([480., 184.])
            .with_max_inner_size([1280., 1188.])
            // The native window region provides the receiver silhouette. An opaque
            // framebuffer avoids the Windows blur-behind compositing path on redraw.
            .with_transparent(false)
            .with_decorations(false)
            .with_resizable(true)
            .with_icon(egui::IconData {
                rgba: icon.into_raw(),
                width,
                height,
            }),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "RETRO | Digital Audio Receiver",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)?))),
    )
}
