use crate::model_config::{GapSettings, TimeGap, MAX_MANUAL_GAP};
use dioxus::prelude::*;

#[component]
pub fn TimeGapSelect(settings: GapSettings, on_change: EventHandler<TimeGap>) -> Element {
    let selected = match settings.selection {
        TimeGap::Auto => "auto".to_owned(),
        TimeGap::Frames(n) => n.to_string(),
    };
    let auto = settings.automatic();
    rsx! {
        document::Link { rel: "stylesheet", href: asset!("./style.css") }
        div { class: "form-group gap-control",
            label { class: "form-label", r#for: "time-gap", "Time Gap (frames)" }
            select {
                class: "form-control",
                id: "time-gap",
                value: "{selected}",
                title: "Choose how many frames back to look for the support frame.",
                onchange: move |evt| {
                    if let Some(gap) = TimeGap::parse(&evt.value()) {
                        on_change.call(gap);
                    }
                    // Reapply the controlled value if the parent rejected the change.
                    dioxus::core::needs_update();
                },
                option { value: "auto", selected: selected == "auto", "Auto ({auto})" }
                for n in 1..=MAX_MANUAL_GAP {
                    option { value: "{n}", selected: settings.selection == TimeGap::Frames(n), "{n}" }
                }
            }
        }
    }
}
