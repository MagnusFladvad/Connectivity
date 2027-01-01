# Security

**A design to think through. Nothing here is built yet.** It covers one question: what can other programs on the same computer see and do, if one of them is malicious? How an account is protected at the service is in [account protection](apis/account-protection.md).

## The aim

At least as safe as a browser, and safer for those who want it. The user decides how much. Every protection can be turned off, and is on from the start.

A browser protects well against websites, but little against programs that the user runs: [Chrome's own security guide](https://chromium.googlesource.com/chromium/src/+/main/docs/security/faq.md) leaves attacks from the user's own computer outside what it can defend against.

## Today

Linux lets all programs of one user read each other's files. Tried on a test copy with a made-up account, a small unrelated script could:

- ask the Accounts service for the sign-in, and get it
- read the sign-in from the service's memory

From the code, a program could also read what Drive stores, read the key of an app's web page, run the apps' commands, and start an app's assistant connection (MCP).

## The protections

| | Protection | Stops | Doesn't stop |
| --- | --- | --- | --- |
| 1 | **Sign-ins and stored data locked with KWallet** ([more](#what-kwallet-does)) | Reading the files, also from a stolen disk, while the wallet is closed | A program that asks KWallet while the wallet is open |
| 2 | **Password to open an app** | A program opening the app unnoticed | Reading the screen once the app is open |
| 3 | **Password for terminal commands**, once per terminal window | Scripts that use the commands to fetch files or mail | Something that already controls that terminal |
| 4 | **Password for an assistant**, each time it starts or only the first time | Programs posing as the assistant. "Only the first time" is weaker: the approval is stored, and could be copied | An approved assistant misusing what it reads |
| 5 | **Lock again** when the screen locks or after a set time | Access while the user is away | Anything while it is unlocked |
| 6 | **Web page off** until turned on with the password | Programs starting it unnoticed | Stealing the browser's saved access while it is on |
| 7 | **Password to delete for good or share outside** | A tricked assistant or a script doing lasting damage | Reading |
| 8 | **Warning before a file leaves the app** | Exposing a file by accident | Programs reading the file afterwards |

3 and 6 are no longer needed once the commands and the web pages [are gone](architecture.md#how-an-app-is-used).

2 to 7 can only be trusted if Accounts answers nobody but the real apps ([below](#an-addition-to-kwallet)). Otherwise a program can go around the question and ask the service directly.

Turning a protection off must itself ask for the password. Otherwise malicious code would do that first.

## What KWallet does

KWallet is KDE's place for passwords. Accounts already keeps the sign-ins there. Drive's stored data and the web page keys are not in it: they would be encrypted with a key that is.

**It stops** anyone who has the disk but not the wallet's password, and other users of the computer.

**It doesn't stop** the user's own programs while the wallet is open. KDE's handbook says: "Once the wallet is opened, the contents can be read by any user process, so this may be a security issue" ([KWallet handbook](https://lxr.kde.org/source/utilities/kwalletmanager/doc/index.docbook)). On many systems the wallet opens by itself at login, if it has the same password as the user, and then it is open for as long as its settings say.

So KWallet alone gives about the level of a browser, but not protection against malicious programs.

A **wallet of our own**, with its own password, would stay closed until an app is used. While it is open, other programs can still read it.

### An addition to KWallet

The sign-ins stay in KWallet, but Accounts encrypts them first, with a key that only the installed apps can reach. Another program that asks KWallet then gets something it can't read. The same key check lets Accounts refuse anything but the real apps. It asks the user nothing.

- **How:** the installed programs get a Linux group of their own, which other programs of the user don't have.
- **Tried:** in a throwaway copy, the script above was refused by the service and could no longer read its memory. Not tried on a real KDE desktop.
- **Known gap:** code named in the user's GTK settings is still loaded into the app's window. It must be closed first.
- **Cost:** the apps don't start inside some sandboxes, and a program built from the source needs a sign-in of its own.

## What nothing here stops

- A program that takes pictures of the screen while an app is open. KDE [allows this by design](https://bugs.kde.org/show_bug.cgi?id=497273), through its own screenshot program.
- A fake password window that tricks the user.
- A program with administrator access.
- Copies that have already left the apps, such as downloads.

Signing out ends new access to an account, but doesn't take back what was already copied.

## To decide

1. **KWallet:** KWallet alone, a wallet of our own, or KWallet with the addition above? The addition is recommended: it is the only one of the three that keeps malicious programs out while the wallet is open.
2. **Which of 2 to 8** to build, and which are on from the start.
3. **Which password:** the computer's, or one only for these apps? The computer's is easier to remember. One of its own does less harm if a fake window catches it.
4. **How often:** each time an app opens, or once until the screen locks? Once is less work, but until then any program can open the apps.
5. **Assistants:** the password at each start, or only the first time?
