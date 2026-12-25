//! Identifiers Proton hands out. Each is opaque; newtypes keep them apart.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// Wraps an ID string received from Proton.
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// The ID as sent to Proton.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(
    /// A Drive volume (`VolumeID`).
    VolumeId
);
id_type!(
    /// A share, the entry point into a volume with its own key (`ShareID`).
    ShareId
);
id_type!(
    /// A file or folder (`LinkID`).
    LinkId
);
id_type!(
    /// A version of a file's content (`RevisionID`).
    RevisionId
);
id_type!(
    /// One of the account's email addresses (`AddressID`).
    AddressId
);
id_type!(
    /// A position in an event stream (`EventID`).
    EventId
);
id_type!(
    /// A calendar (`CalendarID`).
    CalendarId
);
id_type!(
    /// An event in a calendar (`ID`).
    CalendarEventId
);
