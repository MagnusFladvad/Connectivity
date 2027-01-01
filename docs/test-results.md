# Live test results

What the [tests against the real Proton](testing.md#against-the-real-proton) gave, newest first, failures too. They run by hand on the test account, and the result counts only for the commit beside it. What cannot be tested is in [testing](testing.md#what-is-not-tested).

Look here before a run. Run again only what failed, what has changed since (its own code, or a library it uses), and what has never run. Add the result here after each run.

Proton showed no sign of a block or a limit in any of these runs.

## 2027-01-01

| Commit | What | Result |
| --- | --- | --- |
| `d8d85cd` | Connectivity without default accounts: reads the stored sign-in, `connectivity` live | 7 of 7. One left out [1] |
| `d8d85cd` | `connectivity-drive` live | 12 of 12, in 365 s |
| `417973f` | Calendar: reads the stored sign-in (zbus 5.19.3), `live_pages`, `live_window`, `live_terminal`, `live_assistant` | 16 of 16 |
| `417973f` | Both `live_people`, with about 12 emails to two addresses | 3 of 3. That the emails arrived was not checked |
| `c5191fe` | Calendar: `live_terminal`, `live_assistant`, and `a_repeat_changed_alone_goes_with_all_others` | 9 of 9 |
| `c5191fe` | Calendar: two tests of `live_pages` | **Both failed:** the event was deleted, but the test looked while the question was still open. A fault in the test, fixed in `417973f` |
| `7bfa1c7` | `proton-calendar` live | 15 of 15. Still counts at `417973f`: only its tests have changed |
| `7bfa1c7` | Calendar: `live`, `live_assistant`, `live_terminal`, `live_window` | 11 of 11. One was cut off by an empty battery, and passed when it ran again |
| `7bfa1c7` | Calendar: `live_pages` | **5 of 7.** The color field was empty until Proton had answered: a fault in the app, fixed in `c5191fe`. The other was most likely the fault in the test above: it passed after that fix |
| `0fd67f5` | New versions of the libraries (oo7 0.7, zbus 6): the sign-in stored by the version before is read, renewed, and read again after a restart; Mail, Calendar and Drive get sessions; `connectivity` live | All passed, 7 of 7 live. One left out [1] |
| `0fd67f5` | The notice on the desktop | Sent correctly to a stand-in for the desktop. Not seen in KDE itself |

[1] `a_sign_in_waits_for_approval_and_can_be_given_up`, because it begins a sign-in.

## 2026-12-26 and 27

| Commit | What | Result |
| --- | --- | --- |
| `79fc6ac` | Drive: `live_pages` | **9 passed, 2 failed**, and the rest was cut off. A preview was too wide at 320 pixels, and a message about a name did not show. Both changed since |
| `79fc6ac` | Drive: the account as a folder | **Crashed** on a read past the end of a file. The folder has since been taken out of Drive |
| `b5514cd` | Drive: `live_terminal`, `live_assistant` | 12 of 12 |
| `f58b207` | `connectivity-drive` live | **12 of 13.** A slow upload was cut off after a minute. Fixed in `9b65622` |
| `9346c73`, `80c71b6` | Calendar: everything but `live_people` and the app's `live_delete` | All passed |
| `c43354a` | `proton-calendar` `live_delete`, right after a sign-in | Passed |
| `c2d0985` | Mail (on hold) | **2 passed, 4 failed.** To be looked at when the work on Mail goes on |
| `eb1365a` | Signing in with the password in Connectivity's window, by a person | Worked |
| `eb1365a` | `connectivity` live | 8 of 8 |

## Not run yet

- **The versions published on 2027-01-01** (`6bb4b7f`): reading the stored sign-in, a new sign-in with the password, Connectivity and Drive.
- **Drive** at `d8d85cd`: pages, web, window, terminal and assistant.
- **Drive** with the new versions of the libraries (`0fd67f5`).
- **Calendar:** its own `live_delete`, which needs a sign-in with the password just before, and `an_invitation_is_answered`.
- **Proving the password again** to delete a calendar later (`the_password_again_unlocks_for_a_while`).
