//! The one place that knows which services there are. Everything else asks
//! here what an account can do, so that no part of the app is made for one
//! service. A new service gets an arm in each `match`, and the compiler asks
//! for all of them.

use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts, Service};

use crate::{MailService, Problem, Proton, Role};

/// What only some services have. Everything else in Mail works with any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    /// Mails that come back to the inbox later.
    Snooze,
    /// Mails that go out later.
    SendLater,
    /// Any day and time for both of these, not only the usual ones.
    AnyTime,
    /// A password for readers whose mail can't be encrypted otherwise.
    ReaderPassword,
    /// Sent mails that delete themselves, also for the reader.
    SendExpiring,
    /// Mails in the account that delete themselves.
    DeleteAutomatically,
    /// Asking the reader for a receipt.
    AskReceipt,
    /// Encryption keys: one's own along with a mail, and trusting others'.
    Keys,
    /// Labels, of which a mail can have several.
    Labels,
    /// Categories that the service sorts the inbox into.
    Categories,
    /// A folder with everything.
    AllMail,
    /// Reporting phishing.
    ReportPhishing,
    /// A list of the newsletters.
    Newsletters,
    /// Filters that sort new mail.
    Filters,
    /// Blocking senders, and rules for them.
    SenderRules,
    /// Contacts that Mail can add to.
    Contacts,
    /// Searching in the text of mails.
    SearchText,
}

/// Whether a service has something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    /// It doesn't, so the app doesn't show it.
    No,
    /// Every account there has it.
    Yes,
    /// Only accounts with a paid plan.
    Paid,
}

impl Has {
    /// Whether the app shows it.
    #[must_use]
    pub fn shown(self) -> bool {
        self != Self::No
    }

    /// The mark for something that costs money.
    #[must_use]
    pub fn badge(self) -> Option<String> {
        (self == Self::Paid).then(|| "Paid".to_owned())
    }
}

/// Whether a service has this.
#[must_use]
pub fn has(service: Service, extra: Extra) -> Has {
    match service {
        Service::Proton => crate::proton::has(extra),
    }
}

/// Whether a service has a folder for this.
#[must_use]
pub fn has_role(service: Service, role: Role) -> bool {
    let extra = match role {
        Role::Scheduled => Extra::SendLater,
        Role::Snoozed => Extra::Snooze,
        Role::All => Extra::AllMail,
        Role::Inbox
        | Role::Drafts
        | Role::Sent
        | Role::Archive
        | Role::Spam
        | Role::Trash
        | Role::Starred => return true,
    };
    has(service, extra).shown()
}

/// The service's own page for mail.
#[must_use]
pub fn website(service: Service) -> &'static str {
    match service {
        Service::Proton => crate::proton::WEBSITE,
    }
}

/// How many bytes the files of one mail can have.
#[must_use]
pub fn largest_files(service: Service) -> u64 {
    match service {
        Service::Proton => proton_mail::MAX_FILES_SIZE,
    }
}

/// Opens the mail of an account.
pub async fn open(
    accounts: &Accounts,
    account: &AccountInfo,
) -> Result<Arc<dyn MailService>, Problem> {
    match account.service {
        Service::Proton => {
            let (api, keys) = accounts.proton(&account.id).await?;
            Ok(Arc::new(Proton::new(api, keys)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_costs_money_says_so() {
        assert_eq!(Has::Paid.badge().as_deref(), Some("Paid"));
        assert_eq!(Has::Yes.badge(), None);
        assert!(Has::Paid.shown() && !Has::No.shown());
    }

    #[test]
    fn a_folder_is_there_if_the_service_has_what_it_is_for() {
        let service = Service::Proton;
        assert!(has_role(service, Role::Inbox));
        assert_eq!(
            has_role(service, Role::Snoozed),
            has(service, Extra::Snooze).shown()
        );
    }
}
