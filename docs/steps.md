# Steps

How repeated work is done, the same way each time. Why, and what always holds, is in the [rules](rules.md) and [development practices](development.md). Where code belongs is in [How it is built](architecture.md#the-same-in-every-app).

## Who does what

Work is divided by kind, not by app, and each kind has one owner:

| Kind | What |
| --- | --- |
| Shared code | The crates for every app, and this structure |
| Sketch | The clickable sketches and the shared design |
| Build | The apps' own code |
| Test | Live runs and their results |

Only the owner changes the shared crates. Whoever needs something there asks for it.

## Before any work

1. Read [How it is built](architecture.md), the app's own page in `docs/`, and its newest [test results](test-results.md).
2. Say in one sentence what is asked. Leave out what isn't.
3. Ask of each part: **would another app need this?** Then it goes in a shared crate. **Would another service do it differently?** Then it goes in that service's crate.
4. Search the shared crates for it. If it exists, use it. If an app has it, move it first ([below](#move-copied-code)).

## Write code

1. Name the assumption that would hurt most if it were wrong, and test that first, against the real service if it is about one.
2. For a change the user sees, have the [sketch](#change-a-sketch) approved.
3. Write shared parts first, then the app's own.
4. Make it reachable in the window and as an MCP tool, both through one function.
5. Add its offline tests in the same change ([Test](#test)).
6. Look at the real window: wide, narrow, and wide again, light and dark.
7. Update the app's page in `docs/`.

## Move copied code

1. Compare the copies. Where they differ, find out which one is right. A difference is often a fault that only one app had corrected.
2. Move the best one to the shared crate, with its tests.
3. Use it in one app first, and delete that app's copy. Once it is proven there, do the same in every other app that has one.
4. Run the tests of all those apps. What the user sees stays the same, unless a fault is corrected: say so.

## Correct a fault

1. Write a test that fails because of it. If that can't be done, say why.
2. Look for the same fault in the other apps and services.
3. Correct it where it belongs, which may be a shared crate.
4. Write in the [test results](test-results.md) what was wrong, if a live run found it.

## Test

1. While working, run only the tests of what changed: `cargo test -p <crate>`.
2. Before it is merged, run all three commands in [Without an account](testing.md#without-an-account) once.
3. If some fail, correct them and run only those again.
4. If a service is involved, do a [live run](#live-run) before merging.

## Live run

1. Read the [test results](test-results.md). Choose only what failed, what changed since, and what never ran.
2. Make sure nobody else is running one: the apps share accounts and limits.
3. Note the commit, the tests, the account and the time limit.
4. Run them as in [Against the real Proton](testing.md#against-the-real-proton).
5. At the first sign of a [block or limit](apis/account-protection.md), stop everything. Don't try again that day.
6. Check that nothing of the tests is left in the account or on the computer.
7. Write the result down, also if it failed or could not run.

## Change a sketch

1. Start from the shared design. What every app has is drawn once and used by all sketches.
2. Draw it for any service, with made-up accounts at several.
3. Make it clickable, in light and dark, from phone width to wide.
4. Show it, and build only after a yes.
5. A change to the shared design goes into every sketch, and then into `app-ui`, not into one app.

## Add a service

1. Test what our own code may do there, and write it in [API notes](apis/README.md).
2. Write its limits and warning signs in [account protection](apis/account-protection.md).
3. Add it to `Service`. The compiler then shows every place that needs an answer.
4. Add [its crates](architecture.md#only-in-a-service), and implement the trait of each app it is for.
5. Change no app's pages for it. If that seems needed, the app was made for one service: correct that first.

## Add an app

1. Write what its things and places are, and what they have in common with an app that exists.
2. Sketch it.
3. Write its trait, then one service for it, then its actions, then its pages.
4. Take everything else from the shared crates. If something is missing there, add it there.
5. Add it to `App`, the [list of apps](apps.md) and the [recipe](packaging.md#the-packages).

## Finish

1. The checks pass, the live run is written down, and docs and sketches say what is true now.
2. Look through the change once more for anything copied or not asked for.
3. Merge it. The branch is deleted, and what changed is [published](packaging.md#the-repository) by itself.
