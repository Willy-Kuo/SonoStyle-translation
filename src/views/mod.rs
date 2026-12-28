//! The capture workspace, its edge controls, and the separate tools window.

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
