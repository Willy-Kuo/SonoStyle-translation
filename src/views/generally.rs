use dioxus::prelude::*;
use crate::Route;

#[component]
pub fn Generally() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        match evt.key() {
            Key::Escape => {
                nav.push(Route::Home {  });
            },
            _ => {}
        }
    };
    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "width: 100vw; height: 100vh; display: flex;",
        }
    }
}