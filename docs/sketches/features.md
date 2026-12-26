# Feature checklist

Features of the Proton, iCloud, Google and Microsoft web apps, and the [sketch](README.md) that shows each one. An empty cell means that the feature was not found for that service. ☑ means that the feature's text was found in both the light and the dark sketch.

Sources:

- Proton and iCloud, read on 2026-12-23: the web apps themselves, looked at without changing anything, and the official help pages of [Proton](https://proton.me/support) and [iCloud](https://support.apple.com/guide/icloud/welcome/icloud).
- Google and Microsoft, read on 2026-12-24: only the official help pages of [Gmail](https://support.google.com/mail) and [Microsoft](https://support.microsoft.com). Their web apps have not been looked at for this list. Microsoft means a personal account.

No feature has been tested yet. Some help pages name a feature but not every option in it.

- **paid**: needs a paid plan or an add-on. Paid features were seen on help pages only.
- **not confirmed**: drawn, but not found in the web app or on the help pages that were read.
- **page not opened**: the page exists, but was not opened, so it may hold more features than the sketch shows.
- **New in Connectivity**: not a feature of the services.

The steps of signing in happen in the browser, so the sketch only names them. **Later** means that it is planned for when it is needed, not for the first version.

## All apps

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Several accounts for each service | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | One view of all accounts, or only one account | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Each item shows its account | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [See contacts](README.md#see-contacts) |
| ☑ | Choose the account when creating something | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Create or edit a contact](README.md#create-or-edit-a-contact) |
| ☑ | Default account for each app | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Default account for each app](README.md#default-account-for-each-app) |
| ☑ | Copy or move something to another account, with a warning about what is lost | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Create or edit an event](README.md#create-or-edit-an-event) |
| ☑ | Actions for a mixed selection: only those that every account has | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Settings for one account at a time | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | One account can fail while the others keep working | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [When something breaks](README.md#when-something-breaks) |
| ☑ | Open the same item or view on the service's web page, in the right account | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [When something breaks](README.md#when-something-breaks) |
| ☑ | Offer the web page when something breaks | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [When something breaks](README.md#when-something-breaks) |
| ☑ | Try again, and keep unsent work | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [When something breaks](README.md#when-something-breaks) |
| ☑ | Pause one account in every app when the service blocks calls or something looks wrong | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Account protection](README.md#account-protection) |
| ☑ | Say why an account is paused, and keep changes until it resumes | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Account protection](README.md#account-protection) |
| ☑ | Resume a paused account by hand only, after a check in the browser | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Account protection](README.md#account-protection) |
| ☑ | Alerts and history for paused accounts | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Account protection](README.md#account-protection) |

## Connectivity

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Open the other apps from one place | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Your apps and accounts](README.md#your-apps-and-accounts) |
| ☑ | See all accounts | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Your apps and accounts](README.md#your-apps-and-accounts) |
| ☑ | Name and order of accounts | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Default account for each app](README.md#default-account-for-each-app) |
| ☑ | Choose what is in the combined views | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Default account for each app](README.md#default-account-for-each-app) |
| ☑ | Sign out of one or all accounts | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [Your apps and accounts](README.md#your-apps-and-accounts) |
| ☑ | Choose which apps use an account | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [One account](README.md#one-account) |
| ☑ | Username, display name and password | Yes |  |  |  | [One account](README.md#one-account) |
| ☑ | Sign in on the Proton page in the browser, with a session only for Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Use logins already in a browser, not for Proton (desktop only) | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Add an iCloud, Google or Microsoft account](README.md#add-an-icloud-google-or-microsoft-account) |
| ☑ | Add several accounts at once, not for Proton | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [Add an iCloud, Google or Microsoft account](README.md#add-an-icloud-google-or-microsoft-account) |
| ☑ | Sign in with name and password | Yes | Yes | Yes | Yes | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Confirm with a code | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Confirm with a security key | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Use a recovery code | Yes |  | Yes, not confirmed | Yes, not confirmed | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Second password (two-password mode) | Yes |  |  |  | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Sign in with a QR code | Yes |  |  |  | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | Reset a forgotten password | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [Sign in to Proton](README.md#sign-in-to-proton) |
| ☑ | iCloud web access and hourly approval with Advanced Data Protection |  | Yes |  |  | [Add an iCloud, Google or Microsoft account](README.md#add-an-icloud-google-or-microsoft-account) |
| ☑ | Two-factor authentication, app or key | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Two-password mode | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Password check-ins | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Proton Sentinel | Yes, paid |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Dark Web Monitoring | Yes, paid |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | See and end sessions | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Security logs and account monitor | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Recovery email and phone | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Recovery phrase and file | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Device data backup | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Data recovery contacts | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Signed-in reset | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Emergency access | Yes, paid |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Recover old encrypted data | Yes |  |  |  | [Proton security and recovery](README.md#proton-security-and-recovery) |
| ☑ | Plan, upgrade and payment | Yes, page not opened |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Storage used | Yes | Yes | Yes | Yes | [One account](README.md#one-account) |
| ☑ | Refer a friend or business | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Get the official apps | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Language, time format and week start | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Theme for day and night, or same as system | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Font family and size | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Scrollbars and animations | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Connect Zoom | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Usage data and crash reports | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Delete account | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Import from Google, Yahoo, Outlook and others | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Connected email accounts | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Choose emails from Proton and in-app notifications | Yes |  |  |  | [Proton plan, preferences and import](README.md#proton-plan-preferences-and-import) |
| ☑ | Account photo |  | Yes |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Apple Account settings |  | Yes, page not opened |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Stop apps from showing your name |  | Yes |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Plan and iCloud+ features |  | Yes, page not opened |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Storage per type |  | Yes |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Recover files, contacts, calendars, reminders and bookmarks |  | Yes |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Browser notifications |  | Yes |  |  | [iCloud settings](README.md#icloud-settings) |
| ☑ | Google and Microsoft account settings, on their own pages |  |  | Yes, page not opened | Yes, page not opened | [Google and Microsoft settings](README.md#google-and-microsoft-settings) |

## Mail

Mail's sketches are the same for every service, so an option that the services name differently is drawn once. VIP and favorites, for example, are "Favorite senders". The settings sketch shows the groups and the most common settings. For the other settings, ☑ means that they have a group to go in.

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Inbox, Drafts, Sent and Trash | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Select several and act on them | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Mark as read | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Reply, reply all, forward | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Not spam | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Conversation view | Yes | Yes, not confirmed | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Previous, next and pages | Yes |  |  |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Message that deletes itself | Yes |  |  |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Contacts and calendar beside mail | Yes |  | Yes |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Write, save and discard drafts | Yes | Yes | Yes | Yes | [Write mail](README.md#write-mail) |
| ☑ | Text format: font, size, color, bold and more | Yes | Yes | Yes | Yes | [Write mail](README.md#write-mail) |
| ☑ | Lists, alignment, quote, link and image | Yes | Yes | Yes | Yes | [Write mail](README.md#write-mail) |
| ☑ | Clear formatting | Yes | Yes, not confirmed | Yes, not confirmed | Yes, not confirmed | [Write mail](README.md#write-mail) |
| ☑ | Reminder about a forgotten file | Yes |  |  |  | [Write mail](README.md#write-mail) |
| ☑ | Minimize or enlarge the window | Yes |  | Yes |  | [Write mail](README.md#write-mail) |
| ☑ | Search by sender, recipient, subject, date and folder | Yes | Yes | Yes | Yes | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Search with exact words and exclusions | Yes |  | Yes |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: unsubscribe | Yes |  | Yes |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: list of unsubscribed | Yes |  |  |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: see or block the sender |  |  | Yes |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: move, read, archive and trash | Yes |  |  |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: apply to existing and future mail | Yes |  |  |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: sort | Yes |  |  |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Newsletters: report a mistake | Yes |  |  |  | [Search and newsletters](README.md#search-and-newsletters) |
| ☑ | Mark as unread | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Star | Yes |  | Yes |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Choose star type |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Flag |  | Yes |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Mark as important |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Pin to top |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Snooze | Yes, paid |  | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Remind me to reply |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Mute conversation |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Ignore conversation |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Add label | Yes |  | Yes |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Categorize |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Move to category | Yes, not confirmed | Yes | Yes, not confirmed |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Move to a folder or label | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Archive | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Sweep mail from sender |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Move to spam or junk | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Block sender | Yes | Yes, not confirmed | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Report phishing | Yes |  | Yes, not confirmed | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Add sender to VIP |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Add sender to favorites |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Save sender to contacts | Yes | Yes | Yes, not confirmed | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Find mail from sender |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Add to tasks |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Create event |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Filter messages like this | Yes, not confirmed |  | Yes |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Create rule |  |  |  | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Forward as attachment |  |  | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Forward whole conversation |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Clean up conversation |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | React with an emoji |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Read aloud or in Immersive Reader |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Take back a sent message |  |  |  | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Open in new window |  |  | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Undo last action |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Print | Yes, not confirmed | Yes | Yes, not confirmed | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | View headers | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Download headers | Yes |  |  |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | View source | Yes, not confirmed |  |  |  | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Download message | Yes, not confirmed |  | Yes | Yes, not confirmed | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Delete | Yes | Yes | Yes | Yes | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Delete forever | Yes | Yes | Yes | Yes, not confirmed | [Read and sort mail](README.md#read-and-sort-mail) |
| ☑ | Load blocked images | Yes | Yes | Yes, not confirmed | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | See blocked trackers | Yes | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Unsubscribe | Yes | Yes, not confirmed | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Answer invitation | Yes | Yes | Yes, not confirmed | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Send read receipt | Yes |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Preview or download files | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Save file to Google Drive |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Save file to OneDrive |  |  |  | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Sender could not be verified | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | See encryption status | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Trust sender's key | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Message with an end date | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Track packages and purchases |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Summary cards and quick actions |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Choose sender address | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Cc and Bcc | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Attach files | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Insert from Google Drive |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Insert link from OneDrive |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Signature | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Choose between signatures |  |  | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Plain text | Yes |  | Yes, not confirmed | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Right to left text | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Send later | Yes, paid |  | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Undo send | Yes | Yes, not confirmed | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Password for other readers | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Delete after a set time | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Confidential mode with end date and code |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Encrypt and stop forwarding |  |  |  | Yes, paid | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Ask for a read receipt | Yes |  | Yes, not confirmed | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Ask for a delivery receipt |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | High or low importance |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Attach my public key | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Use Hide My Email address | Yes, not confirmed | Yes, paid |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Write to a group or list | Yes, paid | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Templates |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Spelling check |  |  | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Help me write (Scribe) | Yes, paid |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Writing suggestions |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Picture with a description |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Dictation |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Link previews |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Polls and Loop components |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Add-ins |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Editor and Copilot |  |  |  | Yes, paid | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Tabs: Primary, Social, Promotions, Newsletters, Transactions, Updates | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Tabs: Primary, Transactions, Updates, Promotions |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Tabs: Primary, Social, Promotions, Updates, Forums |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Tabs: Focused and Other |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | VIP |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Favorites |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Important |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Snoozed | Yes |  | Yes | Yes, not confirmed | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Scheduled | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | All mail | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Newsletters and subscriptions | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Folders | Yes | Yes |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Labels | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Labels inside labels |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Search folders |  |  |  | Yes, paid | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Unread | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Has file | Yes | Yes, not confirmed | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Starred or flagged | Yes | Yes | Yes | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | To me or Cc me |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | From VIP |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Mentions me |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | High priority |  |  |  | Yes | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Removed by Cleanup |  | Yes |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Search message text | Yes |  |  |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Search by size |  |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Search without a word | Yes |  | Yes |  | [What every account has, and what a service may add](README.md#what-every-account-has-and-what-a-service-may-add) |
| ☑ | Layout | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | List density | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Messages per page | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Group conversations | Yes | Yes, not confirmed |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Show sender images | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Unread count in tab icon | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Sort into categories | Yes | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Unread count per category | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Notify for categories | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Keyboard shortcuts | Yes | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Daily email notification | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Try new features early (beta) | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Load remote images | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Load embedded images | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Block email tracking | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Confirm links before opening | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Keep moved mail in Sent and Drafts | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Leave spam and trash out of All mail | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Empty spam and trash after 30 days | Yes, paid |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Sticky labels | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Unsubscribe when moved to spam | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Window size | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Format | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Text direction | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Font and size | Yes |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Undo send (setting) | Yes |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Remove image metadata | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Save new contacts automatically | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Writing assistant | Yes, paid |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Default address | Yes | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Add address | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Order, disable or delete addresses | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Short @pm.me address | Yes, paid |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Connect a Gmail address | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Hide-my-email aliases | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Own domain | Yes, paid, page not opened | Yes, paid, page not opened |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Catch-all address | Yes, paid |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Display name | Yes | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Signature (setting) | Yes | Yes |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Proton footer | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Folders and labels | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Filters and their order | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Sieve filter | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Spam, block and allow lists | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Forward mail | Yes, paid | Yes | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Automatic reply | Yes, paid | Yes | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Ask to trust keys | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Check keys with Key Transparency | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Sign mail to other services | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Attach public key | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | PGP format | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Post-quantum protection | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Email keys | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Account keys | Yes |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | IMAP and SMTP access | Yes, paid, page not opened |  |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Mail Privacy Protection |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | VIP people |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Cleanup suggestions |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Clean up old mail automatically |  | Yes, not confirmed |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | New mail notifications |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Email aliases |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Hide My Email addresses |  | Yes, paid |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | People on own domain |  | Yes, paid |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Receive all mail to own domain |  | Yes, paid |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Import mail to own domain |  | Yes, paid |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Recent addresses |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Folders (setting) |  | Yes |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Rules and their order |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Delete forwarded mail |  | Yes, not confirmed |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Reply dates and text |  | Yes |  |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Inbox type: default, important first, unread first, starred first, priority, multiple inboxes |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Category tabs |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Reading pane |  |  | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Theme |  |  | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Conversation view (setting) |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Stars |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Smart features |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Package tracking |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Work offline |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Own keyboard shortcuts |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Notifications |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Side panel apps |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Chat and Meet |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Working hours |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Language |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Default text style |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Signatures |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Templates (setting) |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Smart Compose |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Grammar, spelling and autocorrect |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Send mail as |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Default sender |  |  | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Reply-to address |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Labels (setting) |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Filters |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Blocked addresses |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Delegate the mailbox to other people |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | POP and IMAP access |  |  | Yes | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Profile picture |  |  | Yes |  | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Focused Inbox |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Density |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Dark mode |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Language and time zone |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Conditional formatting |  |  |  | Yes, paid | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Quick steps |  |  |  | Yes, paid | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Search folders (setting) |  |  |  | Yes, paid | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Read receipts |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Addresses |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Keep a copy of forwarded mail |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Rules |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Sweep rules |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Categories and colors |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Blocked and safe senders |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |
| ☑ | Restore deleted mail |  |  |  | Yes | [Settings of an account](README.md#settings-of-an-account) |

## Calendar

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Month view | Yes | Yes |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Previous, next, today and go to date | Yes | Yes |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Search events | Yes | Yes, not confirmed |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Show and hide calendars | Yes | Yes |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Event details | Yes | Yes |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Join a video call | Yes |  |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Answer invitations | Yes | Yes |  | Yes | [See your calendars](README.md#see-your-calendars) |
| ☑ | Day and week view | Yes | Yes |  | Yes | [Week and day view](README.md#week-and-day-view) |
| ☑ | 3-day and work week view |  |  |  | Yes | [Week and day view](README.md#week-and-day-view) |
| ☑ | Choose time zone in the calendar | Yes | Yes |  |  | [Week and day view](README.md#week-and-day-view) |
| ☑ | Title, place, all day, start and end | Yes | Yes |  | Yes | [Create or edit an event](README.md#create-or-edit-an-event) |
| ☑ | Booking pages: length, times, notice, place, note | Yes, paid |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Booking pages: calendars that block times | Yes, paid |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Booking pages: copy link, open, edit, delete | Yes, paid |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Work hours and place |  |  |  | Yes | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Repeat, with own rules | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Time zone per event | Yes | Yes |  | Yes, not confirmed | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Color for one event | Yes, paid |  |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Category |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Invite people | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Optional people | Yes, not confirmed | Yes, not confirmed |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Ask for answers, allow forwarding |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Copy addresses of people | Yes |  |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Email people | Yes | Yes |  | Yes, not confirmed | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | See when people are free |  | Yes, not confirmed |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Show as busy or free |  | Yes, not confirmed |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Show as unsure, away or elsewhere |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Private event |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Proton Meet link | Yes |  |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Zoom link | Yes |  |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Online meeting link |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Alert as notification | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Alert as email | Yes |  |  | Yes, not confirmed | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Link |  | Yes |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Files |  | Yes |  |  | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Note | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Duplicate | Yes, not confirmed | Yes, not confirmed |  | Yes, not confirmed | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Forward invitation |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Cancel with a message |  |  |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Change one, later or all repeats | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | Delete one, later or all repeats | Yes | Yes |  | Yes | [Event options for each service](README.md#event-options-for-each-service) |
| ☑ | New calendar | Yes | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Name and color | Yes | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Description | Yes | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Order of calendars |  | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Invitation address | Yes |  |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Event length | Yes |  |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Default alert | Yes | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Default calendar | Yes |  |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Public holidays | Yes |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Birthday calendar |  |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Family calendar |  |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Subscribe from a link | Yes | Yes, not confirmed |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Import calendar file | Yes |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Import from Google or Outlook | Yes |  |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Export calendar file | Yes |  |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Restore older copies |  | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Delete calendar | Yes | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Share with people, view or edit | Yes, paid | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Share with a link | Yes, paid | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Link shows | Yes, paid |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Link for a web page or calendar app |  |  |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Email me when others make changes |  | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Public calendar |  | Yes |  |  | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Accept or decline a shared calendar | Yes | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Stop sharing | Yes | Yes |  | Yes | [Calendars and sharing for each service](README.md#calendars-and-sharing-for-each-service) |
| ☑ | Opens in | Yes | Yes |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Week starts on | Yes | Yes |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Week numbers | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Time zone | Yes | Yes |  | Yes | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Second time zone | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Detect time zone | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Time zone support |  | Yes |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Other calendar system |  | Yes |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Invitation language | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Add invitations as waiting | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Add Proton Meet link automatically | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Get invitations by |  | Yes, not confirmed |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |
| ☑ | Keyboard shortcuts | Yes |  |  |  | [Booking pages and settings](README.md#booking-pages-and-settings) |

## Contacts

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | See, search and select contacts | Yes | Yes |  | Yes | [See contacts](README.md#see-contacts) |
| ☑ | Show the same person from several accounts as one | New in Connectivity | New in Connectivity | New in Connectivity | New in Connectivity | [See contacts](README.md#see-contacts) |
| ☑ | Write email | Yes | Yes |  | Yes | [See contacts](README.md#see-contacts) |
| ☑ | Message, call or video call |  | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Directions to address |  | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Add to group | Yes, paid |  |  |  | [See contacts](README.md#see-contacts) |
| ☑ | Add to list |  | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Add to favorites |  |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Recent mail and files |  |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Merge duplicates | Yes |  |  |  | [See contacts](README.md#see-contacts) |
| ☑ | Select several | Yes | Yes |  | Yes | [See contacts](README.md#see-contacts) |
| ☑ | Print |  | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Set as my card |  | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Categorize |  |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Check signature and sign again | Yes |  |  |  | [See contacts](README.md#see-contacts) |
| ☑ | Export as vCard | Yes | Yes |  |  | [See contacts](README.md#see-contacts) |
| ☑ | Export as CSV |  |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Delete | Yes | Yes |  | Yes | [See contacts](README.md#see-contacts) |
| ☑ | Name, email, phone and address | Yes | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Organization and birthday | Yes | Yes |  | Yes, not confirmed | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Nickname | Yes, not confirmed | Yes |  | Yes, not confirmed | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Photo, with crop | Yes | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Own labels and extra fields |  | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Note | Yes | Yes |  | Yes, not confirmed | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Groups | Yes, paid |  |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Lists |  | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Folders |  |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Import vCard | Yes | Yes |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Import CSV | Yes |  |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Import from Google or Outlook | Yes |  |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Export all | Yes | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Restore deleted contacts |  | Yes |  | Yes, not confirmed | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Sort by |  | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Show first |  | Yes |  | Yes | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Address format |  | Yes, not confirmed |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Save people I write to | Yes |  |  |  | [Contact options for each service](README.md#contact-options-for-each-service) |
| ☑ | Encrypt emails | Yes |  |  |  | [Create or edit a contact](README.md#create-or-edit-a-contact) |
| ☑ | Sign emails | Yes |  |  |  | [Create or edit a contact](README.md#create-or-edit-a-contact) |
| ☑ | Email format | Yes |  |  |  | [Create or edit a contact](README.md#create-or-edit-a-contact) |
| ☑ | PGP format | Yes |  |  |  | [Create or edit a contact](README.md#create-or-edit-a-contact) |
| ☑ | Trusted public keys | Yes |  |  |  | [Create or edit a contact](README.md#create-or-edit-a-contact) |

## Tasks

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Create and edit tasks |  | Yes |  | Yes | [All tasks and an iCloud reminder](README.md#all-tasks-and-an-icloud-reminder) |
| ☑ | Categories |  |  |  | Yes | [A Microsoft To Do task](README.md#a-microsoft-to-do-task) |
| ☑ | Print |  |  |  | Yes | [A Microsoft To Do task](README.md#a-microsoft-to-do-task) |
| ☑ | Title and note |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Mark as done |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Remind on a day and time |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Remind at a place |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Due date |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Repeat (iCloud: older reminders only) |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Flag |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Priority (older reminders only) |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Important |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Subtasks |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Steps |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | My Day |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Files |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Assign to a person |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Move to another list |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Delete |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Add, rename or delete list |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Color or icon |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Theme |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Groups of lists |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Sort by importance, date, My Day or name |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Show or hide completed |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Share with people |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Share with a link |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Limit a shared list to its current members |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Stop sharing |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Accept a shared list |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Leave shared list |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Assigned to me |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Flagged mail as tasks |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Suggestions for My Day |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Deleted reminders and older copies |  | Yes |  |  | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Restore deleted tasks |  |  |  | Yes, not confirmed | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Alerts from shared lists |  |  |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |
| ☑ | Search |  | Yes |  | Yes | [Task options for each service](README.md#task-options-for-each-service) |

## Notes

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Create and edit notes |  | Yes |  | Yes | [All notes and an iCloud note](README.md#all-notes-and-an-icloud-note) |
| ☑ | Folders: create, rename, move, delete |  | Yes |  |  | [All notes and an iCloud note](README.md#all-notes-and-an-icloud-note) |
| ☑ | Show or hide the lists |  | Yes |  |  | [All notes and an iCloud note](README.md#all-notes-and-an-icloud-note) |
| ☑ | Who can open it and what they can do |  | Yes |  |  | [Share, unlock and recover iCloud notes](README.md#share-unlock-and-recover-icloud-notes) |
| ☑ | Mark all as done, move done items last |  | Yes, not confirmed |  |  | [Share, unlock and recover iCloud notes](README.md#share-unlock-and-recover-icloud-notes) |
| ☑ | Recover or delete forever |  | Yes |  |  | [Share, unlock and recover iCloud notes](README.md#share-unlock-and-recover-icloud-notes) |
| ☑ | Section groups |  |  |  | Yes | [A Microsoft OneNote page](README.md#a-microsoft-onenote-page) |
| ☑ | Work on a page together |  |  |  | Yes | [A Microsoft OneNote page](README.md#a-microsoft-onenote-page) |
| ☑ | Text styles |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Bullet and numbered lists |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Checklist |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | To-do tag |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Table |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Link |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Undo and redo |  | Yes, not confirmed |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Pictures with a description |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | View or download files |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Add file or printout |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Spelling check |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Align, indent and text direction |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Pin note |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Add tag |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Move to folder |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Move or reorder page |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Page versions |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Show who wrote what |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Print |  | Yes, not confirmed |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Copy link to page |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Open in OneNote app |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Delete |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Folders inside folders |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Notebooks and sections |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Show several tags at once |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Search |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Share note |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Share folder |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Share notebook |  |  |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | View or edit access |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Stop sharing or change access |  | Yes |  | Yes | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Leave shared note |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Hide alerts |  | Yes, not confirmed |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Open locked note |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |
| ☑ | Recently deleted |  | Yes |  |  | [Note options for each service](README.md#note-options-for-each-service) |

## Drive

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Search | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Others can upload with a folder link | Yes, not confirmed |  |  |  | [Sharing](README.md#sharing) |
| ☑ | Upload and download progress | Yes | Yes |  | Yes | [Versions, trash, computers and import](README.md#versions-trash-computers-and-import) |
| ☑ | Preview or download an older version | Yes, paid |  |  | Yes, not confirmed | [Versions, trash, computers and import](README.md#versions-trash-computers-and-import) |
| ☑ | Preview | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Download | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Rename | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Move to folder | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Make a copy | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Copy link | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Email file |  | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Add to favorites |  | Yes |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Version history | Yes, paid |  |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Details | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Checksum | Yes, not confirmed |  |  |  | [Files and folders](README.md#files-and-folders) |
| ☑ | Delete | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | Upload files and folders | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | New folder | Yes | Yes |  | Yes | [Files and folders](README.md#files-and-folders) |
| ☑ | New document or spreadsheet | Yes |  |  |  | [Files and folders](README.md#files-and-folders) |
| ☑ | New Word, Excel or PowerPoint file |  |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | My files | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Recents |  | Yes |  | Yes, not confirmed | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Favorites |  | Yes |  | Yes, not confirmed | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Shared by me | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Shared with me | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Links that others shared, saved in Drive | Yes |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Computers | Yes |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Personal Vault |  |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | List or grid | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Sort by name, date or size | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Sort by kind |  | Yes |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Invite people, view or edit | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Suggest changes only |  |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | View without download |  |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Message with invitation | Yes |  |  | Yes, not confirmed | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Let others add people |  | Yes |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Link, view or edit | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Link password | Yes |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Link end date | Yes |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | New link, stop the old one |  |  |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Change access or remove person | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Stop sharing | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Accept or decline invitation | Yes |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Save a copy of a shared item | Yes |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Leave shared item | Yes | Yes |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Restore | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Delete forever | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Empty trash | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Restore the whole drive to a day in the last 30 days |  |  |  | Yes, paid | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Rename or remove computer | Yes, not confirmed |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Import from Google Drive | Yes |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Keep versions for a set time | Yes, paid, not confirmed |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Email about shared files | Yes, not confirmed |  |  |  | [Drive options for each service](README.md#drive-options-for-each-service) |
| ☑ | Storage used | Yes | Yes |  | Yes | [Drive options for each service](README.md#drive-options-for-each-service) |

## Photos

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Go to a date |  | Yes |  |  | [All photos from all accounts](README.md#all-photos-from-all-accounts) |
| ☑ | Kinds of media, such as Selfies and Panoramas |  | Yes |  |  | [All photos from all accounts](README.md#all-photos-from-all-accounts) |
| ☑ | Remove from favorites | Yes | Yes |  |  | [All photos from all accounts](README.md#all-photos-from-all-accounts) |
| ☑ | Open a photo or video | Yes | Yes |  | Yes | [Open photo and information](README.md#open-photo-and-information) |
| ☑ | Go back to the original date |  | Yes |  |  | [Open photo and information](README.md#open-photo-and-information) |
| ☑ | Camera and who added it | Yes | Yes |  |  | [Open photo and information](README.md#open-photo-and-information) |
| ☑ | Filter albums: mine, shared, shared with me | Yes |  |  |  | [Albums and sharing](README.md#albums-and-sharing) |
| ☑ | Remove unused links |  | Yes |  |  | [Albums and sharing](README.md#albums-and-sharing) |
| ☑ | All photos by date | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Favorites, videos | Yes | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Raw | Yes | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Media types |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Recents and Memories |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Hidden |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Personal or shared library |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Tags for what is in the photo |  |  |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Places |  |  |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Search | Yes, not confirmed | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Zoom and square view |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Slideshow |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Upload | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Favorite | Yes | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Download | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Download original or most compatible |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Add to album | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Hide or show again |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Move to shared library |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Title, caption and keywords |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Stars |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Change date or remove place |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Add, change or remove tags |  |  |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | File information | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Delete | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Create, rename or delete album | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Add or remove photos | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Album cover | Yes |  |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Share album with people | Yes | Yes |  | Yes, not confirmed | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Others can add photos | Yes | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Share album or photo with a link | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Link password and end date | Yes |  |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Public website |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | End after 30 days |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | One-time invitation link |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Approve requests |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Like and comment |  | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Accept, decline or leave shared album | Yes | Yes |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Save photos from others | Yes |  |  |  | [Photo options for each service](README.md#photo-options-for-each-service) |
| ☑ | Restore deleted photos | Yes | Yes |  | Yes | [Photo options for each service](README.md#photo-options-for-each-service) |

## Find

| | Feature | Proton | iCloud | Google | Microsoft | Drawn in |
|---|---|---|---|---|---|---|
| ☑ | Last place and time |  | Yes |  | Yes | [Find devices](README.md#find-devices) |
| ☑ | Map and satellite |  | Yes |  |  | [Find devices](README.md#find-devices) |
| ☑ | Zoom, compass and show all |  | Yes |  |  | [Find devices](README.md#find-devices) |
| ☑ | Refresh |  | Yes |  | Yes | [Find devices](README.md#find-devices) |
| ☑ | Left and right earbud |  | Yes, not confirmed |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Passcode for a device without one |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Change or stop Lost mode |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | See device on a map |  | Yes |  | Yes | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Family devices |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Battery |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Play sound |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Directions |  | Yes, not confirmed |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Lost mode with message and phone number |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Lock |  |  |  | Yes | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Serial number and support |  |  |  | Yes | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Tell me when it is found |  | Yes, not confirmed |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Erase |  | Yes |  |  | [Device actions for each service](README.md#device-actions-for-each-service) |
| ☑ | Remove from account |  | Yes |  | Yes, not confirmed | [Device actions for each service](README.md#device-actions-for-each-service) |

## Not in these nine apps

These belong to the same services, but to other apps or to work and school accounts, so they are not drawn here:

- Editing documents and spreadsheets: Proton Docs and Sheets, iCloud Pages, Numbers and Keynote, and Word, Excel and PowerPoint on the web. Drive creates and opens the files.
- Proton Pass, VPN, Wallet, Meet and Lumo.
- Apple Invites and the tiles on the iCloud home page.
- AirTags and people in Find My. They were not seen in the iCloud web version.
- All Google services other than Gmail.
- Microsoft Teams and Planner.
- Getting mail from other accounts into Gmail (Gmailify and POP import). [Google removes both in January 2027](https://support.google.com/mail/answer/17101213).
