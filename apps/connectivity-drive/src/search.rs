//! Which names fit a search best, the same for every service.

/// How well a name fits the lower-case `words`: `None` if it lacks one, else
/// lower is better.
pub(crate) fn fits(name: &str, words: &[String]) -> Option<u8> {
    let name = name.to_lowercase();
    if words.is_empty() || !words.iter().all(|word| name.contains(word)) {
        return None;
    }
    let whole = words.join(" ");
    let without_ending = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(start, _)| start);
    Some(if name == whole || without_ending == whole {
        0
    } else if name.starts_with(&whole) {
        1
    } else if name.contains(&whole) {
        2
    } else {
        3
    })
}

#[cfg(test)]
mod tests {
    use super::fits;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_lowercase).collect()
    }

    #[test]
    fn the_best_names_come_first() {
        assert_eq!(fits("Budget.ods", &words("budget")), Some(0));
        assert_eq!(fits("Budget 2026.ods", &words("BUDGET")), Some(1));
        assert_eq!(fits("Old budget.ods", &words("budget")), Some(2));
        assert_eq!(fits("2026 budget.ods", &words("budget 2026")), Some(3));
        assert_eq!(fits("Blåbær.txt", &words("BLÅ")), Some(1));
        assert_eq!(fits("notes.txt", &words("budget")), None);
        assert_eq!(fits("notes.txt", &words("  ")), None);
    }
}
