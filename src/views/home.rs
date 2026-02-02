use dioxus::prelude::*;
use crate::Route;
use crate::globals;

#[component]
pub fn Home() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        match evt.key() {
            Key::Escape => {
                nav.push(Route::Information {  });
            },
            _ => {}
        }
    };
    let cap_status = use_context::<globals::Cap>();
    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "display: flex; flex-direction: column; align-items: center; background: #222; color: white; min-height: 100vh; font-family: sans-serif;",

            img {
                src: "{cap_status.image_src}",
                style: "max-width: 90%; max-height: 90%; object-fit: contain;",
            }
        }
    }
}
