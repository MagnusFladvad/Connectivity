//! Items for the unit tests.

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Way};

use crate::{Item, ItemId, Kind};

/// An item with this name, and an ID made of it.
pub(crate) fn item(name: &str, kind: Kind) -> Item {
    Item {
        id: ItemId::new("my", name),
        parent: Some(ItemId::new("my", "top")),
        name: name.to_owned(),
        kind,
        size: (kind == Kind::File).then_some(1),
        changed: 0,
        touched: 0,
        created: 0,
        deleted: None,
        shared: false,
        media_type: None,
        checksum: None,
        has_thumbnail: false,
        verified: true,
    }
}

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
