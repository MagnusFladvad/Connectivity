# Nice to have

Ideas that are not built now, and what is already known about them.

## Accounts as folders in the file explorer

Each account in Drive could be a folder in Dolphin, where online files are opened, copied out and pasted in. It was built and tested with made-up files, and taken out again before it was published. The code is in commit [785a350](https://github.com/MagnusFladvad/Connectivity/tree/785a350), mostly in `apps/connectivity-drive/src/folders`.

What was learned:

- KDE lists only a few kinds of folders under "Remote" and keeps them out of previews. `sshfs` is one of them, so the folder called itself that. Otherwise, programs that make previews save copies on the computer.
- Every program you run can read the folder. So it was off until you switched it on, for one account at a time.
- Files could be added, but never replaced, changed or deleted there.
- It was tried in Dolphin 23.08 and, without adding files, 26.08. It had not passed its tests on the real Proton.

## Download rules in Drive, and folders on the computer

**Sketched, not approved, so nothing is built.** In the Drive sketch, a file or folder can have a rule: always keep it on this computer, keep it after use, or free it up after use. What is in a folder follows the folder's rule unless it has its own. A folder can also be mounted, so that other programs see it as a folder on the computer, and can add, move and delete files there. That is more than the folder above could do.
