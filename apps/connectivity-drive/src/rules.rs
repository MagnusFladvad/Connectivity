//! Which files stay on this computer. Everything, an account, a folder or a
//! file can have a rule of its own; for the rest, the nearest one on the way up
//! counts.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use accounts_client::AccountId;
use serde::{Deserialize, Serialize};

use crate::{ItemId, Problem};

/// What happens to the copy of a file on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// It is downloaded right away, and stays.
    AlwaysKeep,
    /// It is downloaded when it is opened, and stays.
    KeepAfterUse,
    /// It is downloaded when it is opened, and removed when it is closed.
    #[default]
    FreeUpAfterUse,
}

impl Rule {
    /// All of them, the one that keeps most first.
    pub const ALL: [Self; 3] = [Self::AlwaysKeep, Self::KeepAfterUse, Self::FreeUpAfterUse];

    /// What it is called.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::AlwaysKeep => "Always keep",
            Self::KeepAfterUse => "Keep after use",
            Self::FreeUpAfterUse => "Free up after use",
        }
    }

    /// What it does.
    #[must_use]
    pub fn about(self) -> &'static str {
        match self {
            Self::AlwaysKeep => "Downloaded right away, and stays on this computer.",
            Self::KeepAfterUse => "Downloaded when it is opened, and stays on this computer.",
            Self::FreeUpAfterUse => {
                "Downloaded when it is opened, and removed from this computer when it is closed."
            }
        }
    }

    /// Whether a copy stays when the file is closed.
    #[must_use]
    pub fn keeps(self) -> bool {
        self != Self::FreeUpAfterUse
    }
}

/// Where a rule or a mount belongs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Spot {
    /// All accounts.
    Everything,
    /// An account's own files.
    Account(AccountId),
    /// A file or folder in an account.
    Item(AccountId, ItemId),
}

impl Spot {
    /// An item and everything above it, the nearest first. `above` are the
    /// folders it is in, from the top; the account's top folder is the account.
    #[must_use]
    pub fn way_up(account: &AccountId, top: &ItemId, above: &[ItemId], item: &ItemId) -> Vec<Self> {
        let mut way: Vec<Self> = std::iter::once(item)
            .chain(above.iter().rev())
            .filter(|id| *id != top)
            .map(|id| Self::Item(account.clone(), id.clone()))
            .collect();
        way.extend([Self::Account(account.clone()), Self::Everything]);
        way
    }

    /// The account it is in, unless it is everything.
    #[must_use]
    pub fn account(&self) -> Option<&AccountId> {
        match self {
            Self::Everything => None,
            Self::Account(account) | Self::Item(account, _) => Some(account),
        }
    }
}

impl fmt::Display for Spot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Everything => f.write_str("/"),
            Self::Account(account) => write!(f, "{account}"),
            Self::Item(account, item) => write!(f, "{account}/{item}"),
        }
    }
}

impl FromStr for Spot {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        if text == "/" {
            return Ok(Self::Everything);
        }
        Ok(match text.split_once('/') {
            None => Self::Account(AccountId(text.to_owned())),
            Some((account, item)) => Self::Item(AccountId(account.to_owned()), item.parse()?),
        })
    }
}

impl Serialize for Spot {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Spot {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// The rules the user has set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rules(BTreeMap<Spot, Rule>);

impl Rules {
    /// The rule that counts for the first spot of a [way up](Spot::way_up), and
    /// whose it is.
    #[must_use]
    pub fn nearest(&self, way_up: &[Spot]) -> (Rule, Spot) {
        let found = way_up.iter().find_map(|spot| Some((self.own(spot)?, spot)));
        found.map_or((Rule::default(), Spot::Everything), |(rule, spot)| {
            (rule, spot.clone())
        })
    }

    /// The rule of its own that something has. Everything always has one.
    #[must_use]
    pub fn own(&self, spot: &Spot) -> Option<Rule> {
        let usual = (*spot == Spot::Everything).then(Rule::default);
        self.0.get(spot).copied().or(usual)
    }

    /// Gives something a rule of its own, or takes it away.
    pub fn set(&mut self, spot: Spot, rule: Option<Rule>) {
        match rule {
            Some(rule) => self.0.insert(spot, rule),
            None => self.0.remove(&spot),
        };
    }

    /// Every spot with a rule of its own; everything is first.
    #[must_use]
    pub fn all(&self) -> Vec<(Spot, Rule)> {
        let first = (
            Spot::Everything,
            self.own(&Spot::Everything).unwrap_or_default(),
        );
        let others = self.0.iter().filter(|(spot, _)| **spot != first.0);
        std::iter::once(first.clone())
            .chain(others.map(|(spot, rule)| (spot.clone(), *rule)))
            .collect()
    }

    /// Forgets the rules for which `stays` is false.
    pub fn retain(&mut self, stays: impl Fn(&Spot) -> bool) {
        self.0.retain(|spot, _| stays(spot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(item: &str) -> ItemId {
        ItemId::new("my", item)
    }

    fn spot(item: &str) -> Spot {
        Spot::Item(AccountId("a".to_owned()), id(item))
    }

    #[test]
    fn the_nearest_rule_on_the_way_up_counts() {
        let account = AccountId("a".to_owned());
        let way = Spot::way_up(&account, &id("top"), &[id("top"), id("trip")], &id("x"));
        let all = [
            spot("x"),
            spot("trip"),
            Spot::Account(account),
            Spot::Everything,
        ];
        assert_eq!(way, all);
        let mut rules = Rules::default();
        assert_eq!(
            rules.nearest(&way),
            (Rule::FreeUpAfterUse, Spot::Everything)
        );
        // From the farthest to the nearest: each goes before the one above it.
        for (at, rule) in [
            (3, Rule::KeepAfterUse),
            (2, Rule::AlwaysKeep),
            (1, Rule::FreeUpAfterUse),
            (0, Rule::AlwaysKeep),
        ] {
            rules.set(all[at].clone(), Some(rule));
            assert_eq!(rules.nearest(&way), (rule, all[at].clone()));
        }
        rules.set(spot("x"), None);
        assert_eq!(rules.nearest(&way), (Rule::FreeUpAfterUse, spot("trip")));
    }

    #[test]
    fn everything_always_has_a_rule() {
        let mut rules = Rules::default();
        rules.set(Spot::Everything, Some(Rule::AlwaysKeep));
        rules.set(spot("x"), Some(Rule::KeepAfterUse));
        rules.set(Spot::Everything, None);
        let all = [
            (Spot::Everything, Rule::FreeUpAfterUse),
            (spot("x"), Rule::KeepAfterUse),
        ];
        assert_eq!(rules.all(), all);
    }

    #[test]
    fn the_top_folder_is_the_account() {
        let account = AccountId("a".to_owned());
        let way = Spot::way_up(&account, &id("top"), &[], &id("top"));
        assert_eq!(way, [Spot::Account(account), Spot::Everything]);
    }

    #[test]
    fn rules_are_stored() {
        let mut rules = Rules::default();
        rules.set(spot("x"), Some(Rule::AlwaysKeep));
        rules.set(
            Spot::Account(AccountId("b".to_owned())),
            Some(Rule::KeepAfterUse),
        );
        rules.set(Spot::Everything, Some(Rule::FreeUpAfterUse));
        let text = serde_json::to_string(&rules).expect("writes");
        assert_eq!(
            text,
            r#"{"/":"free-up-after-use","b":"keep-after-use","a/my/x":"always-keep"}"#
        );
        assert_eq!(serde_json::from_str::<Rules>(&text).expect("reads"), rules);
    }
}
