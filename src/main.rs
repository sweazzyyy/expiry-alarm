#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod chime;
mod core;
mod engine;
mod net;
mod photo;
mod picture;
mod platform;
mod store;
mod sync;
mod ui;

use eframe::egui;

/// Иконка приложения, RGBA.
pub fn icon_rgba() -> (Vec<u8>, u32, u32) {
    let mut r = png::Decoder::new(&include_bytes!("../assets/icon.png")[..]).read_info().expect("иконка");
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).expect("иконка");
    (buf, i.width, i.height)
}

fn main() -> eframe::Result {
    if !platform::acquire_single_instance() {
        return Ok(());
    }
    let hidden = std::env::args().any(|a| a == "--hidden");
    let shared = engine::start();
    platform::start_tray();
    let (rgba, width, height) = icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Будильник сроков")
            .with_inner_size([1100.0, 800.0])
            .with_min_inner_size([640.0, 520.0])
            .with_icon(egui::IconData { rgba, width, height }),
        ..Default::default()
    };
    eframe::run_native(
        "ExpiryAlarmRust",
        options,
        Box::new(move |cc| {
            platform::attach_window(cc);
            let _ = shared.ctx.set(cc.egui_ctx.clone());
            Ok(Box::new(ui::App::new(cc, shared, hidden)))
        }),
    )
}
