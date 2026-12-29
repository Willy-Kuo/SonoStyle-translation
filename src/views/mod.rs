//! The capture workspace, its edge controls, and the separate tools window.

use crate::{
    model_config::{ModelConfig, TimeGap},
    notification::AppNotifications,
};
use dioxus::prelude::consume_context;
use std::path::Path;

mod home;
pub use home::Home;

mod settings;
pub use settings::Settings;

mod dashboard;
pub use dashboard::Dashboard;

mod models;
pub use models::Models;

mod tools_window;
use tools_window::use_tools_window;

mod logs;
use logs::SystemLogs;

/// Both windows publish a change only after the model's settings are saved.
fn save_time_gap(folder: &Path, gap: TimeGap) -> bool {
    if let Err(error) = ModelConfig::save_gap(folder, gap) {
        consume_context::<AppNotifications>().error(format!("Could not save time gap: {error:#}"));
        return false;
    }
    true
}

#[cfg(test)]
mod tests;
