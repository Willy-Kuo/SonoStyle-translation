use crate::Route;
use dioxus::prelude::*;

const APP_CSS: Asset = asset!("/assets/styling/app.css");

/// The Navbar component that will be rendered on all pages of our app since every page is under the layout.
///
///
/// This layout component wraps the UI of [Route::Home] and [Route::Blog] in a common navbar. The contents of the Home and Blog
/// routes will be rendered under the outlet inside this component
#[component]
pub fn Navbar() -> Element {
    let nav = use_navigator();
    let handle_keydown = move |evt: KeyboardEvent| {
        if evt.key() == Key::Escape {
            nav.push(Route::Home {});
        }
    };

    rsx! {
        document::Link { rel: "stylesheet", href: APP_CSS }

        nav {
            onkeydown: handle_keydown,
            class: "navbar",

            Link {
                to: Route::Home {  },
                style: "text-decoration: none;",
                div { class: "navbar-brand", "SonoTranslation" }
            }

            Link { to: Route::Dashboard {  }, "Dashboard" }
            Link { to: Route::Settings {  }, "Settings" }
            Link { to: Route::Models {  }, "Models" }
        }

        Outlet::<Route> {}
    }
}
