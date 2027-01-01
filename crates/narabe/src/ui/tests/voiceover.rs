//! The texts that VoiceOver reads in each window.

use super::*;

/// Returns the names, the values, and the descriptions in the accessibility tree.
fn spoken(cx: &mut VisualTestContext) -> Vec<String> {
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let tree = cx.update(|window, cx| {
        window.render_frame(cx);
        window.debug_a11y_tree_json().unwrap()
    });
    let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
    let nodes = tree["nodes"].as_object().unwrap().values();
    nodes
        .flat_map(|node| ["label", "value", "description"].map(|part| &node["aria"][part]))
        .filter_map(|text| text.as_str().map(str::to_owned))
        .collect()
}

fn expect_spoken(texts: &[&str], cx: &mut VisualTestContext) {
    let spoken = spoken(cx);
    for text in texts {
        assert!(
            spoken.iter().any(|other| other == text),
            "VoiceOver does not read {text:?} in {spoken:#?}"
        );
    }
}

#[gpui_kit::test]
fn voiceover_reads_the_panel(cx: &mut TestAppContext) {
    let (_, _, cx) = open_panel(cx);
    expect_spoken(
        &[
            "598 mm",
            "Aoba 27U (left)",
            "Main display",
            "Text size",
            "Larger text",
            "More space",
            "2.9 mm",
            "At its real size on this display",
            "65%",
            "Desks",
            "Studio",
            "⌃⌥⌘1",
            "Makes texts on the other displays as large as on Aoba 27U (left)",
            "Replaces Reading with this arrangement",
        ],
        cx,
    );
    click("1920 × 1080", cx);
    expect_spoken(&[SMALL_SIZE], cx);

    // The recommended size and the current size then have the same width.
    click("1920 × 1080, Low resolution", cx);
    expect_spoken(&["1920 × 1080", "1920 × 1080, low resolution"], cx);
}

#[gpui_kit::test]
fn voiceover_reads_why_a_button_is_disabled(cx: &mut TestAppContext) {
    let (_, _, cx) = open_panel(cx);
    click("Match text sizes", cx);
    expect_spoken(
        &[
            "The other displays already have the closest size",
            confirmation::ANSWER_FIRST,
        ],
        cx,
    );
}

#[gpui_kit::test]
fn voiceover_reads_the_keys_that_work_now(cx: &mut TestAppContext) {
    let (_, _, cx) = open_panel(cx);
    let move_help = "Move it with ⌥ and the arrow keys. Add ⇧ for small steps.";
    let draft_help = "Press Return to apply the move, or Esc to cancel it.";
    cx.simulate_keystrokes("tab");
    expect_spoken(&[move_help], cx);
    cx.simulate_keystrokes("alt-down");
    expect_spoken(&[draft_help], cx);
    assert!(!spoken(cx).iter().any(|text| text == move_help));
}

#[gpui_kit::test]
fn voiceover_reads_the_question(cx: &mut TestAppContext) {
    let (_, _, _, cx) = open_question(cx);
    expect_spoken(
        &[
            "Remaining seconds: 15",
            "Keep this arrangement?",
            "Otherwise, the earlier arrangement returns.",
        ],
        cx,
    );
}

#[gpui_kit::test]
fn voiceover_reads_the_settings(cx: &mut TestAppContext) {
    let (fixture, _, cx) = open_preferences(Page::Shortcuts, cx);
    expect_spoken(
        &[
            "Click a shortcut, and press the new keys. Delete removes it. Esc cancels.",
            "Match text sizes",
            "Shortcut for Match text sizes: ⌃⌥⌘M",
            "Shortcut for Brighter: None",
            // The library draws the titles without a name.
            "Shortcuts",
            "Commands",
            "Desks",
        ],
        cx,
    );
    click("Shortcut for Brighter", cx);
    expect_spoken(&["Shortcut for Brighter: Press the keys"], cx);
    assert!(fixture.mac.press(KeyPress::Cancel));

    cx.update(|_, cx| settings::change(cx, |settings| settings.desks.clear()));
    click("Desks", cx);
    expect_spoken(&["No desks yet"], cx);
}
