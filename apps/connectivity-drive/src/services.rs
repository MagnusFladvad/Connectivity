//! The services Drive has, and nothing else about them. A new one gets a module
//! of its own that implements [`DriveService`], and a line in each match here.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use accounts_client::{AccountInfo, Accounts, Service};
use app_core::Open;
use app_core::files::write_private;
use async_trait::async_trait;

use crate::{DriveService, Problem, Proton, proton};

/// Opens an account's files.
pub struct Drives {
    /// The app's folder: for the name of this install, and for what search
    /// uses.
    folder: PathBuf,
    naming: Mutex<()>,
}

impl Drives {
    /// One that keeps what it needs in `folder`.
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            naming: Mutex::default(),
        }
        Service::ICloud => Err(Problem::Other(
            "Drive can't use iCloud accounts yet.".to_owned(),
        )),
    }

    /// Names this install to the service, so that uploads it left behind can
    /// be told from those of another device.
    fn client_uid(&self) -> Result<String, Problem> {
        // One at a time, or two accounts opened at once would make two names.
        let _alone = self.naming.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.folder.join("install-id");
        if let Ok(known) = std::fs::read_to_string(&file)
            && !known.trim().is_empty()
        {
            return Ok(known.trim().to_owned());
        }
        let new = format!("{:032x}", rand::random::<u128>());
        write_private(&file, new.as_bytes())?;
        Ok(new)
    }
}

#[async_trait]
impl Open for Drives {
    type Service = dyn DriveService;
    type Problem = Problem;

    async fn open(
        &self,
        accounts: &Accounts,
        account: &AccountInfo,
    ) -> Result<Arc<dyn DriveService>, Problem> {
        match account.service {
            Service::Proton => {
                let (api, keys) = accounts.proton(&account.id).await?;
                let index = self.folder.join(format!("index-{}.json", account.id));
                let files = Proton::open(api, &keys, &self.client_uid()?, Some(index)).await?;
                Ok(Arc::new(files))
            }
        }
    }
}

/// The account that a file in the app's folder keeps the search index of.
pub(crate) fn index_of(file: &str) -> Option<&str> {
    file.strip_prefix("index-")?.strip_suffix(".json")
}

/// The service's own page for files.
pub(crate) fn website(service: Service) -> &'static str {
    match service {
        Service::Proton => proton::WEBSITE,
        Service::ICloud => Service::ICloud.website(),
    }
}

/// What not every service has. The app shows it only for accounts that have it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feature {
    /// Computers whose folders are in the account.
    Computers,
    /// Older versions of files.
    Versions,
}

/// Whether accounts of a service have this.
pub(crate) fn has(service: Service, feature: Feature) -> bool {
    match service {
        Service::Proton => matches!(feature, Feature::Computers | Feature::Versions),
        Service::ICloud => false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use accounts_client::Service;

    /// The files under `folder` that name a service, except a service's own.
    fn naming(folder: &Path, found: &mut Vec<String>) {
        // `lib.rs` has the words that desktops search for.
        let mut own: Vec<String> = ["services.rs", "lib.rs", "testing.rs"]
            .map(str::to_owned)
            .into();
        own.extend(Service::ALL.iter().map(|s| s.name().to_lowercase()));
        for entry in std::fs::read_dir(folder).expect("the folder is there") {
            let path = entry.expect("it can be read").path();
            let name = path.file_name().expect("a name").to_string_lossy();
            if own.iter().any(|own| *own == name) {
                continue;
            }
            if path.is_dir() {
                naming(&path, found);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let text = text.to_lowercase();
                // Made-up addresses in tests.
                let text = text.replace("@proton.example", "");
                for service in Service::ALL {
                    if text.contains(&service.name().to_lowercase()) {
                        found.push(format!("{} names {}", path.display(), service.name()));
                    }
                }
            }
        }
    }

    #[test]
    fn the_shared_code_names_no_service() {
        let mut found = Vec::new();
        naming(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert!(found.is_empty(), "{found:#?}");
    }
}
