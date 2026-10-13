use super::*;
use crate::core::db::Db;

fn db() -> Db {
    crate::modules::test_db()
}

fn row(id: &str, from: &str, subject: &str) -> MailRow {
    MailRow {
        id: id.into(),
        account: "me@gmail.com".into(),
        thread_id: format!("t{id}"),
        from_name: "Someone".into(),
        from_addr: from.into(),
        subject: subject.into(),
        snippet: "…".into(),
        date: format!("2026-10-06T10:00:0{id}Z"),
        to_me: true,
        ..Default::default()
    }
}

fn folders(c: &Connection) -> Vec<(String, String)> {
    messages::list_mail(c).unwrap().into_iter().map(|m| (m.id, m.folder)).collect()
}

#[test]
fn patterns_are_validated() {
    assert_eq!(normalise_pattern(" Jane@Example.com ").unwrap(), "jane@example.com");
    assert_eq!(normalise_pattern("@Vercel.com").unwrap(), "vercel.com");
    assert_eq!(normalise_pattern("mail.school.org").unwrap(), "mail.school.org");
    for bad in ["", "jane", "a b@x.com", "x@nodot", "@"] {
        assert!(normalise_pattern(bad).is_err(), "{bad}");
    }
}

#[test]
fn fetched_mail_is_filed_and_refiled_when_rules_change() {
    db().with(|c| {
        repo::upsert_account(c, "me@gmail.com", "#111111")?;
        let rows = vec![
            row("1", "jane@example.com", "Lunch?"),
            row("2", "notifications@vercel.com", "Deployment failed"),
            row("3", "teacher@school.org", "Quiz"),
        ];
        assert!(store_fetched_changed(c, "me@gmail.com", rows)?.1);
        let expected: Vec<(String, String)> = [("3", "important"), ("2", "dev"), ("1", "important")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(folders(c), expected);

        let work = create_folder(c, "Side projects")?;
        assert_eq!(work.id, "c_side-projects");
        upsert_rule(c, "vercel.com", &work.id)?;
        set_school_domains(c, &["School.org".into()])?;
        // A teacher writing directly stays important; a bulk school mail would go to School.
        assert_eq!(refile_all(c)?, 3);
        assert_eq!(folders(c)[1], ("2".to_string(), work.id.clone()));

        // Deleting the folder drops its rules; refiling puts the mail back.
        delete_folder(c, &work.id)?;
        assert!(list_rules(c)?.is_empty());
        refile_all(c)?;
        assert_eq!(folders(c)[1], ("2".to_string(), "dev".to_string()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn rules_need_an_existing_folder_and_upsert_by_pattern() {
    db().with(|c| {
        assert!(upsert_rule(c, "x.com", "c_missing").is_err());
        let a = upsert_rule(c, "x.com", "newsletters")?;
        let b = upsert_rule(c, "x.com", "promotions")?;
        assert_eq!(a.id, b.id);
        assert_eq!(list_rules(c)?[0].folder, "promotions");
        assert_eq!(delete_rule(c, a.id)?, 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn folder_names_are_unique_and_never_shadow_built_ins() {
    db().with(|c| {
        assert!(create_folder(c, "important").is_err());
        assert!(create_folder(c, "  ").is_err());
        let a = create_folder(c, "Work!")?;
        assert!(create_folder(c, "WORK!").is_err());
        let b = create_folder(c, "Work?")?;
        assert_eq!((a.id.as_str(), b.id.as_str()), ("c_work", "c_work-1"));
        assert_eq!(list_custom_folders(c)?.len(), 2);
        Ok(())
    })
    .unwrap();
}

#[test]
fn school_domains_merge_settings_and_detection() {
    db().with(|c| {
        assert!(set_school_domains(c, &["not a domain".into()]).is_err());
        set_school_domains(c, &["@district.org".into(), "district.org".into()])?;
        assert_eq!(configured_school_domains(c), vec!["district.org"]);
        repo::upsert_account(c, "alex@student.lincoln.k12.ca.us", "#111111")?;
        repo::upsert_account(c, "me@gmail.com", "#222222")?;
        let timetable = crate::modules::integrations::school::SchoolCalendar {
            account: "alex@hs.example.org".into(),
            calendar_id: "c1@group.calendar.google.com".into(),
            ahead_days: 120,
        };
        assert_eq!(detected_school_domains(c, Some(&timetable))?, vec!["hs.example.org", "student.lincoln.k12.ca.us"]);
        // Without a school calendar provided, only the configured and account domains count.
        assert_eq!(school_domains(c)?, vec!["district.org", "student.lincoln.k12.ca.us"]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn dismissed_mail_is_hidden_and_restorable() {
    db().with(|c| {
        repo::upsert_account(c, "me@gmail.com", "#111111")?;
        assert!(store_fetched_changed(c, "me@gmail.com", vec![row("1", "jane@example.com", "Hi"), row("2", "news@x.com", "Weekly")])?.1);
        assert_eq!(digest_mail(c)?.len(), 1, "only Important and School reach the digest");
        dismiss(c, "me@gmail.com", &["1".into()])?;
        assert_eq!(visible_mail(c)?.len(), 1);
        assert!(digest_mail(c)?.is_empty());
        // A fresh sync keeps the dismissal.
        assert!(store_fetched_changed(c, "me@gmail.com", vec![row("1", "jane@example.com", "Hi")])?.1);
        assert!(visible_mail(c)?.is_empty());
        restore(c, "me@gmail.com", &["1".into()])?;
        assert_eq!(visible_mail(c)?.len(), 1);
        Ok(())
    })
    .unwrap();
}
