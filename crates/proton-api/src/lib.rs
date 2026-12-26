//! Typed client for the Proton API calls Connectivity makes.
//!
//! Every call is documented in `docs/apis/proton.md`, with the Proton source it was
//! checked against. This crate does no cryptography: armored keys, messages and
//! signatures pass through as strings, prepared by `proton-crypto`.
//!
//! An [`ApiClient`] holds one session. It asks its [`account_guard::Gate`] before
//! every request and tells it what came back, so waits, stops and rate limits
//! are decided in one place for every app that uses the account.

mod account;
mod auth;
mod calendar;
mod changes;
mod client;
mod computers;
mod download;
mod error;
mod events;
mod ids;
mod links;
mod pins;
mod session;
mod shares;
mod sharing;
mod signs;
mod storage;
mod thumbnails;
mod upload;
mod versions;

pub use account::{
    Address, AddressKey, KeySalt, ProductSpace, PublicAddressKey, Space, User, UserKey,
};
pub use auth::{
    ForkedSession, HumanCheck, PasswordQuestion, PasswordSession, SecondStep, SessionFork,
    encode_uri_component,
};
pub use calendar::{
    AttendeesInfo, Calendar, CalendarBootstrap, CalendarChanges, CalendarEvent, CalendarKey,
    CalendarKind, CalendarMember, CalendarOwner, CalendarPassphrase, CalendarSettings,
    CalendarUserSettings, ChangedEvent, EVENTS_PAGE, EventAlert, EventAttendee, EventChange,
    EventContent, EventPart, EventSync, EventsKind, EventsPage, EventsWindow, HolidaysCalendar,
    IMPORT_BATCH, JoinCalendar, MemberChange, MemberPassphrase, MovedEvent, NewCalendar,
    NewCalendarKeys, NewEventPart, PublicSessionKey, SettingsChange, SplitMessage, WINDOW_DAYS,
};
pub use changes::{
    CopyLink, CreateFolder, MOVE_BATCH, MoveItem, MoveMultiple, RenameLink, TRASH_BATCH,
};
pub use client::{ApiClient, ApiClientConfig, PROTON, PROTON_MAIL};
pub use computers::{
    Computer, ComputerSystem, NewComputer, NewComputerFolder, NewComputerShare, Share,
    ShareMembership,
};
pub use download::{BLOCKS_PAGE, BlockLocation, RevisionBlocks, Thumbnail};
pub use error::{ApiError, LinkResult};
pub use events::{EventType, VolumeEvent, VolumeEvents};
pub use ids::{
    AddressId, CalendarEventId, CalendarId, EventId, LinkId, RevisionId, ShareId, VolumeId,
};
pub use links::{
    ActiveRevision, AvailableHashes, Children, DETAILS_BATCH, FileDetails, FolderDetails,
    LinkCommon, LinkDetails, LinkMembership, LinkSharing, LinkState, LinkType, PendingHash,
    TRASH_PAGE,
};
pub use pins::{MISMATCH as PIN_MISMATCH, PINS_CHECKED, PROTON_PINS};
pub use session::{Renewer, Session, SessionSaver};
pub use shares::{MyFiles, MyFilesShare, Volume};
pub use sharing::{
    CreateShare, ExternalInvitation, InvitationEmail, InvitationKind, InvitedLink, InvitedShare,
    Member, Modulus, NewExternalInvitation, NewInvitation, PendingInvitation, PublicLink,
    PublicLinkSettings, ReceivedInvitation, Role, SavedLink, SavedLinkToken, SharedWithMe,
};
pub use storage::StorageTarget;
pub use thumbnails::{THUMBNAILS_BATCH, ThumbnailLocation};
pub use upload::{
    BLOCKS_PER_REQUEST, BlockUploadRequest, CommitRevision, CreateFileDraft, FileDraft,
    NewSmallFile, NewSmallRevision, SMALL_FILE_LIMIT, UploadedBlock, VerificationData,
    encode_token, intended_upload_size,
};
pub use versions::FileVersion;
