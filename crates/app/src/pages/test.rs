//! Taking a test: one scrolling page with every question, a sticky bar, a side navigator,
//! keyboard control, strike-out, a timer and autosave.

use std::rc::Rc;
use std::time::Duration;

use dioxus::prelude::*;
use opotester_core::{Fraction, Mode, Timer, expected_value_of_guess};
use opotester_store::sessions::{self, SessionData};

use crate::app::{Route, use_store};
use crate::clock::{clock, now_ms};
use crate::fmt::signed;
use crate::ui::feedback::Feedback;
use crate::ui::question_card::QuestionCard;
use crate::ui::render::{RenderedQuestion, render_question};

#[component]
pub fn Test(id: i64) -> Element {
    let store = use_store();
    let data = use_resource(use_reactive!(|id| {
        let store = store.clone();
        async move { store.call(move |c| sessions::load_session(c, id)).await }
    }));
    match &*data.read_unchecked() {
        None => rsx! { p { class: "muted", "Cargando el test…" } },
        Some(Err(e)) => rsx! { div { class: "banner error", role: "alert", "{e}" } },
        Some(Ok(None)) => rsx! {
            div { class: "banner error", role: "alert", "Este test ya no existe." }
            Link { class: "inline-link", to: Route::Home {}, "Volver al inicio" }
        },
        Some(Ok(Some(d))) if d.meta.finished_at.is_some() => rsx! { Go { to: Route::Resultado { id } } },
        Some(Ok(Some(d))) => rsx! { TestView { key: "{id}", data: d.clone() } },
    }
}

/// Navigates as soon as it is drawn.
#[component]
pub fn Go(to: Route) -> Element {
    let nav = use_navigator();
    use_effect(move || {
        nav.replace(to.clone());
    });
    rsx! { p { class: "muted", "Un momento…" } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct ItemState {
    chosen: Option<u8>,
    struck: u32,
    flagged: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    None,
    Finish,
    Help,
}

/// What never changes during a test.
struct Shared {
    id: i64,
    mode: Mode,
    qids: Vec<i64>,
    orders: Vec<Vec<u8>>,
    /// Original index of the right option, per question.
    correct: Vec<u8>,
    penalty: Fraction,
}

impl Shared {
    fn display_of(&self, pos: usize, original: u8) -> Option<usize> {
        self.orders[pos].iter().position(|o| *o == original)
    }
}

const KEYS_JS: &str = r#"
if (window.__opoKey) window.removeEventListener('keydown', window.__opoKey);
window.__opoKey = (e) => {
  const tag = e.target && e.target.tagName;
  if (tag === 'TEXTAREA' || tag === 'INPUT' || tag === 'SELECT') return;
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') e.preventDefault();
  dioxus.send(e.key);
};
window.addEventListener('keydown', window.__opoKey);
"#;

const OBSERVE_JS: &str = r#"
if (window.__opoObs) window.__opoObs.disconnect();
window.__opoObs = new IntersectionObserver((entries) => {
  for (const en of entries) {
    if (en.isIntersecting) dioxus.send(parseInt(en.target.id.slice(2), 10) - 1);
  }
}, { rootMargin: '-45% 0px -45% 0px' });
document.querySelectorAll('article.q-card').forEach((el) => window.__opoObs.observe(el));
"#;

fn scroll_to(pos: usize) {
    let _ = document::eval(&format!("document.getElementById('q-{}')?.scrollIntoView({{block:'center'}})", pos + 1));
}

/// The clock. It owns its own `now`, so its half-second tick redraws only these few characters.
#[component]
fn ClockFace(timer: Timer, started: Signal<i64>, deadline: Signal<Option<i64>>, paused: Signal<Option<i64>>) -> Element {
    let mut now = use_signal(now_ms);
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if paused.peek().is_none() {
                now.set(now_ms());
            }
        }
    });
    let t = paused().unwrap_or(now());
    let end = match timer {
        Timer::Countdown { .. } => deadline(),
        _ => None,
    };
    let (text, urgent) = match end {
        Some(end) => {
            let left = end - t;
            (if left >= 0 { clock(left) } else { format!("+{}", clock(-left)) }, left < 60_000)
        }
        None => (clock(t - started()), false),
    };
    rsx! {
        div { class: if urgent { "timer urgent" } else { "timer" }, role: "timer", "aria-label": "Tiempo",
            span { class: "timer-text", "{text}" }
        }
    }
}

#[component]
fn TestView(data: SessionData) -> Element {
    let store = use_store();
    let nav = use_navigator();

    let shared = use_hook(|| {
        Rc::new(Shared {
            id: data.meta.id,
            mode: data.meta.mode,
            qids: data.items.iter().map(|i| i.question_id).collect(),
            orders: data.items.iter().map(|i| i.option_order.clone()).collect(),
            correct: data.questions.iter().map(|q| q.correct as u8).collect(),
            penalty: data.meta.profile.scoring.penalty_per_wrong,
        })
    });
    let rendered: Rc<Vec<RenderedQuestion>> = use_hook(|| Rc::new(data.questions.iter().map(render_question).collect()));
    let section_names: Rc<Vec<Option<String>>> = use_hook(|| {
        let multi = data.meta.profile.sections.len() > 1;
        Rc::new(
            data.items
                .iter()
                .map(|i| if multi { data.meta.profile.section(&i.section_id).map(|s| s.name.clone()) } else { None })
                .collect(),
        )
    });

    let n = shared.qids.len();
    let practice = shared.mode == Mode::Practice;
    let timer = data.meta.config.timer;
    let auto_submit = data.meta.config.auto_submit;

    let mut items = use_signal(|| {
        data.items.iter().map(|i| ItemState { chosen: i.chosen, struck: i.struck_mask, flagged: i.flagged }).collect::<Vec<_>>()
    });
    let mut current = use_signal(|| data.items.iter().position(|i| i.chosen.is_none()).unwrap_or(0));
    let mut started = use_signal(|| data.meta.started_at);
    let mut deadline = use_signal(|| data.meta.deadline_ms);
    // Time per question lives apart from the rendered state: ticking it must not redraw the page.
    let mut times = use_signal(|| data.items.iter().map(|i| i.time_spent_ms).collect::<Vec<i64>>());
    let mut paused = use_signal(|| None::<i64>);
    let mut dialog = use_signal(|| Dialog::None);
    // Phones show the question map as a bottom sheet instead of a side column.
    let mut map_open = use_signal(|| false);
    let mut strike_mode = use_signal(|| false);
    let mut toast = use_signal(|| None::<String>);
    let mut warned = use_signal(|| 0u8);
    let mut finishing = use_signal(|| false);

    let show_toast = use_callback(move |text: String| {
        toast.set(Some(text.clone()));
        spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if toast.peek().as_deref() == Some(text.as_str()) {
                toast.set(None);
            }
        });
    });

    // Writes one item's state to the database; practice answers also feed the spaced review.
    let persist = use_callback({
        let (store, shared) = (store.clone(), shared.clone());
        move |(pos, review): (usize, Option<bool>)| {
            let s = items.peek()[pos];
            let (store, id, qid) = (store.clone(), shared.id, shared.qids[pos]);
            spawn(async move {
                let saved = store
                    .call(move |c| {
                        sessions::save_item(c, id, pos, s.chosen, s.struck, s.flagged)?;
                        if let Some(ok) = review {
                            sessions::record_review(c, qid, ok, now_ms())?;
                        }
                        Ok(())
                    })
                    .await;
                if let Err(e) = saved {
                    show_toast.call(format!("No se pudo guardar la respuesta: {e}"));
                }
            });
        }
    });

    let goto = use_callback(move |pos: usize| {
        current.set(pos);
        scroll_to(pos);
    });

    let answer = use_callback({
        let shared = shared.clone();
        move |(pos, disp): (usize, usize)| {
            let Some(&original) = shared.orders[pos].get(disp) else { return };
            let before = items.peek()[pos];
            if practice && before.chosen.is_some() {
                return;
            }
            current.set(pos);
            // Clicking the chosen option again clears it (exam mode only).
            let chosen = if !practice && before.chosen == Some(original) { None } else { Some(original) };
            items.write()[pos].chosen = chosen;
            if chosen.is_some() {
                items.write()[pos].struck &= !(1 << original);
            }
            persist.call((pos, if practice { chosen.map(|c| c == shared.correct[pos]) } else { None }));
        }
    });

    let strike = use_callback({
        let shared = shared.clone();
        move |(pos, disp): (usize, usize)| {
            let Some(&original) = shared.orders[pos].get(disp) else { return };
            if practice && items.peek()[pos].chosen.is_some() {
                return;
            }
            current.set(pos);
            {
                let mut all = items.write();
                let item = &mut all[pos];
                item.struck ^= 1 << original;
                if item.struck & (1 << original) != 0 && item.chosen == Some(original) {
                    item.chosen = None;
                }
            }
            persist.call((pos, None));
        }
    });

    let flag = use_callback(move |pos: usize| {
        items.write()[pos].flagged ^= true;
        persist.call((pos, None));
    });

    let clear = use_callback(move |pos: usize| {
        if practice || items.peek()[pos].chosen.is_none() {
            return;
        }
        items.write()[pos].chosen = None;
        persist.call((pos, None));
    });

    let finish = use_callback({
        let (store, shared) = (store.clone(), shared.clone());
        move |_: ()| {
            if finishing() {
                return;
            }
            finishing.set(true);
            dialog.set(Dialog::None);
            let times: Vec<(usize, i64)> = times.peek().iter().copied().enumerate().collect();
            let (store, id) = (store.clone(), shared.id);
            spawn(async move {
                let done = store
                    .call(move |c| {
                        sessions::save_times(c, id, &times)?;
                        sessions::finish_session(c, id, now_ms())
                    })
                    .await;
                match done {
                    Ok(_) => {
                        nav.replace(Route::Resultado { id });
                    }
                    Err(e) => {
                        finishing.set(false);
                        show_toast.call(format!("No se pudo terminar el test: {e}"));
                    }
                }
            });
        }
    });

    let toggle_pause = use_callback({
        let (store, shared) = (store.clone(), shared.clone());
        move |_: ()| {
            let at = *paused.peek();
            match at {
                None => paused.set(Some(now_ms())),
                Some(since) => {
                    let delta = (now_ms() - since).max(0);
                    started += delta;
                    let current_deadline = *deadline.peek();
                    if let Some(d) = current_deadline {
                        deadline.set(Some(d + delta));
                    }
                    paused.set(None);
                    let (store, id) = (store.clone(), shared.id);
                    spawn(async move {
                        let _ = store.call(move |c| sessions::shift_clock(c, id, delta)).await;
                    });
                }
            }
        }
    });

    let on_key = use_callback({
        let shared = shared.clone();
        move |key: String| {
            if finishing() || paused.peek().is_some() {
                return;
            }
            if *dialog.peek() != Dialog::None {
                if key == "Escape" {
                    dialog.set(Dialog::None);
                }
                return;
            }
            let cur = *current.peek();
            let pick = |k: &str| -> Option<usize> {
                let c = k.chars().next().filter(|_| k.chars().count() == 1)?;
                match c.to_ascii_lowercase() {
                    '1'..='9' => Some(c as usize - '1' as usize),
                    l @ 'a'..='d' => Some(l as usize - 'a' as usize),
                    _ => None,
                }
            };
            match key.as_str() {
                "ArrowDown" | "j" => goto.call((cur + 1).min(n - 1)),
                "ArrowUp" | "k" => goto.call(cur.saturating_sub(1)),
                "f" => flag.call(cur),
                "x" => strike_mode.toggle(),
                "Escape" => strike_mode.set(false),
                "Backspace" | "Delete" | "0" => clear.call(cur),
                "?" => dialog.set(Dialog::Help),
                "n" => {
                    let next = (1..=n).map(|d| (cur + d) % n).find(|p| items.peek()[*p].chosen.is_none());
                    if let Some(p) = next {
                        goto.call(p);
                    }
                }
                other => {
                    if let Some(disp) = pick(other).filter(|d| *d < shared.orders[cur].len()) {
                        if *strike_mode.peek() {
                            strike_mode.set(false);
                            strike.call((cur, disp));
                        } else {
                            answer.call((cur, disp));
                        }
                    }
                }
            }
        }
    });

    // Keyboard and «which card is in the middle of the screen».
    use_future(move || async move {
        let mut ev = document::eval(KEYS_JS);
        while let Ok(key) = ev.recv::<String>().await {
            on_key.call(key);
        }
    });
    use_future(move || async move {
        let mut ev = document::eval(OBSERVE_JS);
        while let Ok(pos) = ev.recv::<usize>().await {
            if pos < n && *current.peek() != pos {
                current.set(pos);
            }
        }
    });
    // A 90-minute mock exam must not lock the phone.
    use_hook(|| crate::platform::keep_screen_on(true));
    use_drop(|| {
        crate::platform::keep_screen_on(false);
        let _ = document::eval("if (window.__opoKey) { window.removeEventListener('keydown', window.__opoKey); window.__opoKey = null; } if (window.__opoObs) { window.__opoObs.disconnect(); }");
    });

    // Clock: time per question, warnings, automatic submission, periodic save.
    use_future({
        let (store, shared) = (store.clone(), shared.clone());
        move || {
            let (store, shared) = (store.clone(), shared.clone());
            async move {
                let mut last = now_ms();
                let mut ticks = 0u32;
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let t = now_ms();
                    if paused.peek().is_some() {
                        last = t;
                        continue;
                    }
                    if *finishing.peek() {
                        continue;
                    }
                    let delta = (t - last).clamp(0, 2_000);
                    last = t;
                    let cur = *current.peek();
                    times.write()[cur] += delta;
                    ticks += 1;
                    if ticks % 60 == 0 {
                        let times: Vec<(usize, i64)> = times.peek().iter().copied().enumerate().collect();
                        let (store, id) = (store.clone(), shared.id);
                        spawn(async move {
                            let _ = store.call(move |c| sessions::save_times(c, id, &times)).await;
                        });
                    }
                    if let (Timer::Countdown { .. }, Some(end)) = (timer, *deadline.peek()) {
                        let left = end - t;
                        let level = if left <= 60_000 { 3 } else if left <= 300_000 { 2 } else if left <= 900_000 { 1 } else { 0 };
                        if level > *warned.peek() && left > 0 {
                            warned.set(level);
                            let minutes = (left + 59_999) / 60_000;
                            show_toast.call(if minutes <= 1 { "Queda 1 minuto".to_string() } else { format!("Quedan {minutes} minutos") });
                        }
                        if left <= 0 && auto_submit && *warned.peek() < 4 {
                            warned.set(4);
                            show_toast.call("Se acabó el tiempo: el test se entrega solo.".into());
                            finish.call(());
                        }
                    }
                }
            }
        }
    });

    // Derived figures for the bar and the navigator.
    let snapshot = items.read().clone();
    let answered = snapshot.iter().filter(|s| s.chosen.is_some()).count();
    let blanks = n - answered;
    let flagged_count = snapshot.iter().filter(|s| s.flagged).count();
    let cur = current();
    let penalty = shared.penalty;
    let label = data.meta.config.label.clone();

    rsx! {
        div { class: "test",
            header { class: "test-bar",
                div { class: "test-title",
                    strong { "{label}" }
                    span { class: "badge", if practice { "Práctica" } else { "Examen" } }
                }
                div { class: "test-stats",
                    span { title: "Respondidas", strong { "{answered}" } " / {n}" }
                    span { class: if blanks > 0 { "stat" } else { "stat done" }, title: "En blanco", "{blanks} en blanco" }
                    if flagged_count > 0 { span { class: "stat flag", title: "Marcadas como dudosas", "⚑ {flagged_count}" } }
                }
                div { class: "timer-box",
                    ClockFace { timer, started, deadline, paused }
                    if practice {
                        button { class: "btn small", r#type: "button", onclick: move |_| toggle_pause.call(()), if paused().is_some() { "Reanudar" } else { "Pausa" } }
                    }
                }
                div { class: "test-actions",
                    button { class: "btn small only-narrow", r#type: "button", onclick: move |_| map_open.set(true), "Mapa" }
                    button { class: "btn small hide-touch", r#type: "button", title: "Atajos de teclado (?)", onclick: move |_| dialog.set(Dialog::Help), "?" }
                    Link { class: "btn small", to: Route::Home {}, title: "Tu progreso queda guardado", "Salir" }
                    button { class: "btn primary", r#type: "button", disabled: finishing(), onclick: move |_| dialog.set(Dialog::Finish), "Finalizar" }
                }
            }

            if strike_mode() {
                div { class: "banner info", role: "status", "Descartar: pulsa el número o la letra de la alternativa (Esc cancela)." }
            }

            div { class: "test-body",
                main { class: "test-list",
                    for pos in 0..n {
                        {
                            let st = snapshot[pos];
                            let order = &shared.orders[pos];
                            let r = &rendered[pos];
                            let options: Vec<String> = order.iter().map(|o| r.options[usize::from(*o)].clone()).collect();
                            let struck: Vec<bool> = order.iter().map(|o| st.struck & (1 << o) != 0).collect();
                            let selected = st.chosen.and_then(|c| shared.display_of(pos, c));
                            let answered_here = st.chosen.is_some();
                            let reveal = practice && answered_here;
                            let correct_disp = shared.display_of(pos, shared.correct[pos]).unwrap_or(0);
                            let struck_n = struck.iter().filter(|s| **s).count() as u32;
                            let hint = (practice && !answered_here && struck_n > 0).then(|| {
                                let remaining = options.len() as u32 - struck_n;
                                (remaining, expected_value_of_guess(remaining, penalty))
                            });
                            rsx! {
                                div { key: "{pos}", class: "test-item",
                                    QuestionCard {
                                        number: pos as u32 + 1,
                                        stem: r.stem.clone(),
                                        options,
                                        selected,
                                        correct: reveal.then_some(correct_disp),
                                        struck,
                                        active: pos == cur,
                                        flagged: st.flagged,
                                        show_flag: true,
                                        locked: reveal,
                                        section: section_names[pos].clone(),
                                        on_select: move |d| answer.call((pos, d)),
                                        on_strike: move |d| strike.call((pos, d)),
                                        on_flag: move |_| flag.call(pos),
                                    }
                                    if let Some((remaining, ev)) = hint {
                                        p { class: "q-hint",
                                            "Has descartado alternativas y quedan {remaining}: contestar vale {signed(ev, 2)} puntos de media. "
                                            if ev > 1e-9 { "Merece la pena arriesgar." } else { "Aún no compensa arriesgar." }
                                        }
                                    }
                                    if reveal {
                                        Feedback {
                                            question_id: shared.qids[pos],
                                            rendered: r.clone(),
                                            answered_correctly: Some(st.chosen == Some(shared.correct[pos])),
                                            correct_display: correct_disp,
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "test-end",
                        button { class: "btn primary big", r#type: "button", onclick: move |_| dialog.set(Dialog::Finish), "Finalizar el test" }
                    }
                }
                if map_open() {
                    div { class: "sheet-backdrop only-narrow", onclick: move |_| map_open.set(false) }
                }
                aside { class: if map_open() { "test-nav open" } else { "test-nav" }, "aria-label": "Navegador de preguntas",
                    div { class: "map-head",
                        h3 { "Preguntas" }
                        button { class: "btn small only-narrow", r#type: "button", onclick: move |_| map_open.set(false), "Cerrar" }
                    }
                    div { class: "nav-grid",
                        for pos in 0..n {
                            {
                                let st = snapshot[pos];
                                let verdict = practice.then(|| st.chosen.map(|c| c == shared.correct[pos])).flatten();
                                let mut class = String::from("nav-cell");
                                match verdict {
                                    Some(true) => class.push_str(" good"),
                                    Some(false) => class.push_str(" bad"),
                                    None if st.chosen.is_some() => class.push_str(" answered"),
                                    None => {}
                                }
                                if st.flagged { class.push_str(" flagged"); }
                                if pos == cur { class.push_str(" current"); }
                                rsx! {
                                    button { key: "{pos}", class: "{class}", r#type: "button", title: "Pregunta {pos + 1}", onclick: move |_| { map_open.set(false); goto.call(pos); }, "{pos + 1}" }
                                }
                            }
                        }
                    }
                    ul { class: "nav-legend",
                        li { span { class: "nav-cell mini answered" } "Respondida" }
                        li { span { class: "nav-cell mini" } "En blanco" }
                        li { span { class: "nav-cell mini flagged" } "Dudosa" }
                    }
                }
            }

            if let Some(text) = toast() {
                div { class: "toast", role: "status", "{text}" }
            }

            if paused().is_some() {
                div { class: "overlay", role: "dialog", "aria-label": "En pausa",
                    div { class: "dialog",
                        h2 { "En pausa" }
                        p { class: "muted", "El reloj está parado y las preguntas ocultas." }
                        button { class: "btn primary", r#type: "button", onclick: move |_| toggle_pause.call(()), "Reanudar" }
                    }
                }
            }

            match dialog() {
                Dialog::Finish => rsx! {
                    div { class: "overlay", role: "dialog", "aria-label": "Finalizar el test", onclick: move |_| dialog.set(Dialog::None),
                        div { class: "dialog", onclick: move |e| e.stop_propagation(),
                            h2 { "¿Finalizar el test?" }
                            ul { class: "dialog-facts",
                                li { strong { "{answered}" } " de {n} respondidas" }
                                if blanks > 0 { li { class: "warn-text", strong { "{blanks}" } if blanks == 1 { " pregunta en blanco" } else { " preguntas en blanco" } } }
                                if flagged_count > 0 { li { strong { "{flagged_count}" } " marcadas como dudosas" } }
                            }
                            if blanks > 0 && !practice {
                                p { class: "muted",
                                    "Dejar en blanco no resta. Un fallo resta {penalty_text(penalty)} de acierto: si puedes descartar al menos una alternativa, suele compensar contestar."
                                }
                            }
                            div { class: "row end",
                                if blanks > 0 {
                                    button { class: "btn", r#type: "button", onclick: move |_| {
                                        dialog.set(Dialog::None);
                                        if let Some(p) = items.peek().iter().position(|s| s.chosen.is_none()) { goto.call(p); }
                                    }, "Ir a la primera en blanco" }
                                }
                                button { class: "btn", r#type: "button", onclick: move |_| dialog.set(Dialog::None), "Seguir" }
                                button { class: "btn primary", r#type: "button", disabled: finishing(), onclick: move |_| finish.call(()), "Finalizar y ver la nota" }
                            }
                        }
                    }
                },
                Dialog::Help => rsx! {
                    div { class: "overlay", role: "dialog", "aria-label": "Atajos de teclado", onclick: move |_| dialog.set(Dialog::None),
                        div { class: "dialog", onclick: move |e| e.stop_propagation(),
                            h2 { "Atajos de teclado" }
                            table { class: "table keys",
                                tbody {
                                    tr { td { kbd { "1" } "–" kbd { "4" } " · " kbd { "A" } "–" kbd { "D" } } td { "Elegir alternativa" } }
                                    tr { td { kbd { "J" } " / " kbd { "↓" } } td { "Pregunta siguiente" } }
                                    tr { td { kbd { "K" } " / " kbd { "↑" } } td { "Pregunta anterior" } }
                                    tr { td { kbd { "N" } } td { "Siguiente en blanco" } }
                                    tr { td { kbd { "X" } " luego número" } td { "Descartar una alternativa" } }
                                    tr { td { kbd { "F" } } td { "Marcar como dudosa" } }
                                    tr { td { kbd { "⌫" } } td { "Borrar la respuesta (examen)" } }
                                    tr { td { kbd { "?" } } td { "Esta ayuda" } }
                                }
                            }
                            div { class: "row end",
                                button { class: "btn primary", r#type: "button", onclick: move |_| dialog.set(Dialog::None), "Cerrar" }
                            }
                        }
                    }
                },
                Dialog::None => rsx! {},
            }
        }
    }
}

fn penalty_text(p: Fraction) -> String {
    format!("{}/{}", p.num(), p.den())
}

#[cfg(test)]
mod tests {
    use opotester_core::{TestConfig, Timer, builtin, plan};
    use opotester_store::{Store, review, sessions};

    use crate::testing::{render_at, seed_bank};

    fn start(store: &Store, cfg: TestConfig) -> i64 {
        let profile = builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
        let cands = store.call_blocking(|c| review::candidates(c, "tec-d3", 0)).unwrap();
        let planned = plan(&profile, &cfg, &cands, 11);
        let scoring = planned.scoring.clone();
        store.call_blocking(move |c| sessions::create_session(c, &scoring, &cfg, &planned.items, crate::clock::now_ms())).unwrap()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn exam_screen_shows_every_question_the_timer_and_the_navigator() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 120);
        let profile = builtin::profiles().unwrap().into_iter().find(|p| p.id == "tecnologos-opi-d3").unwrap();
        let id = start(&store, TestConfig::official(&profile));
        store.call_blocking(move |c| sessions::save_item(c, id, 0, Some(1), 0b0100, true)).unwrap();

        let html = render_at(&store, &format!("/test/{id}")).await;
        assert_eq!(html.matches("class=\"q-card").count(), 100, "one card per question");
        assert!(html.contains("<math"), "formulas are rendered");
        assert!(html.contains("role=\"timer\""));
        assert!(html.contains("1:29:") || html.contains("1:30:00"), "90-minute countdown: {}", &html[html.find("timer-text").unwrap_or(0)..][..60]);
        assert_eq!(html.matches("class=\"nav-cell").count() - 3, 100, "navigator cell per question (+3 legend swatches)");
        assert!(html.contains("99 en blanco"), "{}", &html[html.find("test-stats").unwrap_or(0)..][..300]);
        assert!(html.contains("class=\"q-flag on"), "the flagged question shows it");
        assert!(html.contains("Finalizar"));
        assert!(!html.contains("class=\"q-feedback"), "exam mode never reveals answers");
        assert!(!html.contains("class=\"q-option correct"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn practice_screen_reveals_feedback_only_for_answered_questions() {
        let store = Store::open_in_memory().unwrap();
        seed_bank(&store, 30);
        let mut cfg = TestConfig::practice("Práctica", 10);
        cfg.shuffle_questions = false;
        cfg.review_first = false;
        cfg.timer = Timer::None;
        let id = start(&store, cfg);
        let data = store.call_blocking(move |c| sessions::load_session(c, id)).unwrap().unwrap();
        let right = data.questions[0].correct as u8;
        store.call_blocking(move |c| sessions::save_item(c, id, 0, Some(right), 0, false)).unwrap();
        store.call_blocking(move |c| sessions::save_item(c, id, 1, Some((data.questions[1].correct as u8 + 1) % 4), 0, false)).unwrap();
        store.call_blocking(move |c| sessions::save_item(c, id, 2, None, 0b0110, false)).unwrap();

        let html = render_at(&store, &format!("/test/{id}")).await;
        // Two answered questions get feedback blocks; the blank one with struck options gets none.
        assert_eq!(html.matches("class=\"q-feedback").count(), 2, "{}", html.matches("q-feedback").count());
        assert!(html.contains("class=\"q-feedback ok") && html.contains("class=\"q-feedback bad"));
        assert!(html.contains("Reportar un problema"));
        assert!(html.contains("class=\"q-option struck"), "struck options on the unanswered question");
        assert!(html.contains("class=\"q-hint"), "the strike-out hint appears while unanswered");
        assert!(html.contains("Práctica"));
    }
}
