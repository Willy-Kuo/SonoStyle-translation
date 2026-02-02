use dioxus::prelude::*;
use std::time;
use sysinfo::System;
use crate::globals;
use tokio::time::sleep;
use nvml_wrapper::Nvml;

pub fn run() {
    use_hook(|| {
        spawn(async move {
            let mut sys = System::new_all();
            let mut sys_status = use_context::<globals::Sys>();
            let nvml = Nvml::init().expect("");
            let device = nvml.device_by_index(0).expect("");
            
            loop {
                sys.refresh_all(); 
                let vram_info = device.memory_info().expect("");
                
                sys_status.total_memory.set(sys.total_memory() / 1024 / 1024);
                sys_status.used_memory.set(sys.used_memory() / 1024 / 1024);
                sys_status.total_vram.set(vram_info.total / 1024 / 1024);
                sys_status.used_vram.set(vram_info.used / 1024 / 1024);

                sleep(time::Duration::from_secs(1)).await;
            }
        });
    });
}

