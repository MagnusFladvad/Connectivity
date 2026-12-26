//! Accounts and mails for the unit tests.

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Way};

use crate::{Address, AddressId, Mail, OpenMail, Sender, Text};

/// An account with this name, and an ID made of it.
pub(crate) fn account(name: &str) -> AccountInfo {
    AccountInfo {
        id: AccountId(format!("id-{name}")),
        service: Service::Proton,
        name: name.to_owned(),
        email: format!("{name}@example.org"),
        profile: Profile::default(),
        signed_in_at: 0,
        ways: Way::ALL.to_vec(),
        state: State::Active,
        waiting_until: None,
        in_combined: true,
        apps: Vec::new(),
        default_for: Vec::new(),
        notify: true,
    }
}

/// An address with this name, and an ID made of it.
pub(crate) fn address(name: &str) -> Address {
    Address {
        id: AddressId(format!("id-{name}")),
        email: format!("{name}@example.org"),
        name: name.to_owned(),
        signature: String::new(),
        footer: String::new(),
        can_send: true,
        fingerprint: String::new(),
    }
}

/// An open mail that says this.
pub(crate) fn open_mail(mail: Mail, text: Text) -> OpenMail {
    OpenMail {
        mail,
        text,
        files: Vec::new(),
        end_to_end: false,
        stored_encrypted: false,
        sender: Sender::Unknown,
        reply_to: Vec::new(),
        unsubscribing: None,
        wants_receipt: false,
        header: String::new(),
        right_to_left: false,
    }
}
