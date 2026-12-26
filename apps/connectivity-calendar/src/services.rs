//! What the app knows about each service. Everything else in it is the same
//! for all of them: a new service has its own [`CalendarService`], and a line
//! in each `match` here.

use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts, Service};

use crate::proton::Proton;
use crate::{CalendarService, Problem};

/// Opens an account's calendars.
pub(crate) async fn open(
    accounts: &Accounts,
    account: &AccountInfo,
) -> Result<Arc<dyn CalendarService>, Problem> {
    match account.service {
        Service::Proton => {
            let (api, keys) = accounts.proton(&account.id).await?;
            Ok(Arc::new(Proton::new(api, keys)))
        }
    }
}

/// The service's own page for calendars.
pub(crate) fn website(service: Service) -> &'static str {
    match service {
        Service::Proton => "https://calendar.proton.me/",
    }
}
