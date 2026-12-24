use dioxus::prelude::*;
use opotester_core::ExamProfile;
use opotester_store::{Store, queries};

use crate::Boot;
use crate::pages::{banco::Banco, progreso::Progreso, home::Home, import::Importar, import_exam::ImportarExamen, nuevo::Nuevo, preview::Preview, ayuda::Ayuda, repaso::Repaso, resultado::Resultado, test::Test};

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
    #[route("/ayuda?:s")]
    Ayuda { s: String },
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

    // System back (Android): previous screen, or leave the app from the first one.
    let nav = use_navigator();
    use_future(move || async move {
        loop {
            crate::platform::wait_back().await;
            if nav.can_go_back() {
                nav.go_back();
            } else {
                crate::platform::leave_app();
            }
        }
    });

    let current = selected.read().clone();
    let change_profile = use_callback({
        let store = store.clone();
        move |id: String| {
            selected.set(id.clone());
            let store = store.clone();
            spawn(async move {
                if let Err(err) = store.call(move |c| queries::set_setting(c, queries::SELECTED_PROFILE, &id)).await {
                    error.set(Some(err.to_string()));
                }
            });
        }
    });
    let mut more_open = use_signal(|| false);

    rsx! {
        div { class: "shell",
            aside { class: "sidebar",
                div { class: "brand", span { class: "brand-mark", role: "img", "aria-label": "OpoTester", dangerous_inner_html: LOGO } "OpoTester" }
                label { class: "field",
                    span { class: "field-label", "Examen" }
                    ProfileSelect { all, current: current.clone(), on_change: change_profile }
                }
                nav { class: "nav",
                    Link { class: "nav-link", active_class: "active", to: Route::Home {}, "Inicio" }
                    Link { class: "nav-link", active_class: "active", to: Route::Nuevo {}, "Nuevo test" }
                    Link { class: "nav-link", active_class: "active", to: Route::Repaso {}, "Repaso" }
                    Link { class: "nav-link", active_class: "active", to: Route::Progreso {}, "Progreso" }
                    Link { class: "nav-link", active_class: "active", to: Route::Banco {}, "Banco" }
                    Link { class: "nav-link", active_class: "active", to: Route::Importar {}, "Importar" }
                    Link { class: "nav-link", active_class: "active", to: Route::Preview {}, "Vista previa de pregunta" }
                    Link { class: "nav-link", active_class: "active", to: Route::Ayuda { s: String::new() }, "Ayuda" }
                }
            }
            main { class: "content",
                if let Some(message) = error.read().as_ref() {
                    div { class: "banner error", role: "alert", "{message}" }
                }
                Outlet::<Route> {}
            }
            // Phones: tabs at the bottom; the sidebar is hidden by CSS.
            nav { class: "bottom-nav", "aria-label": "Navegación",
                Link { class: "tab-link", active_class: "active", to: Route::Home {}, onclick: move |_| more_open.set(false), span { class: "tab-icon", dangerous_inner_html: ICON_HOME } "Inicio" }
                Link { class: "tab-link", active_class: "active", to: Route::Nuevo {}, onclick: move |_| more_open.set(false), span { class: "tab-icon", dangerous_inner_html: ICON_PLAY } "Nuevo" }
                Link { class: "tab-link", active_class: "active", to: Route::Repaso {}, onclick: move |_| more_open.set(false), span { class: "tab-icon", dangerous_inner_html: ICON_REVIEW } "Repaso" }
                Link { class: "tab-link", active_class: "active", to: Route::Progreso {}, onclick: move |_| more_open.set(false), span { class: "tab-icon", dangerous_inner_html: ICON_CHART } "Progreso" }
                button { class: if more_open() { "tab-link active" } else { "tab-link" }, r#type: "button", "aria-expanded": "{more_open()}", onclick: move |_| more_open.toggle(),
                    span { class: "tab-icon", dangerous_inner_html: ICON_MORE }
                    "Más"
                }
            }
            if more_open() {
                div { class: "sheet-backdrop", onclick: move |_| more_open.set(false) }
                div { class: "sheet", role: "dialog", "aria-label": "Más opciones",
                    label { class: "field",
                        span { class: "field-label", "Examen" }
                        ProfileSelect { all, current: current.clone(), on_change: change_profile }
                    }
                    Link { class: "sheet-link", to: Route::Banco {}, onclick: move |_| more_open.set(false), "Banco de preguntas" }
                    Link { class: "sheet-link", to: Route::Importar {}, onclick: move |_| more_open.set(false), "Importar preguntas o examen" }
                    Link { class: "sheet-link", to: Route::Preview {}, onclick: move |_| more_open.set(false), "Vista previa de pregunta" }
                    Link { class: "sheet-link", to: Route::Ayuda { s: String::new() }, onclick: move |_| more_open.set(false), "Ayuda: guía de uso" }
                }
            }
        }
    }
}

/// The exam chooser, used in the sidebar and in the phone's «Más» sheet.
#[component]
fn ProfileSelect(all: Signal<Vec<ExamProfile>>, current: String, on_change: Callback<String>) -> Element {
    rsx! {
        select {
            value: "{current}",
            onchange: move |e| on_change.call(e.value()),
            for p in all.read().iter() {
                option { key: "{p.id}", value: "{p.id}", selected: p.id == current, "{p.name}" }
            }
        }
    }
}

// Tab icons: 24 px outlines that take the text colour.
const ICON_HOME: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 11l9-8 9 8M5 10v10h5v-6h4v6h5V10"/></svg>"#;
const ICON_PLAY: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="3" width="16" height="18" rx="3"/><path d="M8 9h8M8 13h8M8 17h5"/></svg>"#;
const ICON_REVIEW: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12a8 8 0 0 1 14-5l2 2M20 4v5h-5M20 12a8 8 0 0 1-14 5l-2-2M4 20v-5h5"/></svg>"#;
const ICON_CHART: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 20V4M4 20h16M8 16v-5M12 16V8M16 16v-3"/></svg>"#;
const ICON_MORE: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="19" cy="12" r="1.5"/></svg>"#;
