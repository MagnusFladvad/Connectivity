# Live test results

What the [tests against the real Proton](testing.md#against-the-real-proton) gave, newest first, failures too. They run by hand on the test account, and the result counts only for the commit beside it. What cannot be tested is in [testing](testing.md#what-is-not-tested).

Look here before a run. Run again only what failed, what has changed since (its own code, or a library it uses), and what has never run. Add the result here after each run.

Proton showed no sign of a block or a limit in any of these runs.

## 2027-01-02

| Commit | What | Result |
| --- | --- | --- |
| `0643a1f` | Drive on the first test account: `live`, `live_mount` (a folder always kept and mounted: reading, adding and deleting there, and a file added elsewhere), `live_assistant` | All passed: 14 of 14, 1 of 1, 6 of 6. Nothing stayed mounted. `live_window` was not run: the computer has no `sway` |
| `0643a1f` | Drive's window on a hidden KWin screen, wide, 420 px and wide again, dark only | Usable; the rule column moves under the name when narrow. **Looks:** at 420 px a column's switch in Settings drops to its own line. No rule or mount was added by hand, and light mode was not looked at |
| `45a3e0e` | Connectivity: `live`, on the first test account, after adding iCloud | 6 of 6, all passed |
| `f880681` | iCloud, the user's own account, look only: `icloud-auth`'s `live`, which reads the browser's login and makes two calls | Passed. 1 login read, signed in, 33 services, address, name and both storage numbers there. Apple set 12 cookies anew; they were not written back. Not checked afterwards: that the browser is still signed in. Not tried: the import in the real window |
| `ee2ab65` | Connectivity: `live`, on the first test account, with the sign-in it already had | 6 of 6 run, all passed. `a_sign_in_waits_for_approval_and_can_be_given_up` not run: the sign-in code did not change |
| `ee2ab65` | Connectivity's real window with the test account, on a hidden screen: Home, an account and Settings; wide, 420 pixels and wide again; light and dark | Nothing off screen, the side drags and fits again. Looks: a full stop missing in Settings (corrected), the switches on an account's page look unaligned (shared part) |
| `ee2ab65` | Connectivity on the shared window, no real service: its offline tests, and the real window on a screen that nobody sees, wide, 420 pixels and wide again | All pass. The window folds as it should; seen only without an account, and only light. Not run on the real Proton since the move. 21 controls have no offline test, listed in `apps/connectivity/tests/coverage.rs` |
| `2e6b1e8` | Calendar's window on a Wayland screen that nobody sees: New event and Settings at 1280, 420 and 320 pixels, through the accessibility interface | No sideways scrolling, and the choices open. Settings values changed during the check, probably because the script closed each choice by hiding it. **Not checked with a mouse or keyboard.** The values were put back |
| `d615420` | Calendar: `the_window_saves_a_calendar`, `the_views_show_what_is_there`, and the window on a hidden screen | Both passed. New event scrolled sideways (fixed in `2e6b1e8`). With three events at the same time, their titles are too narrow to read |
| `845d191` to `c1fd628` | Calendar in the new design, on the second test account: `live`, `live_assistant`, `live_pages`, `live_holidays`, `live_window` | All passed, after `the_window_saves_a_calendar` was corrected (it pressed Export once, under the notice of the first). Not run: `live_people` (sends emails), `live_delete` (needs the password). Found in the real window and fixed: sideways scrolling, a close button on its own line, half a line in Week |

## 2027-01-01

| Commit | What | Result |
| --- | --- | --- |
| `df658ce` | Drive: `a_link_is_made`, after the correction | 1 of 1, in 39 s |
| `df658ce` | iCloud with the login in Brave, after Brave had been signed in again with "Keep me signed in": `web-login-probe icloud`, at the start and more than 4 hours later, after the computer had restarted | Session, calendar and Drive's top folder answer `200` both times. The calendar's answer was empty and the folder has no file, so events and downloads were not reached |
| `39aea87` | OneDrive with the login in Brave, right after a sign-in there | **Refused:** the start page let us in, then `403` on the drive. The same call answered `200` from OneDrive's own page. The program did not yet print the error's code |
| `df658ce` | OneDrive again, after the computer had restarted | **Could not run:** Brave no longer had the login |
| `39aea87` | `proton-drive` `live_offline`: the change feed of a file, one block alone, many small files ([what Proton answered](apis/proton.md#the-change-feed)) | 4 of 4, in 2 min 31 s. The feed in several parts was not seen: 80 changes came at once |
| `4c39a7f` | Drive: `live_window`, and `a_computer_is_listed_renamed_and_removed` of `proton-drive` | 1 of 1, 1 of 1. The corrected cleanup works |
| `4c39a7f` | Drive: `live_pages` | **13 of 14.** `a_link_is_made` failed twice: a fault in the test. Since `63aace1`, `gone` waits until no question is open, and this test used it inside one. Corrected in `df658ce` |
| `4c39a7f` | Drive's window on a screen that nobody sees, at 1200, 420 and 1200 pixels | The side menu reaches the bottom, every page scrolls to its end, and nothing runs out of its card. **Two faults:** the search field's hint is cut off when the side is 320 to 340 pixels wide, and the side gets 9 pixels wider when an account is selected |
| `ed67a42` | iCloud, OneDrive and Google with the login in Brave: `tests/web-login-probe` | **Google: let in.** Calendar's and Drive's pages, and all calendars as a zip file ([Google](apis/google.md)). Drive's list is refused without the page's own key. **iCloud and OneDrive could not run:** Brave was signed out of both |
| `4c39a7f` | Connectivity: `a_sign_in_waits_for_approval_and_can_be_given_up`, on the second test account | 1 of 1, in 12 s |
| `4c39a7f` | Connectivity's window on a screen that nobody sees, at 1200, 420 and 1200 pixels, light and dark | The side menu reaches the bottom and its width can be dragged, every page scrolls to its end, and nothing runs out of its card. **Two faults:** the search field's hint is cut off at 420 pixels, and the side gets 20 pixels wider when an account is selected, because its name turns bold. Not tried: a real mouse |
| `a8ba523` | Calendar: an alert in the real window, on the second test account, on a screen that nobody sees | Passed. The notice came once, 5 s after it was due, with the event's name and time. An event without an alert gave none. It went to a stand-in for the desktop, so how KDE shows it was not seen |
| `63aace1` | Calendar: the published package (r28) as installed on a person's computer, without opening it | No files missing. The entry for the app menu is valid, and its program and icon are there |
| `c31225e` | Drive's window after the correction, wide, 420 pixels and wide again | The side menu reaches the bottom on All files and Settings |
| `a8ba523` | The windows of Connectivity, Drive and Calendar, made narrow and wide again, on a screen that nobody sees | Text stays in its card, and Settings is at the far right. **A fault:** Drive's side menu ended halfway down a wide window, also before this change. The box around the app had no height. Corrected, and every page test now checks it |
| `a8ba523` | Connectivity: `the_page_pauses_checks_and_resumes`; Calendar: `the_window_saves_a_calendar` | Passed, on the second test account |
| `a8ba523` | Drive: `the_window_opens_files_and_their_versions` | **Could not run.** Drive was never opened on the second test account, and Proton answers "Volume not found" (2501). This commit changes only Drive's looks |
| `b4ad7ef` | Connectivity: `live`, on the second test account | **6 of 7.** `the_page_pauses_checks_and_resumes`: the test looked for the account under its old name at the side. Corrected after it. `a_sign_in_waits_for_approval_and_can_be_given_up` did not run |
| `b4ad7ef` | Connectivity's window with Settings, on a screen that nobody sees | The look changes at once, and in an open Drive window when it is used next. Settings is at the far right at every width. **A fault:** after the window got narrower, text ran out of its card. WebKit keeps the old heights of a grid in a grid, so cards are no grids any more. Not tried: the order of accounts, which takes two |
| `b4ad7ef` | Connectivity: the apps added to the Claude app and removed again, in a copy of the file that Claude app 20.12914.0 had written | Worked. Everything else in the file stayed the same, and after removing it was the same byte for byte. Started as written there, `connectivity` lists 6 tools and `connectivity-drive` 34. Not tried: the Claude app itself reading it |
| `0c86b99` | Drive with an account that never opened Proton Drive, in the real window at 1200 and 420 pixels | All files says "Not set up yet". The account's page, Settings, Recent, Shared and Trash say that it has no drive yet. Recent and Shared add "Nothing here.", and Trash "The trash is empty." Not yet tried: whether opening Proton's page makes the drive. The side stops partway down a wide window there, which `c31225e` is meant to correct |
| `63aace1` | `proton-drive`: `live`, `live_calls`, `live_clock`, `live_refusals` | **22 of 23.** `a_computer_is_listed_renamed_and_removed` failed while cleaning up: Proton answered 2501 (422, "Device not found") for the computer that the test had already removed. Most likely a fault in the test, in `proton-testkit/src/made.rs`. It passed when it ran again. Reading a computer's folder was not reached: the account has no computer |
| `9579117` | Calendar: a calendar of one's own deleted in the window, with the password typed by a person | Worked. Only that calendar was gone, and the session had no `locked` afterwards. Not yet done for a followed calendar |
| `9579117` | Calendar: `deleting_a_calendar_asks_for_the_password`, after `locked` was given back | 1 of 1. Without that, `locked` had lasted at least 20 minutes after the sign-in |
| `a5874e3` | Drive, again what the two corrections touch: two of `live_pages`, three of `live`, and `files_of_every_size_come_back_the_same` of `proton-drive` | 6 of 6. A 60 MB upload was held at 40 percent, and went on evenly from there |
| `59eb960` | Drive with moving files: `live`, `live_window`, `live_web`, `live_terminal`, `live_assistant` | 14 of 14, 1 of 1, 1 of 1, 6 of 6, 6 of 6 |
| `59eb960` | Drive: `live_pages` | **12 of 14.** `a_transfer_is_paused_on_the_page`: a fault in the app. A file counted as sent once it was read, so 60 MB said 99 percent after 2 s and stood still for 3 minutes, and "Pause" held nothing back. `several_files_are_used_together`: the test expected a message where Drive now asks about the taken name. Both corrected in `a5874e3` |
| `9579117` | Calendar on a second, new test account: `live_assistant`, `live_terminal`, `live_pages`, `live_window` | **16 of 17.** `deleting_a_calendar_asks_for_the_password` must wait until the sign-in is older: 8 and 11 minutes after it, Proton still allowed deleting without the password |
| `9579117` | Calendar with an account that has no calendar yet | Lists nothing, without a word about it. Making the first calendar and choosing it as the default work |
| `ab52a82` | Drive with an account that never opened Drive | **Shows nothing.** The trash says "It is not there any more", and My files can't be listed |
| `1d36c0a` | Calendar: `followed_calendars_come_and_go_in_the_page`, about 29 minutes after the sign-in | **Failed at the removal.** The page followed the link, under the name it was given. Then Proton wanted the password again: the session no longer had `locked`. So followed calendars need it, and public holidays don't |
| `964b7dc` | Calendar: `live_follow`, and `live_holidays` | 4 of 4. A followed calendar keeps the name it is given. Following took 6 s |
| `964b7dc` | Calendar: `live_delete followed_calendars` | **2 of 3.** The page's test pressed "Subscribe" before it could be pressed, so nothing was sent. Most likely a fault in the test |
| `de76974` | A third sign-in with the password that day, in the window | Worked. Followed calendars could still be deleted about 3 minutes after it, and public holidays removed about 4 minutes after it |
| `de76974` | A second sign-in with the password that day, in the window | **Refused.** Proton first asked whether a person was there, and took the answer. Then it answered 8002, which it gives for a wrong address or password. The window said so, nothing was saved or tried again, and the sign-in from before still worked |
| `98e72b1` | Drive: `the_trash_gives_back_and_deletes`. Only the smallest width of buttons differs from `bcb184e` | 1 of 1. The older items in the trash were unchanged |
| `bcb184e` | Drive: `search_finds_and_keeps_up`, `live_window` | 2 of 2 |
| `bcb184e` | Drive: `live_pages` | **13 of 14.** `the_trash_gives_back_and_deletes` now finds its file, but items with very short names have buttons narrower than the 24 pixels that WCAG 2.5.8 asks for: a fault in the page. Restoring and deleting for good were not reached. Every name was read in 66 s |
| `bcb184e` | Apps from before the update with its accounts service: Calendar `de67b1d` and the published Drive `6bb4b7f` | Both start and read the account |
| `294e2f0` | Calendar: `live_follow` | **Failed** before it followed anything: the test account already had the 3 calendars that Proton allows (422, 2011) |
| `aa10a90` | Calendar with the new versions of the libraries: `proton-calendar` live; `live_pages`, `live_terminal`, `live_assistant`, `live_window` | 16 of 16; 16 of 16 |
| `de76974` | A new sign-in with the password, in the window of the version published that day; afterwards mails, calendars and Drive files are read with it | Worked on the first try, without a block or a limit |
| `aa10a90` | Calendar: `live_delete`, right after that sign-in | **0 of 3.** Calendars of one's own were made and deleted, also about 100 s after the sign-in. A calendar followed from a link did not keep the name it was given. Public holidays were not reached |
| `6bb4b7f` | The versions published that day, built from the source: reads the stored sign-in, also after a renewal and a restart; `connectivity` live; `connectivity-drive` live | 7 of 7, one left out [1]; 12 of 12 |
| `0fd67f5` | Drive with the new versions of the libraries: `connectivity-drive` live | 12 of 12 |
| `de67b1d` | Calendar: `an_invitation_is_answered`. The app is the same as at `417973f` | 1 of 1. The three answers were sent, and Google Calendar shows the last one |
| `417973f` | Calendar: `an_invitation_is_answered` | **Failed**, and sent nothing. Most likely the test clicked "Invitations" before the button was there . Corrected in `de67b1d` |
| `d8d85cd` | Drive: `live_web`, `live_terminal`, `live_assistant` | 13 of 13 |
| `d8d85cd` | Drive: `live_pages` | **10 of 14.** See below |
| `d8d85cd` | Drive: `live_window` | **0 of 1.** See below |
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

The five that failed in Drive at `d8d85cd`, and why. All are corrected in `d861d97`. At `bcb184e` four of them pass, and the fifth at `98e72b1`:

- `a_computer_is_renamed_and_removed_on_the_page`: a fault in the test. Nothing has synced a computer that the test made, so "Not known when it synced" is right.
- `a_link_is_made`: a fault in the app. A notice lay over the button "Stop sharing" for five seconds.
- `the_trash_gives_back_and_deletes`: a fault in the app. The trash was sorted by name, not with the latest deleted first.
- `views_of_all_accounts_have_the_file`: "Recent" reads every name the first time, which takes more than a minute on the test account, and it began again each time. Now it says how far it is, and goes on in the background.
- `the_window_opens_files_and_their_versions`: a fault in the app. Two versions of the same minute had buttons with the same name.

Found on the same day: with the service of `d861d97`, the apps from before it did not start ("missing field `default_for`"). The service now sends that field empty.

[1] `a_sign_in_waits_for_approval_and_can_be_given_up`, because it begins a sign-in.

### Drive's window beside file managers

Drive's real window with made-up files, on 2027-01-01. A script moved the pointer and pressed the keys. Nothing was sent to Proton.

| File manager | Dragged out | With Ctrl | Cut and pasted out | Dragged in |
| --- | --- | --- | --- | --- |
| Dolphin 23.08, X11 | Moved | Copied | Moved | Moved, with Ctrl copied |
| Dolphin 23.08, Wayland (KWin) | Moved | Copied if Ctrl was held before the pointer left Drive, else moved | Moved | Moved, with Ctrl copied |
| Dolphin 25.12 of Plasma 6, Wayland (KWin 6.6), at `63aace1` | Moved | Copied if Ctrl was held before the pointer left Drive, else moved | Moved | Moved, with Ctrl copied |
| Thunar, X11 | Moved | Copied | Moved | Not tried |
| GNOME Files, X11 | **Copied:** it always does that from another disk | Copied | Moved | Not tried |

With Dolphin 25.12 the folders and several files at once went too. One thing stood out: when a made-up file had fewer bytes than its size said, a paste in Dolphin stood still for at least 11 seconds, without an error. It has not been seen with a file whose size is right.

On Wayland, no program is told of the keyboard while the pointer is over another program's window, and Dolphin doesn't tell which it was. So Drive says at the pointer when to hold Ctrl.

## 2026-12-26 and 27

| Commit | What | Result |
| --- | --- | --- |
| `79fc6ac` | Drive: `live_pages` | **9 passed, 2 failed**, and the rest was cut off. A preview was too wide at 320 pixels; Drive has no previews any more. "The name can't be empty" did not show, most likely because the question took the focus back from its field. Fixed in `785a350` |
| `79fc6ac` | Drive: the account as a folder | **Crashed** on a read past the end of a file. The folder has since been taken out of Drive |
| `b5514cd` | Drive: `live_terminal`, `live_assistant` | 12 of 12 |
| `f58b207` | `connectivity-drive` live | **12 of 13.** `an_account_is_a_folder_that_other_programs_read` failed: a slow upload was cut off after a minute. Fixed in `9b65622`. The test went with the folder |
| `9346c73`, `80c71b6` | Calendar: everything but `live_people` and the app's `live_delete` | All passed |
| `c43354a` | `proton-calendar` `live_delete`, right after a sign-in | Passed |
| `c2d0985` | Mail (on hold) | **2 passed, 4 failed.** To be looked at when the work on Mail goes on |
| `eb1365a` | Signing in with the password in Connectivity's window, by a person | Worked |
| `eb1365a` | `connectivity` live | 8 of 8 |

## 2026-12-25 and 26, before Drive's first release

| Commit | What | Result |
| --- | --- | --- |
| `9d724ff` | Drive: most live tests | Passed in the end. No counts were kept |
| `dc6cc59` | Drive: a paused upload, `live_invites` | Passed |
| `1dafc88` | `proton-drive` `receive`: accepting an invitation, with a second account that only received | Passed |

- **Found and fixed on the way:** keys refused when the computer's clock is ahead, invitations that could not be listed, a page that stopped when a large file was chosen, and wrong orders in recent files and the trash.
- **Never explained:** one public link was refused once, and passed on the next runs.

## Not run yet

- **Calendar:** removing a followed calendar in the page. It works in the terminal and for an assistant, and for one's own calendars in the page.
- **Drive:** `a_declined_invitation_still_looks_open_to_the_sender`. It sends an email. It, `live_invites` and `receive` need somebody who agreed to get the emails.
- `the_password_again_unlocks_for_a_while`. A person has done the same in Calendar's window.
