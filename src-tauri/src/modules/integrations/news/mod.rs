//! AI news: feeds (aggregator links resolved to the article) → dedup/cluster →
//! source registry → diversity-aware ranking → linked article text for thin
//! excerpts → neutral daily briefing, plus on-demand research per story.

pub mod aggregators;
pub mod article;
pub mod briefing;
pub mod cluster;
pub mod extract;
pub mod feeds;
pub mod hn_comments;
pub mod prompt;
pub mod rank;
pub mod registry;
pub mod research;
pub mod research_prompt;
pub mod stories;
pub mod store;
