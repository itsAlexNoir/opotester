//! Topic suggestions for an untagged question: TF-IDF cosine against one «document» per topic,
//! built from the topic title and from the questions already tagged with it.

use std::collections::HashMap;

use crate::syllabus::Syllabus;

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub topic: u32,
    /// Cosine similarity, 0..=1.
    pub score: f64,
}

const STOPWORDS: &[&str] = &[
    "de", "la", "el", "los", "las", "un", "una", "unos", "unas", "en", "y", "o", "a", "que", "se", "es", "por", "con", "para", "del", "al",
    "su", "sus", "como", "mas", "sin", "son", "ser", "cual", "cuales", "segun", "entre", "sobre", "este", "esta", "esto", "estos", "estas",
    "lo", "le", "les", "no", "si", "ni", "ha", "han", "hay", "puede", "pueden", "cada", "todo", "todos", "todas", "otro", "otra", "solo",
    "siguientes", "siguiente", "correcta", "correcto", "afirmacion", "opcion", "respuesta", "cuando", "donde", "como", "tambien", "ante",
];

fn fold(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        other => other,
    }
}

/// Lower-case words without accents, stop words removed, cut to six letters as a crude stem
/// (so «algoritmos» and «algoritmo», «estadístico» and «estadística» meet).
pub fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(fold)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .filter(|w| w.chars().count() >= 3 && !STOPWORDS.contains(w))
        .map(|w| w.chars().take(6).collect())
        .collect()
}

#[derive(Debug, Clone)]
pub struct TopicSuggester {
    idf: HashMap<String, f64>,
    /// Per topic: normalised tf-idf vector.
    topics: Vec<(u32, HashMap<String, f64>)>,
}

impl TopicSuggester {
    /// `tagged` are `(topic number, text)` pairs of questions that already have a topic.
    pub fn new(syllabus: &Syllabus, tagged: &[(u32, String)]) -> Self {
        let mut counts: HashMap<u32, HashMap<String, f64>> = HashMap::new();
        for t in syllabus.topics() {
            let doc = counts.entry(t.number).or_default();
            for w in tokens(&t.title) {
                *doc.entry(w).or_default() += 3.0; // a title word weighs more than a word of one question
            }
        }
        for (topic, text) in tagged {
            if let Some(doc) = counts.get_mut(topic) {
                for w in tokens(text) {
                    *doc.entry(w).or_default() += 1.0;
                }
            }
        }
        let n = counts.len().max(1) as f64;
        let mut df: HashMap<&str, f64> = HashMap::new();
        for doc in counts.values() {
            for w in doc.keys() {
                *df.entry(w.as_str()).or_default() += 1.0;
            }
        }
        let idf: HashMap<String, f64> = df.into_iter().map(|(w, d)| (w.to_string(), (n / d).ln() + 1.0)).collect();
        let mut topics: Vec<(u32, HashMap<String, f64>)> = counts
            .into_iter()
            .map(|(topic, doc)| {
                let mut v: HashMap<String, f64> = doc.into_iter().map(|(w, c)| { let weight = (1.0 + c).ln() * idf[&w]; (w, weight) }).collect();
                normalise(&mut v);
                (topic, v)
            })
            .collect();
        topics.sort_by_key(|(t, _)| *t);
        Self { idf, topics }
    }

    /// Best topics for `text`, highest similarity first; topics with no word in common are left out.
    pub fn suggest(&self, text: &str, limit: usize) -> Vec<Suggestion> {
        let mut tf: HashMap<String, f64> = HashMap::new();
        for w in tokens(text) {
            *tf.entry(w).or_default() += 1.0;
        }
        let mut q: HashMap<String, f64> =
            tf.into_iter().filter_map(|(w, c)| self.idf.get(&w).map(|idf| (w.clone(), (1.0 + c).ln() * idf))).collect();
        normalise(&mut q);
        let mut out: Vec<Suggestion> = self
            .topics
            .iter()
            .map(|(topic, v)| Suggestion { topic: *topic, score: q.iter().map(|(w, x)| x * v.get(w).copied().unwrap_or(0.0)).sum() })
            .filter(|s| s.score > 0.0)
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.topic.cmp(&b.topic)));
        out.truncate(limit);
        out
    }
}

fn normalise(v: &mut HashMap<String, f64>) {
    let norm = v.values().map(|x| x * x).sum::<f64>().sqrt();
    if norm > 0.0 {
        v.values_mut().for_each(|x| *x /= norm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;

    fn tec() -> Syllabus {
        builtin::syllabi().unwrap().into_iter().find(|s| s.id == "tec-d3").unwrap()
    }

    #[test]
    fn tokens_drop_accents_stopwords_and_endings() {
        assert_eq!(tokens("El Algoritmo estadístico de la Ciencia"), vec!["algori", "estadi", "cienci"]);
        assert_eq!(tokens("¿Qué es un  PDE?"), vec!["pde"]);
    }

    #[test]
    fn titles_alone_find_an_obvious_topic() {
        let s = tec();
        let target = s.topics().find(|t| t.title.starts_with("Pruebas de hipótesis")).expect("hypothesis-test topic");
        let suggester = TopicSuggester::new(&s, &[]);
        let top = suggester.suggest("En las pruebas de hipótesis, ¿cuándo se usa chi-cuadrado frente a ANOVA?", 3);
        assert_eq!(top[0].topic, target.number, "{top:?}");
        assert!(top[0].score > 0.0 && top[0].score <= 1.0);
    }

    #[test]
    fn tagged_questions_teach_the_suggester_new_vocabulary() {
        let s = tec();
        let topic = s.topics().nth(10).unwrap().number;
        let other = s.topics().nth(30).unwrap().number;
        let tagged = vec![
            (topic, "El coeficiente zzyzx de Wombat mide la dispersión".to_string()),
            (topic, "wombat y zzyzx aparecen siempre juntos".to_string()),
            (other, "algo completamente distinto sobre otra cosa".to_string()),
        ];
        let top = TopicSuggester::new(&s, &tagged).suggest("¿Qué es el wombat zzyzx?", 1);
        assert_eq!(top[0].topic, topic);
    }

    #[test]
    fn unrelated_text_yields_nothing() {
        assert!(TopicSuggester::new(&tec(), &[]).suggest("qqqq wwww eeee", 3).is_empty());
    }
}
