use dioxus::prelude::*;
use opotester_core::ExamProfile;
use opotester_store::{Store, queries};

use crate::Boot;
use crate::pages::{banco::Banco, progreso::Progreso, home::Home, import::Importar, import_exam::ImportarExamen, nuevo::Nuevo, preview::Preview, repaso::Repaso, resultado::Resultado, test::Test};

const CSS: &str = include_str!("../assets/app.css");
/// The logo mark, drawn inline so it works offline and in dark mode.
const LOGO: &str = include_str!("../../../assets/logo/mark.svg");

#[derive(Routable, Clone, PartialEq)]
pub enum Route {
    #[layout(Shell)]
    #[route("/")]
    Home {},
    #[route("/nuevo")]
    Nuevo {},
    #[route("/repaso")]
    Repaso {},
    #[route("/test/:id")]
    Test { id: i64 },
    #[route("/resultado/:id")]
    Resultado { id: i64 },
    #[route("/progreso")]
    Progreso {},
    #[route("/banco")]
    Banco {},
    #[route("/importar")]
    Importar {},
    #[route("/importar/examen")]
    ImportarExamen {},
    #[route("/vista-previa")]
    Preview {},
}

/// Profiles and the chosen one, shared by every page.
#[derive(Clone, Copy)]
pub struct Profiles {
    pub all: Signal<Vec<ExamProfile>>,
    pub selected: Signal<String>,
}

impl Profiles {
    pub fn current(&self) -> Option<ExamProfile> {
        let id = self.selected.read();
        self.all.read().iter().find(|p| p.id == *id).cloned()
    }
}

pub fn use_store() -> Store {
    use_context::<Store>()
}

#[component]
pub fn App() -> Element {
    let boot = use_context::<Boot>();
    rsx! {
        style { dangerous_inner_html: CSS }
        match boot {
            Boot::Ready(store) => rsx! { Root { store } },
            Boot::Failed(message) => rsx! {
                main { class: "fatal",
                    h1 { "No se pudo abrir la base de datos" }
                    pre { "{message}" }
                    p { "Cierra la aplicación y revisa el archivo indicado. Tus datos no se han modificado." }
                }
            },
        }
    }
}

/// Starting address, only provided by tests that mount the app on a given screen.
#[derive(Clone)]
pub struct StartAt(pub String);

#[component]
fn Root(store: Store) -> Element {
    use_context_provider(|| store);
    if let Some(StartAt(path)) = try_consume_context::<StartAt>() {
        use_hook(|| dioxus::history::provide_history_context(std::rc::Rc::new(dioxus::history::MemoryHistory::with_initial_path(path))));
    }
    rsx! { Router::<Route> {} }
}

#[component]
fn Shell() -> Element {
    let store = use_store();
    let mut all = use_signal(Vec::<ExamProfile>::new);
    let mut selected = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    use_context_provider(|| Profiles { all, selected });

    // Load profiles and the remembered choice once.
    use_future({
        let store = store.clone();
        move || {
            let store = store.clone();
            async move {
                let loaded = store.call(|c| Ok((queries::list_profiles(c)?, queries::get_setting(c, queries::SELECTED_PROFILE)?))).await;
                match loaded {
                    Ok((profiles, remembered)) => {
                        let pick = remembered
                            .filter(|id| profiles.iter().any(|p| &p.id == id))
                            .or_else(|| profiles.iter().find(|p| p.id == opotester_core::builtin::DEFAULT_PROFILE_ID).map(|p| p.id.clone()))
                            .or_else(|| profiles.first().map(|p| p.id.clone()))
                            .unwrap_or_default();
                        selected.set(pick);
                        all.set(profiles);
                    }
                    Err(e) => error.set(Some(e.to_string())),
                }
            }
        }
    });

    let current = selected.read().clone();
    rsx! {
        div { class: "shell",
            aside { class: "sidebar",
                div { class: "brand", span { class: "brand-mark", role: "img", "aria-label": "OpoTester", dangerous_inner_html: LOGO } "OpoTester" }
                label { class: "field",
                    span { class: "field-label", "Examen" }
                    select {
                        value: "{current}",
                        onchange: move |e| {
                            let id = e.value();
                            selected.set(id.clone());
                            let store = store.clone();
                            spawn(async move {
                                if let Err(err) = store.call(move |c| queries::set_setting(c, queries::SELECTED_PROFILE, &id)).await {
                                    error.set(Some(err.to_string()));
                                }
                            });
                        },
                        for p in all.read().iter() {
                            option { key: "{p.id}", value: "{p.id}", selected: p.id == current, "{p.name}" }
                        }
                    }
                }
                nav { class: "nav",
                    Link { class: "nav-link", active_class: "active", to: Route::Home {}, "Inicio" }
                    Link { class: "nav-link", active_class: "active", to: Route::Nuevo {}, "Nuevo test" }
                    Link { class: "nav-link", active_class: "active", to: Route::Repaso {}, "Repaso" }
                    Link { class: "nav-link", active_class: "active", to: Route::Progreso {}, "Progreso" }
                    Link { class: "nav-link", active_class: "active", to: Route::Banco {}, "Banco" }
                    Link { class: "nav-link", active_class: "active", to: Route::Importar {}, "Importar" }
                    Link { class: "nav-link", active_class: "active", to: Route::Preview {}, "Vista previa de pregunta" }
                }
            }
            main { class: "content",
                if let Some(message) = error.read().as_ref() {
                    div { class: "banner error", role: "alert", "{message}" }
                }
                Outlet::<Route> {}
            }
        }
    }
}
