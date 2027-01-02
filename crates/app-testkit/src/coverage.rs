//! Fails when something new has no test. It only looks for the name of each
//! tool, operation and control in the tests; what the tests do with it is for
//! people to judge.
//!
//! An app's `tests/coverage.rs` hands these its sources with `include_str!`,
//! and asserts that nothing is left over.

/// What no test uses, and why.
pub type Excused<'a> = &'a [(&'a str, &'a str)];

/// The names of a server's tools.
///
/// # Panics
///
/// If the server doesn't list them.
pub async fn tools(server: &dyn app_mcp::Tools) -> Vec<String> {
    let ask = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let answer = app_mcp::answer(server, ask).await.expect("answers");
    let tools = answer["result"]["tools"].as_array().expect("a list").iter();
    tools
        .map(|tool| tool["name"].as_str().expect("a name").to_owned())
        .collect()
}

/// The names of the functions of `pub trait {name}` in this source, and of
/// what follows it there.
///
/// # Panics
///
/// If the trait isn't there.
#[must_use]
pub fn operations(source: &str, name: &str) -> Vec<String> {
    let (_, rest) = source
        .split_once(&format!("pub trait {name}"))
        .expect("the trait");
    let functions = rest.split("fn ").skip(1);
    functions
        .filter_map(|rest| Some(rest.split_once(['(', '<'])?.0.to_owned()))
        .collect()
}

/// The names of the controls in these pages: one for each `label:`, or two for
/// `if … { "…" } else { "…" }`.
#[must_use]
pub fn controls(pages: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for label in pages.split("label: ").skip(1) {
        let line = label.lines().next().unwrap_or_default();
        if let Some(rest) = line.strip_prefix('"') {
            names.extend(rest.split('"').next().map(ToOwned::to_owned));
        } else if line.starts_with("if ") {
            names.extend(line.split('"').skip(1).step_by(2).map(ToOwned::to_owned));
        }
    }
    names.sort();
    names.dedup();
    names
}

/// The tools no test names.
#[must_use]
pub fn untested_tools(names: Vec<String>, tests: &str, excused: Excused) -> Vec<String> {
    left(names, excused, |name| in_quotes(tests, name))
}

/// The operations no test calls, by itself or through the tool of the same
/// name.
#[must_use]
pub fn untested_operations(names: Vec<String>, tests: &str, excused: Excused) -> Vec<String> {
    left(names, excused, |name| {
        tests.contains(&format!(".{name}(")) || in_quotes(tests, name)
    })
}

/// The controls no test uses.
#[must_use]
pub fn untested_controls(names: Vec<String>, tests: &str, excused: Excused) -> Vec<String> {
    left(names, excused, |name| match name.split_once('{') {
        // Some have what they are for after it, as "Edit {calendar}".
        None => {
            let with = |word: &str| tests.contains(&format!("\"{name} {word}{{"));
            in_quotes(tests, name) || ["", "in ", "into "].into_iter().any(with)
        }
        // Starting with something of the user's: what is after it.
        Some(("", after)) => after
            .split_once('}')
            .is_some_and(|(_, end)| tests.contains(end)),
        // Else the words before it.
        Some((before, _)) => tests.contains(&format!("\"{before}")),
    })
}

fn in_quotes(tests: &str, name: &str) -> bool {
    tests.contains(&format!("\"{name}\""))
}

fn left(names: Vec<String>, excused: Excused, used: impl Fn(&str) -> bool) -> Vec<String> {
    let excused = |name: &str| excused.iter().any(|(one, _)| *one == name);
    let names = names.into_iter();
    names.filter(|name| !used(name) && !excused(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_has_no_test() {
        let source = "pub trait Service {\n async fn list(&self);\n fn send<T>(&self); }";
        let names = operations(source, "Service");
        assert_eq!(names, ["list", "send"]);
        assert_eq!(untested_operations(names, "x.list()", &[]), ["send"]);

        let pages = concat!(
            "label: \"Save\",\nlabel: \"Edit {name}\",\n",
            "label: if new { \"Add\" } else { \"Keep\" },\n",
        );
        let names = controls(pages);
        assert_eq!(names, ["Add", "Edit {name}", "Keep", "Save"]);
        let tests = r#"click("Add"); click("Edit Work")"#;
        assert_eq!(
            untested_controls(names, tests, &[("Keep", "why")]),
            ["Save"]
        );
    }
}
