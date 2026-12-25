//! Shared configuration: `.tlmbench/` folders read, compared, shared, pulled and exported.

use std::fs;
use std::path::{Path, PathBuf};

use tlmbench_store::config::{self, Category, Kind, Own, Recording, State, TimeMapFile, Widget};
use tlmbench_store::events::{self, Event};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/recordings/.tlmbench")
}

fn user_event(id: &str, start: i64) -> Event {
    Event {
        id: id.into(),
        name: format!("event {id}"),
        start: start.to_string(),
        duration: "0".into(),
        category: "alarm".into(),
        source: "user".into(),
        ..Default::default()
    }
}

#[test]
fn the_example_folder_reads_clean_and_compares_equal_to_itself() {
    let (items, problems) = config::read_folder(&examples());
    assert!(problems.is_empty(), "{problems:?}");
    for k in [Kind::Views, Kind::Checks, Kind::Categories, Kind::Recipes, Kind::Widgets] {
        assert!(items.iter().any(|i| i.kind == k), "{k:?}");
    }
    assert!(config::compare(&items, &items).iter().all(|r| r.state == State::Same));
    assert!(config::validate(&examples()).is_empty());
}

#[test]
fn share_writes_once_and_rewrites_nothing_when_unchanged() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    let (ex, _) = config::read_folder(&examples());
    // the cache holds the example's recipes and check sets
    config::pull(cache.path(), &ex, &Own::default()).unwrap();
    let items = config::cache_items(cache.path(), &Own::default());
    assert!(items.iter().any(|i| i.kind == Kind::Recipes) && items.iter().any(|i| i.kind == Kind::Checks));
    let rows = config::compare(&items, &[]);
    assert!(rows.iter().all(|r| r.state == State::New));
    let first = config::share(&dir, &items).unwrap();
    assert!(!first.is_empty());
    assert!(config::share(&dir, &items).unwrap().is_empty(), "an unchanged object rewrites nothing");
    let (back, problems) = config::read_folder(&dir);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(config::compare(&items, &back).iter().all(|r| r.state == State::Same));
    // a changed recipe shows as changed, and only its file is written
    let mut changed = items.clone();
    let r = changed.iter_mut().find(|i| i.kind == Kind::Recipes).unwrap();
    let text = String::from_utf8(r.files[0].1.clone()).unwrap().replace("decimals = ", "decimals = 1");
    r.files[0].1 = text.into_bytes();
    let rows = config::compare(&changed, &back);
    assert_eq!(rows.iter().filter(|r| r.state == State::Changed).count(), 1);
    assert_eq!(config::share(&dir, &changed).unwrap().len(), 1);
}

#[test]
fn nothing_is_written_outside_the_dot_tlmbench_folder() {
    let folder = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("run.csv"), "t,a\n0,1\n").unwrap();
    let own = Own {
        categories: vec![Category {
            id: "alarm".into(),
            name: "Alarm".into(),
            color: "#f00".into(),
            show_on_charts: true,
            icon: None,
        }],
        ..Default::default()
    };
    config::share(&folder.path().join(".tlmbench"), &config::cache_items(cache.path(), &own)).unwrap();
    let names: Vec<_> = std::fs::read_dir(folder.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(folder.path().join(".tlmbench/categories.toml").exists());
}

#[test]
fn events_merge_by_id_and_find_their_recording_by_identity_then_name() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    let rec = Recording { name: "runs/a.csv".into(), identity: "aaaa".into(), ..Default::default() };
    let own = Own { recordings: vec![rec.clone()], ..Default::default() };
    events::save(cache.path(), "aaaa", user_event("e1", 100)).unwrap();
    events::save(cache.path(), "aaaa", user_event("e2", 200)).unwrap();
    config::share(&dir, &config::cache_items(cache.path(), &own)).unwrap();
    // a colleague adds e3 to the folder's file; yours then has e1, e2 and the folder e1, e2, e3
    let path = dir.join("events/runs-a-csv.toml");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("\n[[event]]\nid = \"e3\"\nname = \"theirs\"\nstart = 150\nduration = 0\n");
    std::fs::write(&path, text).unwrap();
    let (folder_items, _) = config::read_folder(&dir);
    let rows = config::compare(&config::cache_items(cache.path(), &own), &folder_items);
    let row = rows.iter().find(|r| r.kind == Kind::Events).unwrap();
    assert_eq!(row.state, State::Changed);
    assert_eq!(row.detail.as_deref(), Some("1 of theirs not yours"));
    // sharing again keeps e3
    config::share(&dir, &config::cache_items(cache.path(), &own)).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("e3"));
    // pulling into another cache puts them under the open recording's identity, matched by name
    let other = tempfile::tempdir().unwrap();
    let renamed = Own {
        recordings: vec![Recording { name: "runs/a.csv".into(), identity: "bbbb".into(), ..Default::default() }],
        ..Default::default()
    };
    let (folder_items, _) = config::read_folder(&dir);
    config::pull(other.path(), &folder_items, &renamed).unwrap();
    let got: Vec<String> = events::list(other.path(), "bbbb").unwrap().into_iter().map(|e| e.id).collect();
    assert_eq!(got, ["e1", "e3", "e2"]);
}

#[test]
fn widgets_categories_and_time_maps_round_trip() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    let w = Widget {
        id: "w1".into(),
        name: "Throttle lever".into(),
        icon: Some("<svg/>".into()),
        svg: Some("<svg>{{value}}</svg>".into()),
        angle: Some([-60.0, 60.0]),
        ..Default::default()
    };
    let code = Widget {
        id: "w2".into(),
        name: "Level".into(),
        code: Some("({ build(){}, update(){} })".into()),
        by: Some("j.kim".into()),
        inputs: vec![
            tlmbench_store::config::WidgetInput { role: "roll".into(), label: None },
            tlmbench_store::config::WidgetInput { role: "pitch".into(), label: Some("Pitch channel".into()) },
        ],
        params: vec![tlmbench_store::config::WidgetParam {
            name: "gain".into(),
            kind: "number".into(),
            default: Some("2".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let own = Own { widgets: vec![w.clone(), code.clone()], ..Default::default() };
    config::share(&dir, &config::cache_items(cache.path(), &own)).unwrap();
    assert!(
        dir.join("widgets/throttle-lever/widget.toml").exists() && dir.join("widgets/throttle-lever/icon.svg").exists()
    );
    let back = config::from_folder(&dir);
    let by_name = |n: &str| back.widgets.iter().find(|w| w.name == n).unwrap().clone();
    assert_eq!(by_name("Throttle lever").svg, w.svg);
    assert_eq!(by_name("Throttle lever").angle, w.angle);
    assert_eq!(by_name("Level").code, code.code);
    // a code widget's inputs by role and parameters travel in its widget.toml
    assert_eq!(by_name("Level").inputs, code.inputs);
    assert_eq!(by_name("Level").params, code.params);
    assert!(by_name("Throttle lever").inputs.is_empty());
    // a time map goes through the cache's folder as the folder's own file
    let t = TimeMapFile {
        schema: 1,
        primary: "a.csv".into(),
        file: "b.csv".into(),
        method: "sync".into(),
        knots: vec![[0, 10], [100, 111]],
        pairs: vec![[1.0, 1.5]],
        ..Default::default()
    };
    std::fs::create_dir_all(cache.path().join("timemaps")).unwrap();
    std::fs::write(cache.path().join("timemaps").join(t.file_name()), config::timemap_to_toml(&t)).unwrap();
    let items = config::cache_items(cache.path(), &Own::default());
    assert_eq!(items.iter().filter(|i| i.kind == Kind::Timemaps).count(), 1);
    let out = tempfile::tempdir().unwrap();
    config::export(cache.path(), &Own::default(), out.path()).unwrap();
    let text = std::fs::read_to_string(out.path().join("timemaps/a--b.toml")).unwrap();
    assert_eq!(config::timemap_from_toml(&text).unwrap(), t);
}

/// Share writes your name into a widget that has none: the widget is still yours as shared, not changed by you.
#[test]
fn a_widget_signed_by_share_still_matches_yours() {
    let folder = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let mine = Widget { id: "w".into(), name: "Bar".into(), svg: Some("<svg/>".into()), ..Default::default() };
    let items = |w: &Widget| {
        config::cache_items(cache.path(), &Own { widgets: vec![w.clone()], ..Default::default() })
            .into_iter()
            .filter(|i| i.kind == Kind::Widgets)
            .collect::<Vec<_>>()
    };
    let signed = Widget { by: Some("ana".into()), ..mine.clone() };
    config::share(folder.path(), &items(&signed)).unwrap();
    let (theirs, _) = config::read_folder(folder.path());
    let state = |w: &Widget| config::compare(&items(w), &theirs)[0].state;
    assert_eq!(state(&mine), State::Same);
    assert_eq!(state(&Widget { svg: Some("<svg><g/></svg>".into()), ..mine.clone() }), State::Changed);
    assert_eq!(state(&Widget { icon: Some("<svg/>".into()), ..mine }), State::Changed);
}

#[test]
fn profiles_share_as_toml_and_come_back() {
    use tlmbench_decode::profile::{self, ImportProfile, RateChoice};
    let cache = tempfile::tempdir().unwrap();
    let header: Vec<String> = ["time", "price", "volume"].iter().map(|s| s.to_string()).collect();
    let p = ImportProfile { rate: RateChoice::Resample { hz: 10.0 }, ..Default::default() };
    profile::save(cache.path(), &header, &p).unwrap();
    let items = config::cache_items(cache.path(), &Own::default());
    let item = items.iter().find(|i| i.kind == Kind::Profiles).unwrap();
    assert!(item.files[0].0.starts_with("profiles/time-price-volume-"), "{}", item.files[0].0);
    let other = tempfile::tempdir().unwrap();
    let folder = other.path().join(".tlmbench");
    config::share(&folder, &items).unwrap();
    let (back, problems) = config::read_folder(&folder);
    assert!(problems.is_empty(), "{problems:?}");
    let third = tempfile::tempdir().unwrap();
    config::pull(third.path(), &back, &Own::default()).unwrap();
    assert_eq!(profile::find(third.path(), &header).exact, Some(p));
}

/// Profiles of files that start with the same columns were all "time, altitude, speed" in Share (1.0.1's test).
#[test]
fn profiles_of_files_that_start_alike_are_told_apart() {
    use tlmbench_decode::profile::{self, ImportProfile};
    let cache = tempfile::tempdir().unwrap();
    let save = |header: &str, name: Option<&str>| {
        let header: Vec<String> = header.split(' ').map(Into::into).collect();
        let p = ImportProfile { name: name.map(Into::into), ..Default::default() };
        profile::save(cache.path(), &header, &p).unwrap();
    };
    let names = |folder: &[config::Item]| -> Vec<String> {
        let rows = config::compare(&config::cache_items(cache.path(), &Own::default()), folder);
        rows.into_iter().filter(|r| r.kind == Kind::Profiles).map(|r| r.name).collect()
    };
    save("time altitude speed", None);
    save("time price volume", None);
    assert_eq!(names(&[]), ["time, altitude, speed", "time, price, volume"], "nothing to tell apart");
    save("time altitude speed temp", None);
    let base = "time, altitude, speed";
    assert_eq!(names(&[])[..2], [format!("{base} (with temp)"), format!("{base} (without temp)")]);
    // a few columns at most; a profile with a name of its own goes by that
    save("time altitude speed a b c d", None);
    save("time altitude speed e", Some("Bench 2"));
    let got = names(&[]);
    assert_eq!(got[..2], ["Bench 2".to_string(), format!("{base} (with a, b and 2 more)")]);
    assert!(got[3].starts_with(&format!("{base} (without ")) && got[3].ends_with(" and 3 more)"), "{}", got[3]);
    // one of the folder's counts too: yours is told apart from it
    let theirs = config::cache_items(cache.path(), &Own::default());
    profile::remove(cache.path(), &["time", "altitude", "speed", "temp"].map(String::from));
    assert_eq!(names(&theirs), got);
}

/// A profile's file copied by hand in a folder has the same columns: the files' names tell the two apart (they both read
/// "(without )").
#[test]
fn profiles_with_the_same_columns_go_by_their_files() {
    use tlmbench_decode::profile::{self, ImportProfile};
    let cache = tempfile::tempdir().unwrap();
    let save = |header: &[&str]| {
        let header: Vec<String> = header.iter().map(|c| c.to_string()).collect();
        profile::save(cache.path(), &header, &ImportProfile::default()).unwrap();
    };
    save(&["time", "altitude", "speed"]);
    let folder = tempfile::tempdir().unwrap();
    let shared = folder.path().join(".tlmbench");
    let names = || -> Vec<String> {
        config::share(&shared, &config::cache_items(cache.path(), &Own::default())).unwrap();
        let (items, problems) = config::read_folder(&shared);
        assert!(problems.is_empty(), "{problems:?}");
        let rows = config::compare(&[], &items);
        rows.into_iter().filter(|r| r.kind == Kind::Profiles).map(|r| r.name).collect()
    };
    assert_eq!(names(), ["time, altitude, speed"]);
    let file = std::fs::read_dir(shared.join("profiles")).unwrap().next().unwrap().unwrap();
    std::fs::copy(file.path(), shared.join("profiles/copy.toml")).unwrap();
    let own = file.file_name().into_string().unwrap();
    let base = "time, altitude, speed";
    assert_eq!(names(), [format!("{base} (copy.toml)"), format!("{base} ({own})")]);
    // beside one with another column, which is told apart by that alone
    save(&["time", "altitude", "speed", "temp"]);
    let want = ["with temp".to_string(), "without temp, copy.toml".into(), format!("without temp, {own}")];
    assert_eq!(names(), want.map(|w| format!("{base} ({w})")));
}

#[test]
fn a_bad_file_is_a_problem_not_a_crash_and_validate_finds_bad_expressions() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    std::fs::write(dir.join("recipes/broken.toml"), "schema = 1\n[[recipe]\n").unwrap();
    std::fs::write(dir.join("recipes/bad-expr.toml"), "schema = 1\n[[recipe]]\nname = \"x\"\nexpr = \"a +\"\n")
        .unwrap();
    std::fs::write(dir.join("recipes/future.toml"), "schema = 9\n").unwrap();
    let problems = config::validate(&dir);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems.iter().any(|p| p.why.contains("schema 9")));
}

#[test]
fn the_nearest_folder_is_found_from_a_file_or_config_wins() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join(".tlmbench")).unwrap();
    std::fs::create_dir_all(root.path().join("runs/day1")).unwrap();
    let file = root.path().join("runs/day1/a.csv");
    std::fs::write(&file, "t\n1\n").unwrap();
    let want = std::fs::canonicalize(root.path().join(".tlmbench")).unwrap();
    assert_eq!(config::nearest(&file), Some(want.clone()));
    assert_eq!(config::dirs_for(&file, &[]), vec![want]);
    let other = PathBuf::from("/somewhere/else");
    assert_eq!(config::dirs_for(&file, std::slice::from_ref(&other)), vec![other]);
}

#[test]
fn the_folders_recipes_sets_events_and_profiles_fill_in_behind_yours() {
    use tlmbench_store::Library;
    let folder = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    let (ex, _) = config::read_folder(&examples());
    // the folder shares the example's recipes and sets, and one recording's events
    config::share(&dir, &ex).unwrap();
    let rec = Recording { name: "a.csv".into(), identity: "aaaa".into(), ..Default::default() };
    let theirs = tempfile::tempdir().unwrap();
    events::save(theirs.path(), "aaaa", user_event("e1", 5)).unwrap();
    let own = Own { recordings: vec![rec], ..Default::default() };
    config::share(&dir, &config::cache_items(theirs.path(), &own)).unwrap();
    config::set_overlay(vec![dir.clone()]);
    let names: Vec<String> = Library::new(cache.path()).list().into_iter().map(|r| r.name).collect();
    assert!(names.contains(&"Power".to_string()), "{names:?}");
    // a recipe of your own with the same name wins
    let mine = tlmbench_expr::Recipe {
        name: "Power".into(),
        expr: "1".into(),
        unit: None,
        category: None,
        decimals: None,
        automatic: true,
    };
    Library::new(cache.path()).save(&mine, None).unwrap();
    assert_eq!(Library::new(cache.path()).get("Power").unwrap().expr, "1");
    assert!(!tlmbench_store::checks::Sets::new(cache.path()).list().is_empty());
    assert!(
        tlmbench_store::checks::Sets::in_dir(&cache.path().join("none")).list().is_empty(),
        "a plain folder doesn't overlay"
    );
    let shared = config::shared_events(std::slice::from_ref(&dir), "aaaa", "");
    assert_eq!((shared.len(), shared[0].source.as_str()), (1, "shared"));
    assert_eq!(config::shared_events(&[dir], "zzzz", "a.csv").len(), 1, "found by name when the identity changed");
    config::set_overlay(vec![]);
    assert!(Library::new(cache.path()).list().iter().all(|r| r.expr == "1"));
}

#[test]
fn a_layout_matches_its_shared_view_and_keeps_the_view_files_and_range() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join(".tlmbench");
    let shared = serde_json::json!({"schema":1,"name":"Flight","by":"a.chen","files":[{"path":"a.csv","slot":1}],"view":[0.0,5.0],"panes":[{"channels":["x"]}]});
    let layout = serde_json::json!({"schema":1,"name":"Flight","panes":[{"channels":["x"]}]});
    let view = |v: &serde_json::Value| config::View { file: "flight.tlmview.json".into(), view: v.clone() };
    let own = |v: &serde_json::Value| Own { views: vec![view(v)], ..Default::default() };
    let cache = tempfile::tempdir().unwrap();
    config::share(&dir, &config::cache_items(cache.path(), &own(&shared))).unwrap();
    let (theirs, _) = config::read_folder(&dir);
    let rows = config::compare(&config::cache_items(cache.path(), &own(&layout)), &theirs);
    assert_eq!(rows[0].state, State::Same, "{rows:?}");
    // changing the layout changes the shared file, and the view's files and range stay
    let moved = serde_json::json!({"schema":1,"name":"Flight","panes":[{"channels":["x","y"]}]});
    let rows = config::compare(&config::cache_items(cache.path(), &own(&moved)), &theirs);
    assert_eq!(rows[0].state, State::Changed);
    config::share(&dir, &config::cache_items(cache.path(), &own(&moved))).unwrap();
    let text = std::fs::read_to_string(dir.join("views/flight.tlmview.json")).unwrap();
    assert!(text.contains("\"files\"") && text.contains("a.chen") && text.contains("\"y\""), "{text}");
}

#[test]
fn folder_events_match_a_recording_opened_by_a_path_that_isnt_resolved() {
    // The test plan's 5.4 on Windows: the folder's events name `flight-1.csv`, the `.tlmbench/` found above the folder
    // is resolved (`\\?\C:\...`) while the file's path is as the dialog gave it, so the name came out empty. A symlink
    // gives the same mismatch here (and macOS's /var is /private/var).
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    std::fs::create_dir_all(real.join(".tlmbench/events")).unwrap();
    std::fs::write(real.join("flight-1.csv"), "time,a\n0,1\n").unwrap();
    std::fs::write(
        real.join(".tlmbench/events/flight-1.toml"),
        "schema = 1\nrecording = \"flight-1.csv\"\nidentity = \"\"\n\n[[event]]\nid = \"ev-takeoff\"\nname = \"Takeoff\"\nstart = 5000000000\nduration = 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    let folder = {
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        link
    };
    #[cfg(not(unix))]
    let folder = real.clone();
    let dirs: Vec<PathBuf> = config::nearest(&folder).into_iter().collect();
    assert_eq!(dirs.len(), 1);
    let file = folder.join("flight-1.csv");
    assert_eq!(config::relative_name(dirs[0].parent().unwrap(), &file).as_deref(), Some("flight-1.csv"));
    let got = config::shared_events_for(&dirs, "some-identity", &file);
    assert_eq!(got.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Takeoff"]);
    // a file outside the folder has no name there
    assert_eq!(config::relative_name(&real, tmp.path()), None);
}

/// Your copy of a subfolder's descriptor isn't offered to a folder above it (its Share would land beside the folder's
/// and change nothing); the folder that holds the descriptor gets it, to write over (owner, rc.7 14.16).
#[test]
fn a_copy_of_a_subfolders_descriptor_is_shared_only_where_it_came_from() {
    let cache = tempfile::tempdir().unwrap();
    let top = tempfile::tempdir().unwrap();
    let sub = top.path().join("other").join(".tlmbench").join("decoders");
    fs::create_dir_all(&sub).unwrap();
    let toml = concat!(
        "schema = 1\nname = \"Bench records\"\nfiles = [\"*.bin\"]\nrecord_size = 12\n",
        "[time]\nsource = \"field\"\nfield = \"t\"\nunit = \"us\"\n",
        "[[fields]]\nname = \"t\"\ntype = \"u32\"\noffset = 0\n",
        "[[fields]]\nname = \"altitude\"\ntype = \"f32\"\noffset = 4\nunit = \"m\"\n",
    );
    fs::write(sub.join("bench.toml"), toml).unwrap();
    let theirs = tlmbench_decode::descriptor::Descriptor::load(&sub.join("bench.toml")).unwrap();
    let mut mine = theirs.clone();
    mine.fields[1].unit = Some("ft".into());
    tlmbench_decode::descriptor::save_as(&mine, &sub.join("bench.toml"), cache.path()).unwrap();
    let items = config::cache_items(cache.path(), &Own::default());
    assert!(items.iter().any(|i| i.kind == Kind::Decoders), "your copy is in the cache");
    let above = config::for_folder(cache.path(), &top.path().join(".tlmbench"), items.clone());
    assert!(!above.iter().any(|i| i.kind == Kind::Decoders), "not offered to the folder above");
    let here = config::for_folder(cache.path(), &top.path().join("other").join(".tlmbench"), items);
    assert!(here.iter().any(|i| i.kind == Kind::Decoders), "offered where it came from");
}
