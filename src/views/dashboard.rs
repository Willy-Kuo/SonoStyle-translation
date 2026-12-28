use crate::globals;
use crate::notification::AppNotifications;
use dioxus::prelude::*;
use nvml_wrapper::Nvml;
use std::time;
use sysinfo::System;
use tokio::time::sleep;
use tracing::{error as log_error, warn};

#[component]
pub fn Dashboard() -> Element {
    let mut gpu_available = use_signal(|| true);
    use_hook(|| {
        spawn(async move {
            let mut sys = System::new();
            let mut sys_status = use_context::<globals::Sys>();
            let mut notifs = use_context::<AppNotifications>();
            let nvml_opt = match Nvml::init() {
                Ok(nvml) => match nvml.device_by_index(0) {
                    Ok(_) => Some(nvml),
                    Err(e) => {
                        warn!("GPU device query failed: {}", e);
                        notifs.warning(format!("GPU monitoring unavailable: {}", e));
                        gpu_available.set(false);
                        None
                    }
                },
                Err(e) => {
                    warn!("NVML initialization failed: {}", e);
                    notifs.warning(format!(
                        "GPU monitoring unavailable (NVML init failed): {}",
                        e,
                    ));
                    gpu_available.set(false);
                    None
                }
            };
            loop {
                sys.refresh_memory();
                sys_status
                    .total_memory
                    .set(sys.total_memory() / 1024 / 1024);
                sys_status.used_memory.set(sys.used_memory() / 1024 / 1024);
                if let Some(ref nvml) = nvml_opt {
                    if let Ok(device) = nvml.device_by_index(0) {
                        match device.memory_info() {
                            Ok(vram_info) => {
                                sys_status.total_vram.set(vram_info.total / 1024 / 1024);
                                sys_status.used_vram.set(vram_info.used / 1024 / 1024);
                            }
                            Err(e) => {
                                log_error!("GPU VRAM query failed: {}", e);
                            }
                        }
                    }
                }
                sleep(time::Duration::from_secs(1)).await;
            }
        });
    });
    let cap_status = use_context::<globals::Cap>();
    let sys_status = use_context::<globals::Sys>();
    let vram_used = (sys_status.used_vram)();
    let vram_total = (sys_status.total_vram)();
    let vram_pct = if vram_total > 0 {
        (vram_used as f64 / vram_total as f64) * 100.0
    } else {
        0.0
    };
    let mem_used = (sys_status.used_memory)();
    let mem_total = (sys_status.total_memory)();
    let mem_pct = if mem_total > 0 {
        (mem_used as f64 / mem_total as f64) * 100.0
    } else {
        0.0
    };
    let is_gpu_available = (gpu_available)();
    rsx! {
        aside {
            class: "edge-dock dashboard-dock",
            aria_label: "Performance dashboard",
            button {
                class: "edge-trigger dashboard-trigger",
                aria_label: "Show performance dashboard",
                aria_controls: "dashboard-panel",
            }
            div { id: "dashboard-panel", class: "dashboard-panel edge-panel",
                h2 { class: "dashboard-title", "Performance" }
                div { class: "metric",
                    div { class: "stat-label", "FPS" }
                    div { class: "stat-value", "{cap_status.fps}" }
                }
                div { class: "metric",
                    div { class: "stat-label", "Frame latency" }
                    div { class: "stat-value",
                        "{cap_status.latency:.1}"
                        span { class: "stat-unit", " ms" }
                    }
                }
                div { class: "metric",
                    div { class: "stat-label", "Inference" }
                    div { class: "stat-value",
                        "{cap_status.model_latency:.1}"
                        span { class: "stat-unit", " ms" }
                    }
                }
                div { class: "metric",
                    div { class: "stat-label", "VRAM" }
                    if is_gpu_available {
                        div { class: "stat-value",
                            "{vram_used}"
                            span { class: "stat-unit", " MB" }
                        }
                        div { class: "stat-detail", "of {vram_total} MB" }
                        div { class: "progress-container",
                            div {
                                class: format!(
                                    "progress-bar {}",
                                    if vram_pct > 90.0 { "danger" } else if vram_pct > 75.0 { "warning" } else { "" },
                                ),
                                style: "width: {vram_pct.clamp(0.0, 100.0)}%;",
                            }
                        }
                    } else {
                        div { class: "stat-value stat-unavailable", "N/A" }
                        div { class: "stat-detail", "GPU monitoring unavailable" }
                    }
                }
                div { class: "metric",
                    div { class: "stat-label", "RAM" }
                    div { class: "stat-value",
                        "{mem_used}"
                        span { class: "stat-unit", " MB" }
                    }
                    div { class: "stat-detail", "of {mem_total} MB" }
                    div { class: "progress-container",
                        div {
                            class: format!(
                                "progress-bar {}",
                                if mem_pct > 90.0 { "danger" } else if mem_pct > 75.0 { "warning" } else { "" },
                            ),
                            style: "width: {mem_pct.clamp(0.0, 100.0)}%;",
                        }
                    }
                }
            }
        }
    }
}
