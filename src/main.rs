#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clipboard;
mod config;
mod input;
mod session;
mod ui;

use clap::Parser;
use eframe::egui;

#[derive(Parser, Debug)]
#[command(name = "gaVNC", about = "Fast tabbed VNC Viewer for Windows")]
struct Cli {
    /// Optional host:port or saved alias to connect to immediately
    target: Option<String>,
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "gaVNC=info".into()),
        )
        .init();

    let cli = Cli::parse();

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("Failed to load embedded icon.png");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(std::sync::Arc::new(icon))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 420.0])
            .with_title("gaVNC — VNC Viewer"),
        ..Default::default()
    };

    let app = app::GaVncApp::new(cli.target).expect("Failed to initialize gaVNC");

    eframe::run_native(
        "gaVNC",
        native_options,
        Box::new(|_cc| Ok(Box::new(app))),
    )
}
