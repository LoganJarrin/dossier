//! Sender facts the folder classifier relies on: address parts, automated
//! senders, and the built-in domain lists. Pure functions only.

/// Developer tools and cloud services filed under "Dev & services".
pub const DEV_DOMAINS: &[&str] = &[
    "vercel.com",
    "convex.dev",
    "convex.cloud",
    "developer.apple.com",
    "appstoreconnect.apple.com",
    "testflight.apple.com",
    "cloud.google.com",
    "firebase.google.com",
    "anthropic.com",
    "claude.com",
    "neon.tech",
    "neon.com",
    "posthog.com",
    "sentry.io",
    "getsentry.com",
    "npmjs.com",
    "netlify.com",
    "cloudflare.com",
    "supabase.com",
    "supabase.io",
    "railway.app",
    "fly.io",
    "render.com",
    "expo.dev",
    "docker.com",
    "openai.com",
    "stripe.com",
    "linear.app",
    "figma.com",
    "digitalocean.com",
    "heroku.com",
    "resend.com",
    "clerk.dev",
    "clerk.com",
    "planetscale.com",
    "upstash.com",
    "gitlab.com",
    "bitbucket.org",
    "jetbrains.com",
    "aws.amazon.com",
    "amazonaws.com",
    "azure.com",
    "pypi.org",
    "crates.io",
    "rust-lang.org",
    "tauri.app",
];

/// Display names for Dev & services sub-groups, by base domain. Services not
/// listed here are grouped under their base domain.
const SERVICE_NAMES: &[(&str, &str)] = &[
    ("vercel.com", "Vercel"),
    ("sentry.io", "Sentry"),
    ("getsentry.com", "Sentry"),
    ("convex.dev", "Convex"),
    ("convex.cloud", "Convex"),
    ("developer.apple.com", "Apple"),
    ("appstoreconnect.apple.com", "Apple"),
    ("testflight.apple.com", "Apple"),
    ("apple.com", "Apple"),
    ("cloud.google.com", "Google Cloud"),
    ("firebase.google.com", "Firebase"),
    ("google.com", "Google Cloud"),
    ("anthropic.com", "Anthropic"),
    ("claude.com", "Anthropic"),
    ("neon.tech", "Neon"),
    ("neon.com", "Neon"),
    ("posthog.com", "PostHog"),
    ("npmjs.com", "npm"),
    ("supabase.com", "Supabase"),
    ("supabase.io", "Supabase"),
    ("expo.dev", "Expo"),
    ("stripe.com", "Stripe"),
    ("openai.com", "OpenAI"),
    ("cloudflare.com", "Cloudflare"),
    ("linear.app", "Linear"),
];

/// The Dev & services sub-group for a sender domain: a known service name,
/// else the dev domain it falls under, else the domain itself.
pub fn service_name(domain: &str) -> String {
    let named = SERVICE_NAMES.iter().filter(|(b, _)| domain_under(domain, b)).max_by_key(|(b, _)| b.len());
    if let Some((_, name)) = named {
        return (*name).to_string();
    }
    DEV_DOMAINS
        .iter()
        .filter(|b| domain_under(domain, b))
        .max_by_key(|b| b.len())
        .map(|b| (*b).to_string())
        .unwrap_or_else(|| domain.to_string())
}

/// Apple's developer mail comes from apple.com with these subject words.
pub const APPLE_DEV_WORDS: &[&str] =
    &["app store connect", "testflight", "developer program", "app review", "apple developer", "your submission"];

/// Google Classroom and school platforms filed under "School".
pub const SCHOOL_SERVICE_DOMAINS: &[&str] = &[
    "classroom.google.com",
    "instructure.com",
    "schoology.com",
    "powerschool.com",
    "blackbaud.com",
    "myschoolapp.com",
    "managebac.com",
    "remind.com",
    "gradescope.com",
    "collegeboard.org",
    "parentsquare.com",
    "veracross.com",
    "toddle.app",
    "turnitin.com",
    "edpuzzle.com",
    "seesaw.me",
];

/// Social networks filed under "Social".
pub const SOCIAL_DOMAINS: &[&str] = &[
    "facebookmail.com",
    "facebook.com",
    "instagram.com",
    "linkedin.com",
    "x.com",
    "twitter.com",
    "discord.com",
    "reddit.com",
    "redditmail.com",
    "tiktok.com",
    "snapchat.com",
    "pinterest.com",
    "threads.net",
    "bsky.app",
    "youtube.com",
    "twitch.tv",
    "strava.com",
];

/// Free consumer mailbox domains: never a school domain.
pub const CONSUMER_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "yahoo.com",
    "proton.me",
    "protonmail.com",
    "aol.com",
    "fastmail.com",
];

/// Local parts that mean "a machine sent this".
const AUTOMATED_LOCALS: &[&str] = &[
    "noreply",
    "no-reply",
    "no_reply",
    "donotreply",
    "do-not-reply",
    "do_not_reply",
    "notifications",
    "notification",
    "notify",
    "alerts",
    "alert",
    "mailer-daemon",
    "postmaster",
    "news",
    "newsletter",
    "newsletters",
    "updates",
    "update",
    "digest",
    "marketing",
    "promo",
    "promotions",
    "info",
    "hello",
    "team",
    "support",
    "billing",
    "receipts",
    "invoice",
    "invoices",
    "orders",
    "account",
    "accounts",
    "security",
    "automated",
    "bounce",
    "bounces",
];

/// The part after `@`, lowercased ("" when there is none).
pub fn domain_of(addr: &str) -> String {
    addr.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default()
}

/// The part before `@`, lowercased.
pub fn local_of(addr: &str) -> String {
    addr.rsplit_once('@').map(|(l, _)| l.trim().to_ascii_lowercase()).unwrap_or_default()
}

/// `domain` is `base` or a subdomain of it (`mail.vercel.com` is under `vercel.com`).
pub fn domain_under(domain: &str, base: &str) -> bool {
    domain == base || domain.strip_suffix(base).is_some_and(|rest| rest.ends_with('.'))
}

pub fn under_any(domain: &str, bases: &[&str]) -> bool {
    bases.iter().any(|b| domain_under(domain, b))
}

/// The local part names a machine (`noreply`, `notifications+abc`, `no-reply-123`).
pub fn is_automated_local(local: &str) -> bool {
    let base = local.split('+').next().unwrap_or(local);
    AUTOMATED_LOCALS
        .iter()
        .any(|a| base == *a || base.starts_with(&format!("{a}-")) || base.starts_with(&format!("{a}_")) || base.starts_with(&format!("{a}.")))
}

/// A school domain from settings: lowercased, no `@`, at least one dot.
pub fn normalise_domain(raw: &str) -> Option<String> {
    let d = raw.trim().trim_start_matches('@').trim_end_matches('.').to_ascii_lowercase();
    let ok = d.len() <= 253
        && d.contains('.')
        && !d.starts_with('.')
        && d.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then_some(d)
}

/// The domain of an account or calendar id, if it could be a school's
/// (not a consumer mailbox, not Google's own calendar ids).
pub fn school_candidate(addr: &str) -> Option<String> {
    let d = domain_of(addr);
    let google_owned = domain_under(&d, "google.com");
    (!d.is_empty() && !google_owned && !under_any(&d, CONSUMER_DOMAINS)).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_addresses() {
        assert_eq!(domain_of("Jane@Mail.Example.COM"), "mail.example.com");
        assert_eq!(local_of("Jane@x.com"), "jane");
        assert_eq!(domain_of("nobody"), "");
    }

    #[test]
    fn matches_subdomains_only_on_dot_boundaries() {
        assert!(domain_under("vercel.com", "vercel.com"));
        assert!(domain_under("mail.vercel.com", "vercel.com"));
        assert!(!domain_under("notvercel.com", "vercel.com"));
        assert!(under_any("em.linkedin.com", SOCIAL_DOMAINS));
        assert!(!under_any("box.com", SOCIAL_DOMAINS), "x.com must not match box.com");
    }

    #[test]
    fn recognises_automated_locals() {
        for l in ["noreply", "no-reply", "notifications+abc", "no-reply-123", "info", "alerts.billing"] {
            assert!(is_automated_local(l), "{l}");
        }
        for l in ["jane", "jane.doe", "informatics", "newsom", "teamlead"] {
            assert!(!is_automated_local(l), "{l}");
        }
    }

    #[test]
    fn names_dev_services() {
        assert_eq!(service_name("md.getsentry.com"), "Sentry");
        assert_eq!(service_name("em.sentry.io"), "Sentry");
        assert_eq!(service_name("vercel.com"), "Vercel");
        assert_eq!(service_name("email.apple.com"), "Apple");
        assert_eq!(service_name("mail.railway.app"), "railway.app");
        assert_eq!(service_name("odd.example"), "odd.example");
    }

    #[test]
    fn normalises_domains() {
        assert_eq!(normalise_domain(" @School.EDU ").as_deref(), Some("school.edu"));
        assert!(normalise_domain("localhost").is_none());
        assert!(normalise_domain("bad domain.com").is_none());
        assert!(normalise_domain(".edu").is_none());
    }

    #[test]
    fn picks_school_candidates() {
        assert_eq!(school_candidate("alex@student.school.org").as_deref(), Some("student.school.org"));
        assert!(school_candidate("me@gmail.com").is_none());
        assert!(school_candidate("abc@group.calendar.google.com").is_none());
    }
}
