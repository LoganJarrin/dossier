//! URL normalisation and same-story clustering (title trigram Jaccard).

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use reqwest::Url;

pub const JACCARD_THRESHOLD: f64 = 0.6;
pub const WINDOW_HOURS: i64 = 48;

const TRACKING_PARAMS: [&str; 9] = ["fbclid", "gclid", "mc_cid", "mc_eid", "ref", "ref_src", "source", "cmpid", "guccounter"];

/// Canonical form used as the unique key: https, lowercase host without
/// `www.`, no fragment, no tracking params, sorted query, no trailing slash.
pub fn normalize_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_lowercase();
            !k.starts_with("utm_") && !TRACKING_PARAMS.contains(&k.as_str())
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    let path = url.path().trim_end_matches('/').to_string();
    let query = if pairs.is_empty() {
        String::new()
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in &pairs {
            ser.append_pair(k, v);
        }
        format!("?{}", ser.finish())
    };
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("https://{host}{port}{path}{query}"))
}

/// Character trigrams of a lowercased, punctuation-free title.
pub fn trigrams(title: &str) -> HashSet<String> {
    let cleaned: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = format!(" {words} ").chars().collect();
    chars.windows(3).map(|w| w.iter().collect()).collect()
}

pub fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    inter / union
}

/// An already-clustered item considered as a match candidate.
pub struct Candidate {
    pub cluster_id: String,
    pub grams: HashSet<String>,
    pub published: DateTime<Utc>,
}

/// Best matching cluster within the time window, if any clears the threshold.
pub fn find_cluster<'a>(title: &str, published: DateTime<Utc>, existing: &'a [Candidate]) -> Option<&'a str> {
    let grams = trigrams(title);
    let window = Duration::hours(WINDOW_HOURS);
    existing
        .iter()
        .filter(|c| (c.published - published).abs() <= window)
        .map(|c| (c, jaccard(&grams, &c.grams)))
        .filter(|(_, s)| *s > JACCARD_THRESHOLD)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| c.cluster_id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls() {
        assert_eq!(
            normalize_url("http://www.Example.com/a/b/?utm_source=x&b=2&a=1&fbclid=z#frag").unwrap(),
            "https://example.com/a/b?a=1&b=2"
        );
        assert_eq!(normalize_url("https://example.com/").unwrap(), "https://example.com");
        assert_eq!(
            normalize_url("https://example.com/x").unwrap(),
            normalize_url("https://www.example.com/x/?utm_medium=rss").unwrap()
        );
        assert!(normalize_url("mailto:a@b.c").is_none());
        assert!(normalize_url("not a url").is_none());
    }

    #[test]
    fn trigram_similarity() {
        let a = trigrams("OpenAI releases GPT-6 with longer context");
        let b = trigrams("OpenAI releases GPT-6, with longer context!");
        let c = trigrams("Mistral raises new funding round");
        assert!((jaccard(&a, &b) - 1.0).abs() < 1e-9);
        assert!(jaccard(&a, &c) < 0.2);
        assert_eq!(jaccard(&HashSet::new(), &HashSet::new()), 0.0);
    }

    #[test]
    fn clusters_within_window_only() {
        let now = Utc::now();
        let existing = vec![
            Candidate { cluster_id: "c1".into(), grams: trigrams("Google DeepMind unveils Gemini 4 model"), published: now },
            Candidate {
                cluster_id: "old".into(),
                grams: trigrams("Anthropic launches Claude agent tools"),
                published: now - Duration::hours(72),
            },
        ];
        assert_eq!(find_cluster("Google DeepMind unveils Gemini 4 model today", now, &existing), Some("c1"));
        assert_eq!(find_cluster("Anthropic launches Claude agent tools", now, &existing), None);
        assert_eq!(find_cluster("Something unrelated entirely", now, &existing), None);
    }
}
