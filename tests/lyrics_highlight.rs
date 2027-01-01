use soundgiraffe::web::{active_lyric_line, parse_lrc, plain_lyrics};

fn entry(ms: u64, text: &str) -> (u64, String) {
    (ms, text.to_string())
}

#[test]
fn parse_lrc_supports_fraction_and_hour_formats() {
    let lrc = concat!(
        "\u{FEFF}[ar:Test Artist]\n",
        "[ti:Test Title]\n",
        "[by:Author]\n",
        "\n",
        "[00:01.2]One digit hundredths\n",
        "[00:02.34]Two digits\n",
        "[00:03.345]Three digits\n",
        "[00:04]No fraction\n",
        "[01:02.50]Minute boundary\n",
        "[02:30.005]Leading zero millis\n",
        "[02:30.05]Two digit millis\n",
        "[01:00:00.0]Hour tag one digit\n",
        "[01:02:03.400]Hour tag three digits\n",
        "Untimed trailing line\n",
    );
    assert_eq!(
        parse_lrc(lrc),
        vec![
            entry(1200, "One digit hundredths"),
            entry(2340, "Two digits"),
            entry(3345, "Three digits"),
            entry(4000, "No fraction"),
            entry(62_500, "Minute boundary"),
            entry(150_005, "Leading zero millis"),
            entry(150_050, "Two digit millis"),
            entry(3_600_000, "Hour tag one digit"),
            entry(3_723_400, "Hour tag three digits"),
        ]
    );
}

#[test]
fn parse_lrc_offset_tags_are_metadata_and_do_not_shift_timestamps() {
    let lrc = concat!(
        "\u{FEFF}[offset:+500]\n",
        "[ar:Test Artist]\n",
        "[00:01.00]First\n",
        "[offset:-1000]\n",
        "[00:02.000]Second\n",
        "[offset:0]\n",
    );
    assert_eq!(
        parse_lrc(lrc),
        vec![entry(1000, "First"), entry(2000, "Second")]
    );
    assert!(parse_lrc("[offset:+500]\n[offset:-250]\n").is_empty());
    assert_eq!(plain_lyrics(lrc), "First\nSecond");
}

#[test]
fn parse_lrc_expands_multiple_timestamps_per_line() {
    let lrc = concat!(
        "[00:01.00][00:03.500][01:02.25]Refrain\n",
        "[00:05][00:05.000]Same instant\n",
        "[00:04.00]   \n",
    );
    assert_eq!(
        parse_lrc(lrc),
        vec![
            entry(1000, "Refrain"),
            entry(3500, "Refrain"),
            entry(5000, "Same instant"),
            entry(5000, "Same instant"),
            entry(62_250, "Refrain"),
        ]
    );
    assert_eq!(plain_lyrics(lrc), "Refrain\nSame instant");
}

#[test]
fn parse_lrc_ignores_malformed_timestamps() {
    let lrc = concat!(
        "[xx:yy.zz]Not a timestamp\n",
        "[00:01.1234]Too many fraction digits\n",
        "[00:01.]Empty fraction\n",
        "[00:01.a]Non numeric fraction\n",
        "[00:01,50]Comma separator\n",
        "[1:2:3:4]Too many colons\n",
        "[00:]Missing seconds\n",
        "[:01.00]Missing minutes\n",
        "[-00:01.00]Negative minutes\n",
        "[00:-1.00]Negative seconds\n",
        "[00:01.1234]\n",
        "[unclosed\n",
        "[00:01.00]Good line\n",
        "[bad:tag][00:02.50]Valid after malformed\n",
        "[00:03.00][00:04.1234]Only first timestamp valid\n",
        "[00:05.00][00:05.1x]Only first timestamp valid again\n",
        "[00:06.00]Good last line\n",
    );
    assert_eq!(
        parse_lrc(lrc),
        vec![
            entry(1000, "Good line"),
            entry(2500, "Valid after malformed"),
            entry(3000, "Only first timestamp valid"),
            entry(5000, "Only first timestamp valid again"),
            entry(6000, "Good last line"),
        ]
    );
    assert!(parse_lrc("[00:01.1234][xx:yy][00:01.]").is_empty());
}

#[test]
fn parse_lrc_sorts_timestamps_and_keeps_equal_timestamp_order() {
    let lrc = concat!(
        "[01:00.00]Late\n",
        "[00:02.00]Second\n",
        "[00:01.00]First duplicate\n",
        "[00:01.000]Second duplicate\n",
        "[00:00.00]Zero\n",
    );
    assert_eq!(
        parse_lrc(lrc),
        vec![
            entry(0, "Zero"),
            entry(1000, "First duplicate"),
            entry(1000, "Second duplicate"),
            entry(2000, "Second"),
            entry(60_000, "Late"),
        ]
    );
}

#[test]
fn parse_lrc_empty_and_text_only_inputs() {
    assert!(parse_lrc("").is_empty());
    assert!(parse_lrc("\u{FEFF}").is_empty());
    assert!(parse_lrc("\n\n   \n").is_empty());
    assert!(parse_lrc("plain text without timestamps\nsecond line").is_empty());
    assert!(parse_lrc("[00:01.00]\n[00:02.00]   \n").is_empty());
    assert!(parse_lrc("[ar:Artist]\n[ti:Title]\n[offset:+100]\n").is_empty());
}

#[test]
fn active_lyric_line_before_between_and_after_lines() {
    let lines = parse_lrc(concat!(
        "[00:01.20]First line\n",
        "[00:03.00]Second line\n",
        "[00:05.5]Third line\n",
        "[01:02.345]Fourth line\n",
    ));
    assert_eq!(lines.len(), 4);

    assert_eq!(active_lyric_line(&lines, 0), None);
    assert_eq!(active_lyric_line(&lines, 1199), None);
    assert_eq!(active_lyric_line(&lines, 1200), Some(0));
    assert_eq!(active_lyric_line(&lines, 2000), Some(0));
    assert_eq!(active_lyric_line(&lines, 2999), Some(0));
    assert_eq!(active_lyric_line(&lines, 3000), Some(1));
    assert_eq!(active_lyric_line(&lines, 5499), Some(1));
    assert_eq!(active_lyric_line(&lines, 5500), Some(2));
    assert_eq!(active_lyric_line(&lines, 62_344), Some(2));
    assert_eq!(active_lyric_line(&lines, 62_345), Some(3));
    assert_eq!(active_lyric_line(&lines, u64::MAX), Some(3));

    assert_eq!(active_lyric_line(&[], 5000), None);
    assert_eq!(active_lyric_line(&[], u64::MAX), None);
}

#[test]
fn active_lyric_line_prefers_last_equal_timestamp() {
    let lines = vec![
        entry(1000, "A"),
        entry(1000, "B"),
        entry(1000, "C"),
        entry(5000, "D"),
    ];
    assert_eq!(active_lyric_line(&lines, 999), None);
    assert_eq!(active_lyric_line(&lines, 1000), Some(2));
    assert_eq!(active_lyric_line(&lines, 4999), Some(2));
    assert_eq!(active_lyric_line(&lines, 5000), Some(3));

    let parsed = parse_lrc("[00:01.00][00:01.000][00:01.0]Shared\n[00:02.00]Next\n");
    assert_eq!(active_lyric_line(&parsed, 999), None);
    assert_eq!(active_lyric_line(&parsed, 1000), Some(2));
    assert_eq!(active_lyric_line(&parsed, 2000), Some(3));
}

#[test]
fn active_lyric_line_handles_single_line_at_zero() {
    let lines = vec![entry(0, "Starts immediately")];
    assert_eq!(active_lyric_line(&lines, 0), Some(0));
    assert_eq!(active_lyric_line(&lines, 10_000), Some(0));
}

#[test]
fn plain_lyrics_strips_all_tags_and_drops_blank_lines() {
    let lrc = concat!(
        "\u{FEFF}[ar:Test Artist]\n",
        "[ti:Test Title]\n",
        "[offset:+250]\n",
        "[00:01.20]First line  \n",
        "[00:03.00][00:05.000]Second line\n",
        "\n",
        "   \n",
        "Plain line\n",
        "[00:07.00]   \n",
        "[00:08.1234]Malformed tag text\n",
        "[bad:tag]Metadata-shaped tag\n",
        "[00:10.00]Text [with] brackets\n",
    );
    assert_eq!(
        plain_lyrics(lrc),
        concat!(
            "First line\n",
            "Second line\n",
            "Plain line\n",
            "Malformed tag text\n",
            "Metadata-shaped tag\n",
            "Text [with] brackets",
        )
    );
}

#[test]
fn plain_lyrics_empty_and_tag_only_inputs() {
    assert_eq!(plain_lyrics(""), "");
    assert_eq!(plain_lyrics("\u{FEFF}"), "");
    assert_eq!(plain_lyrics("\n\n   \n\t\n"), "");
    assert_eq!(plain_lyrics("[00:01.00]\n[00:02.00]  \n[ar:Artist]\n"), "");
    assert_eq!(plain_lyrics("[00:01.00]Only line"), "Only line");
    assert_eq!(plain_lyrics("  \n  First  \n  Second\n"), "First\nSecond");
}

#[test]
fn parse_plain_and_active_lyrics_agree_on_one_fixture() {
    let lrc = concat!(
        "\u{FEFF}[ar:Artist]\n",
        "[00:01.00]Line one\n",
        "[00:02.50][00:02.75]Line two\n",
        "[00:03.000]Line three\n",
    );
    let lines = parse_lrc(lrc);
    assert_eq!(
        lines,
        vec![
            entry(1000, "Line one"),
            entry(2500, "Line two"),
            entry(2750, "Line two"),
            entry(3000, "Line three"),
        ]
    );
    assert_eq!(plain_lyrics(lrc), "Line one\nLine two\nLine three");
    assert_eq!(active_lyric_line(&lines, 0), None);
    assert_eq!(active_lyric_line(&lines, 1000), Some(0));
    assert_eq!(active_lyric_line(&lines, 2499), Some(0));
    assert_eq!(active_lyric_line(&lines, 2750), Some(2));
    assert_eq!(active_lyric_line(&lines, 3000), Some(3));
}
