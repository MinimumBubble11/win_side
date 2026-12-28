#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod commands;
mod config;
mod features;
mod icon_art;
mod logging;
mod platform;
mod ui;

use std::sync::Arc;

use anyhow::{Context as _, anyhow};
use eframe::egui::{IconData, ViewportBuilder};
use tracing::{info, warn};

use crate::app::WinSideApp;
use crate::config::ConfigStore;
use crate::platform::single_instance::{self, AcquireOutcome};

fn main() -> anyhow::Result<()> {
    let _log_guard = logging::init();
    info!(version = env!("CARGO_PKG_VERSION"), "WinSide starting");

    let instance = match single_instance::acquire().context("single-instance setup failed")? {
        AcquireOutcome::AlreadyRunning => {
            info!("another instance is already running; activation signalled");
            return Ok(());
        }
        AcquireOutcome::Started(guard) => guard,
    };

    let store = ConfigStore::load();

    let icon = IconData {
        rgba: icon_art::rgba(64, 64),
        width: 64,
        height: 64,
    };

    // Window geometry and visibility are managed by DockManager / handles so that
    // AppBar placement is authoritative from the first frame.
    let viewport = ViewportBuilder::default()
        .with_title("WinSide")
        .with_app_id("WinSide")
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false)
        .with_icon(Arc::new(icon));

    let force_glow = matches!(
        std::env::var("WINSIDE_RENDERER").as_deref(),
        Ok("glow") | Ok("gl")
    );
    let renderer = if force_glow {
        eframe::Renderer::Glow
    } else {
        eframe::Renderer::Wgpu
    };

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    let backend_note = if force_glow {
        "glow"
    } else if std::env::var_os("WGPU_BACKEND").is_some() {
        "wgpu-env"
    } else if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        if dx12_adapter_available() {
            setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
            "dx12"
        } else {
            setup.instance_descriptor.backends =
                eframe::wgpu::Backends::PRIMARY | eframe::wgpu::Backends::GL;
            "fallback"
        }
    } else {
        "wgpu"
    };
    info!(backend = backend_note, "selecting renderer");

    let native_options = eframe::NativeOptions {
        viewport,
        centered: false,
        persist_window: false,
        system_font_fallback: true,
        renderer,
        wgpu_options,
        ..Default::default()
    };

    let result = eframe::run_native(
        "WinSide",
        native_options,
        Box::new(move |cc| Ok(Box::new(WinSideApp::new(cc, store, instance)))),
    );

    match result {
        Ok(()) => {
            info!("WinSide exited normally");
            Ok(())
        }
        Err(err) => {
            warn!(error = ?err, "eframe exited with an error");
            Err(anyhow!("eframe failed: {err:?}"))
        }
    }
}

fn dx12_adapter_available() -> bool {
    use eframe::wgpu;

    let descriptor = wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    };
    let instance = wgpu::Instance::new(descriptor);
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).is_ok()
}
