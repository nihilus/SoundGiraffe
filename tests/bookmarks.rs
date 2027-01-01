mod common;

use common::Sandbox;
use soundgiraffe::bookmarks::{
    Bookmark, BookmarkStore, MAX_BOOKMARKS, format_time, parse_seek, parse_time,
};
use soundgiraffe::paths;

#[test]
fn parse_time_accepts_all_absolute_formats() {
    assert_eq!(parse_time("0"), Some(0));
    assert_eq!(parse_time("9"), Some(9000));
    assert_eq!(parse_time("59"), Some(59_000));
    assert_eq!(parse_time("90"), Some(90_000));
    assert_eq!(parse_time("1:30"), Some(90_000));
    assert_eq!(parse_time("01:02"), Some(62_000));
    assert_eq!(parse_time("1:30.250"), Some(90_250));
    assert_eq!(parse_time("0:00.005"), Some(5));
    assert_eq!(parse_time("0:00.5"), Some(500));
    assert_eq!(parse_time("1:02:03"), Some(3_723_000));
    assert_eq!(parse_time("01:02:03.456"), Some(3_723_456));
    assert_eq!(parse_time("  2:05  "), Some(125_000));
}

#[test]
fn parse_time_rejects_invalid_specs() {
    for spec in [
        "",
        "   ",
        "abc",
        ":",
        "1:",
        ":30",
        "1::30",
        "1:2:3:4",
        "1:60",
        "1:02:60",
        "1:02:60.000",
        "1:02:03:04",
        "1.2.3",
        "1:30.",
        "1:30.1234",
        "1:30.abc",
        "1:-2",
        "-1:30",
        "+30s",
        "+30",
        "30s",
        "2m",
        "-15s",
        "1 2",
        "999999999999999999999999999999:00",
    ] {
        assert_eq!(parse_time(spec), None, "expected None for {spec:?}");
    }
}

#[test]
fn format_time_round_trips_through_parse_time() {
    for ms in [
        0, 5, 500, 999, 1000, 90_250, 3_723_456, 3_600_000, 7_265_432,
    ] {
        let text = format_time(ms);
        assert_eq!(parse_time(&text), Some(ms), "round trip for {ms} ms");
    }
    assert_eq!(format_time(90_250), "01:30.250");
    assert_eq!(format_time(3_723_456), "01:02:03.456");
}

#[test]
fn parse_seek_handles_relative_offsets_and_absolute_positions() {
    assert_eq!(parse_seek("+30s"), Some(30_000));
    assert_eq!(parse_seek("-15s"), Some(-15_000));
    assert_eq!(parse_seek("+30"), Some(30_000));
    assert_eq!(parse_seek("-45"), Some(-45_000));
    assert_eq!(parse_seek("+1.5s"), Some(1500));
    assert_eq!(parse_seek("-0.25s"), Some(-250));
    assert_eq!(parse_seek("+500ms"), Some(500));
    assert_eq!(parse_seek("-250ms"), Some(-250));
    assert_eq!(parse_seek("+2m"), Some(120_000));
    assert_eq!(parse_seek("-1m"), Some(-60_000));
    assert_eq!(parse_seek("+1h"), Some(3_600_000));
    assert_eq!(parse_seek("+1:30"), Some(90_000));
    assert_eq!(parse_seek("-1:30.250"), Some(-90_250));
    assert_eq!(parse_seek("+1:02:03"), Some(3_723_000));
    assert_eq!(parse_seek("+0s"), Some(0));
    assert_eq!(parse_seek("30s"), Some(30_000));
    assert_eq!(parse_seek("1:30"), Some(90_000));
    assert_eq!(parse_seek("01:02:03.456"), Some(3_723_456));
}

#[test]
fn parse_seek_rejects_invalid_specs() {
    for spec in [
        "",
        "   ",
        "+",
        "-",
        "++30s",
        "--30s",
        "+abc",
        "-15x",
        "+30.1234s",
        "+1:60",
        "+1:30.1234",
        "+1h2m",
        "+30ms.5",
        "-999999999999999999999999h",
        "not a time",
    ] {
        assert_eq!(parse_seek(spec), None, "expected None for {spec:?}");
    }
}

#[test]
fn add_lists_and_removes_bookmarks() {
    let mut store = BookmarkStore::default();
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;

    let first = store.add("track-a", "Intro", 1000).clone();
    let second = store.add("track-a", "Chorus", 45_000).clone();
    let other = store.add("track-b", "Solo", 12_345).clone();
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;

    assert_ne!(first.id, second.id);
    assert_ne!(second.id, other.id);
    assert_eq!(first.track_id, "track-a");
    assert_eq!(first.label, "Intro");
    assert_eq!(first.position_ms, 1000);
    assert!((before..=after).contains(&first.created_ms));
    assert_eq!(store.bookmarks.len(), 3);

    let track_a: Vec<&Bookmark> = store.for_track("track-a");
    assert_eq!(track_a.len(), 2);
    assert_eq!(track_a[0], &first);
    assert_eq!(track_a[1], &second);
    assert_eq!(store.for_track("track-b"), vec![&other]);
    assert!(store.for_track("unknown").is_empty());

    assert!(store.remove(&second.id));
    assert!(!store.remove(&second.id));
    assert!(!store.remove("missing-id"));
    assert_eq!(store.for_track("track-a"), vec![&first]);
    assert_eq!(store.bookmarks.len(), 2);
}

#[test]
fn nearest_before_selects_closest_at_or_before_position() {
    let mut store = BookmarkStore::default();
    assert_eq!(store.nearest_before("track-a", 10_000), None);

    let intro = store.add("track-a", "Intro", 1000).clone();
    let verse = store.add("track-a", "Verse", 10_000).clone();
    let chorus = store.add("track-a", "Chorus", 45_000).clone();
    let _other = store.add("track-b", "Solo", 20_000);

    assert_eq!(store.nearest_before("track-a", 0), None);
    assert_eq!(store.nearest_before("track-a", 999), None);
    assert_eq!(store.nearest_before("track-a", 1000), Some(&intro));
    assert_eq!(store.nearest_before("track-a", 9999), Some(&intro));
    assert_eq!(store.nearest_before("track-a", 10_000), Some(&verse));
    assert_eq!(store.nearest_before("track-a", 44_999), Some(&verse));
    assert_eq!(store.nearest_before("track-a", 45_000), Some(&chorus));
    assert_eq!(store.nearest_before("track-a", 1_000_000), Some(&chorus));
}

#[test]
fn save_and_load_round_trip_with_default_path() {
    let _sb = Sandbox::new("bookmarks-persistence");
    assert_eq!(BookmarkStore::path(), paths::file("bookmarks.json"));

    let mut store = BookmarkStore::default();
    store.add("track-a", "Intro", 1500);
    store.add("track-b", "Bridge", parse_seek("+1:30").unwrap() as u64);
    store.save(&BookmarkStore::path()).unwrap();

    let loaded = BookmarkStore::load(&BookmarkStore::path());
    assert_eq!(loaded, store);
    assert_eq!(loaded.for_track("track-a")[0].label, "Intro");
    assert_eq!(loaded.for_track("track-b")[0].position_ms, 90_000);
}

#[test]
fn load_handles_missing_corrupt_and_nested_paths() {
    let sb = Sandbox::new("bookmarks-load");
    let missing = sb.path("missing/bookmarks.json");
    assert_eq!(BookmarkStore::load(&missing), BookmarkStore::default());

    let corrupt = sb.path("corrupt.json");
    std::fs::write(&corrupt, "{not valid json").unwrap();
    assert_eq!(BookmarkStore::load(&corrupt), BookmarkStore::default());

    let nested = sb.path("nested/dir/bookmarks.json");
    let mut store = BookmarkStore::default();
    store.add("track-a", "Mark", 3210);
    store.save(&nested).unwrap();
    assert_eq!(BookmarkStore::load(&nested).bookmarks, store.bookmarks);
}

#[test]
fn cap_enforcement_evicts_oldest_bookmarks() {
    assert_eq!(MAX_BOOKMARKS, 500);
    let mut store = BookmarkStore::default();
    for i in 0..(MAX_BOOKMARKS + 25) {
        store.add("track-a", format!("mark-{i}"), i as u64 * 100);
    }
    assert_eq!(store.bookmarks.len(), MAX_BOOKMARKS);
    assert_eq!(store.bookmarks[0].label, "mark-25");
    assert_eq!(
        store.bookmarks[MAX_BOOKMARKS - 1].label,
        format!("mark-{}", MAX_BOOKMARKS + 24)
    );

    let sb = Sandbox::new("bookmarks-cap");
    let path = sb.path("bookmarks.json");
    store.save(&path).unwrap();
    assert_eq!(BookmarkStore::load(&path).bookmarks.len(), MAX_BOOKMARKS);

    let mut oversized = Vec::new();
    for i in 0..(MAX_BOOKMARKS + 10) {
        oversized.push(Bookmark {
            id: format!("bm-{i}"),
            track_id: "track-a".into(),
            label: format!("mark-{i}"),
            position_ms: i as u64,
            created_ms: i as u64 * 10,
        });
    }
    std::fs::write(
        &path,
        serde_json::to_string(&BookmarkStore {
            bookmarks: oversized,
        })
        .unwrap(),
    )
    .unwrap();
    let loaded = BookmarkStore::load(&path);
    assert_eq!(loaded.bookmarks.len(), MAX_BOOKMARKS);
    assert_eq!(loaded.bookmarks[0].label, "mark-10");
    assert_eq!(
        loaded.bookmarks[MAX_BOOKMARKS - 1].label,
        format!("mark-{}", MAX_BOOKMARKS + 9)
    );
}
