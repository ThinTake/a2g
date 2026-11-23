use a2g_protocol::{A2gNamespace, A2gUri};
use std::str::FromStr;

#[test]
fn parse_and_format_round_trip() {
    let s = "a2g://studio.j2v.editor/win-1/tools/timeline.add_keyframe";
    let uri = A2gUri::from_str(s).unwrap();
    assert_eq!(uri.app_id, "studio.j2v.editor");
    assert_eq!(uri.instance_id, "win-1");
    assert_eq!(uri.namespace, A2gNamespace::Tools);
    assert_eq!(uri.identifier, "timeline.add_keyframe");
    assert_eq!(uri.to_string(), s);
}

#[test]
fn focused_alias_and_canonical() {
    let uri = A2gUri::from_str("a2g://studio.j2v.editor/@focused/tools/timeline.seek").unwrap();
    assert!(uri.is_focused_alias());
    assert_eq!(
        uri.canonical_instance_uri(),
        "a2g://studio.j2v.editor/@focused"
    );
    assert_eq!(
        A2gUri::canonical_instance_of("com.microsoft.vscode", "win-main"),
        "a2g://com.microsoft.vscode/win-main"
    );
}

#[test]
fn reject_bad_uris() {
    assert!(A2gUri::from_str("http://x/y/tools/z").is_err());
    assert!(A2gUri::from_str("a2g://app/inst/bogus/id").is_err());
    assert!(A2gUri::from_str("a2g://app/inst/tools/").is_err());
    assert!(A2gUri::from_str("a2g://app//tools/id").is_err());
    assert!(A2gUri::from_str("a2g:///inst/tools/id").is_err());
}

#[test]
fn wildcard_matching_table() {
    let cases = vec![
        (
            "a2g://studio.j2v.editor/*/events/render.*",
            "a2g://studio.j2v.editor/win-1/events/render.failed",
            true,
        ),
        (
            "a2g://studio.j2v.editor/*/events/render.*",
            "a2g://studio.j2v.editor/win-1/events/timeline.seek",
            false,
        ),
        (
            "a2g://com.microsoft.vscode/*/events/diagnostics.error",
            "a2g://com.microsoft.vscode/win-main/events/diagnostics.error",
            true,
        ),
        (
            "a2g://*/*/events/window.focus_changed",
            "a2g://studio.j2v.editor/win-1/events/window.focus_changed",
            true,
        ),
        (
            "a2g://*/*/events/window.focus_changed",
            "a2g://other/win-2/events/other",
            false,
        ),
        (
            "a2g://*/*/events/**",
            "a2g://a/b/events/anything.at.all",
            true,
        ),
        (
            "a2g://*/*/states/*",
            "a2g://a/b/states/timeline.selection",
            true,
        ),
        (
            "a2g://*/*/states/*",
            "a2g://a/b/events/timeline.selection",
            false,
        ),
    ];
    for (pattern, uri_s, expected) in cases {
        let uri = A2gUri::from_str(uri_s).unwrap();
        assert_eq!(
            uri.matches_pattern(pattern),
            expected,
            "pattern {pattern} vs {uri_s}"
        );
    }
}
