# Development practices

Every change goes through [the same cycle](steps.md#the-cycle): sketch, test the API, build, test, then publish and record the results. Steps that don't apply are skipped. The fixed steps for repeated work are on the same page.

- Be as lazy as you can: do as little as the task allows. Build only what is asked for, share only what an app needs now, and never write, test or research again what exists.
- Make every app and every sketch for any service. Only a service's own code may name it, and sketches use made-up services.
- Write and draw what more than one app needs only once: shared code in a [shared crate](architecture.md#the-same-in-every-app), and one shared design.
- Give an app a window and an MCP server, and nothing else.
- Do independent work [in parallel](steps.md#in-parallel). Live tests run at the same time on different accounts, with one run per account.
- Test each assumption before building on it.
- Sketch GUI changes first, clickable, in light and dark. Show the sketches early, and build only after a yes.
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
