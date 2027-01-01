use soundgiraffe::advanced::{self, QueryTerm};
use soundgiraffe::library::Track;

fn track(id: &str, path: &str, title: &str, artist: &str) -> Track {
    Track {
        id: id.to_string(),
        path: path.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: artist.to_string(),
        album: "Album".to_string(),
        genre: "Rock".to_string(),
        year: 2010,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 1024,
        rating: 3,
        play_count: 2,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn parse_query_handles_fields_operators_quotes_and_bare_words() {
    let terms = advanced::parse_query(
        "artist:>=4 rating:>=4 title:\"multi word\" rock AND OR plays:<=10 unknown:thing",
    );
    assert_eq!(
        terms[0],
        QueryTerm {
            field: Some("artist".into()),
            op: ">=".into(),
            value: "4".into()
        }
    );
    assert_eq!(
        terms[1],
        QueryTerm {
            field: Some("rating".into()),
            op: ">=".into(),
            value: "4".into()
        }
    );
    assert_eq!(
        terms[2],
        QueryTerm {
            field: Some("title".into()),
            op: ":".into(),
            value: "multi word".into()
        }
    );
    assert_eq!(
        terms[3],
        QueryTerm {
            field: None,
            op: ":".into(),
            value: "rock".into()
        }
    );
    assert_eq!(
        terms[4],
        QueryTerm {
            field: Some("plays".into()),
            op: "<=".into(),
            value: "10".into()
        }
    );
    assert_eq!(
        terms[5],
        QueryTerm {
            field: None,
            op: ":".into(),
            value: "unknown:thing".into()
        }
    );
    assert_eq!(terms.len(), 6);

    let quoted = advanced::parse_query("\"hello world\" genre:!=Jazz year:>1999");
    assert_eq!(
        quoted,
        vec![
            QueryTerm {
                field: None,
                op: ":".into(),
                value: "hello world".into()
            },
            QueryTerm {
                field: Some("genre".into()),
                op: "!=".into(),
                value: "Jazz".into()
            },
            QueryTerm {
                field: Some("year".into()),
                op: ">".into(),
                value: "1999".into()
            },
        ]
    );
    assert!(advanced::parse_query("   AND OR  ").is_empty());
}

#[test]
fn matches_terms_ands_all_terms() {
    let mut t = track("1", "/music/song & more.mp3", "Long Road", "The Giraffes");
    t.year = 2015;
    t.rating = 5;
    t.play_count = 7;
    t.genre = "Indie Rock".into();
    t.comment = "live \"session\"".into();

    assert!(advanced::matches_terms(&t, &[]));
    assert!(advanced::matches_terms(
        &t,
        &advanced::parse_query("rating:>=4 plays:<=10 year:>2010 artist:Giraffes \"long road\"")
    ));
    assert!(!advanced::matches_terms(
        &t,
        &advanced::parse_query("rating:>=4 plays:>10")
    ));
    assert!(!advanced::matches_terms(
        &t,
        &advanced::parse_query("genre:!=rock")
    ));
    assert!(advanced::matches_terms(
        &t,
        &advanced::parse_query("path:music comment:session")
    ));
    assert!(advanced::matches_terms(
        &t,
        &advanced::parse_query("album:album")
    ));
    assert!(!advanced::matches_terms(
        &t,
        &advanced::parse_query("title:missing")
    ));
}

#[test]
fn find_duplicates_merges_metadata_and_file_matches() {
    let a = track("a", "/a.mp3", "Hey Jude", "The Beatles");
    let mut b = track("b", "/b.mp3", " HEY  jude! ", "the beatles");
    b.size_bytes = 2048;
    let mut c = track("c", "/c.mp3", "Different", "Other Artist");
    c.size_bytes = a.size_bytes;
    c.duration_ms = a.duration_ms;
    let d = track("d", "/d.mp3", "Unique", "Nobody");

    let groups = advanced::find_duplicates(&[a, b, c, d]);
    assert_eq!(
        groups,
        vec![vec!["a".to_string(), "b".to_string(), "c".to_string()]]
    );

    let mut e = track("e", "/e.mp3", "Different One", "Artist");
    let mut f = track("f", "/f.mp3", "Different Two", "Artist");
    e.size_bytes = 0;
    e.duration_ms = 0;
    f.size_bytes = 0;
    f.duration_ms = 0;
    assert!(advanced::find_duplicates(&[e, f]).is_empty());

    let mut g = track("g", "/g.mp3", "One", "Solo");
    let mut h = track("h", "/h.mp3", "Two", "Solo");
    g.size_bytes = 9999;
    h.size_bytes = 9999;
    g.duration_ms = 12345;
    h.duration_ms = 12345;
    assert_eq!(
        advanced::find_duplicates(&[g, h]),
        vec![vec!["g".to_string(), "h".to_string()]]
    );
}

#[test]
fn xspf_round_trip_escapes_xml_entities() {
    let mut t1 = track(
        "1",
        "/music/a & b <c> \"d\" 'e'.mp3",
        "Rock & Roll <Live>",
        "A & B",
    );
    t1.album = "The \"Best\"".into();
    let t2 = track("2", "/music/second.mp3", "Plain", "Artist");
    let name = "Mix & <Match> \"Vol. 1\"";
    let xml = advanced::export_xspf(name, &[t1.clone(), t2.clone()]);

    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xml.contains("<title>Mix &amp; &lt;Match&gt; &quot;Vol. 1&quot;</title>"));
    assert!(xml.contains(
        "<location>/music/a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;.mp3</location>"
    ));
    assert!(!xml.contains("<creator>A & B</creator>"));
    assert_eq!(
        advanced::parse_xspf(&xml),
        vec![t1.path.clone(), t2.path.clone()]
    );
}

#[test]
fn pls_export_import_round_trip_and_index_order() {
    let entries = vec![
        track("1", "/music/one & two.mp3", "One", "Artist"),
        track("2", "/music/three.mp3", "Two", "Artist"),
    ];
    let pls = advanced::export_pls(&entries);
    assert!(pls.starts_with("[playlist]\nNumberOfEntries=2\n"));
    assert!(pls.contains("File1=/music/one & two.mp3\n"));
    assert!(pls.contains("Version=2\n"));
    assert_eq!(
        advanced::parse_pls(&pls),
        vec![
            "/music/one & two.mp3".to_string(),
            "/music/three.mp3".to_string()
        ]
    );

    let unsorted = concat!(
        "[playlist]\r\n",
        "NumberOfEntries=3\r\n",
        "; a comment\r\n",
        "File3=/c.mp3\r\n",
        "Title3=C\r\n",
        "File1=/a.mp3\r\n",
        "File2=/b.mp3\r\n",
        "Version=2\r\n",
    );
    assert_eq!(
        advanced::parse_pls(unsorted),
        vec![
            "/a.mp3".to_string(),
            "/b.mp3".to_string(),
            "/c.mp3".to_string()
        ]
    );
}
