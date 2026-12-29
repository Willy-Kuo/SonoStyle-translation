use super::{
    tools_window::{LibraryEvent, ModelLibrary},
    Models, Settings,
};
use crate::{
    capture::{CapCommand, CapRequest},
    config::Config,
    globals::{self, ActiveModel, Cap},
    model_config::{ModelConfig, TimeGap, CONFIG_NAME},
    notification::AppNotifications,
};
use dioxus::{
    core::{AttributeValue, ElementId, Mutation},
    prelude::*,
};
use std::{any::Any, fs, path::PathBuf, rc::Rc, time::Duration};
use tokio::sync::{mpsc, watch};

fn temporal_folder(name: &str) -> PathBuf {
    set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    let folder = std::env::temp_dir().join(format!("sonostyle-{name}-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    fs::write(
        folder.join(CONFIG_NAME),
        r#"
        time_gap = "auto"
        inputs = [{ name = "image", kind = "f32" }, { name = "support", kind = "f32" }]
        outputs = []
        [metadata]
        training_time_gap = "3"
    "#,
    )
    .unwrap();
    folder
}

fn auto_select(edits: &[Mutation]) -> Option<ElementId> {
    edits.iter().find_map(|edit| match edit {
        Mutation::SetAttribute {
            name: "value",
            value: AttributeValue::Text(value),
            id,
            ..
        } if value == "auto" => Some(*id),
        _ => None,
    })
}

fn choose(dom: &VirtualDom, select: ElementId, value: &str) {
    let input = SerializedFormData::new(value.into(), vec![]);
    let data = Rc::new(PlatformEventData::new(Box::new(input))) as Rc<dyn Any>;
    dom.runtime()
        .handle_event("change", Event::new(data, true), select);
}

fn settings_window() -> Element {
    let (folder, commands) = use_context::<(PathBuf, mpsc::UnboundedSender<CapRequest>)>();
    use_context_provider(AppNotifications::new);
    use_context_provider(|| Config::new(&folder.join("config.toml").to_string_lossy()));
    use_context_provider(|| globals::Models {
        models_folder_path: Signal::new(folder.parent().unwrap().to_owned()),
        model_folder_paths: Signal::new(vec![folder.clone()]),
        onnx_lib_path: Signal::new(PathBuf::new()),
        tensorrt_cache_path: Signal::new(PathBuf::new()),
    });
    use_context_provider(|| {
        let mut cap = Cap::new();
        cap.cmd_tx.set(commands);
        cap.active_model.set(Some(ActiveModel {
            gap: ModelConfig::read(&folder).unwrap().gap_settings(),
            folder,
        }));
        cap
    });
    rsx! { Settings { on_open_tools: move |_| {} } }
}

#[tokio::test]
async fn settings_only_dispatch_saved_changes() {
    let folder = temporal_folder("settings");
    let (tx, mut rx) = mpsc::unbounded_channel::<CapRequest>();
    let mut dom = VirtualDom::new(settings_window).with_root_context((folder.clone(), tx));
    let select = auto_select(&dom.rebuild_to_vec().edits).unwrap();
    for (value, expected) in [("1", TimeGap::Frames(1)), ("auto", TimeGap::Auto)] {
        choose(&dom, select, value);
        dom.render_immediate_to_vec();
        assert_eq!(ModelConfig::read(&folder).unwrap().time_gap, Some(expected));
        assert!(
            matches!(rx.try_recv().unwrap().command, CapCommand::UpdateTimeGap(gap) if gap == expected)
        );
    }
    fs::remove_file(folder.join(CONFIG_NAME)).unwrap();
    choose(&dom, select, "4");
    assert_eq!(
        auto_select(&dom.render_immediate_to_vec().edits),
        Some(select)
    );
    assert!(rx.try_recv().is_err());
    fs::remove_dir(folder).unwrap();
}

#[tokio::test]
async fn model_library_saves_and_notifies_the_capture_window() {
    let folder = temporal_folder("library");
    let (events, mut rx) = mpsc::unbounded_channel();
    let (_tx, active) = watch::channel(None);
    let library = ModelLibrary {
        directory: folder.parent().unwrap().to_owned(),
        initial_models: vec![folder.clone()],
        runtime: PathBuf::new(),
        events,
        active,
    };
    let mut dom = VirtualDom::new(|| {
        use_context_provider(AppNotifications::new);
        rsx! { Models {} }
    })
    .with_root_context(library);
    let select = tokio::time::timeout(Duration::from_secs(3), async {
        let mut edits = dom.rebuild_to_vec().edits;
        loop {
            if let Some(id) = auto_select(&edits) {
                break id;
            }
            dom.wait_for_work().await;
            edits = dom.render_immediate_to_vec().edits;
        }
    })
    .await
    .unwrap();
    choose(&dom, select, "5");
    assert_eq!(
        ModelConfig::read(&folder).unwrap().time_gap,
        Some(TimeGap::Frames(5))
    );
    assert!(
        matches!(rx.try_recv().unwrap(), LibraryEvent::TimeGapChanged(path, TimeGap::Frames(5)) if path == folder)
    );
    drop(dom);
    fs::remove_file(folder.join(CONFIG_NAME)).unwrap();
    fs::remove_dir(folder).unwrap();
}
