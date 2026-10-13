//! Who published a URL: a pure map from domain (and optional path prefix) to
//! the organisation behind it and what kind of source it is. The briefing
//! uses this to tell a lab's own announcement apart from press coverage, a
//! preprint, or an aggregator link.

use std::fmt;
use std::str::FromStr;

use reqwest::Url;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

/// What the owner said a configured feed is, as stored in
/// `integrations_news_sources.kind`. It classifies only the URLs the map
/// below does not know (see `classify`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedKind {
    Lab,
    Press,
    Research,
    Commentary,
    Aggregator,
}

impl FeedKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FeedKind::Lab => "lab",
            FeedKind::Press => "press",
            FeedKind::Research => "research",
            FeedKind::Commentary => "commentary",
            FeedKind::Aggregator => "aggregator",
        }
    }
}

impl fmt::Display for FeedKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for FeedKind {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "lab" => FeedKind::Lab,
            "press" => FeedKind::Press,
            "research" => FeedKind::Research,
            "commentary" => FeedKind::Commentary,
            "aggregator" => FeedKind::Aggregator,
            _ => return Err(()),
        })
    }
}

impl FromSql for FeedKind {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| FromSqlError::InvalidType)
    }
}

impl ToSql for FeedKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// An AI lab's own blog, research site or newsroom.
    OfficialLab,
    /// A company's official product, developer or code-hosting channel.
    OfficialPlatform,
    /// Preprint servers, journals and conference proceedings.
    ResearchVenue,
    /// Independent press.
    News,
    /// Link aggregators (Hacker News, Techmeme): discussion, never the story.
    Aggregator,
    /// Forums, social posts, personal blogs and other websites.
    Community,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OfficialLab => "official_lab",
            Self::OfficialPlatform => "official_platform",
            Self::ResearchVenue => "research_venue",
            Self::News => "news",
            Self::Aggregator => "aggregator",
            Self::Community => "community",
        }
    }

    /// Prompt label, e.g. "OFFICIAL LAB".
    pub fn label(self) -> &'static str {
        match self {
            Self::OfficialLab => "OFFICIAL LAB",
            Self::OfficialPlatform => "OFFICIAL PLATFORM",
            Self::ResearchVenue => "RESEARCH VENUE",
            Self::News => "NEWS",
            Self::Aggregator => "AGGREGATOR",
            Self::Community => "COMMUNITY",
        }
    }

    pub fn is_official(self) -> bool {
        matches!(self, Self::OfficialLab | Self::OfficialPlatform)
    }

    /// Lower is a better primary source for a story.
    pub fn rank(self) -> u8 {
        match self {
            Self::OfficialLab => 0,
            Self::OfficialPlatform => 1,
            Self::ResearchVenue => 2,
            Self::News => 3,
            Self::Community => 4,
            Self::Aggregator => 5,
        }
    }

    /// Kind implied by a configured feed's kind, for URLs the map does not know.
    pub fn from_feed_kind(kind: FeedKind) -> Self {
        match kind {
            FeedKind::Lab => Self::OfficialLab,
            FeedKind::Press => Self::News,
            FeedKind::Research => Self::ResearchVenue,
            FeedKind::Aggregator => Self::Aggregator,
            FeedKind::Commentary => Self::Community,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub org: String,
    pub kind: SourceKind,
    /// Extra caution for the reader, e.g. "preprint, not peer-reviewed".
    pub note: Option<&'static str>,
}

use SourceKind::{Aggregator as Agg, Community as Com, News, OfficialLab as Lab, OfficialPlatform as Plat, ResearchVenue as Venue};

/// (host, path prefix, org, kind). A host also matches its subdomains; the
/// longest host, then the longest path prefix, wins.
const DOMAINS: &[(&str, &str, &str, SourceKind)] = &[
    ("openai.com", "", "OpenAI", Lab),
    ("platform.openai.com", "", "OpenAI", Plat),
    ("anthropic.com", "", "Anthropic", Lab),
    ("docs.anthropic.com", "", "Anthropic", Plat),
    ("claude.com", "", "Anthropic", Lab),
    ("deepmind.google", "", "Google DeepMind", Lab),
    ("deepmind.com", "", "Google DeepMind", Lab),
    ("blog.google", "", "Google", Lab),
    ("ai.google.dev", "", "Google", Lab),
    ("ai.google", "", "Google", Lab),
    ("research.google", "", "Google Research", Lab),
    ("developers.googleblog.com", "", "Google", Plat),
    ("ai.meta.com", "", "Meta", Lab),
    ("research.meta.ai", "", "Meta", Lab),
    ("research.facebook.com", "", "Meta", Lab),
    ("engineering.fb.com", "", "Meta", Lab),
    ("about.fb.com", "", "Meta", Lab),
    ("llama.com", "", "Meta", Lab),
    ("mistral.ai", "", "Mistral AI", Lab),
    ("x.ai", "", "xAI", Lab),
    ("nvidia.com", "", "NVIDIA", Plat),
    ("nvidia.com", "/blog", "NVIDIA", Lab),
    ("blogs.nvidia.com", "", "NVIDIA", Lab),
    ("developer.nvidia.com", "", "NVIDIA", Lab),
    ("research.nvidia.com", "", "NVIDIA", Lab),
    ("nvidianews.nvidia.com", "", "NVIDIA", Lab),
    ("microsoft.com", "", "Microsoft", Plat),
    ("microsoft.com", "/en-us/research", "Microsoft Research", Lab),
    ("microsoft.com", "/research", "Microsoft Research", Lab),
    ("blogs.microsoft.com", "", "Microsoft", Lab),
    ("news.microsoft.com", "", "Microsoft", Lab),
    ("machinelearning.apple.com", "", "Apple", Lab),
    ("apple.com", "/newsroom", "Apple", Plat),
    ("huggingface.co", "", "Hugging Face", Plat),
    ("huggingface.co", "/blog", "Hugging Face", Lab),
    ("huggingface.co", "/papers", "Hugging Face Papers", Agg),
    ("cohere.com", "", "Cohere", Lab),
    ("cohere.ai", "", "Cohere", Lab),
    ("deepseek.com", "", "DeepSeek", Lab),
    ("qwenlm.github.io", "", "Qwen (Alibaba)", Lab),
    ("qwen.ai", "", "Qwen (Alibaba)", Lab),
    ("alibabacloud.com", "", "Alibaba Cloud", Plat),
    ("amazon.science", "", "Amazon", Lab),
    ("aboutamazon.com", "", "Amazon", Plat),
    ("allenai.org", "", "Ai2", Lab),
    ("stability.ai", "", "Stability AI", Lab),
    ("arxiv.org", "", "arXiv", Venue),
    ("openreview.net", "", "OpenReview", Venue),
    ("aclanthology.org", "", "ACL Anthology", Venue),
    ("proceedings.neurips.cc", "", "NeurIPS", Venue),
    ("proceedings.mlr.press", "", "PMLR", Venue),
    ("nature.com", "", "Nature", Venue),
    ("science.org", "", "Science", Venue),
    ("techcrunch.com", "", "TechCrunch", News),
    ("theverge.com", "", "The Verge", News),
    ("technologyreview.com", "", "MIT Technology Review", News),
    ("arstechnica.com", "", "Ars Technica", News),
    ("news.mit.edu", "", "MIT News", News),
    ("wired.com", "", "Wired", News),
    ("reuters.com", "", "Reuters", News),
    ("bloomberg.com", "", "Bloomberg", News),
    ("nytimes.com", "", "The New York Times", News),
    ("wsj.com", "", "The Wall Street Journal", News),
    ("ft.com", "", "Financial Times", News),
    ("theinformation.com", "", "The Information", News),
    ("venturebeat.com", "", "VentureBeat", News),
    ("cnbc.com", "", "CNBC", News),
    ("axios.com", "", "Axios", News),
    ("bbc.com", "", "BBC", News),
    ("bbc.co.uk", "", "BBC", News),
    ("theguardian.com", "", "The Guardian", News),
    ("404media.co", "", "404 Media", News),
    ("semafor.com", "", "Semafor", News),
    ("the-decoder.com", "", "The Decoder", News),
    ("spectrum.ieee.org", "", "IEEE Spectrum", News),
    ("zdnet.com", "", "ZDNET", News),
    ("engadget.com", "", "Engadget", News),
    ("theregister.com", "", "The Register", News),
    ("news.ycombinator.com", "", "Hacker News", Agg),
    ("hn.algolia.com", "", "Hacker News", Agg),
    ("techmeme.com", "", "Techmeme", Agg),
    ("lobste.rs", "", "Lobsters", Agg),
    ("reddit.com", "", "Reddit", Com),
    ("x.com", "", "X", Com),
    ("twitter.com", "", "X", Com),
    ("youtube.com", "", "YouTube", Com),
    ("medium.com", "", "Medium", Com),
    ("substack.com", "", "Substack", Com),
    ("simonwillison.net", "", "Simon Willison", Com),
    ("importai.substack.com", "", "Import AI", Com),
    ("jack-clark.net", "", "Import AI", Com),
    ("interconnects.ai", "", "Interconnects", Com),
    ("latent.space", "", "Latent Space", Com),
    ("semianalysis.com", "", "SemiAnalysis", Com),
    ("stratechery.com", "", "Stratechery", Com),
    ("github.blog", "", "GitHub", Plat),
    ("github.com", "", "GitHub", Plat),
];

/// Code-hosting and model-hub owners that belong to a known lab.
const OWNERS: &[(&str, &str)] = &[
    ("openai", "OpenAI"),
    ("anthropics", "Anthropic"),
    ("google-deepmind", "Google DeepMind"),
    ("google-research", "Google Research"),
    ("google", "Google"),
    ("facebookresearch", "Meta"),
    ("meta-llama", "Meta"),
    ("mistralai", "Mistral AI"),
    ("xai-org", "xAI"),
    ("nvidia", "NVIDIA"),
    ("microsoft", "Microsoft"),
    ("apple", "Apple"),
    ("huggingface", "Hugging Face"),
    ("cohere-ai", "Cohere"),
    ("cohereforai", "Cohere"),
    ("deepseek-ai", "DeepSeek"),
    ("qwenlm", "Qwen (Alibaba)"),
    ("qwen", "Qwen (Alibaba)"),
    ("allenai", "Ai2"),
    ("stability-ai", "Stability AI"),
    ("stabilityai", "Stability AI"),
];

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))
}

fn path_matches(path: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn owner_org(owner: &str) -> Option<&'static str> {
    let owner = owner.to_lowercase();
    OWNERS.iter().find(|(o, _)| *o == owner).map(|(_, org)| *org)
}

/// GitHub repos and Hugging Face model pages belong to their owner: a lab's
/// own repo or model card is first-party; anyone else's is community.
fn owned_page(host: &str, path: &str) -> Option<SourceInfo> {
    if host != "github.com" && host != "huggingface.co" {
        return None;
    }
    let owner = path.trim_start_matches('/').split('/').next().filter(|s| !s.is_empty())?;
    if host == "huggingface.co" && matches!(owner, "blog" | "papers" | "docs" | "spaces" | "datasets" | "models") {
        return None;
    }
    let (org, kind) = match owner_org(owner) {
        Some(org) => (org.to_string(), Lab),
        None if host == "github.com" => (format!("GitHub: {owner}"), Com),
        None => (format!("Hugging Face: {owner}"), Com),
    };
    Some(SourceInfo { org, kind, note: None })
}

fn note_for(host: &str) -> Option<&'static str> {
    host_matches(host, "arxiv.org").then_some("preprint, not peer-reviewed")
}

/// Look up who published `url`. `None` when the domain is unknown.
pub fn lookup(url: &str) -> Option<SourceInfo> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let path = parsed.path().to_lowercase();
    if let Some(owned) = owned_page(&host, &path) {
        return Some(owned);
    }
    DOMAINS
        .iter()
        .filter(|(d, p, _, _)| host_matches(&host, d) && path_matches(&path, p))
        .max_by_key(|(d, p, _, _)| (d.len(), p.len()))
        .map(|(_, _, org, kind)| SourceInfo { org: (*org).to_string(), kind: *kind, note: note_for(&host) })
}

/// Classify an item: the map first, then the feed it came from. A link that
/// an aggregator pointed at an unknown site is that site, not the aggregator.
pub fn classify(url: &str, feed_name: &str, feed_kind: FeedKind) -> SourceInfo {
    if let Some(info) = lookup(url) {
        return info;
    }
    let kind = SourceKind::from_feed_kind(feed_kind);
    if kind == Agg {
        let host = Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()));
        if let Some(host) = host {
            return SourceInfo { org: host, kind: Com, note: None };
        }
    }
    SourceInfo { org: feed_name.to_string(), kind, note: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn org_kind(url: &str) -> Option<(String, SourceKind)> {
        lookup(url).map(|i| (i.org, i.kind))
    }

    #[test]
    fn feed_kinds_keep_their_wire_strings() {
        let all = [FeedKind::Lab, FeedKind::Press, FeedKind::Research, FeedKind::Commentary, FeedKind::Aggregator];
        let wire = ["lab", "press", "research", "commentary", "aggregator"];
        assert_eq!(serde_json::to_value(all).unwrap(), serde_json::json!(wire));
        for (kind, s) in all.into_iter().zip(wire) {
            assert_eq!(kind.as_str(), s);
            assert_eq!(s.parse::<FeedKind>(), Ok(kind));
        }
        assert!("blog".parse::<FeedKind>().is_err());
        assert!(serde_json::from_str::<FeedKind>("\"blog\"").is_err(), "an unknown kind from Settings never reaches the store");
        assert_eq!(SourceKind::from_feed_kind(FeedKind::Commentary), SourceKind::Community);
    }

    #[test]
    fn matches_labs_and_subdomains() {
        assert_eq!(org_kind("https://ai.meta.com/blog/muse-wonder/"), Some(("Meta".into(), Lab)));
        assert_eq!(org_kind("https://www.openai.com/index/gpt-6"), Some(("OpenAI".into(), Lab)));
        assert_eq!(org_kind("https://cdn.openai.com/paper.pdf"), Some(("OpenAI".into(), Lab)));
        assert_eq!(org_kind("https://deepmind.google/discover/blog/x"), Some(("Google DeepMind".into(), Lab)));
        assert_eq!(org_kind("https://blog.google/technology/ai/x/"), Some(("Google".into(), Lab)));
        assert_eq!(org_kind("https://ai.google.dev/gemini-api/docs"), Some(("Google".into(), Lab)));
        assert_eq!(org_kind("https://about.fb.com/news/2026/10/llama/"), Some(("Meta".into(), Lab)));
        assert_eq!(org_kind("https://x.ai/news/grok-5"), Some(("xAI".into(), Lab)));
        assert_eq!(org_kind("https://api-docs.deepseek.com/news/x"), Some(("DeepSeek".into(), Lab)));
        assert_eq!(org_kind("https://qwenlm.github.io/blog/qwen4/"), Some(("Qwen (Alibaba)".into(), Lab)));
        assert_eq!(org_kind("https://machinelearning.apple.com/research/x"), Some(("Apple".into(), Lab)));
    }

    #[test]
    fn lookalike_domains_do_not_match() {
        assert_eq!(lookup("https://notopenai.com/news"), None);
        assert_eq!(lookup("https://openai.com.evil.net/news"), None);
        assert_eq!(org_kind("https://max.ai/news").map(|x| x.0), None, "x.ai must not match max.ai");
        assert_eq!(lookup("ftp://openai.com/x"), None);
    }

    #[test]
    fn path_prefixes_pick_the_right_channel() {
        assert_eq!(org_kind("https://www.nvidia.com/blog/x"), Some(("NVIDIA".into(), Lab)));
        assert_eq!(org_kind("https://www.nvidia.com/en-us/gpus/"), Some(("NVIDIA".into(), Plat)));
        assert_eq!(org_kind("https://www.nvidia.com/blogger"), Some(("NVIDIA".into(), Plat)));
        assert_eq!(org_kind("https://developer.nvidia.com/blog/x"), Some(("NVIDIA".into(), Lab)));
        assert_eq!(org_kind("https://www.microsoft.com/en-us/research/blog/x/"), Some(("Microsoft Research".into(), Lab)));
        assert_eq!(org_kind("https://huggingface.co/blog/smollm4"), Some(("Hugging Face".into(), Lab)));
        assert_eq!(org_kind("https://huggingface.co/papers/2610.01234"), Some(("Hugging Face Papers".into(), Agg)));
    }

    #[test]
    fn repos_and_model_cards_belong_to_their_owner() {
        assert_eq!(org_kind("https://github.com/meta-llama/llama-models/releases"), Some(("Meta".into(), Lab)));
        assert_eq!(org_kind("https://github.com/someone/tool"), Some(("GitHub: someone".into(), Com)));
        assert_eq!(org_kind("https://huggingface.co/deepseek-ai/DeepSeek-V5"), Some(("DeepSeek".into(), Lab)));
        assert_eq!(org_kind("https://github.com"), Some(("GitHub".into(), Plat)));
    }

    #[test]
    fn venues_news_and_aggregators() {
        let arxiv = lookup("https://arxiv.org/abs/2610.01234").unwrap();
        assert_eq!((arxiv.kind, arxiv.note), (Venue, Some("preprint, not peer-reviewed")));
        assert_eq!(org_kind("https://www.theverge.com/ai/1"), Some(("The Verge".into(), News)));
        assert_eq!(org_kind("https://news.ycombinator.com/item?id=1"), Some(("Hacker News".into(), Agg)));
        assert_eq!(org_kind("https://old.reddit.com/r/LocalLLaMA/x"), Some(("Reddit".into(), Com)));
        assert_eq!(org_kind("https://lobste.rs/s/7r9dcc"), Some(("Lobsters".into(), Agg)));
        assert_eq!(org_kind("https://the-decoder.com/x/"), Some(("The Decoder".into(), News)));
        assert_eq!(org_kind("https://importai.substack.com/p/x"), Some(("Import AI".into(), Com)));
        assert_eq!(org_kind("https://github.blog/ai-and-ml/x/"), Some(("GitHub".into(), Plat)));
    }

    #[test]
    fn classify_falls_back_to_the_feed_or_the_target_host() {
        let unknown_lab = classify("https://newlab.example/post", "New Lab", FeedKind::Lab);
        assert_eq!((unknown_lab.org.as_str(), unknown_lab.kind), ("New Lab", Lab));
        let via_hn = classify("https://someblog.dev/post", "Hacker News (100+ points)", FeedKind::Aggregator);
        assert_eq!((via_hn.org.as_str(), via_hn.kind), ("someblog.dev", Com));
        let hn_self = classify("https://news.ycombinator.com/item?id=2", "Hacker News (100+ points)", FeedKind::Aggregator);
        assert_eq!(hn_self.kind, Agg);
    }
}
