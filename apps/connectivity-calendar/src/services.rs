//! What the app knows about each service. Everything else in it is the same
//! for all of them: a new service has its own [`CalendarService`], and a line
//! in each `match` here.

use std::sync::Arc;

use accounts_client::{AccountInfo, Accounts, Service};
use app_core::Open;
use async_trait::async_trait;

use crate::proton::Proton;
use crate::{CalendarService, Problem};

/// Opens an account's calendars.
pub struct Calendars;

#[async_trait]
impl Open for Calendars {
    type Service = dyn CalendarService;
    type Problem = Problem;

    async fn open(
        &self,
        accounts: &Accounts,
        account: &AccountInfo,
    ) -> Result<Arc<dyn CalendarService>, Problem> {
        match account.service {
            Service::Proton => {
                let (api, keys) = accounts.proton(&account.id).await?;
                Ok(Arc::new(Proton::new(api, keys, account.email.clone())))
            }
            Service::ICloud => Err(Problem::other(
                "Calendar can't use iCloud accounts yet.".to_owned(),
            )),
        }
    }
}
