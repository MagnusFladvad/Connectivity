//! Made-up items for the unit tests, and for looking at the layout.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use account_guard::State;
use accounts_client::{AccountId, AccountInfo, Profile, Service, Way};

use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{
    Access, Change, Changes, Computer, Content, DriveService, Each, Invitation, Invite, Item,
    ItemId, Kind, LinkSettings, Person, Problem, PublicLink, Role, SavedLink, Sharing, Storage,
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
        version: (kind == Kind::File).then(|| "1".to_owned()),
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
        notify: true,
        default_for: [],
    }
}

/// An account's files as the pages show them, all made up, to look at the
/// layout. It says nothing about how a service answers: only the real one
/// can (`docs/testing.md`). Files and folders can be added to it, moved and
/// deleted.
#[derive(Default)]
pub(crate) struct Samples {
    pub(crate) added: Mutex<Vec<(Item, Vec<u8>)>>,
    /// What was taken out of the trash, or deleted for good.
    pub(crate) left_trash: Mutex<Vec<ItemId>>,
    /// The folder and the name of what was moved or renamed.
    pub(crate) placed: Mutex<HashMap<ItemId, (ItemId, String)>>,
    /// What to tell as changed.
    pub(crate) changes: Mutex<Vec<Change>>,
    /// While every name is read.
    pub(crate) reading: std::sync::atomic::AtomicBool,
    /// Nothing can be reached.
    pub(crate) is_offline: std::sync::atomic::AtomicBool,
    /// The place where the feed of changes was left is unknown, once.
    pub(crate) is_lost: std::sync::atomic::AtomicBool,
    /// What was asked for: the lists and the downloads.
    pub(crate) asked: Mutex<Vec<(&'static str, ItemId)>>,
    /// Its drive was never opened.
    pub(crate) is_unopened: bool,
}

pub(crate) const LONG: &str = "Minutes of the annual general meeting of the neighbourhood association, \
    second draft with comments (final).odt";

impl Samples {
    fn added(&self) -> MutexGuard<'_, Vec<(Item, Vec<u8>)>> {
        self.added.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes a change, as if it came from elsewhere.
    pub(crate) fn changed(&self, change: Change) {
        let changes = &self.changes;
        let mut changes = changes.lock().unwrap_or_else(PoisonError::into_inner);
        changes.push(change);
    }

    /// Notes a question, and fails while nothing can be reached.
    fn ask(&self, what: &'static str, id: &ItemId) -> Result<(), Problem> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push((what, id.clone()));
        if self.is_offline.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Problem::from(app_core::Problem::Offline("Samples")));
        }
        Ok(())
    }

    /// How often this was asked about an item.
    pub(crate) fn times(&self, what: &str, id: &ItemId) -> usize {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let same = asked.iter().filter(|one| one.0 == what && one.1 == *id);
        same.count()
    }

    fn left_trash(&self) -> MutexGuard<'_, Vec<ItemId>> {
        self.left_trash
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, folder: &ItemId, name: &str, kind: Kind, content: Vec<u8>, changed: i64) -> Item {
        let mut one = item(name, kind);
        one.id = ItemId::new("added", &self.added().len().to_string());
        one.parent = Some(folder.clone());
        one.size = (kind == Kind::File).then_some(content.len() as u64);
        one.changed = changed;
        self.added().push((one.clone(), content));
        one
    }

    fn placed(&self) -> MutexGuard<'_, HashMap<ItemId, (ItemId, String)>> {
        self.placed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything, where it is now.
    fn all(&self) -> Vec<Item> {
        let added = self.added().iter().map(|(one, _)| one.clone()).collect();
        let mut all = [added, Self::items()].concat();
        let gone = self.left_trash();
        all.retain(|one| !gone.contains(&one.id));
        let placed = self.placed();
        for one in &mut all {
            if let Some((folder, name)) = placed.get(&one.id) {
                one.parent = Some(folder.clone());
                one.name.clone_from(name);
            }
        }
        all
    }

    async fn is_free(&self, folder: &ItemId, name: &str) -> Result<(), Problem> {
        let there = self.list(folder).await?;
        let taken = there.into_iter().find(|one| one.name == name);
        taken.map_or(Ok(()), |one| {
            Err(Problem::NameTaken {
                existing: Some(one.id),
            })
        })
    }

    fn items() -> Vec<Item> {
        let mut items = vec![
            item("Documents", Kind::Folder),
            item("Pictures from the summer holiday", Kind::Folder),
            item(LONG, Kind::File),
            item("budget.ods", Kind::File),
            item(&format!("{}.tar.gz", "a1b2c3d4e5f6".repeat(6)), Kind::File),
            item("notes.txt", Kind::File),
            item("q", Kind::File),
            item("i", Kind::Folder),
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

/// The size of every made-up file.
const SIZE: u64 = 1_234_567;

const NOT_HERE: Problem = Problem::GONE;

#[async_trait::async_trait]
impl DriveService for Samples {
    fn top(&self) -> ItemId {
        ItemId::new("my", "top")
    }
    async fn item(&self, id: &ItemId) -> Result<Item, Problem> {
        self.ask("item", id)?;
        if *id == self.top() {
            let mut top = item("top", Kind::Folder);
            top.parent = None;
            return Ok(top);
        }
        let mut all = self.all().into_iter();
        all.find(|one| one.id == *id).ok_or(NOT_HERE)
    }
    async fn list(&self, folder: &ItemId) -> Result<Vec<Item>, Problem> {
        if self.is_unopened {
            return Err(Problem::NoDrive);
        }
        self.ask("list", folder)?;
        let top = self.top();
        let mut items = self.all();
        // Every folder that was not added has the same in it.
        items.retain(|one| {
            let is_everywhere = one.id.scope == "my" && one.parent.as_ref() == Some(&top);
            one.parent.as_ref() == Some(folder) || (is_everywhere && folder.scope == "my")
        });
        Ok(items)
    }
    async fn changes(&self, since: Option<&str>) -> Result<Changes, Problem> {
        self.ask("changes", &self.top())?;
        let once = std::sync::atomic::Ordering::SeqCst;
        if since.is_some() && self.is_lost.swap(false, once) {
            return Err(Problem::other("There is no such place.".to_owned()));
        }
        let changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        let from = since.map_or(Ok(changes.len()), str::parse);
        Ok(Changes {
            changes: changes[from.unwrap_or(0)..].to_vec(),
            next: changes.len().to_string(),
            everything: false,
        })
    }
    async fn above(&self, id: &ItemId) -> Result<Vec<Item>, Problem> {
        let mut path = Vec::new();
        let mut at = self.item(id).await?;
        while let Some(parent) = at.parent {
            at = self.item(&parent).await?;
            path.insert(0, at.clone());
        }
        Ok(path)
    }
    async fn create_folder(&self, folder: &ItemId, name: &str) -> Result<Item, Problem> {
        if name.contains('/') {
            return Err(Problem::BadName);
        }
        self.is_free(folder, name).await?;
        Ok(self.add(folder, name, Kind::Folder, Vec::new(), 0))
    }
    async fn rename(&self, id: &ItemId, name: &str) -> Result<(), Problem> {
        let parent = self.item(id).await?.parent.ok_or(NOT_HERE)?;
        self.placed().insert(id.clone(), (parent, name.to_owned()));
        Ok(())
    }
    async fn move_to(&self, ids: &[ItemId], folder: &ItemId) -> Result<Each, Problem> {
        let mut each = Each::new();
        for id in ids {
            let name = self.item(id).await?.name;
            let there = self.list(folder).await?;
            let is_taken = there.iter().any(|one| one.name == name && one.id != *id);
            each.push((
                id.clone(),
                if is_taken {
                    Err(Problem::NameTaken { existing: None })
                } else {
                    self.placed().insert(id.clone(), (folder.clone(), name));
                    Ok(())
                },
            ));
        }
        Ok(each)
    }
    async fn copy_file(&self, _: &ItemId, folder: &ItemId, name: &str) -> Result<Item, Problem> {
        self.is_free(folder, name).await?;
        Ok(self.add(folder, name, Kind::File, b"copied".to_vec(), 0))
    }
    async fn trash(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.left_trash().extend_from_slice(ids);
        Ok(ids.iter().map(|id| (id.clone(), Ok(()))).collect())
    }
    async fn trashed(&self) -> Result<Vec<Item>, Problem> {
        let mut items = Self::items();
        for one in &mut items {
            // In another order than any the user can choose.
            let later = match &*one.name {
                "notes.txt" => 100,
                "Pictures from the summer holiday" => 50,
                _ => 0,
            };
            one.deleted = Some(one.changed + later * 86_400);
        }
        let left = self.left_trash();
        items.retain(|one| !left.contains(&one.id));
        Ok(items)
    }
    async fn restore(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.left_trash().extend_from_slice(ids);
        Ok(ids.iter().map(|id| (id.clone(), Ok(()))).collect())
    }
    async fn delete_forever(&self, ids: &[ItemId]) -> Result<Each, Problem> {
        self.restore(ids).await
    }
    async fn upload(
        &self,
        folder: &ItemId,
        name: &str,
        mut content: Content,
    ) -> Result<Item, Problem> {
        if name.starts_with("refused") {
            return Err(app_core::Problem::Full.into());
        }
        self.is_free(folder, name).await?;
        let mut bytes = Vec::new();
        content.reader.read_to_end(&mut bytes).await?;
        // One that is sent in four parts, after all of it is read.
        if let Some(way) = content.way.filter(|_| name.starts_with("slow")) {
            for _ in 0..4 {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                std::future::poll_fn(|cx| way.poll_may_go(cx)).await;
                way.received(content.size / 4);
            }
        }
        let changed = content.modified.duration_since(UNIX_EPOCH);
        let changed = changed.map_or(0, |time| time.as_secs().cast_signed());
        Ok(self.add(folder, name, Kind::File, bytes, changed))
    }
    async fn upload_version(&self, id: &ItemId, mut content: Content) -> Result<(), Problem> {
        let mut bytes = Vec::new();
        content.reader.read_to_end(&mut bytes).await?;
        let mut added = self.added();
        let found = added.iter_mut().find(|(one, _)| one.id == *id);
        let (one, now) = found.ok_or(NOT_HERE)?;
        one.size = Some(bytes.len() as u64);
        let version = one.version.as_deref().and_then(|now| now.parse().ok());
        one.version = Some((version.unwrap_or(0_u32) + 1).to_string());
        *now = bytes;
        self.changed(Change {
            id: id.clone(),
            parent: one.parent.clone(),
            gone: false,
        });
        Ok(())
    }
    async fn download(
        &self,
        id: &ItemId,
        _: Option<&str>,
        out: &mut (dyn AsyncWrite + Send + Unpin),
    ) -> Result<(), Problem> {
        let added = self.added().iter().find(|(one, _)| one.id == *id).cloned();
        // What began arrives in part, also when nothing can be reached.
        let asked = self.ask("download", id);
        if let Some((one, content)) = added {
            let (start, rest) = content.split_at(content.len() / 2);
            out.write_all(start).await?;
            asked?;
            if one.name.starts_with("endless") {
                std::future::pending::<()>().await;
            }
            if one.name.starts_with("slow") {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            out.write_all(rest).await?;
            return Ok(());
        }
        asked?;
        let text = "A line of text that is long enough to need several lines. ".repeat(20);
        out.write_all(text.as_bytes()).await?;
        // One that never ends, to see how far it is.
        if id.item == LONG {
            out.write_all(&vec![0; 400_000]).await?;
            out.flush().await?;
            std::future::pending::<()>().await;
        }
        Ok(())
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
    async fn set_link(&self, id: &ItemId, _: &LinkSettings) -> Result<PublicLink, Problem> {
        self.sharing(id).await?.link.ok_or(Problem::GONE)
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
        if self.is_unopened {
            return Err(Problem::NoDrive);
        }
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
        let reading = std::sync::atomic::Ordering::Relaxed;
        self.reading.store(true, reading);
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        self.reading.store(false, reading);
        Ok(Self::items())
    }
    fn names_read(&self) -> Option<usize> {
        let reading = self.reading.load(std::sync::atomic::Ordering::Relaxed);
        reading.then_some(206)
    }
    fn web_page(&self, _: &Item) -> Option<String> {
        Some("https://drive.example.org/".to_owned())
    }
}
