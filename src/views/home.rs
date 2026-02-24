use dioxus::prelude::*;
use crate::Route;
use crate::{globals, config};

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
    let config = use_context::<config::Config>();
    rsx! {
        div {
            tabindex: "0",
            autofocus: true,
            onkeydown: handle_keydown,
            style: "display: flex; flex-direction: column; align-items: center; background: #222; color: white; min-height: 100vh; font-family: sans-serif;",

            div {
                style: "
                    flex: 1; 
                    width: 100%; 
                    display: flex; 
                    justify-content: center; 
                    align-items: center;
                    gap: 10px;
                    padding: 10px;
                    box_sizing: border_box;
                ",
                
                if (config.view.home.dual_display)() {
                    img {
                        src: "{cap_status.original_image_src}",
                        style: "
                            flex: 1;
                            width: 50%;
                            height: 100%;
                            object-fit: contain;
                            background: black;
                            border: 1px solid #555;
                        "
                    }
                    img {
                        src: "{cap_status.predicted_image_src}",
                        style: "
                            flex: 1; 
                            width: 50%;
                            height: 100%;
                            object-fit: contain;
                            background: black;
                            border: 1px solid #555;
                        "
                    }
                } else {
                    img {
                        src: "{cap_status.predicted_image_src}",
                        style: "
                            max-width: 90%; 
                            max-height: 90%; 
                            object-fit: contain;
                            box-shadow: 0 0 20px rgba(0,0,0,0.5);
                        ",
                    }
                }
            }
        }
    }
}
