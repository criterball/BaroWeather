//! BaroWeather for Windows. Shares the pressure rules, units and weather codes
//! with the Android app through `../core` (unchanged).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod draw;
mod extras;
mod fmt;
mod history;
mod mapgrid;
mod maps;
mod model;
mod net;
mod store;
mod tempgraph;
mod theme;
mod winnotify;

use std::sync::{Arc, Mutex};

/// Which renderer drew the window, shown in Settings › About.
pub static RENDERER: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Copy, PartialEq)]
enum Renderer {
    /// Direct3D 12 on a real GPU, else the WARP software adapter.
    Dx12,
    /// Direct3D 12 on the WARP software adapter only.
    Warp,
    /// OpenGL (needs a GPU driver).
    Gl,
}

fn viewport() -> eframe::egui::ViewportBuilder {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("BaroWeather")
        .with_inner_size(if std::env::var_os("BAROWEATHER_SCREENSHOT").is_some() { [1320.0, 880.0] } else { [1280.0, 860.0] })
        .with_min_inner_size([760.0, 560.0]);
    if let Ok(i) = image::load_from_memory(include_bytes!("../assets/icon_256.png")) {
        let i = i.to_rgba8();
        viewport = viewport.with_icon(Arc::new(eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }));
    }
    viewport
}

fn options(r: Renderer) -> eframe::NativeOptions {
    let mut o = eframe::NativeOptions { viewport: viewport(), ..Default::default() };
    if r == Renderer::Gl {
        o.renderer = eframe::Renderer::Glow;
        return o;
    }
    o.renderer = eframe::Renderer::Wgpu;
    let warp_only = r == Renderer::Warp;
    // Test switch: make Direct3D 12 fail to prove the OpenGL fallback works.
    let fail = std::env::var("BAROWEATHER_RENDERER").as_deref() == Ok("test-fallback");
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    // Real GPU first (discrete, then integrated, then other); WARP (DeviceType::Cpu) last.
    setup.native_adapter_selector = Some(Arc::new(move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
        if fail {
            return Err("Direct3D 12 disabled for the fallback test".into());
        }
        let rank = |a: &wgpu::Adapter| match a.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
            wgpu::DeviceType::Cpu => 3,
        };
        let best = adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .filter(|a| !warp_only || a.get_info().device_type == wgpu::DeviceType::Cpu)
            .min_by_key(|a| rank(a))
            .cloned()
            .ok_or_else(|| "no Direct3D 12 adapter".to_string())?;
        let info = best.get_info();
        let kind = if info.device_type == wgpu::DeviceType::Cpu { "software" } else { "GPU" };
        *RENDERER.lock().unwrap() = format!("Direct3D 12 ({kind}: {})", info.name);
        Ok(best)
    }));
    o.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    o
}

fn main() -> eframe::Result {
    let chain: &[Renderer] = match std::env::var("BAROWEATHER_RENDERER").as_deref() {
        Ok("gpu") | Ok("dx12") => &[Renderer::Dx12],
        Ok("warp") => &[Renderer::Warp],
        Ok("gl") => &[Renderer::Gl],
        // "test-fallback" (see options) and anything else: the full chain.
        _ => &[Renderer::Dx12, Renderer::Gl],
    };
    let mut result = Ok(());
    for &r in chain {
        if r == Renderer::Gl {
            *RENDERER.lock().unwrap() = "OpenGL".into();
        }
        result = eframe::run_native("BaroWeather", options(r), Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
        match &result {
            Ok(()) => {
                eprintln!("BaroWeather: graphics: {}", RENDERER.lock().unwrap());
                break;
            }
            Err(e) => eprintln!("BaroWeather: renderer failed, trying the next one: {e}"),
        }
    }
    winnotify::cleanup();
    if let Err(e) = &result {
        winnotify::error_box(&format!(
            "BaroWeather could not start its window: no usable graphics.\n\nTried Direct3D 12 (GPU and software) and OpenGL.\n\n{e}"
        ));
    }
    result
}
