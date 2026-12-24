//! WCAG 2.2: 1.4.3 (text, 4.5 to 1) and 1.4.11 (edges and states, 3 to 1), for
//! every pair of colours the style sheet uses together, in light and dark.

use std::collections::HashMap;

type Colours = HashMap<String, [f64; 3]>;

/// The colours in one `:root` block.
fn colours(block: &str) -> Colours {
    block
        .lines()
        .filter_map(|line| line.trim().strip_prefix("--"))
        .filter_map(|line| line.trim_end_matches(';').split_once(": #"))
        .map(|(name, hex)| {
            let part = |at: usize| {
                let value = u8::from_str_radix(&hex[at..at + 2], 16).expect("a hex colour");
                let share = f64::from(value) / 255.0;
                if share <= 0.04045 {
                    share / 12.92
                } else {
                    ((share + 0.055) / 1.055).powf(2.4)
                }
            };
            (name.to_owned(), [part(0), part(2), part(4)])
        })
        .collect()
}

fn contrast(one: [f64; 3], other: [f64; 3]) -> f64 {
    let light = |c: [f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] + 0.05;
    let (one, other) = (light(one), light(other));
    one.max(other) / one.min(other)
}

#[test]
fn every_pair_of_colours_has_enough_contrast() {
    let css = app_ui::theme::CSS;
    let blocks: Vec<&str> = css.split(":root {").skip(1).take(2).collect();
    assert_eq!(blocks.len(), 2, "light and dark");
    let text = [
        ("text", "page"),
        ("text", "side"),
        ("text", "chosen"),
        ("text", "note"),
        ("quiet", "page"),
        ("quiet", "side"),
        ("quiet", "chosen"),
        ("on-accent", "accent"),
        ("danger", "page"),
        ("danger", "side"),
    ];
    let marks = [
        ("edge", "page"),
        ("edge", "side"),
        ("accent", "page"),
        ("accent", "side"),
        ("accent", "chosen"),
        ("danger", "page"),
    ];
    for (theme, block) in ["light", "dark"].iter().zip(blocks) {
        let colours = colours(block.split('}').next().expect("a block"));
        for (pairs, least) in [(&text[..], 4.5), (&marks[..], 3.0)] {
            for (front, back) in pairs {
                let found = contrast(colours[*front], colours[*back]);
                assert!(
                    found >= least,
                    "{front} on {back} in {theme} is {found:.2}, needs {least}"
                );
            }
        }
    }
}
