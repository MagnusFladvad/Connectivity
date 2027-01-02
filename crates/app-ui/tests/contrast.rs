//! WCAG 2.2: 1.4.3 (text, 4.5 to 1) and 1.4.11 (edges and states, 3 to 1), for
//! every pair of colours the style sheet uses together, in light and dark.

use std::collections::HashMap;

type Colours = HashMap<String, [f64; 3]>;

/// The colours of the light or the dark look.
fn colours(block: &str, dark: bool) -> Colours {
    block
        .lines()
        .filter_map(|line| line.trim().strip_prefix("--"))
        .filter_map(|line| line.split_once(": light-dark("))
        .map(|(name, both)| {
            let (light, other) = both.trim_end_matches(");").split_once(", ").expect("two");
            (name, if dark { other } else { light })
        })
        .filter_map(|(name, colour)| Some((name, colour.strip_prefix('#')?)))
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
    let block = css.split(":root {").nth(1).expect("the colours");
    let block = block.split('}').next().expect("a block");
    let text = [
        ("text", "page"),
        ("text", "card"),
        ("text", "hover"),
        ("text", "tint"),
        ("quiet", "page"),
        ("quiet", "card"),
        ("quiet", "hover"),
        ("quiet", "tint"),
        ("on-accent", "accent"),
        ("page", "text"),
        ("danger", "page"),
        ("danger", "hover"),
        ("danger", "tint"),
    ];
    let marks = [
        ("edge", "page"),
        ("edge", "hover"),
        ("accent", "page"),
        ("accent", "hover"),
        ("accent", "tint"),
        ("danger", "page"),
    ];
    for (theme, dark) in [("light", false), ("dark", true)] {
        let colours = colours(block, dark);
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
