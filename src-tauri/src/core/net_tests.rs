use super::*;

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn done_waits_the_full_interval_and_resets_retries() {
    assert_eq!(next_wait(Tick::Done, HOUR, 3), (HOUR, 0));
}

#[test]
fn offline_reprobes_soon_without_using_retries() {
    assert_eq!(next_wait(Tick::Offline, HOUR, 2), (OFFLINE_RETRY, 2));
    // A loop shorter than 30 s never waits longer than its own interval.
    let short = Duration::from_secs(10);
    assert_eq!(next_wait(Tick::Offline, short, 0), (short, 0));
}

#[test]
fn network_failures_retry_a_few_times_then_back_off() {
    let mut quick = 0;
    for n in 1..=MAX_QUICK_RETRIES {
        let (wait, q) = next_wait(Tick::NetworkFailed, HOUR, quick);
        assert_eq!(wait, OFFLINE_RETRY);
        assert_eq!(q, n);
        quick = q;
    }
    assert_eq!(next_wait(Tick::NetworkFailed, HOUR, quick), (HOUR, 0));
}

#[test]
fn recognises_network_errors() {
    assert!(is_network_error("Google is unreachable: error sending request for url (<url>)"));
    assert!(is_network_error("GitHub could not be reached. Check the network connection and try again."));
    assert!(is_network_error("error connecting to api.github.com"));
    assert!(is_network_error("Post \"https://api.github.com/graphql\": dial tcp: lookup api.github.com: no such host; could not resolve host"));
    assert!(is_network_error("me@gmail.com: Gmail is unreachable: operation timed out"));
    assert!(!is_network_error("Gmail answered HTTP 401: Invalid Credentials"));
    assert!(!is_network_error("gh is not signed in to GitHub. Run `gh auth login` in a terminal, then try again."));
    assert!(!is_network_error("database error: no such table"));
}

#[test]
fn ticks_from_results() {
    let ok: AppResult<()> = Ok(());
    assert_eq!(tick_of(&ok), Tick::Done);
    let plain: AppResult<()> = Err(AppError::External("Cal.com answered HTTP 500: boom".into()));
    assert_eq!(tick_of(&plain), Tick::Done);
    let net: AppResult<()> = Err(AppError::External("News feeds is unreachable: error sending request".into()));
    assert_eq!(tick_of(&net), Tick::NetworkFailed);
}

#[test]
fn jitter_is_bounded() {
    assert!(jitter(10) < Duration::from_secs(10));
    assert_eq!(jitter(0), Duration::from_secs(0));
}

#[test]
fn a_probe_is_trusted_for_a_while() {
    let at = Instant::now();
    assert_eq!(cached_probe(None, at), None);
    assert_eq!(cached_probe(Some((at, true)), at + Duration::from_secs(59)), Some(true));
    assert_eq!(cached_probe(Some((at, true)), at + PROBE_OK_TTL), None);
    assert_eq!(cached_probe(Some((at, false)), at + Duration::from_secs(10)), Some(false));
    assert_eq!(cached_probe(Some((at, false)), at + PROBE_FAIL_TTL), None);
    // Each offline re-probe is a real one.
    assert!(PROBE_FAIL_TTL < OFFLINE_RETRY);
}
