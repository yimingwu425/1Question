//! Offline lexical search for the question bank, with a retained compatibility worker for old local indexes.
#[cfg(test)]
use super::*;
#[cfg(test)]
use std::collections::HashSet;
use std::sync::LazyLock;
#[cfg(test)]
fn embedding(query: &str) -> Vec<f32> {
    static CONCEPTS: std::sync::LazyLock<Vec<Vec<(String, Option<regex::Regex>)>>> =
        std::sync::LazyLock::new(|| {
            let raw: Vec<Vec<String>> =
                serde_json::from_str(include_str!("../assets/concepts.json")).unwrap();
            raw.into_iter()
                .map(|group| {
                    group
                        .into_iter()
                        .map(|term| {
                            let t = term.to_lowercase();
                            let matcher = t.is_ascii().then(|| {
                                regex::Regex::new(&format!(
                                    "(^|[^a-z0-9]){}([^a-z0-9]|$)",
                                    regex::escape(&t)
                                ))
                                .unwrap()
                            });
                            (t, matcher)
                        })
                        .collect()
                })
                .collect()
        });
    let mut vector = vec![0f32; 128];
    let lower = query.to_lowercase();
    for (i, group) in CONCEPTS.iter().enumerate() {
        let mut strength: f64 = 0.;
        for (term, matcher) in group {
            let matched = matcher
                .as_ref()
                .map_or_else(|| lower.contains(term), |re| re.is_match(&lower));
            if matched {
                strength += if term.chars().count() > 3 { 1.5 } else { 1.0 };
            }
        }
        if strength > 0.0 {
            vector[i] = (vector[i] as f64 + strength.ln_1p() * 2.0) as f32;
            let j = (i + 32) % 64;
            vector[j] = (vector[j] as f64 + strength.ln_1p() * 0.8) as f32;
        }
    }
    let en = regex::Regex::new(r"[a-zA-Z0-9_\-\.\$]+").unwrap();
    let zh = regex::Regex::new(r"[一-龥]{1,4}").unwrap();
    let mut seen = HashSet::new();
    for token in en
        .find_iter(&lower)
        .map(|m| m.as_str())
        .chain(zh.find_iter(query).map(|m| m.as_str()))
    {
        if !seen.insert(token) {
            continue;
        }
        let hash = md5::Md5::digest(token.as_bytes());
        let h = u32::from_be_bytes(hash[..4].try_into().unwrap());
        let a = 64 + (h % 32) as usize;
        let b = 96 + (((h >> 8) & 0xffff) % 32) as usize;
        let sign = if h & 1 == 1 { 1.0 } else { -1.0 };
        vector[a] = (vector[a] as f64 + sign) as f32;
        vector[b] = (vector[b] as f64 - sign * 0.7) as f32;
    }
    let norm = vector
        .iter()
        .map(|x| (*x as f64) * (*x as f64))
        .sum::<f64>()
        .sqrt();
    if norm > 1e-8 {
        for v in &mut vector {
            *v = (*v as f64 / norm) as f32
        }
    } else {
        vector[0] = 1.0;
    }
    vector
}
pub(crate) fn exact_syllabus_ref(query: &str) -> bool {
    static REF: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^[0-9]+(?:\.[0-9]+){1,4}$").unwrap());
    REF.is_match(query.trim())
}

pub(crate) fn lexical_query(query: &str) -> Vec<Vec<String>> {
    static CONCEPTS: LazyLock<Vec<Vec<String>>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../assets/bilingual-search.json"))
            .expect("exam terminology")
    });
    static TOKENS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\p{Han}+|[a-z0-9]+(?:['’][a-z0-9]+)?").unwrap());
    fn aliases(term: &str, concepts: &[Vec<String>]) -> Vec<String> {
        let mut aliases = vec![term.to_owned()];
        for group in concepts
            .iter()
            .filter(|g| g.iter().any(|item| item.eq_ignore_ascii_case(term)))
        {
            for item in group.iter().filter(|item| item.as_str() != term) {
                let hits = item.to_lowercase();
                if !aliases.contains(&hits) && aliases.len() < 10 {
                    aliases.push(hits);
                }
            }
        }
        aliases
    }
    let lower = query.trim().to_lowercase();
    let exact = aliases(&lower, &CONCEPTS);
    if exact.len() > 1 {
        return vec![exact];
    }
    TOKENS
        .find_iter(&lower)
        .take(12)
        .map(|m| aliases(m.as_str(), &CONCEPTS))
        .collect()
}

pub(crate) fn english_match(term: &str) -> Option<String> {
    let term = term.replace('’', "'");
    if !term.is_ascii() || !term.bytes().any(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    // A quoted FTS5 phrase is an input value, never SQL syntax. Porter in the index handles morphology.
    Some(format!("\"{}\"", term.replace('"', "\"\"")))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_and_ascii_boundaries() {
        let a = embedding("shadow has");
        let b = embedding("ad as");
        assert_ne!(a, b);
        let q = embedding("内阻 internal resistance");
        let n: f64 = q.iter().map(|v| (*v as f64).powi(2)).sum();
        assert!((n - 1.0).abs() < 1e-6);
    }
}
