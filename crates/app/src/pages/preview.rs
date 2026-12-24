//! A real question rendered with the production card: proves Markdown + math + interaction.

use dioxus::prelude::*;
use opotester_core::scoring::expected_value_of_guess;

use crate::app::Profiles;
use crate::fmt::signed;
use crate::ui::question_card::QuestionCard;
use crate::ui::render::markdown_to_html;

const STEM: &str = "En el método de Euler explícito para el problema de valor inicial $y' = f(t, y)$ con paso $h$, \
la aproximación en el instante siguiente se obtiene como:";
const OPTIONS: [&str; 4] = [
    "$y_{n+1} = y_n + h\\, f(t_n, y_n)$",
    "$y_{n+1} = y_n + h\\, f(t_{n+1}, y_{n+1})$",
    "$y_{n+1} = y_n + \\frac{h}{2}\\left[f(t_n, y_n) + f(t_{n+1}, y_{n+1})\\right]$",
    "$y_{n+1} = y_{n-1} + 2h\\, f(t_n, y_n)$",
];
const EXPLANATION: &str = "Euler explícito usa la pendiente en el punto actual; la opción (b) es Euler implícito \
(requiere resolver una ecuación en $y_{n+1}$), la (c) es el trapecio y la (d) es el salto de la rana (*leapfrog*). \
El error global es $O(h)$:\n\n$$ y(t_n) - y_n = O(h) $$";

#[component]
pub fn Preview() -> Element {
    let profiles = use_context::<Profiles>();
    let stem = use_memo(|| markdown_to_html(STEM));
    let options = use_memo(|| OPTIONS.iter().map(|o| markdown_to_html(o)).collect::<Vec<_>>());
    let explanation = use_memo(|| markdown_to_html(EXPLANATION));
    let mut selected = use_signal(|| None::<usize>);
    let mut struck = use_signal(|| vec![false; OPTIONS.len()]);

    let remaining = struck.read().iter().filter(|s| !**s).count() as u32;
    let advice = profiles.current().map(|p| {
        let ev = expected_value_of_guess(remaining, p.scoring.penalty_per_wrong);
        (ev, p.scoring.penalty_per_wrong.to_string())
    });

    rsx! {
        header { class: "page-head",
            h1 { "Vista previa de pregunta" }
            p { class: "muted", "Así se ve una pregunta en el test: texto con fórmulas, alternativas y descarte. Pulsa una alternativa para marcarla y ✕ para descartarla." }
        }
        QuestionCard {
            number: 1,
            stem: stem(),
            options: options(),
            selected: selected(),
            struck: struck(),
            on_select: move |i: usize| {
                selected.set(if selected() == Some(i) { None } else { Some(i) });
                // Choosing an option brings it back if it had been ruled out.
                struck.with_mut(|s| s[i] = false);
            },
            on_strike: move |i: usize| {
                struck.with_mut(|s| s[i] = !s[i]);
                if selected() == Some(i) { selected.set(None); }
            },
        }
        if let Some((ev, penalty)) = advice {
            aside { class: "hint",
                strong { "Quedan {remaining} alternativas. " }
                if remaining == 0 { "Has descartado todas." }
                else if ev > 1e-9 { "Con una penalización de −{penalty}, responder a ciegas entre ellas vale {signed(ev, 2)} aciertos de media: compensa contestar." }
                else if ev < -1e-9 { "Responder a ciegas entre ellas vale {signed(ev, 2)} aciertos de media: mejor déjala en blanco si no puedes descartar más." }
                else { "Responder a ciegas vale 0 de media: es indiferente." }
            }
        }
        section { class: "panel",
            h2 { "Explicación" }
            div { class: "prose", dangerous_inner_html: "{explanation}" }
        }
    }
}
