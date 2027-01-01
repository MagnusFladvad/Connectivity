# Development practices

Repeated work, such as writing code and testing, has [fixed steps](steps.md).

- Build only what is asked for.
- Write what more than one app needs only once, in a [shared crate](architecture.md#the-same-in-every-app).
- Test each assumption before building on it.
- Sketch GUI changes first, in light and dark, and show the sketches early.
- Ask few questions, in plain words, and clear them once they are answered.
- Test everything against the real services and document it. API docs come from those tests.
- Write each result in [live test results](test-results.md), failures too, and look there first, so that nothing is done twice.
- On real accounts, back up first, and change only items the tests created.
- Give every test run, build and wait a time limit, about twice what it took before. One that reaches it has failed: report it at once, clean up, and go on with the next.
- Clean up after tests: remove everything they created, also when they fail.
- Keep passwords, tokens and personal data out of the repository.
- Follow the [Google Rust style guide](https://google.github.io/styleguide/rustguide.html).
- Keep code, docs and sketches up to date.
- Delete a branch once it is merged.
