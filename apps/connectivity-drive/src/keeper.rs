//! Keeps on this computer what the rules say: it downloads what is always kept,
//! follows what changes at the services, and removes copies that are to go.
//!
//! Everything is asked one after another, with a pause in between: what the
//! user does goes first.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{File, TryLockError};
use std::sync::Arc;
use std::time::Duration;

use accounts_client::AccountId;
use tokio::time::Instant;

use crate::{
    Change, Choices, DriveService, Hub, Item, ItemId, Job, Kept, Kind, Problem, Rule, Rules, Spot,
    Status, Transfers,
};

/// How often something is tried before it is left out.
const TRIES: u32 = 3;

/// The rule that counts for an item, and whose it is.
pub async fn rule_of(
    files: &dyn DriveService,
    account: &AccountId,
    item: &ItemId,
    rules: &Rules,
) -> Result<(Rule, Spot), Problem> {
    let above = if has_items(rules, account) {
        files.above(item).await?
    } else {
        Vec::new()
    };
    let above: Vec<ItemId> = above.into_iter().map(|folder| folder.id).collect();
    Ok(rules.nearest(&Spot::way_up(account, &files.top(), &above, item)))
}

/// Whether files or folders of an account have rules of their own. Else it
/// makes no difference where in it something is.
fn has_items(rules: &Rules, account: &AccountId) -> bool {
    let all = rules.all();
    all.iter()
        .any(|(spot, _)| matches!(spot, Spot::Item(of, _) if of == account))
}

/// The rule of an account.
fn of_account(rules: &Rules, account: &AccountId) -> Rule {
    let way = [Spot::Account(account.clone()), Spot::Everything];
    rules.nearest(&way).0
}

/// Where an account must be walked: everything that is always kept.
fn roots(rules: &Rules, account: &AccountId) -> Vec<Step> {
    let top = (of_account(rules, account) == Rule::AlwaysKeep).then_some(Step::Top);
    let items = rules
        .all()
        .into_iter()
        .filter_map(|(spot, rule)| match spot {
            Spot::Item(of, item) if of == *account && rule == Rule::AlwaysKeep => {
                Some(Step::Look(item))
            }
            _ => None,
        });
    top.into_iter().chain(items).collect()
}

/// Whether the whole account can't be used now, and not just one file.
fn stops(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::Common(app_core::Problem::Offline(_) | app_core::Problem::Account(_))
            | Problem::NoDrive
    )
}

/// How often things are done.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    /// Trying to be the one that works.
    lock: Duration,
    /// Asking what changed, and which accounts there are.
    changes: Duration,
    /// Walking what others share, of which no change is told, and trying again
    /// after the disk was full.
    walk: Duration,
    /// The rest after an account failed. It doubles each time.
    rest: Duration,
    /// The longest rest.
    longest: Duration,
    /// The pause between two questions to a service.
    between: Duration,
    /// The pause after something changed here, as more may come.
    settle: Duration,
    /// How many files wait for their download at once.
    at_once: usize,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            lock: Duration::from_secs(5),
            changes: Duration::from_mins(1),
            walk: Duration::from_mins(15),
            rest: Duration::from_mins(1),
            longest: Duration::from_mins(15),
            between: Duration::from_millis(500),
            settle: Duration::from_millis(200),
            at_once: 50,
        }
    }
}

/// One question to a service, and what follows from its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// Ask what changed.
    Feed,
    /// Something changed.
    Changed(Change),
    /// Walk all of the account.
    Top,
    /// Walk this, whatever it is.
    Look(ItemId),
    /// Walk this folder.
    Inside(ItemId),
    /// Find out where a copy belongs, and whether its file is still there.
    Copy(ItemId),
}

/// What is known of an account, and what is to do there.
#[derive(Default)]
struct Account {
    top: Option<ItemId>,
    /// The folder that each item is in, as far as known.
    parents: HashMap<ItemId, Option<ItemId>>,
    /// Where the feed of changes goes on.
    since: Option<String>,
    /// Whether to ask for changes now.
    asks: bool,
    news: VecDeque<Change>,
    walk: VecDeque<Step>,
    /// The folders that this walk has been in.
    walked: HashSet<ItemId>,
    /// Files to keep that aren't here.
    found: VecDeque<Item>,
    /// Copies of which it isn't known where they belong.
    copies: VecDeque<ItemId>,
    /// Whether it was ever looked at what is to be kept here.
    has_begun: bool,
    /// How often the same step failed.
    tries: u32,
    /// The last rest, and when it ends.
    rest: Option<Duration>,
    rests_until: Option<Instant>,
    /// The downloads that failed with the account.
    failed: HashSet<u64>,
}

impl Account {
    /// The next thing to do, in this order: changes, the walk, the copies.
    fn take(&mut self) -> Option<Step> {
        if std::mem::take(&mut self.asks) {
            return Some(Step::Feed);
        }
        if let Some(change) = self.news.pop_front() {
            return Some(Step::Changed(change));
        }
        if !self.walk.is_empty() {
            // First what is found, or a big account would fill the memory.
            let may_go = self.found.is_empty();
            return may_go.then(|| self.walk.pop_front()).flatten();
        }
        self.copies.pop_front().map(Step::Copy)
    }

    /// Does a step again later.
    fn put_back(&mut self, step: Step) {
        match step {
            Step::Feed => self.asks = true,
            Step::Changed(change) => self.news.push_front(change),
            Step::Copy(id) => self.copies.push_front(id),
            Step::Top | Step::Look(_) | Step::Inside(_) => self.walk.push_front(step),
        }
    }

    /// The folders above an item, from the top, or the first of the way up that
    /// isn't known.
    fn above(&self, id: &ItemId) -> Result<Vec<ItemId>, ItemId> {
        let mut above = Vec::new();
        let mut at = id;
        while self.top.as_ref() != Some(at) {
            match self.parents.get(at) {
                None => return Err(at.clone()),
                Some(Some(parent)) if !above.contains(parent) => {
                    above.push(parent.clone());
                    at = parent;
                }
                Some(_) => break,
            }
        }
        above.reverse();
        Ok(above)
    }

    /// Walks these again, as if nothing were known.
    fn begin(&mut self, roots: Vec<Step>) {
        self.has_begun = true;
        self.parents.clear();
        self.walked.clear();
        self.asks |= self.since.is_none() && !roots.is_empty();
        self.walk = roots.into();
    }

    fn rest(&mut self, pace: &Pace) {
        let rest = self.rest.map_or(pace.rest, |last| last * 2);
        let rest = rest.min(pace.longest);
        self.rest = Some(rest);
        self.rests_until = Some(Instant::now() + rest);
    }
}

/// Keeps the copies on this computer as the rules say.
pub struct Keeper {
    hub: Arc<Hub>,
    transfers: Transfers,
    choices: Choices,
    kept: Kept,
    pace: Pace,
    rules: Rules,
    /// The accounts there are, once that is known.
    listed: Option<Vec<AccountId>>,
    accounts: BTreeMap<AccountId, Account>,
    /// The account that had the last turn.
    last: Option<AccountId>,
    /// Copies that go once a program has closed them.
    leaving: Vec<(AccountId, ItemId)>,
    /// Whether copies may have to go.
    must_look: bool,
    /// Whether the disk was full. Then nothing is downloaded until the next
    /// walk.
    is_full: bool,
    next_changes: Instant,
    next_walk: Instant,
}

impl Keeper {
    /// Works for ever. Of several processes, only one does at a time; the
    /// others wait for it to end.
    pub async fn run(hub: Arc<Hub>, transfers: Transfers, choices: Choices, kept: Kept) {
        Self::at_pace(Pace::default(), hub, transfers, choices, kept).await;
    }

    pub(crate) async fn at_pace(
        pace: Pace,
        hub: Arc<Hub>,
        transfers: Transfers,
        choices: Choices,
        kept: Kept,
    ) {
        let _alone = alone(&hub, pace.lock).await;
        let now = Instant::now();
        let mut keeper = Self {
            rules: choices.now().rules,
            hub,
            transfers,
            choices: choices.clone(),
            kept,
            pace,
            listed: None,
            accounts: BTreeMap::new(),
            last: None,
            leaving: Vec::new(),
            must_look: true,
            is_full: false,
            next_changes: now,
            next_walk: now + pace.walk,
        };
        tokio::select! {
            () = choices.follow() => {}
            () = keeper.work() => {}
        }
    }

    async fn work(&mut self) {
        let mut chosen = self.choices.watch();
        let mut moving = self.transfers.watch();
        let mut copies = self.kept.watch();
        loop {
            let rules = chosen.borrow_and_update().rules.clone();
            moving.mark_unchanged();
            if rules != self.rules {
                self.choose(rules);
            }
            if Instant::now() >= self.next_changes {
                self.next_changes = Instant::now() + self.pace.changes;
                self.look_at_accounts().await;
            }
            if Instant::now() >= self.next_walk {
                self.next_walk = Instant::now() + self.pace.walk;
                self.walk_again();
            }
            self.tend_failed();
            let is_busy = self.start_found();
            // While many arrive, once at the end is enough.
            if !is_busy && copies.has_changed().unwrap_or(false) {
                copies.mark_unchanged();
                self.must_look = true;
            }
            let is_closed = |(account, id): &(AccountId, ItemId)| {
                let transfers = &self.transfers;
                !transfers.is_open(account, id)
            };
            if self.must_look || self.leaving.iter().any(is_closed) {
                self.must_look = false;
                self.free();
            }
            if let Some((account, step)) = self.next() {
                self.advance(&account, step).await;
                tokio::time::sleep(self.pace.between).await;
                continue;
            }
            let rests = self.accounts.values().filter_map(|one| one.rests_until);
            let due = rests.chain([self.next_changes, self.next_walk]).min();
            tokio::select! {
                _ = chosen.changed() => {}
                _ = moving.changed() => {}
                _ = copies.changed(), if !is_busy => {
                    self.must_look = true;
                }
                () = tokio::time::sleep_until(due.unwrap_or(self.next_changes)) => {}
            }
            tokio::time::sleep(self.pace.settle).await;
        }
    }

    /// The account that is next, and what to do there. They take turns.
    fn next(&mut self) -> Option<(AccountId, Step)> {
        let (mut later, mut ids): (Vec<_>, Vec<_>) = self
            .accounts
            .iter()
            .filter(|(_, one)| one.rests_until.is_none())
            .map(|(id, _)| id.clone())
            .partition(|id| Some(id) > self.last.as_ref());
        later.append(&mut ids);
        for id in later {
            if let Some(step) = self.accounts.get_mut(&id).and_then(Account::take) {
                self.last = Some(id.clone());
                return Some((id, step));
            }
        }
        None
    }

    /// Whether the account may be there. It is taken to be until it is known.
    fn is_there(&self, account: &AccountId) -> bool {
        let listed = self.listed.as_ref();
        listed.is_none_or(|listed| listed.contains(account))
    }

    /// Looks which accounts there are, and asks those that matter for changes.
    async fn look_at_accounts(&mut self) {
        match self.hub.accounts().await {
            Ok(listed) => {
                let listed: Vec<AccountId> = listed.into_iter().map(|one| one.id).collect();
                if let Err(problem) = self.kept.clean(|account| listed.contains(account)) {
                    tracing::warn!(%problem, "copies of accounts that are gone stay");
                }
                self.accounts.retain(|id, _| listed.contains(id));
                self.listed = Some(listed);
            }
            Err(problem) => tracing::warn!(%problem, "the accounts can't be listed"),
        }
        let named = self.rules.all();
        let named = named.iter().filter_map(|(spot, _)| spot.account().cloned());
        let all: Vec<AccountId> = self.listed.iter().flatten().cloned().chain(named).collect();
        for id in all {
            if !self.is_there(&id) {
                continue;
            }
            let roots = roots(&self.rules, &id);
            let is_followed = !roots.is_empty();
            let account = self.accounts.entry(id).or_default();
            if account.has_begun {
                account.asks |= is_followed;
            } else {
                account.begin(roots);
                self.must_look = true;
            }
        }
    }

    /// Walks again what nothing is told about.
    fn walk_again(&mut self) {
        let was_full = std::mem::take(&mut self.is_full);
        for (id, account) in &mut self.accounts {
            let mut roots = roots(&self.rules, id);
            if was_full {
                account.begin(roots);
                continue;
            }
            let Some(top) = account.top.as_ref().filter(|_| account.walk.is_empty()) else {
                continue;
            };
            roots.retain(|root| matches!(root, Step::Look(item) if !item.is_near(top)));
            if !roots.is_empty() {
                account.parents.retain(|item, _| item.is_near(top));
                account.walk = roots.into();
            }
        }
    }

    /// The rule of something, if it is known where it is or makes no difference.
    fn rule(&self, account: &AccountId, id: &ItemId) -> Option<Rule> {
        if !has_items(&self.rules, account) {
            return Some(of_account(&self.rules, account));
        }
        let known = self.accounts.get(account)?;
        let top = known.top.as_ref()?;
        let way = Spot::way_up(account, top, &known.above(id).ok()?, id);
        Some(self.rules.nearest(&way).0)
    }

    /// Follows new rules.
    fn choose(&mut self, rules: Rules) {
        let old = std::mem::replace(&mut self.rules, rules);
        self.must_look = true;
        for transfer in self.transfers.list() {
            if let Job::Keep { account, item } = &transfer.job
                && transfer.status != Status::Running
                && self
                    .rule(account, &item.id)
                    .is_some_and(|rule| rule != Rule::AlwaysKeep)
            {
                self.transfers.stop_keeping(account, &item.id);
            }
        }
        // Before anything that is known is forgotten.
        self.free();
        let spots: HashSet<Spot> = old
            .all()
            .into_iter()
            .chain(self.rules.all())
            .map(|one| one.0)
            .collect();
        let ids: Vec<AccountId> = self.accounts.keys().cloned().collect();
        for id in &ids {
            let found = self.accounts.get(id).map(|one| one.found.clone());
            let mut found = found.unwrap_or_default();
            found.retain(|item| {
                self.rule(id, &item.id)
                    .is_none_or(|rule| rule == Rule::AlwaysKeep)
            });
            let Some(account) = self.accounts.get_mut(id) else {
                continue;
            };
            account.found = found;
            account.walked.clear();
            let all = roots(&self.rules, id);
            if all.is_empty() {
                account.since = None;
                account.asks = false;
                account.news.clear();
                account.walk.clear();
                continue;
            }
            if roots(&old, id).is_empty() {
                // Nothing was told meanwhile of what changed there.
                account.since = None;
                account.begin(all);
                continue;
            }
            for spot in &spots {
                let own = self.rules.own(spot);
                // One that has lost its rule may be in something that is kept.
                let may_keep = own.is_none_or(|rule| rule == Rule::AlwaysKeep);
                if own == old.own(spot) || !may_keep {
                    continue;
                }
                let step = match spot {
                    Spot::Item(of, item) if of == id => Step::Look(item.clone()),
                    Spot::Account(of) if of == id => Step::Top,
                    Spot::Everything => Step::Top,
                    Spot::Account(_) | Spot::Item(..) => continue,
                };
                account.walk.push_back(step);
            }
        }
        // Accounts that only a rule names, while they can't be listed.
        self.next_changes = self.next_changes.min(Instant::now());
    }

    /// Lets accounts rest whose downloads fail, and tries those again after it.
    fn tend_failed(&mut self) {
        let now = Instant::now();
        let list = self.transfers.list();
        for (id, one) in &mut self.accounts {
            one.rests_until = one.rests_until.filter(|until| *until > now);
            let failed = list.iter().filter(|transfer| {
                matches!(&transfer.job, Job::Keep { account, .. } if account == id)
                    && matches!(&transfer.status, Status::Failed(problem) if stops(problem))
            });
            let failed: HashSet<u64> = failed.map(|transfer| transfer.id).collect();
            if !failed.is_subset(&one.failed) {
                one.failed = failed;
                if one.rests_until.is_none() {
                    one.rest(&self.pace);
                }
            } else if one.rests_until.is_none() {
                one.failed.clear();
                for transfer in failed {
                    self.transfers.try_again(transfer, None);
                }
            }
        }
    }

    /// Starts downloads of what was found, a limited number at once. Returns
    /// whether any are still to come.
    fn start_found(&mut self) -> bool {
        let list = self.transfers.list();
        let keeps = || {
            list.iter()
                .filter(|one| matches!(one.job, Job::Keep { .. }))
        };
        let (mut coming, mut bytes) = (0, 0);
        for one in keeps().filter(|one| !one.status.is_over()) {
            coming += 1;
            bytes += one.job_size().saturating_sub(one.done);
        }
        for (id, account) in &mut self.accounts {
            if account.rests_until.is_some() {
                continue;
            }
            while let Some(item) = account.found.front() {
                let is_refused = keeps().any(|one| {
                    one.status == Status::Cancelled
                        && matches!(&one.job, Job::Keep { account, item: there }
                            if account == id && there.id == item.id && there.version == item.version)
                });
                if is_refused || self.kept.has(id, item) {
                    account.found.pop_front();
                    continue;
                }
                let size = item.size.unwrap_or(0);
                let has_room = self.kept.has_room(bytes + size);
                if coming >= self.pace.at_once || (!has_room && coming > 0) {
                    return true;
                }
                // Without room, it says so itself.
                let _ = self.transfers.start(Job::Keep {
                    account: id.clone(),
                    item: item.clone(),
                });
                account.found.pop_front();
                coming += 1;
                bytes += size;
                if !has_room {
                    self.is_full = true;
                    self.next_walk = Instant::now() + self.pace.walk;
                    break;
                }
            }
            if self.is_full {
                break;
            }
        }
        if self.is_full {
            for account in self.accounts.values_mut() {
                account.found.clear();
                account.walk.clear();
            }
        }
        coming > 0
    }

    /// Removes the copies whose rule says so. Those of which it isn't known
    /// where they belong are looked at later.
    fn free(&mut self) {
        self.leaving.clear();
        for account in self.accounts.values_mut() {
            account.copies.clear();
        }
        for (account, id) in self.kept.all() {
            if !self.is_there(&account) {
                continue;
            }
            if self.rule(&account, &id).is_some_and(|rule| !rule.keeps()) {
                self.let_go(&account, &id);
                continue;
            }
            let known = self.accounts.entry(account).or_default();
            if known.above(&id).is_err() {
                known.copies.push_back(id);
            }
        }
    }

    /// Removes a copy, unless a program has it open: then later.
    fn let_go(&mut self, account: &AccountId, id: &ItemId) {
        if self.transfers.is_open(account, id) {
            self.leaving.push((account.clone(), id.clone()));
        } else {
            self.remove(account, id);
        }
    }

    fn remove(&self, account: &AccountId, id: &ItemId) {
        if let Err(problem) = self.kept.remove(account, id) {
            tracing::warn!(%problem, "a copy can't be removed");
        }
    }

    /// Does one step, and rests if the account fails.
    async fn advance(&mut self, id: &AccountId, step: Step) {
        let done = match self.step(id, step.clone()).await {
            // What went while it was looked at is told as a change.
            Err(Problem::GONE) if step != Step::Feed => Ok(()),
            done => done,
        };
        let pace = self.pace;
        let Some(account) = self.accounts.get_mut(id) else {
            return;
        };
        match done {
            Ok(()) => {
                account.tries = 0;
                account.rest = None;
                let walks = matches!(step, Step::Top | Step::Look(_) | Step::Inside(_));
                if walks && account.walk.is_empty() {
                    account.walked.clear();
                    self.must_look = true;
                }
            }
            Err(problem) => {
                tracing::warn!(%problem, account = %id, "files that stay here can't be looked at");
                account.rest(&pace);
                if stops(&problem) {
                    account.put_back(step);
                } else if step == Step::Feed && account.since.take().is_some() {
                    // The place in the feed may be too old.
                    account.begin(roots(&self.rules, id));
                } else if account.tries + 1 < TRIES {
                    account.tries += 1;
                    account.put_back(step);
                } else {
                    account.tries = 0;
                }
            }
        }
    }

    async fn step(&mut self, id: &AccountId, step: Step) -> Result<(), Problem> {
        let files = self.hub.files(id).await?;
        let files = files.as_ref();
        self.accounts.entry(id.clone()).or_default().top = Some(files.top());
        match step {
            Step::Feed => self.feed(files, id).await,
            Step::Changed(change) if change.gone => {
                self.gone(id, &change.id);
                Ok(())
            }
            Step::Changed(change) => {
                if self.matters(files, id, &change).await? {
                    self.look(files, id, &change.id, false).await?;
                }
                Ok(())
            }
            Step::Top => self.inside(files, id, &files.top()).await,
            Step::Look(item) => self.look(files, id, &item, true).await,
            Step::Inside(folder) => self.inside(files, id, &folder).await,
            Step::Copy(item) => {
                if self.find(files, id, &item).await? {
                    if self.rule(id, &item).is_some_and(|rule| !rule.keeps()) {
                        self.let_go(id, &item);
                    }
                } else {
                    self.gone(id, &item);
                }
                Ok(())
            }
        }
    }

    /// Asks what changed.
    async fn feed(&mut self, files: &dyn DriveService, id: &AccountId) -> Result<(), Problem> {
        let account = self.accounts.entry(id.clone()).or_default();
        let told = files.changes(account.since.as_deref()).await?;
        let is_new = account.since.replace(told.next).is_none();
        if told.everything || (is_new && account.walk.is_empty()) {
            account.news.clear();
            account.begin(roots(&self.rules, id));
            return Ok(());
        }
        // Only how each is now matters. What is gone comes last: something in a
        // folder that is gone may have been moved out of it before.
        let mut seen = HashSet::new();
        let mut last: Vec<Change> = told.changes;
        last.reverse();
        last.retain(|change| seen.insert(change.id.clone()));
        last.reverse();
        let (gone, other): (Vec<Change>, Vec<Change>) = last.into_iter().partition(|one| one.gone);
        account.news.extend(other.into_iter().chain(gone));
        Ok(())
    }

    /// Whether a change is of something that is kept, or comes to where things
    /// are always kept.
    async fn matters(
        &mut self,
        files: &dyn DriveService,
        id: &AccountId,
        change: &Change,
    ) -> Result<bool, Problem> {
        let known = self.accounts.get(id);
        let is_known = known.is_some_and(|known| known.parents.contains_key(&change.id));
        let own = self.rules.own(&Spot::Item(id.clone(), change.id.clone()));
        let Some(parent) = change.parent.as_ref().filter(|_| !is_known) else {
            return Ok(true);
        };
        if let Some(own) = own {
            return Ok(own == Rule::AlwaysKeep);
        }
        Ok(self.find(files, id, parent).await? && self.always(id, parent))
    }

    fn always(&self, account: &AccountId, id: &ItemId) -> bool {
        self.rule(account, id) == Some(Rule::AlwaysKeep)
    }

    /// Finds out where something is. `false`: it is gone or in the trash.
    async fn find(
        &mut self,
        files: &dyn DriveService,
        account: &AccountId,
        id: &ItemId,
    ) -> Result<bool, Problem> {
        loop {
            let known = self.accounts.entry(account.clone()).or_default();
            let Err(next) = known.above(id) else {
                return Ok(true);
            };
            match files.item(&next).await {
                Ok(item) if item.deleted.is_none() => {
                    known.parents.insert(next, item.parent);
                }
                Ok(_) => return Ok(false),
                // Of a folder above, this doesn't say that the file is gone.
                Err(Problem::GONE) if next == *id => return Ok(false),
                Err(problem) => return Err(problem),
            }
        }
    }

    /// Reads something again, and keeps it if its rule says so. What is in a
    /// folder is looked at if the folder came here, or `all` of it is to be.
    async fn look(
        &mut self,
        files: &dyn DriveService,
        id: &AccountId,
        what: &ItemId,
        all: bool,
    ) -> Result<(), Problem> {
        let item = match files.item(what).await {
            Ok(item) if item.deleted.is_none() => item,
            Ok(_) | Err(Problem::GONE) => {
                self.gone(id, what);
                return Ok(());
            }
            Err(problem) => return Err(problem),
        };
        let account = self.accounts.entry(id.clone()).or_default();
        let before = account.parents.insert(what.clone(), item.parent.clone());
        let has_moved = before.as_ref() != Some(&item.parent);
        // The rule may be another one there, also for what is in it.
        self.must_look |= has_moved && before.is_some();
        if !self.find(files, id, what).await? {
            self.gone(id, what);
        } else if !self.always(id, what) {
            self.transfers.stop_keeping(id, what);
        } else if item.is_folder() {
            if all || has_moved {
                let account = self.accounts.entry(id.clone()).or_default();
                account.walked.remove(what);
                account.walk.push_back(Step::Inside(what.clone()));
            }
        } else {
            self.keep(id, item);
        }
        Ok(())
    }

    /// Keeps a file, when it is its turn.
    fn keep(&mut self, id: &AccountId, item: Item) {
        let can_stay = item.kind == Kind::File && item.version.is_some();
        if can_stay && !self.is_full && !self.kept.has(id, &item) {
            let account = self.accounts.entry(id.clone()).or_default();
            account.found.push_back(item);
        }
    }

    /// Walks one folder. What has another rule of its own is left out.
    async fn inside(
        &mut self,
        files: &dyn DriveService,
        id: &AccountId,
        folder: &ItemId,
    ) -> Result<(), Problem> {
        let account = self.accounts.entry(id.clone()).or_default();
        if account.walked.contains(folder)
            || !self.find(files, id, folder).await?
            || !self.always(id, folder)
        {
            return Ok(());
        }
        let listed = files.list(folder).await?;
        let account = self.accounts.entry(id.clone()).or_default();
        account.walked.insert(folder.clone());
        for item in listed {
            let account = self.accounts.entry(id.clone()).or_default();
            let parent = item.parent.clone().or_else(|| Some(folder.clone()));
            account.parents.insert(item.id.clone(), parent);
            let own = self.rules.own(&Spot::Item(id.clone(), item.id.clone()));
            if own.is_some_and(|rule| rule != Rule::AlwaysKeep) {
                continue;
            }
            if item.is_folder() {
                account.walk.push_back(Step::Inside(item.id));
            } else {
                self.keep(id, item);
            }
        }
        Ok(())
    }

    /// Removes the copy of something that is gone from the service, and of all
    /// that was in it.
    fn gone(&mut self, id: &AccountId, what: &ItemId) {
        let account = self.accounts.entry(id.clone()).or_default();
        let has_more = account
            .parents
            .values()
            .any(|parent| parent.as_ref() == Some(what));
        let mut all = vec![what.clone()];
        if has_more {
            let is_in = |item: &ItemId| account.above(item).is_ok_and(|above| above.contains(what));
            all.extend(account.parents.keys().filter(|item| is_in(item)).cloned());
        }
        account.found.retain(|item| !all.contains(&item.id));
        account.walked.clear();
        for item in &all {
            account.parents.remove(item);
        }
        for item in &all {
            self.transfers.stop_keeping(id, item);
            self.remove(id, item);
        }
    }
}

/// Waits until no other process does this work. It is so until the file is
/// closed.
async fn alone(hub: &Hub, again: Duration) -> File {
    loop {
        let file = std::fs::create_dir_all(hub.folder())
            .and_then(|()| File::create(hub.folder().join("keeper.lock")));
        match file.map(|file| (file.try_lock(), file)) {
            Ok((Ok(()), file)) => return file,
            Ok((Err(TryLockError::WouldBlock), _)) => {}
            Ok((Err(TryLockError::Error(error)), _)) | Err(error) => {
                tracing::warn!(%error, "files that stay here can't be looked after");
            }
        }
        tokio::time::sleep(again).await;
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::Ordering;
    use std::time::UNIX_EPOCH;

    use accounts_client::{Accounts, App};
    use connectivity::TestService;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::opened::Opener;
    use crate::testing::Samples;
    use crate::{Content, IfTaken, Transfer};

    const QUICK: Pace = Pace {
        lock: Duration::from_millis(20),
        changes: Duration::from_millis(50),
        walk: Duration::from_hours(1),
        rest: Duration::from_millis(50),
        longest: Duration::from_millis(200),
        between: Duration::ZERO,
        settle: Duration::from_millis(5),
        at_once: 50,
    };

    /// Made-up files of one account, and what keeps them.
    struct Setup {
        hub: Arc<Hub>,
        files: Arc<Samples>,
        id: AccountId,
        transfers: Transfers,
        folder: tempfile::TempDir,
    }

    impl Setup {
        fn new() -> Self {
            let folder = tempfile::tempdir().expect("a folder");
            let accounts = Accounts::at(&folder.path().join("none"), App::Drive);
            Self::of(folder, accounts, AccountId("one".to_owned()))
        }

        fn of(folder: tempfile::TempDir, accounts: Accounts, id: AccountId) -> Self {
            let hub = Arc::new(Hub::new(accounts, folder.path().join("data")));
            let files = Arc::new(Samples::default());
            hub.put(&id, files.clone());
            let kept = Kept::of(hub.folder());
            Self {
                transfers: Self::transfers(folder.path(), &hub, kept),
                hub,
                files,
                id,
                folder,
            }
        }

        /// A program has each file open until there is a file "close".
        fn transfers(folder: &Path, hub: &Arc<Hub>, kept: Kept) -> Transfers {
            use std::os::unix::fs::PermissionsExt;
            let program = folder.join("drive");
            let script = "#!/bin/sh\ncd \"$2\"; cat > got; echo ready\n\
                          while [ ! -e close ]; do sleep .02; done";
            std::fs::write(&program, script).expect("writes");
            let may_run = std::fs::Permissions::from_mode(0o700);
            std::fs::set_permissions(&program, may_run).expect("may run");
            let opener = Opener::at(folder, Some(program));
            Transfers::with(Arc::clone(hub), opener, Choices::of(hub.folder()), kept)
        }

        fn kept(&self) -> &Kept {
            self.transfers.kept()
        }

        fn has(&self, item: &Item) -> bool {
            self.kept().has(&self.id, item)
        }

        fn rule(&self, item: &Item, rule: Option<Rule>) {
            self.set(Spot::Item(self.id.clone(), item.id.clone()), rule);
        }

        fn set(&self, spot: Spot, rule: Option<Rule>) {
            let set = self.transfers.choices().change(|chosen| {
                chosen.rules.set(spot, rule);
                Ok(())
            });
            set.expect("keeps the rule");
        }

        fn keeper(&self, pace: Pace) -> JoinHandle<()> {
            let (transfers, hub) = (self.transfers.clone(), Arc::clone(&self.hub));
            let (choices, kept) = (transfers.choices().clone(), transfers.kept().clone());
            tokio::spawn(Keeper::at_pace(pace, hub, transfers, choices, kept))
        }

        async fn folder(&self, within: &ItemId, name: &str) -> Item {
            let made = self.files.create_folder(within, name).await;
            made.expect("makes")
        }

        async fn file(&self, within: &ItemId, name: &str) -> Item {
            let added = self.files.upload(within, name, content("text")).await;
            added.expect("adds")
        }

        async fn now(&self, item: &Item) -> Item {
            self.files.item(&item.id).await.expect("is there")
        }

        /// Changes the content, as if elsewhere.
        async fn change(&self, item: &Item) -> Item {
            let new = self.files.upload_version(&item.id, content("new text"));
            new.await.expect("changes");
            self.now(item).await
        }

        /// Deletes something, as if elsewhere.
        async fn delete(&self, item: &Item) {
            let ids = std::slice::from_ref(&item.id);
            self.files.trash(ids).await.expect("deletes");
            self.files.changed(Change {
                id: item.id.clone(),
                parent: item.parent.clone(),
                gone: true,
            });
        }

        fn job(&self, item: &Item) -> Job {
            Job::Keep {
                account: self.id.clone(),
                item: item.clone(),
            }
        }

        /// Opens a file, and returns its transfer once a program has it.
        async fn open(&self, item: &Item) -> u64 {
            let _ = std::fs::remove_file(self.folder.path().join("close"));
            let id = self.transfers.start(Job::Open {
                account: self.id.clone(),
                item: item.clone(),
                version: None,
            });
            let open = self.transfers.wait(id).await.expect("is there");
            assert_eq!(open.status, Status::Open);
            id
        }

        async fn close(&self) {
            std::fs::write(self.folder.path().join("close"), "").expect("closes");
            until(|| self.transfers.list().is_empty()).await;
        }

        fn downloads(&self, item: &Item) -> usize {
            self.files.times("download", &item.id)
        }

        fn only(&self) -> Transfer {
            let list = self.transfers.list();
            assert_eq!(list.len(), 1, "{list:?}");
            list[0].clone()
        }
    }

    fn content(text: &str) -> Content {
        Content {
            reader: Box::new(std::io::Cursor::new(text.as_bytes().to_vec())),
            size: text.len() as u64,
            modified: UNIX_EPOCH,
            way: None,
        }
    }

    async fn until(is_so: impl Fn() -> bool) {
        let wait = async {
            while !is_so() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let waited = tokio::time::timeout(Duration::from_secs(10), wait).await;
        waited.expect("it never came to be so");
    }

    /// Long enough for the keeper to do what it should not.
    async fn a_while() {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    #[tokio::test]
    async fn the_rule_says_whether_an_opened_file_stays() {
        let setup = Setup::new();
        let file = setup.file(&setup.files.top(), "a.txt").await;
        for (rule, stays) in [
            (Rule::FreeUpAfterUse, false),
            (Rule::KeepAfterUse, true),
            (Rule::AlwaysKeep, true),
        ] {
            setup.rule(&file, Some(rule));
            setup.kept().remove(&setup.id, &file.id).expect("removes");
            let before = setup.downloads(&file);
            for _ in 0..2 {
                setup.open(&file).await;
                let got = std::fs::read_to_string(setup.folder.path().join("got"));
                assert_eq!(got.expect("reads"), "text");
                setup.close().await;
                assert_eq!(setup.has(&file), stays, "{rule:?}");
            }
            let times = setup.downloads(&file) - before;
            assert_eq!(times, if stays { 1 } else { 2 }, "{rule:?}");
        }
        // What is here opens without the service.
        setup.files.is_offline.store(true, Ordering::SeqCst);
        setup.open(&file).await;
        setup.close().await;
        setup.files.is_offline.store(false, Ordering::SeqCst);
        // A new version is downloaded, in place of the old one.
        let new = setup.change(&file).await;
        setup.open(&new).await;
        setup.close().await;
        assert!(setup.has(&new) && !setup.has(&file));
        // Without a version, nothing would tell when it is out of date.
        let mut untold = setup.file(&setup.files.top(), "b.txt").await;
        setup.rule(&untold, Some(Rule::KeepAfterUse));
        untold.version = None;
        setup.open(&untold).await;
        setup.close().await;
        assert_eq!(setup.kept().all(), [(setup.id.clone(), file.id)]);
    }

    #[tokio::test]
    async fn what_did_not_arrive_whole_leaves_no_copy() {
        let setup = Setup::new();
        let top = setup.files.top();
        let endless = setup.file(&top, "endless").await;
        let id = setup.transfers.start(setup.job(&endless));
        until(|| setup.only().done > 0).await;
        // It is on its way already.
        assert_eq!(setup.transfers.start(setup.job(&endless)), 0);
        setup.transfers.cancel(id);
        assert_eq!(setup.only().status, Status::Cancelled);
        setup.transfers.clear();

        let file = setup.file(&top, "a.txt").await;
        setup.files.is_offline.store(true, Ordering::SeqCst);
        let id = setup.transfers.start(setup.job(&file));
        let over = setup.transfers.wait(id).await.expect("stays");
        assert!(matches!(
            over.status,
            Status::Failed(Problem::Common(app_core::Problem::Offline(_)))
        ));
        assert!(setup.kept().all().is_empty());
        let left = std::fs::read_dir(setup.hub.folder().join("kept"));
        assert_eq!(left.expect("lists").count(), 0);

        setup.files.is_offline.store(false, Ordering::SeqCst);
        setup.transfers.try_again(id, None);
        until(|| setup.transfers.list().is_empty()).await;
        assert!(setup.has(&file));
        assert_eq!(setup.transfers.start(setup.job(&file)), 0);
    }

    #[tokio::test]
    async fn a_file_on_its_way_opens_without_a_second_download() {
        let setup = Setup::new();
        let top = setup.files.top();
        let slow = setup.file(&top, "slow").await;
        setup.rule(&slow, Some(Rule::AlwaysKeep));
        let id = setup.transfers.start(setup.job(&slow));
        until(|| setup.only().done > 0).await;
        setup.transfers.pause(id, true);
        setup.open(&slow).await;
        assert_eq!(setup.downloads(&slow), 1);
        setup.close().await;
        // One that waits for others is fetched by who opens it.
        let others = [
            setup.file(&top, "endless 1").await,
            setup.file(&top, "endless 2").await,
        ];
        let file = setup.file(&top, "a.txt").await;
        setup.rule(&file, Some(Rule::AlwaysKeep));
        for one in others.iter().chain([&file]) {
            let _ = setup.transfers.start(setup.job(one));
        }
        setup.open(&file).await;
        assert!(setup.has(&file));
        for one in &others {
            setup.transfers.stop_keeping(&setup.id, &one.id);
        }
        setup.close().await;
        assert_eq!(setup.downloads(&file), 1);
    }

    #[tokio::test]
    async fn a_folder_is_kept_and_followed() {
        let setup = Setup::new();
        let top = setup.files.top();
        let trip = setup.folder(&top, "trip").await;
        let day = setup.folder(&trip.id, "day").await;
        let other = setup.folder(&trip.id, "other").await;
        let [a, b, c] = [
            setup.file(&trip.id, "a.txt").await,
            setup.file(&day.id, "b.txt").await,
            setup.file(&other.id, "c.txt").await,
        ];
        let outside = setup.file(&top, "outside.txt").await;
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        setup.rule(&other, Some(Rule::KeepAfterUse));
        // The made-up service lists a folder itself when something is added.
        let listed = [&other, &day].map(|one| setup.files.times("list", &one.id));
        let keeper = setup.keeper(QUICK);
        until(|| setup.has(&a) && setup.has(&b)).await;
        a_while().await;
        // A nearer rule is left out, and never even listed.
        assert!(!setup.has(&c) && !setup.has(&outside));
        assert_eq!(setup.files.times("list", &other.id), listed[0]);
        assert_eq!(setup.files.times("list", &day.id), listed[1] + 1);

        let new = setup.change(&a).await;
        until(|| setup.has(&new)).await;
        assert!(!setup.has(&a));
        // Something new elsewhere is nothing to keep.
        let new = setup.change(&outside).await;
        // One that moves here is, with all that is in it.
        let far = setup.folder(&top, "far").await;
        let inner = setup.file(&far.id, "d.txt").await;
        let moved = setup.files.move_to(std::slice::from_ref(&far.id), &day.id);
        moved.await.expect("moves");
        setup.files.changed(Change {
            id: far.id.clone(),
            parent: Some(day.id.clone()),
            gone: false,
        });
        until(|| setup.has(&inner)).await;
        assert!(!setup.has(&new));
        // What was in a folder goes with it.
        setup.delete(&day).await;
        until(|| !setup.has(&b) && !setup.has(&inner)).await;
        assert_eq!(setup.kept().all(), [(setup.id.clone(), a.id.clone())]);
        // The feed is begun anew when its place is lost.
        let later = setup.file(&trip.id, "e.txt").await;
        setup.files.is_lost.store(true, Ordering::SeqCst);
        until(|| setup.has(&later)).await;
        keeper.abort();
    }

    #[tokio::test]
    async fn new_rules_count_at_once() {
        let setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let a = setup.file(&trip.id, "a.txt").await;
        let b = setup.file(&trip.id, "b.txt").await;
        let keeper = setup.keeper(QUICK);
        a_while().await;
        assert!(setup.kept().all().is_empty());
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        until(|| setup.has(&a) && setup.has(&b)).await;
        setup.rule(&trip, Some(Rule::KeepAfterUse));
        a_while().await;
        assert!(setup.has(&a) && setup.has(&b));
        // The one that is open goes when it is closed.
        setup.open(&a).await;
        setup.rule(&trip, None);
        until(|| !setup.has(&b)).await;
        a_while().await;
        assert!(setup.has(&a));
        setup.close().await;
        until(|| !setup.has(&a)).await;
        // One that loses its own rule follows its folder's.
        setup.rule(&a, Some(Rule::FreeUpAfterUse));
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        until(|| setup.has(&b)).await;
        assert!(!setup.has(&a));
        setup.rule(&a, None);
        until(|| setup.has(&a)).await;
        // What waits is stopped.
        for name in ["endless 1", "endless 2", "endless 3"] {
            setup.file(&trip.id, name).await;
        }
        setup.rule(&trip, None);
        until(|| !setup.has(&a)).await;
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        until(|| setup.transfers.list().len() >= 3).await;
        setup.rule(&trip, None);
        until(|| {
            let list = setup.transfers.list();
            list.iter().all(|one| one.status == Status::Running)
        })
        .await;
        keeper.abort();
    }

    #[tokio::test]
    async fn only_what_is_gone_is_removed() {
        let setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let a = setup.file(&trip.id, "a.txt").await;
        let b = setup.file(&trip.id, "b.txt").await;
        setup.rule(&trip, Some(Rule::KeepAfterUse));
        for one in [&a, &b] {
            setup.open(one).await;
            setup.close().await;
        }
        setup.files.is_offline.store(true, Ordering::SeqCst);
        // It went while nobody looked.
        let ids = std::slice::from_ref(&b.id);
        setup.files.trash(ids).await.expect("deletes");
        let keeper = setup.keeper(QUICK);
        a_while().await;
        assert!(setup.has(&a) && setup.has(&b));
        // It rested meanwhile, and didn't ask again and again.
        let asked = setup.files.times("item", &a.id) + setup.files.times("item", &b.id);
        assert!((1..=5).contains(&asked), "{asked}");
        setup.files.is_offline.store(false, Ordering::SeqCst);
        until(|| !setup.has(&b)).await;
        a_while().await;
        assert!(setup.has(&a));
        keeper.abort();
    }

    #[tokio::test]
    async fn downloads_go_on_when_the_service_is_back() {
        let setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let slow = setup.file(&trip.id, "slow").await;
        let more: Vec<String> = (0..8).map(|n| format!("slow {n}")).collect();
        for name in &more {
            setup.file(&trip.id, name).await;
        }
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        let keeper = setup.keeper(Pace {
            at_once: 3,
            ..QUICK
        });
        until(|| setup.downloads(&slow) > 0).await;
        assert!(setup.transfers.list().len() <= 3);
        setup.files.is_offline.store(true, Ordering::SeqCst);
        a_while().await;
        // The others aren't tried while nothing can be reached.
        assert!(setup.transfers.list().len() <= 3);
        setup.files.is_offline.store(false, Ordering::SeqCst);
        until(|| setup.kept().all().len() == 9).await;
        keeper.abort();
    }

    #[tokio::test]
    async fn a_full_disk_stops_it() {
        let mut setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        for name in ["a.txt", "b.txt", "c.txt"] {
            setup.file(&trip.id, name).await;
        }
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        let full = Kept::of(setup.hub.folder()).when_full();
        setup.transfers = Setup::transfers(setup.folder.path(), &setup.hub, full);
        let keeper = setup.keeper(QUICK);
        until(|| !setup.transfers.list().is_empty()).await;
        a_while().await;
        let failed = setup.only();
        assert!(
            matches!(&failed.status, Status::Failed(problem)
                if problem.to_string().starts_with("There is not enough room on this computer")),
            "{failed:?}"
        );
        assert!(setup.kept().all().is_empty());
        keeper.abort();
    }

    #[tokio::test]
    async fn one_keeper_works_at_a_time() {
        let setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let file = setup.file(&trip.id, "a.txt").await;
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        let before = setup.files.times("list", &trip.id);
        let first = setup.keeper(QUICK);
        until(|| setup.has(&file)).await;
        let second = setup.keeper(QUICK);
        a_while().await;
        assert_eq!(setup.files.times("list", &trip.id), before + 1);
        first.abort();
        until(|| setup.files.times("list", &trip.id) == before + 2).await;
        second.abort();
    }

    #[tokio::test]
    async fn what_others_share_is_walked_again() {
        let setup = Setup::new();
        // Made-up files that were added are in another tree than the top.
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let old = setup.file(&trip.id, "old.txt").await;
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        let walk = Duration::from_millis(100);
        let keeper = setup.keeper(Pace { walk, ..QUICK });
        until(|| setup.has(&old)).await;
        let new = setup.file(&trip.id, "new.txt").await;
        let ids = std::slice::from_ref(&old.id);
        setup.files.trash(ids).await.expect("deletes");
        until(|| setup.has(&new) && !setup.has(&old)).await;
        keeper.abort();
    }

    #[tokio::test]
    async fn everything_is_every_account_there_is() {
        let folder = tempfile::tempdir().expect("a folder");
        let id = TestService::add_account(folder.path(), "one@example.org").await;
        let service = TestService::start(folder.path());
        let accounts = Accounts::at(service.socket(), App::Drive);
        let setup = Setup::of(folder, accounts, id);
        let file = setup.file(&setup.files.top(), "a.txt").await;
        // The copy of an account that is gone.
        let other = AccountId("gone".to_owned());
        let copy = setup.kept().fill(&other, &file).expect("begins");
        copy.finish().expect("keeps");
        setup.set(Spot::Everything, Some(Rule::AlwaysKeep));
        let keeper = setup.keeper(QUICK);
        until(|| setup.has(&file)).await;
        assert!(!setup.kept().has(&other, &file));
        keeper.abort();
    }

    #[tokio::test]
    async fn a_cancelled_one_is_not_begun_again() {
        let setup = Setup::new();
        let trip = setup.folder(&setup.files.top(), "trip").await;
        let file = setup.file(&trip.id, "endless").await;
        setup.rule(&trip, Some(Rule::AlwaysKeep));
        let walk = Duration::from_millis(50);
        let keeper = setup.keeper(Pace { walk, ..QUICK });
        until(|| setup.downloads(&file) == 1).await;
        setup.transfers.cancel(setup.only().id);
        a_while().await;
        assert_eq!(setup.only().status, Status::Cancelled);
        assert_eq!(setup.downloads(&file), 1);
        keeper.abort();
    }

    #[tokio::test]
    async fn the_keepers_downloads_leave_room_for_the_users() {
        let setup = Setup::new();
        let top = setup.files.top();
        for n in 0..5 {
            let one = setup.file(&top, &format!("endless {n}")).await;
            let _ = setup.transfers.start(setup.job(&one));
        }
        let item = setup.file(&top, "a.txt").await;
        let id = setup.transfers.start(Job::Download {
            account: setup.id.clone(),
            item,
            version: None,
            to: setup.folder.path().to_owned(),
            if_taken: IfTaken::Ask,
            merge: false,
            then_trash: false,
        });
        let over = setup.transfers.wait(id).await.expect("is there");
        assert_eq!(over.status, Status::Done);
    }
}
