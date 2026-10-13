//! Pure folder classifier for synced mail. Owner rules win; then the
//! built-in checks run in a fixed order (see [`classify`]).

use std::sync::LazyLock;

use regex::Regex;

use super::senders::{
    domain_of, domain_under, is_automated_local, local_of, service_name, under_any, APPLE_DEV_WORDS,
    DEV_DOMAINS, SCHOOL_SERVICE_DOMAINS, SOCIAL_DOMAINS,
};
use crate::modules::integrations::mail::model::MailRow;

pub const IMPORTANT: &str = "important";
pub const GITHUB: &str = "github";
pub const DEV: &str = "dev";
pub const SCHOOL: &str = "school";
pub const RECEIPTS: &str = "receipts";
pub const NEWSLETTERS: &str = "newsletters";
pub const SOCIAL: &str = "social";
pub const PROMOTIONS: &str = "promotions";
pub const OTHER: &str = "other";

/// How a folder's messages collapse into rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    /// One row per Gmail thread, full detail.
    Thread,
    /// One row per repository item (PR/issue), counting updates.
    GitHubItem,
    /// One row per sender, counting messages.
    Sender,
}

pub struct BuiltinFolder {
    pub id: &'static str,
    pub name: &'static str,
    /// Hidden from the folder rail's default view (still reachable).
    pub hidden: bool,
    pub grouping: Grouping,
    /// Shown nested inside this folder in the rail, which also counts its mail
    /// (GitHub lives under Dev & services).
    pub parent: Option<&'static str>,
}

const fn folder(id: &'static str, name: &'static str, hidden: bool, grouping: Grouping) -> BuiltinFolder {
    BuiltinFolder { id, name, hidden, grouping, parent: None }
}

/// Built-in folders in rail order (a child follows its parent).
pub const BUILTIN: [BuiltinFolder; 9] = [
    folder(IMPORTANT, "Important", false, Grouping::Thread),
    folder(DEV, "Dev & services", false, Grouping::Sender),
    BuiltinFolder { id: GITHUB, name: "GitHub", hidden: false, grouping: Grouping::GitHubItem, parent: Some(DEV) },
    folder(SCHOOL, "School", false, Grouping::Thread),
    folder(RECEIPTS, "Receipts & accounts", false, Grouping::Thread),
    folder(NEWSLETTERS, "Newsletters", false, Grouping::Sender),
    folder(SOCIAL, "Social", false, Grouping::Sender),
    folder(PROMOTIONS, "Promotions", true, Grouping::Sender),
    folder(OTHER, "Other", false, Grouping::Sender),
];

/// Built-in folders nested inside `id` (Dev & services → GitHub).
pub fn children_of(id: &str) -> Vec<&'static str> {
    BUILTIN.iter().filter(|f| f.parent == Some(id)).map(|f| f.id).collect()
}

/// Folders the AI digest and the Home brief count.
pub const DIGEST_FOLDERS: [&str; 2] = [IMPORTANT, SCHOOL];

pub fn builtin(id: &str) -> Option<&'static BuiltinFolder> {
    BUILTIN.iter().find(|f| f.id == id)
}

/// Grouping for any folder id; custom folders list threads.
pub fn grouping_of(id: &str) -> Grouping {
    builtin(id).map(|f| f.grouping).unwrap_or(Grouping::Thread)
}

/// An owner rule: a full address or a domain (subdomains included) → folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub id: i64,
    pub pattern: String,
    pub folder: String,
}

pub struct Context<'a> {
    pub rules: &'a [Rule],
    /// Lowercased school domains (settings + detected).
    pub school_domains: &'a [String],
}

/// Where a message goes: a folder and an optional sub-group (GitHub repo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub folder: String,
    pub group: Option<String>,
}

impl Placement {
    fn to(folder: &str) -> Self {
        Placement { folder: folder.to_string(), group: None }
    }

    /// Dev & services, sub-grouped by service (Sentry, Vercel, …).
    fn dev(domain: &str) -> Self {
        Placement { folder: DEV.to_string(), group: Some(service_name(domain)) }
    }
}

static ACCOUNT_SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(verification code|security code|sign[- ]?in code|log[- ]?in code|one[- ]time (pass)?code|confirmation code|two[- ]factor|2fa|security alert|new sign[- ]?in|new log[- ]?in|password reset|reset your password|verify your (email|account|device|identity)|confirm your (email|account))\b",
    )
    .expect("account subject regex")
});
static RECEIPT_SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(receipt|invoice|your order|order (confirmation|confirmed|#|no\.?|number)|payment (received|confirmation|confirmed|successful|failed|due)|billing|subscription (renewal|renewed|confirmed|receipt)|has shipped|shipping confirmation|out for delivery|delivered|refund|purchase|welcome to)\b",
    )
    .expect("receipt subject regex")
});
static SUBJECT_REPO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)\]").expect("repo regex"));

/// `owner/repo` from a GitHub List-Id (`owner/repo <repo.owner.github.com>`)
/// or, failing that, a subject tag like `[owner/repo]`.
pub fn github_repo(list_id: Option<&str>, subject: &str) -> Option<String> {
    if let Some(id) = list_id {
        let (name, angle) = match id.split_once('<') {
            Some((n, rest)) => (n.trim().trim_matches('"').trim(), rest.trim_end_matches('>').trim()),
            None => ("", id.trim()),
        };
        if name.contains('/') && !name.contains(' ') {
            return Some(name.to_string());
        }
        if let Some(stem) = angle.strip_suffix(".github.com") {
            if let Some((repo, owner)) = stem.rsplit_once('.') {
                if !repo.is_empty() && !owner.is_empty() {
                    return Some(format!("{owner}/{repo}"));
                }
            }
        }
    }
    SUBJECT_REPO.captures(subject).map(|c| c[1].to_string())
}

/// The most specific matching rule: an exact address beats any domain, and a
/// longer domain beats a shorter one.
pub fn rule_for<'a>(addr: &str, rules: &'a [Rule]) -> Option<&'a Rule> {
    let addr = addr.to_ascii_lowercase();
    let domain = domain_of(&addr);
    if let Some(r) = rules.iter().find(|r| r.pattern.contains('@') && r.pattern == addr) {
        return Some(r);
    }
    rules
        .iter()
        .filter(|r| !r.pattern.contains('@') && !domain.is_empty() && domain_under(&domain, &r.pattern))
        .max_by_key(|r| r.pattern.len())
}

fn has_label(m: &MailRow, label: &str) -> bool {
    m.labels.iter().any(|l| l == label)
}

/// Sent by a machine or to a list rather than written to the owner.
pub fn is_automated(m: &MailRow) -> bool {
    is_automated_local(&local_of(&m.from_addr)) || m.is_newsletter || m.list_id.is_some() || m.bulk
}

fn is_github(m: &MailRow, domain: &str) -> bool {
    domain_under(domain, "github.com")
        || m.list_id.as_deref().is_some_and(|l| l.trim_end_matches('>').trim().ends_with(".github.com"))
}

fn is_dev(m: &MailRow, domain: &str) -> bool {
    if under_any(domain, DEV_DOMAINS) {
        return true;
    }
    let subject = m.subject.to_lowercase();
    (domain_under(domain, "apple.com") && APPLE_DEV_WORDS.iter().any(|w| subject.contains(w)))
        || (domain_under(domain, "google.com")
            && ["google cloud", "firebase", "play console", "google workspace admin"].iter().any(|w| subject.contains(w)))
}

/// File one message. Order: owner rule → sign-in codes and security alerts →
/// GitHub → school platforms and school domains → dev services → receipts →
/// Gmail promotions → social → people writing to the owner → bulk mail → Other.
pub fn classify(m: &MailRow, ctx: &Context<'_>) -> Placement {
    let domain = domain_of(&m.from_addr);
    let automated = is_automated(m);
    if let Some(rule) = rule_for(&m.from_addr, ctx.rules) {
        if rule.folder == DEV {
            return Placement::dev(&domain);
        }
        let group = (rule.folder == GITHUB).then(|| github_repo(m.list_id.as_deref(), &m.subject)).flatten();
        return Placement { folder: rule.folder.clone(), group };
    }
    if automated && ACCOUNT_SUBJECT.is_match(&m.subject) {
        return Placement::to(RECEIPTS);
    }
    if is_github(m, &domain) {
        return Placement { folder: GITHUB.into(), group: github_repo(m.list_id.as_deref(), &m.subject) };
    }
    if under_any(&domain, SCHOOL_SERVICE_DOMAINS) || m.from_name.ends_with("(Classroom)") {
        return Placement::to(SCHOOL);
    }
    if ctx.school_domains.iter().any(|s| domain_under(&domain, s)) {
        return Placement::to(if automated { SCHOOL } else { IMPORTANT });
    }
    if is_dev(m, &domain) {
        return Placement::dev(&domain);
    }
    if automated && RECEIPT_SUBJECT.is_match(&m.subject) {
        return Placement::to(RECEIPTS);
    }
    if has_label(m, "CATEGORY_PROMOTIONS") {
        return Placement::to(PROMOTIONS);
    }
    if has_label(m, "CATEGORY_SOCIAL") || under_any(&domain, SOCIAL_DOMAINS) {
        return Placement::to(SOCIAL);
    }
    if !automated && (m.to_me || has_label(m, "CATEGORY_PERSONAL") || has_label(m, "IMPORTANT")) {
        return Placement::to(IMPORTANT);
    }
    if m.is_newsletter || m.list_id.is_some() || m.bulk || has_label(m, "CATEGORY_FORUMS") {
        return Placement::to(NEWSLETTERS);
    }
    Placement::to(OTHER)
}

#[cfg(test)]
#[path = "classify_tests.rs"]
mod tests;
