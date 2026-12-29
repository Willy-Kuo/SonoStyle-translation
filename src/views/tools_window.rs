use super::{Models, SystemLogs};
use crate::{
    components::ToastContainer, globals, log_buffer::LogBuffer, model_config::TimeGap,
    notification::AppNotifications,
};
use dioxus::desktop::{Config, LogicalSize, WeakDesktopContext, WindowBuilder};
use dioxus::prelude::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tokio::sync::{mpsc, watch};

pub(super) enum LibraryEvent {
    Imported(PathBuf),
    TimeGapChanged(PathBuf, TimeGap),
}

/// Each window owns its signals. Only values and channels cross the boundary.
#[derive(Clone)]
pub(super) struct ModelLibrary {
    pub directory: PathBuf,
    pub runtime: PathBuf,
    pub initial_models: Vec<PathBuf>,
    pub events: mpsc::UnboundedSender<LibraryEvent>,
    pub active: watch::Receiver<Option<globals::ActiveModel>>,
}

#[derive(Default)]
struct ToolsWindowState {
    window: WeakDesktopContext,
    opening: bool,
}

pub(super) fn use_tools_window() -> EventHandler<()> {
    let mut models = use_context::<globals::Models>();
    let mut cap = use_context::<globals::Cap>();
    let log_buffer = use_context::<LogBuffer>();
    let mut notifications = use_context::<AppNotifications>();
    let state = use_hook(|| Rc::new(RefCell::new(ToolsWindowState::default())));

    let active = use_hook(move || watch::channel((cap.active_model)()).0);
    let updates = active.clone();
    use_effect(move || {
        updates.send_replace((cap.active_model)());
    });
    let events = use_hook(move || {
        let (tx, mut rx) = mpsc::unbounded_channel();
        spawn(async move {
            while let Some(event) = rx.recv().await {
                match event {
                    LibraryEvent::Imported(path) => {
                        if !models.model_folder_paths.peek().contains(&path) {
                            models.model_folder_paths.write().push(path);
                        }
                    }
                    LibraryEvent::TimeGapChanged(folder, gap) => cap.apply_time_gap(&folder, gap),
                }
            }
        });
        tx
    });

    let cleanup_state = state.clone();
    use_drop(move || {
        if let Some(window) = cleanup_state.borrow().window.upgrade() {
            window.close();
        }
    });

    use_callback(move |()| {
        // A weak handle allows the native window to be destroyed and reopened.
        if let Some(window) = state.borrow().window.upgrade() {
            window.set_minimized(false);
            window.set_focus();
            return;
        }
        if state.borrow().opening {
            return;
        }
        state.borrow_mut().opening = true;
        let library = ModelLibrary {
            directory: models.models_folder_path.peek().clone(),
            runtime: models.onnx_lib_path.peek().clone(),
            initial_models: models.model_folder_paths.peek().clone(),
            events: events.clone(),
            active: active.subscribe(),
        };
        let dom = VirtualDom::new(ToolsWindow)
            .with_root_context(library)
            .with_root_context(log_buffer.clone());
        let config = Config::new()
            .with_window(
                WindowBuilder::new()
                    .with_title("Models & System Logs — SonoStyle Translation")
                    .with_inner_size(LogicalSize::new(1000.0, 740.0))
                    .with_min_inner_size(LogicalSize::new(640.0, 480.0)),
            )
            .with_menu(None);
        let pending = dioxus::desktop::window().new_window(dom, config);
        let state = state.clone();
        spawn(async move {
            match pending.try_resolve().await {
                Ok(window) => state.borrow_mut().window = Rc::downgrade(&window),
                Err(error) => notifications.error(format!("Could not open tools window: {error}")),
            }
            state.borrow_mut().opening = false;
        });
    })
}

#[component]
fn ToolsWindow() -> Element {
    use_context_provider(AppNotifications::new);
    let mut show_logs = use_signal(|| false);

    rsx! {
        document::Link { rel: "stylesheet", href: crate::THEME_CSS }
        document::Link { rel: "stylesheet", href: crate::APP_CSS }
        main { class: "tools-window",
            header { class: "tools-header",
                div {
                    p { class: "eyebrow", "SONOSTYLE TRANSLATION" }
                    h1 { "Models & System Logs" }
                }
                button {
                    class: "btn btn-secondary",
                    onclick: move |_| dioxus::desktop::window().close(),
                    "Return to video"
                }
            }
            nav { class: "tools-tabs", aria_label: "Tools sections",
                button {
                    class: if !show_logs() { "tools-tab active" } else { "tools-tab" },
                    aria_pressed: !show_logs(),
                    aria_controls: "models-panel",
                    onclick: move |_| show_logs.set(false),
                    "Model library"
                }
                button {
                    class: if show_logs() { "tools-tab active" } else { "tools-tab" },
                    aria_pressed: show_logs(),
                    aria_controls: "logs-panel",
                    onclick: move |_| show_logs.set(true),
                    "System logs"
                }
            }
            // Preserve the import form when switching between sections.
            section {
                id: "models-panel",
                class: "tools-content",
                hidden: show_logs(),
                Models {}
            }
            if show_logs() {
                section { id: "logs-panel", class: "tools-content logs-content", SystemLogs {} }
            }
        }
        ToastContainer {}
    }
}
