//! Explorer's folder, the import dialog, and the descriptor form for binary files.

use serde_json::{Value, json};

use crate::daemon::{Daemon, channel, flight, ns};

#[test]
fn a_folder_lists_what_opens_and_watching_it_tells_of_a_new_file() {
    let mut d = Daemon::start();
    d.write("b/flight.csv", flight());
    d.write("a.csv", flight());
    d.write("notes.docx", "x");
    d.write("raw.bin", [0u8, 1, 2, 3, 255, 0, 0, 7]);
    d.write("words.dat", "just text\n");
    let folder = d.data();
    let l = d.ok("list_folder", json!({ "path": folder }));
    let seen: Vec<(&str, bool)> = l["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap(), c["openable"].as_bool().unwrap()))
        .collect();
    assert_eq!(seen, [("b", false), ("a.csv", true), ("notes.docx", false), ("raw.bin", true), ("words.dat", true)]);
    assert_eq!(l["children"][0]["children"][0]["name"], "flight.csv");
    assert!(
        d.refused("list_folder", json!({ "path": folder.join("gone") })).ends_with("isn't a folder that can be read")
    );

    // what the two unclaimed ones hold is read apart
    let at = |n: &str| folder.join(n);
    let sniff = json!({ "paths": [at("raw.bin"), at("words.dat"), at("gone")] });
    assert_eq!(d.ok("folder_sniff", sniff), json!([true, false, null]));
    assert_eq!(d.ok("needs_descriptor", json!({ "path": at("raw.bin") })), true);
    assert_eq!(d.ok("needs_descriptor", json!({ "path": at("words.dat") })), false);
    assert_eq!(d.ok("paths_are_folders", json!({ "paths": [folder, at("a.csv")] })), json!([true, false]));

    d.ok("watch_folder", json!({ "path": folder }));
    d.write("new.csv", "time,x\n0,1\n");
    assert_eq!(d.event("folder-changed")["path"], json!(folder));
    d.ok("watch_folder", json!({ "path": null }));
    assert!(d.ask("watch_folder", json!({ "path": folder.join("gone") })).is_err());
}

#[test]
fn a_folder_being_listed_is_told_to_the_page() {
    let mut d = Daemon::start();
    d.write("a.csv", flight());
    let folder = d.data();
    d.ok("list_folder", json!({ "path": folder }));
    // on a slow machine a count of the files found so far can come first
    let told = std::iter::repeat_with(|| d.event("folder-listing")).find(|e| e["files"].is_null());
    assert_eq!(told, Some(json!({ "path": folder, "done": true })));
}

#[test]
fn an_import_choice_is_kept_for_files_with_that_header() {
    let mut d = Daemon::start();
    let csv = d.write("odd.csv", "tick,volts\n0,1.5\n1,2.5\n2,3.5\n");
    let text = d.write("a.docx", "x");
    let i = d.ok("import_inspect", json!({ "paths": [csv, text, d.data().join("gone.csv")] }));
    assert!(i[0]["error"].is_null() && i[0]["found"]["exact"].is_null());
    let header: Vec<&Value> = i[0]["inspection"]["columns"].as_array().unwrap().iter().map(|c| &c["source"]).collect();
    assert_eq!(header, ["tick", "volts"]);
    assert_eq!(i[1]["error"], "not a CSV, TSV, TXT, HDF5 or MAT file");
    assert!(i[2]["error"].is_string());

    let profile = json!({ "name": "Bench", "time": { "type": "column", "name": "tick", "unit": "ms" },
                          "columns": [{ "source": "volts", "name": "Supply", "unit": "V" }], "event_columns": ["volts"] });
    d.ok("profile_save", json!({ "header": ["tick", "volts"], "profile": profile }));
    // applied on the next open without asking, and by the names it gives
    let o = d.open(&csv);
    assert_eq!(o["range"], json!(["0", ns(0.002)]));
    assert_eq!(o["info"]["channels"][channel(&o, "Supply")]["unit"], "V");
    assert_eq!((&o["profile"]["name"], &o["event_channels"]), (&json!("Bench"), &json!(["Supply"])));
    let i = d.ok("import_inspect", json!({ "paths": [csv] }));
    assert_eq!(i[0]["found"]["exact"]["name"], "Bench");
    let l = d.ok("profile_list", json!({}));
    assert_eq!(l[0]["header"], json!(["tick", "volts"]));
    d.ok("profile_delete", json!({ "header": ["tick", "volts"] }));
    assert_eq!(d.ok("profile_list", json!({})), json!([]));
}

/// 100 records of a u16 counter, a u16 of the counter × 10, both little-endian, behind an `A55A` sync word.
fn frames() -> Vec<u8> {
    (0..100u16)
        .flat_map(|i| [vec![0xA5, 0x5A], i.to_le_bytes().to_vec(), (i * 10).to_le_bytes().to_vec()].concat())
        .collect()
}

fn framed() -> Value {
    json!({ "schema": 1, "name": "Bench box", "files": ["*.frames"], "record_size": 6,
            "time": { "source": "rate", "rate_hz": 10.0 }, "events": ["n"],
            "fields": [{ "name": "n", "type": "u16", "offset": 2 },
                       { "name": "level", "type": "u16", "offset": 4, "unit": "mV", "scale": 0.5 }] })
}

#[test]
fn a_binary_file_opens_once_its_descriptor_is_saved() {
    let mut d = Daemon::start();
    let bin = d.write("run.frames", frames());
    let found = d.ok("descriptor_find_frames", json!({ "path": bin }));
    assert_eq!(found, json!({ "sync": "A55A", "stride": 6, "start": 0 }));
    let p = d.ok("descriptor_preview", json!({ "path": bin, "descriptor": framed() }));
    assert!(p["problem"].is_null() && p["error"].is_null(), "{p}");
    assert!(p["rows"].as_array().unwrap().len() > 2 && p["toml"].as_str().unwrap().contains("Bench box"));
    let p = d.ok("descriptor_preview", json!({ "path": bin, "descriptor": { "schema": "one" } }));
    assert!(p["problem"].is_string(), "a form that isn't a descriptor yet says why");
    assert_eq!(d.ok("needs_descriptor", json!({ "path": bin })), true);

    let k = d.ok("descriptor_save", json!({ "descriptor": framed() }));
    assert_eq!(k["shared"], false);
    assert_eq!(d.ok("needs_descriptor", json!({ "path": bin })), false);
    let o = d.open(&bin);
    assert_eq!((&o["info"]["samples"], &o["event_channels"]), (&json!(100), &json!(["n"])));
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "level")], "t": ns(2.0) }));
    assert_eq!(v[0]["value"], 100.0, "record 20: 200 stored, half a millivolt each");
    let l = d.ok("descriptor_list", json!({ "path": bin }));
    assert_eq!((&l[0]["id"], &l[0]["claims"]), (&k["id"], &json!(true)));
    assert_eq!(d.ok("packet_parts", json!({ "path": bin })), json!([]), "one kind of record: no parts to choose");

    // shared with the folder it goes beside the data, because the person asked
    let at = d.ok("descriptor_share", json!({ "path": bin, "descriptor": framed() }));
    assert!(at.as_str().unwrap().contains(".tlmbench/decoders/"), "{at}");
    let l = d.ok("descriptor_list", json!({ "path": bin }));
    assert!(l.as_array().unwrap().iter().any(|k| k["shared"] == true));
    // an edit of the folder's is a copy of yours under its name
    let mut mine = framed();
    mine["fields"][1]["scale"] = json!(1.0);
    let k = d.ok("descriptor_save", json!({ "descriptor": mine, "shadow": at }));
    assert_eq!(k["shared"], false);
    let o = d.open(&bin);
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "level")], "t": ns(2.0) }));
    assert_eq!(v[0]["value"], 200.0, "yours wins");
}

#[test]
fn a_file_of_two_packet_types_opens_by_part() {
    let mut d = Daemon::start();
    let mut b = Vec::new();
    for i in 0..60u8 {
        // sync, type (1 most of the time, 2 every third), then two bytes
        b.extend([0xA5, 0x5A, if i % 3 == 0 { 2 } else { 1 }, i, i / 2]);
    }
    let bin = d.write("mixed.pkt", b);
    let kind = |id: u8, name: &str, field: &str, offset: u8| {
        json!({ "id": id, "name": name, "record_size": 2, "time": { "source": "rate", "rate_hz": 1.0 },
                "fields": [{ "name": field, "type": "u8", "offset": offset }] })
    };
    let two = json!({ "schema": 1, "name": "Mixed", "files": ["*.pkt"],
                      "packets": { "sync": "A55A", "header_size": 3, "id": { "offset": 2, "type": "u8" } },
                      "packet_types": [kind(1, "imu", "i", 3), kind(2, "gps", "half", 4)] });
    d.ok("descriptor_save", json!({ "descriptor": two }));
    assert_eq!(d.ok("packet_parts", json!({ "path": bin })), json!(["imu", "gps"]));
    let imu = d.open_with(json!({ "path": bin, "part": "imu" }));
    let gps = d.open_with(json!({ "path": bin, "part": "gps" }));
    assert_eq!((&imu["info"]["samples"], &gps["info"]["samples"]), (&json!(40), &json!(20)));
    // the second gps packet is the file's fourth: i = 3
    let v = d.ok("values_at", json!({ "file": gps["id"], "channels": [channel(&gps, "half")], "t": ns(1.0) }));
    assert_eq!(v[0]["value"], 1.0);
}

#[test]
fn a_profile_brings_its_recipes_and_one_file_may_leave_one_out() {
    let mut d = Daemon::start();
    let csv = d.write("odd.csv", "time,volts\n0,1.5\n1,2.5\n");
    for (name, expr) in [("Double", "volts * 2"), ("Half", "volts / 2")] {
        d.ok("recipe_save", json!({ "recipe": { "name": name, "expr": expr } }));
    }
    let profile = json!({ "name": "Bench", "recipes": ["Double", "Half"] });
    d.ok("profile_save", json!({ "header": ["time", "volts"], "profile": profile }));
    let o = d.open(&csv);
    let derived = |o: &Value| o["derived"].as_array().unwrap().iter().map(|r| r["name"].clone()).collect::<Vec<_>>();
    assert_eq!(derived(&o), ["Double", "Half"]);
    let o = d.open_with(json!({ "path": csv, "recipes": ["Double"], "exclude": ["Half"] }));
    assert_eq!(derived(&o), ["Double"]);
}

#[test]
fn a_link_lists_as_what_it_points_to_and_a_file_lists_alone() {
    let mut d = Daemon::start();
    let csv = d.write("real/flight.csv", flight());
    let shown = d.data().join("shown");
    std::fs::create_dir_all(&shown).unwrap();
    std::os::unix::fs::symlink(&csv, shown.join("link.csv")).unwrap();
    std::os::unix::fs::symlink(d.data().join("real"), shown.join("folder")).unwrap();
    std::os::unix::fs::symlink(d.data().join("gone"), shown.join("broken.csv")).unwrap();
    let l = d.ok("list_folder", json!({ "path": shown }));
    let names: Vec<_> =
        l["children"].as_array().unwrap().iter().map(|c| (c["name"].clone(), c["dir"].clone())).collect();
    assert_eq!(names, [(json!("folder"), json!(true)), (json!("link.csv"), json!(false))], "a broken link is left out");
    assert_eq!(l["children"][1]["bytes"], flight().len());
    let one = d.ok("list_folder", json!({ "path": csv }));
    assert_eq!((&one["name"], &one["dir"], &one["openable"]), (&json!("flight.csv"), &json!(false), &json!(true)));
}
