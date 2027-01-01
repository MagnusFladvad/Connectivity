# API notes

One file per service: [Proton](proton.md), [Microsoft](microsoft.md), [iCloud](icloud.md), [Gmail](gmail.md), [Google Calendar and Drive](google.md). How other projects call the same services, and what looks odd, is in [Comparison](comparison.md). When our apps stop calling a service, and the warning signs for each one, is in [Account protection](account-protection.md). How many calls are allowed, and the limits we set ourselves, is in [Rate limits](rate-limits.md).

Every statement carries one of these marks, so observed behaviour is never mixed up with what we only read:

| Mark | Meaning |
| --- | --- |
| Observed | Seen in the network traffic of the service's own web app |
| Tested | Our own code made the call against the real service |
| Read | Taken from the vendor's source code or documentation, not yet tested by us |

"Observed" means the request was seen to succeed. It does not mean that our own code has made the same call. That takes a test in this repository.

## How traffic is recorded

1. Open the web app in Chrome. On real accounts we only browse. Creating, changing, sending and deleting is done on a Proton test account only, with items made for the test.
2. Record the method, host, path, query parameter names, status and header names.
3. Record JSON bodies as shapes only: key names and value types.
4. Replace every identifier in a path with `{id}`. Never record header values that identify a session or account, nor query values or body values.

Limits: requests made while a page first loads are recorded without their method, headers and body. Headers that the browser adds by itself, and the order of headers on the wire, are not visible with this method. Opening an app for the first time can change the account by itself, for example by creating a default calendar.
