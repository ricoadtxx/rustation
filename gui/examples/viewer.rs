//! `cargo run -p rustation-gui --example viewer -- [file.las|file.laz]`
//! Without a file, writes a small synthetic cloud into the temporary folder and opens it.

use std::error::Error;
use std::path::PathBuf;

use eframe::egui;
use rustation_gui::style;
use rustation_gui::text::Lang;
use rustation_gui::viewer::{Viewer, Wanted};
use rustation_lasio::{Options, Point, Writer};
use rustation_time::GpsTime;

/// Rolling terrain in four strips, coloured by position.
fn synthetic() -> Result<PathBuf, Box<dyn Error>> {
    let folder = std::env::temp_dir().join("rustation-viewer-example");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("synthetic.laz");
    let options = Options {
        color: true,
        offset_m: [0.0; 3],
        wkt: "LOCAL_CS[\"synthetic\"]".to_owned(),
        creation_date: (2026, 1),
    };
    let mut writer = Writer::create(&path, options)?;
    const SIDE: u32 = 600;
    for i in 0..SIDE * SIDE {
        let (x, y) = (f64::from(i % SIDE) * 0.5, f64::from(i / SIDE) * 0.5);
        let tree = (x * 0.09).sin() * (y * 0.07).sin() > 0.6 && i % 3 == 0;
        let z = 8.0 * (x * 0.03).sin() * (y * 0.025).cos() + if tree { 9.0 } else { 0.0 };
        writer.write(&Point {
            x,
            y,
            z,
            gps_time: GpsTime::from_ns(1_000_000_000_000_000_000 + i64::from(i) * 10_000),
            intensity: (400.0 + 300.0 * (x * 0.11).sin()) as u16,
            return_number: if tree { 1 } else { 2 },
            number_of_returns: 2,
            scan_angle_rad: 0.0,
            point_source_id: (i % SIDE / (SIDE / 4)) as u16 + 1,
            rgb: Some([
                (x / 300.0 * 65_535.0) as u16,
                (y / 300.0 * 65_535.0) as u16,
                30_000,
            ]),
        })?;
    }
    writer.finish()?;
    Ok(path)
}

struct App(Viewer, PathBuf);

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let wanted = Wanted {
            flight: self.1.clone(),
            path: self.1.clone(),
            view: None,
        };
        self.0.set_flight(Some(&self.1), None, Vec::new());
        self.0.set_clouds(ui.ctx(), None, vec![wanted]);
        if self.0.has_timeline() {
            egui::Panel::bottom("timeline")
                .resizable(true)
                .default_size(style::TIMELINE_HEIGHT)
                .min_size(style::TIMELINE_MIN_HEIGHT)
                .show(ui, |ui| self.0.timeline(ui, Lang::default()));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.0.ui(ui, Lang::default()));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = match std::env::args_os().nth(1) {
        Some(path) => PathBuf::from(path),
        None => synthetic()?,
    };
    let options = eframe::NativeOptions {
        depth_buffer: 32,
        viewport: egui::ViewportBuilder::default().with_inner_size(style::WINDOW_SIZE),
        ..Default::default()
    };
    eframe::run_native(
        "RUSTATION viewer",
        options,
        Box::new(move |cc| {
            style::apply(&cc.egui_ctx);
            let rs = cc
                .wgpu_render_state
                .as_ref()
                .ok_or("wgpu backend required")?;
            Ok(Box::new(App(Viewer::new(rs), path)))
        }),
    )?;
    Ok(())
}
