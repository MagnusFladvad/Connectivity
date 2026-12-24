//! Volume events: the cheap way to learn what changed.

use serde::Deserialize;

use crate::{ApiClient, ApiError, EventId, LinkId, VolumeId};

/// What happened to a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    /// Deleted.
    Delete,
    /// Created.
    Create,
    /// Content or location changed.
    Update,
    /// Only metadata changed.
    UpdateMetadata,
    /// A type this client doesn't know; treated like an update.
    Other(u8),
}

impl<'de> Deserialize<'de> for EventType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match u8::deserialize(deserializer)? {
            0 => Self::Delete,
            1 => Self::Create,
            2 => Self::Update,
            3 => Self::UpdateMetadata,
            other => Self::Other(other),
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EventLink {
    #[serde(rename = "LinkID")]
    link_id: LinkId,
    #[serde(rename = "ParentLinkID")]
    parent_link_id: Option<LinkId>,
    #[serde(default)]
    is_trashed: bool,
}

/// One change.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VolumeEvent {
    /// Event ID.
    #[serde(rename = "EventID")]
    pub event_id: EventId,
    /// What happened.
    pub event_type: EventType,
    #[serde(rename = "Link")]
    link: EventLink,
}

impl VolumeEvent {
    /// The link that changed.
    #[must_use]
    pub fn link_id(&self) -> &LinkId {
        &self.link.link_id
    }

    /// Its parent folder, if known.
    #[must_use]
    pub fn parent_link_id(&self) -> Option<&LinkId> {
        self.link.parent_link_id.as_ref()
    }

    /// Whether the link is in the trash now.
    #[must_use]
    pub fn is_trashed(&self) -> bool {
        self.link.is_trashed
    }
}

/// A page of events.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VolumeEvents {
    /// The changes, oldest first.
    pub events: Vec<VolumeEvent>,
    /// The cursor to ask from next time.
    #[serde(rename = "EventID")]
    pub event_id: EventId,
    /// More events are waiting: ask again at once.
    pub more: bool,
    /// Too much changed: re-list everything.
    pub refresh: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LatestEvent {
    #[serde(rename = "EventID")]
    event_id: EventId,
}

impl ApiClient {
    /// `GET drive/volumes/{vol}/events/latest`: the cursor to start from.
    pub async fn latest_volume_event(&self, volume: &VolumeId) -> Result<EventId, ApiError> {
        let path = format!("drive/volumes/{volume}/events/latest");
        Ok(self.get::<LatestEvent>(&path).await?.event_id)
    }

    /// `GET drive/v2/volumes/{vol}/events/{cursor}`: what changed since `cursor`.
    pub async fn volume_events(
        &self,
        volume: &VolumeId,
        cursor: &EventId,
    ) -> Result<VolumeEvents, ApiError> {
        self.get(&format!("drive/v2/volumes/{volume}/events/{cursor}"))
            .await
    }
}
