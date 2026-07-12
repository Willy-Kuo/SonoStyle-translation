use crate::globals;
use crate::notification::AppNotifications;
use crate::Route;
use dioxus::prelude::*;
use nvml_wrapper::Nvml;
use std::time;
use sysinfo::System;
use tokio::time::sleep;
use tracing::{warn, error as log_error};

#[component]
pub fn Dashboard() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| match evt.key() {
        Key::Escape => {
            nav.push(Route::Home {});
        }
        _ => {}
    };

    let mut gpu_available = use_signal(|| true);

    use_hook(|| {
        spawn(async move {
            let mut sys = System::new_all();
            let mut sys_status = use_context::<globals::Sys>();
            let mut notifs = use_context::<AppNotifications>();

            // Graceful NVML initialization – degrade instead of panicking
            let nvml_opt = match Nvml::init() {
                Ok(nvml) => {
                    // Verify we can access at least one GPU device
                    match nvml.device_by_index(0) {
                        Ok(_) => Some(nvml),
                        Err(e) => {
                            warn!("GPU device query failed: {}", e);
                            notifs.warning(format!("GPU monitoring unavailable: {}", e));
                            gpu_available.set(false);
                            None
                        }
                    }
                },
                Err(e) => {
                    warn!("NVML initialization failed: {}", e);
                    notifs.warning(format!("GPU monitoring unavailable (NVML init failed): {}", e));
                    gpu_available.set(false);
                    None
                }
            };

            loop {
                sys.refresh_all();

                // RAM is always available
                sys_status
                    .total_memory
                    .set(sys.total_memory() / 1024 / 1024);
                sys_status.used_memory.set(sys.used_memory() / 1024 / 1024);

                // VRAM only when NVML is available
                if let Some(ref nvml) = nvml_opt {
                    if let Ok(device) = nvml.device_by_index(0) {
                        match device.memory_info() {
                            Ok(vram_info) => {
                                sys_status.total_vram.set(vram_info.total / 1024 / 1024);
                                sys_status.used_vram.set(vram_info.used / 1024 / 1024);
                            },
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
        div {
            onmounted: move |evt| {
                _ = evt.set_focus(true);
            },
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            class: "page-container",

            h1 { class: "page-title", "System Dashboard" }

            div {
                style: "flex: 1; display: flex; flex-direction: column; gap: 20px;",

                div {
                    class: "grid-3",

                    div { class: "stat-card",
                        div { class: "stat-value", "{cap_status.fps}" }
                        div { class: "stat-label", "FPS" }
                    }

                    div { class: "stat-card",
                        div { class: "stat-value", "{cap_status.latency}", span { style: "font-size: 16px;", " ms" } }
                        div { class: "stat-label", "Frame Latency" }
                    }

                    div { class: "stat-card",
                        div { class: "stat-value", "{cap_status.model_latency}", span { style: "font-size: 16px;", " ms" } }
                        div { class: "stat-label", "Inference Latency" }
                    }
                }

                div {
                    class: "grid-2",

                    if is_gpu_available {
                        div { class: "stat-card",
                            div { class: "stat-value", "{vram_used}", span { style: "font-size: 16px; color: var(--text-muted);", " / {vram_total} MB" } }
                            div { class: "stat-label", "VRAM Usage" }
                            div { class: "progress-container",
                                div {
                                    class: format!("progress-bar {}", if vram_pct > 90.0 { "danger" } else if vram_pct > 75.0 { "warning" } else { "" }),
                                    style: "width: {vram_pct}%;"
                                }
                            }
                        }
                    } else {
                        div { class: "stat-card",
                            div { class: "stat-value", style: "font-size: 20px; color: var(--text-muted);", "N/A" }
                            div { class: "stat-label", "VRAM Usage" }
                            div { style: "font-size: 12px; color: var(--warning); margin-top: 8px;", "⚠ GPU monitoring unavailable" }
                        }
                    }

                    div { class: "stat-card",
                        div { class: "stat-value", "{mem_used}", span { style: "font-size: 16px; color: var(--text-muted);", " / {mem_total} MB" } }
                        div { class: "stat-label", "RAM Usage" }
                        div { class: "progress-container",
                            div {
                                class: format!("progress-bar {}", if mem_pct > 90.0 { "danger" } else if mem_pct > 75.0 { "warning" } else { "" }),
                                style: "width: {mem_pct}%;"
                            }
                        }
                    }
                }
            }

            div {
                style: "
                    height: 200px; background-color: #0B0F19; border: 1px solid var(--border-color);
                    border-radius: 12px; padding: 15px; font-family: monospace; font-size: 13px;
                    color: var(--success); overflow-y: auto; box-shadow: inset 0 2px 4px rgba(0,0,0,0.5);
                    margin-top: 20px;
                ",
                strong { style: "color: #fff; display: block; margin-bottom: 8px;", "System Logs" }
                div { "> Ready and waiting for capture streams..." }
            }
        }
    }
}
