//! The services Drive has, and nothing else about them. A new one gets a module
//! of its own that implements [`DriveService`], and a line in each match here.

use std::path::PathBuf;
use std::sync::Arc;

use accounts_client::{AccountId, Accounts, Service};

use crate::{DriveService, Problem, Proton, proton};

/// What a service may need to open an account.
pub(crate) struct Opening<'a> {
    pub accounts: &'a Accounts,
    pub account: &'a AccountId,
    /// Names this install.
    pub client_uid: &'a str,
    /// Where it can keep what search uses.
    pub index: PathBuf,
}

/// Opens an account's files.
pub(crate) async fn open(
    service: Service,
    with: Opening<'_>,
) -> Result<Arc<dyn DriveService>, Problem> {
    match service {
        Service::Proton => {
            let (api, keys) = with.accounts.proton(with.account).await?;
            let files = Proton::open(api, &keys, with.client_uid, Some(with.index)).await?;
            Ok(Arc::new(files))
        }
        Service::ICloud => Err(Problem::Other(
            "Drive can't use iCloud accounts yet.".to_owned(),
        )),
    }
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
