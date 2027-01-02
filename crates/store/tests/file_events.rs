//! Events from the file (D-ui-12): a marked column makes one event at each change of its value.

use std::fs;

use tlmbench_store::{Store, events};

#[test]
fn an_event_is_added_changed_by_its_id_and_refused_with_times_that_arent() {
    let cache = tempfile::tempdir().unwrap();
    let ev = |id: &str, start: &str, duration: &str| events::Event {
        id: id.into(),
        start: start.into(),
        duration: duration.into(),
        ..Default::default()
    };
    let ids = |l: Vec<events::Event>| l.into_iter().map(|e| e.id).collect::<Vec<_>>();
    let save = |e| events::save(cache.path(), "f00d", e);
    save(ev("a", "5", "0")).unwrap();
    assert_eq!(ids(save(ev("b", "-1", "3")).unwrap()), ["b", "a"]);
    assert_eq!(ids(save(ev("b", "9", "0")).unwrap()), ["a", "b"], "changed, it moves");
    for (bad, why) in
        [(ev("c", "soon", "0"), "start"), (ev("c", "1", "1.5"), "duration"), (ev("c", "1", "-1"), "negative")]
    {
        assert!(save(bad).unwrap_err().to_string().contains(why));
    }
    assert_eq!(ids(events::list(cache.path(), "f00d").unwrap()), ["a", "b"], "nothing kept of those");
    assert_eq!(ids(events::delete(cache.path(), "f00d", "a").unwrap()), ["b"]);
}

#[test]
fn a_note_is_kept_tidied_and_has_a_longest_length() {
    let cache = tempfile::tempdir().unwrap();
    let save = |note: Option<&str>| {
        let e = events::Event {
            id: "a".into(),
            start: "5".into(),
            duration: "0".into(),
            note: note.map(Into::into),
            ..Default::default()
        };
        events::save(cache.path(), "f00d", e).map(|l| l[0].note.clone())
    };
    assert_eq!(
        save(Some("  Rotor 2 hit a branch.\r\n\r\nSwapped it.\n")).unwrap().unwrap(),
        "Rotor 2 hit a branch.\n\nSwapped it."
    );
    let kept = || events::list(cache.path(), "f00d").unwrap()[0].note.clone();
    assert_eq!(kept().unwrap(), "Rotor 2 hit a branch.\n\nSwapped it.", "read again from the disk");
    // as long as it may be, in characters; one more is refused and what was kept stays
    let most = "é".repeat(events::MAX_NOTE);
    assert_eq!(save(Some(&most)).unwrap().as_deref(), Some(&most[..]));
    assert_eq!(save(Some(&format!("{most}!"))).unwrap_err().to_string(), "An event's note is at most 10000 characters");
    assert_eq!(kept().as_deref(), Some(&most[..]));
    // one of nothing but spaces is none, and the file doesn't mention it
    assert_eq!(save(Some(" \n ")).unwrap(), None);
    let text = fs::read_to_string(cache.path().join("events/f00d.json")).unwrap();
    assert!(!text.contains("note"), "{text}");
}

#[test]
fn a_marked_column_makes_an_event_at_each_change() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = data.path().join("run.csv");
    fs::write(&path, "t,mode,x\n0,0,1\n1,0,2\n2,1,3\n3,1,4\n4,2,5\n5,2,6\n6,1,7\n").unwrap();
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    let rec = opened.recording();
    let mode = rec.info().channels.iter().position(|c| c.name == "mode").unwrap();
    let got = events::from_channels(rec, &[mode]);
    let at: Vec<(String, String)> = got.iter().map(|e| (e.start.clone(), e.name.clone())).collect();
    assert_eq!(
        at,
        vec![("2000000000".into(), "1".into()), ("4000000000".into(), "2".into()), ("6000000000".into(), "1".into())],
        "the first sample is the starting state, each change after it an event"
    );
    assert!(got.iter().all(|e| e.source == "file" && e.channels == ["mode"] && e.duration == "0"));
    assert!(events::from_channels(rec, &[]).is_empty());
}
