//! Made-up items for the unit tests, and for looking at the layout.

use std::sync::Arc;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Way};

use tokio::io::{AsyncWrite, AsyncWriteExt};

use crate::{
    Access, Computer, Content, DriveService, Each, Invitation, Invite, Item, ItemId, Kind,
    LinkSettings, OpenFile, Person, Problem, PublicLink, Role, SavedLink, Sharing, Storage,
    Version,
};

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
        state: State::Active,
        waiting_until: None,
        in_combined: true,
        ways: Way::ALL.to_vec(),
        apps: Vec::new(),
        default_for: Vec::new(),
        notify: true,
    }
}

/// An account's files as the pages show them, all made up, to look at the
/// layout. It says nothing about how a service answers: only the real one
/// can (`docs/testing.md`). Nothing can be changed in it.
pub(crate) struct Samples;

const LONG: &str = "Minutes of the annual general meeting of the neighbourhood association, \
    second draft with comments (final).odt";

impl Samples {
    fn items() -> Vec<Item> {
        let mut items = vec![
            item("Documents", Kind::Folder),
            item("Pictures from the summer holiday", Kind::Folder),
            item(LONG, Kind::File),
            item("budget.ods", Kind::File),
            item(&format!("{}.tar.gz", "a1b2c3d4e5f6".repeat(6)), Kind::File),
            item("notes.txt", Kind::File),
            item("Plans", Kind::Document),
        ];
        items.extend((1..=30).map(|n| item(&format!("IMG_{n:04}.jpg"), Kind::File)));
        for (at, one) in (0..).zip(&mut items) {
            one.changed = 1_760_000_000 - at * 86_400;
            one.touched = one.changed;
            one.created = one.changed;
            one.size = one.size.map(|_| SIZE);
            one.shared = at % 3 == 1;
        }
        items
    }
}

/// The content of every made-up file: `0123456789` again and again.
struct Bytes;

pub(crate) const SIZE: u64 = 1_234_567;

#[async_trait::async_trait]
impl OpenFile for Bytes {
    async fn read_at(&self, from: u64, length: usize) -> Result<Vec<u8>, Problem> {
        let bytes = (from..SIZE).take(length);
        Ok(bytes.map(|at| b'0' + (at % 10) as u8).collect())
    }
}

const NOT_HERE: Problem = Problem::Gone;

#[async_trait::async_trait]
impl DriveService for Samples {
    fn top(&self) -> ItemId {
        ItemId::new("my", "top")
    }
    async fn item(&self, id: &ItemId) -> Result<Item, Problem> {
        if *id == self.top() {
            let mut top = item("top", Kind::Folder);
            top.parent = None;
            return Ok(top);
        }
        let found = Self::items().into_iter().find(|one| one.id == *id);
        found.ok_or(NOT_HERE)
    }
    async fn list(&self, _: &ItemId) -> Result<Vec<Item>, Problem> {
        Ok(Self::items())
    }
    async fn above(&self, id: &ItemId) -> Result<Vec<Item>, Problem> {
        if *id == self.top() {
            return Ok(Vec::new());
        }
        Ok(vec![self.item(&self.top()).await?])
    }
    async fn create_folder(&self, _: &ItemId, _: &str) -> Result<Item, Problem> {
        Err(NOT_HERE)
    }
    async fn rename(&self, _: &ItemId, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn move_to(&self, _: &[ItemId], _: &ItemId) -> Result<Each, Problem> {
        Err(NOT_HERE)
    }
    async fn copy_file(&self, _: &ItemId, _: &ItemId, _: &str) -> Result<Item, Problem> {
        Err(NOT_HERE)
    }
    async fn trash(&self, _: &[ItemId]) -> Result<Each, Problem> {
        Err(NOT_HERE)
    }
    async fn trashed(&self) -> Result<Vec<Item>, Problem> {
        let mut items = Self::items();
        for one in &mut items {
            one.deleted = Some(one.changed);
        }
        Ok(items)
    }
    async fn restore(&self, _: &[ItemId]) -> Result<Each, Problem> {
        Err(NOT_HERE)
    }
    async fn delete_forever(&self, _: &[ItemId]) -> Result<Each, Problem> {
        Err(NOT_HERE)
    }
    async fn upload(&self, _: &ItemId, _: &str, _: Content) -> Result<Item, Problem> {
        Err(NOT_HERE)
    }
    async fn upload_version(&self, _: &ItemId, _: Content) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn download(
        &self,
        _: &ItemId,
        _: Option<&str>,
        out: &mut (dyn AsyncWrite + Send + Unpin),
    ) -> Result<(), Problem> {
        let text = "A line of text that is long enough to need several lines. ".repeat(20);
        out.write_all(text.as_bytes()).await?;
        Ok(())
    }
    async fn open_file(&self, id: &ItemId) -> Result<Arc<dyn OpenFile>, Problem> {
        match self.item(id).await?.kind {
            Kind::File => Ok(Arc::new(Bytes)),
            Kind::Folder => Err(Problem::NotAFile),
            _ => Err(Problem::OnlyInBrowser),
        }
    }
    async fn thumbnail(&self, _: &ItemId) -> Result<Option<Vec<u8>>, Problem> {
        Ok(None)
    }
    async fn versions(&self, _: &ItemId) -> Result<Vec<Version>, Problem> {
        let version = |at: i64| Version {
            id: at.to_string(),
            current: at == 0,
            uploaded: 1_760_000_000 - at * 86_400,
            size: Some(1_234_567),
        };
        Ok((0..4).map(version).collect())
    }
    async fn restore_version(&self, _: &ItemId, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn computers(&self) -> Result<Vec<Computer>, Problem> {
        Ok(vec![Computer {
            id: "1".to_owned(),
            name: "The computer in the living room upstairs".to_owned(),
            folder: self.top(),
            synced: Some(1_760_000_000),
        }])
    }
    async fn rename_computer(&self, _: &str, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn remove_computer(&self, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn shared_by_me(&self) -> Result<Vec<Item>, Problem> {
        Ok(Self::items().into_iter().take(4).collect())
    }
    async fn shared_with_me(&self) -> Result<Vec<Item>, Problem> {
        Ok(Self::items().into_iter().take(3).collect())
    }
    async fn sharing(&self, _: &ItemId) -> Result<Sharing, Problem> {
        let person = |id: &str, access| Person {
            id: id.to_owned(),
            email: format!("{id}.with.a.rather.long.name@mail.example.org"),
            role: Role::View,
            access,
        };
        Ok(Sharing {
            people: vec![
                person("someone", Access::Has),
                person("another", Access::Invited),
                person("newcomer", Access::NeedsAccount),
            ],
            link: Some(PublicLink {
                url: format!("https://drive.example.org/urls/{}", "A1B2C3".repeat(8)),
                role: Role::View,
                password: Some("secret".to_owned()),
                ends: Some(1_800_000_000),
                opened: 12,
            }),
        })
    }
    async fn invite(&self, _: &ItemId, _: &Invite) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn let_in(&self, _: &ItemId, _: &Person) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn set_role(&self, _: &ItemId, _: &Person, _: Role) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn invite_again(&self, _: &ItemId, _: &Person) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn remove_person(&self, _: &ItemId, _: &Person) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn set_link(&self, _: &ItemId, _: &LinkSettings) -> Result<PublicLink, Problem> {
        Err(NOT_HERE)
    }
    async fn remove_link(&self, _: &ItemId) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn stop_sharing(&self, _: &ItemId) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn leave(&self, _: &ItemId) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn invitations(&self) -> Result<Vec<Invitation>, Problem> {
        Ok(vec![Invitation {
            id: "1".to_owned(),
            name: LONG.to_owned(),
            is_folder: false,
            from: "someone.with.a.rather.long.name@mail.example.org".to_owned(),
            verified: true,
            role: Role::Edit,
            sent: 1_760_000_000,
        }])
    }
    async fn answer_invitation(&self, _: &str, _: bool) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn saved_links(&self) -> Result<Vec<SavedLink>, Problem> {
        Ok(vec![SavedLink {
            id: "1".to_owned(),
            name: LONG.to_owned(),
            is_folder: false,
            url: "https://drive.example.org/urls/A1B2C3".to_owned(),
            password: Some("secret".to_owned()),
        }])
    }
    async fn remove_saved_link(&self, _: &str) -> Result<(), Problem> {
        Err(NOT_HERE)
    }
    async fn storage(&self) -> Result<Storage, Problem> {
        Ok(Storage {
            files: 1_200_000_000,
            used: 1_500_000_000,
            total: 5_000_000_000,
        })
    }
    async fn search(&self, _: &str) -> Result<Vec<Item>, Problem> {
        Ok(Self::items())
    }
    async fn recent(&self) -> Result<Vec<Item>, Problem> {
        Ok(Self::items())
    }
    fn web_page(&self, _: &Item) -> Option<String> {
        Some("https://drive.example.org/".to_owned())
    }
}
