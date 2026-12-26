//! The MCP server's tools. An assistant can see and set up accounts, but it
//! can't sign in for the user, sign out or resume a paused account: those need
//! the user, who has to look at the account in the browser first.

use accounts_client::{AccountId, AccountInfo, Accounts, App};
use app_mcp::{Kind, Tool, Tools};
use async_trait::async_trait;
use serde_json::{Value, json};

use crate::words;

/// The tools of Connectivity.
pub struct AccountTools;

fn account_argument() -> Value {
    json!({ "type": "string", "description": "The account's id from list_accounts" })
}

fn app_argument() -> Value {
    json!({ "type": "string", "enum": App::USERS })
}

fn described(account: &AccountInfo) -> Value {
    json!({
        "id": account.id,
        "service": account.service.name(),
        "name": account.name,
        "address": account.email,
        "state": words::state(account.service, account.state),
        "usable": account.state == account_guard::State::Active,
        "apps": account.apps,
        "default_for": account.default_for,
        "in_combined_views": account.in_combined,
        "used_bytes": account.profile.used_space,
        "all_bytes": account.profile.max_space,
    })
}

/// A required argument. The server has checked that it's there.
fn argument<T: serde::de::DeserializeOwned>(arguments: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(arguments[name].clone()).map_err(|error| format!("{name}: {error}"))
}

#[async_trait]
impl Tools for AccountTools {
    fn name(&self) -> &'static str {
        "connectivity"
    }

    fn title(&self) -> &'static str {
        "Connectivity"
    }

    fn instructions(&self) -> &'static str {
        "The accounts the user signed in to for the Connectivity apps. An account that is not \
         usable is paused to protect it, or needs a new sign-in: tell the user, who resumes it or \
         signs in in Connectivity. Never try to work around a pause."
    }

    fn list(&self) -> Vec<Tool> {
        vec![
            Tool::new(
                "list_accounts",
                Kind::Reads,
                "The accounts, whether they can be used, and which apps use them.",
                json!({}),
                &[],
            ),
            Tool::new(
                "get_account_history",
                Kind::Reads,
                "When and why an account was paused or signed out, oldest first.",
                json!({ "account": account_argument() }),
                &["account"],
            ),
            Tool::new(
                "rename_account",
                Kind::Changes,
                "Changes what the apps call an account. Nothing changes at the service.",
                json!({ "account": account_argument(), "name": { "type": "string" } }),
                &["account", "name"],
            ),
            Tool::new(
                "set_app_access",
                Kind::Changes,
                "Lets an app use an account, or not.",
                json!({
                    "account": account_argument(),
                    "app": app_argument(),
                    "allowed": { "type": "boolean" },
                }),
                &["account", "app", "allowed"],
            ),
            Tool::new(
                "set_default_account",
                Kind::Changes,
                "Chooses the account an app uses for new things.",
                json!({ "account": account_argument(), "app": app_argument() }),
                &["account", "app"],
            ),
            Tool::new(
                "set_combined_views",
                Kind::Changes,
                "Shows an account in views of several accounts together, or not.",
                json!({ "account": account_argument(), "shown": { "type": "boolean" } }),
                &["account", "shown"],
            ),
            Tool::new(
                "pause_account",
                Kind::Changes,
                "Stops every app from using an account. Only the user can resume it.",
                json!({ "account": account_argument() }),
                &["account"],
            ),
        ]
    }

    async fn call(&self, tool: &str, arguments: &Value) -> Result<Value, String> {
        run(tool, arguments).await
    }
}

async fn run(tool: &str, arguments: &Value) -> Result<Value, String> {
    let accounts = Accounts::connect(App::Accounts)
        .await
        .map_err(|failure| failure.to_string())?;
    if tool == "list_accounts" {
        let listed = accounts.list().await.map_err(|f| f.to_string())?;
        let listed: Vec<Value> = listed.iter().map(described).collect();
        return Ok(json!({ "accounts": listed }));
    }
    let account: AccountId = argument(arguments, "account")?;
    let done = match tool {
        "get_account_history" => {
            let events = accounts
                .history(&account)
                .await
                .map_err(|f| f.to_string())?;
            let listed = accounts.list().await.map_err(|f| f.to_string())?;
            let service = listed
                .iter()
                .find(|listed| listed.id == account)
                .ok_or("The account is gone.")?
                .service;
            let lines: Vec<String> = events
                .iter()
                .map(|event| words::event(service, event))
                .collect();
            return Ok(json!({ "history": lines }));
        }
        "rename_account" => {
            let name: String = argument(arguments, "name")?;
            accounts.set_name(&account, &name).await
        }
        "set_app_access" => {
            let app = argument(arguments, "app")?;
            let allowed = argument(arguments, "allowed")?;
            accounts.set_access(&account, app, allowed).await
        }
        "set_default_account" => {
            accounts
                .set_default(argument(arguments, "app")?, &account)
                .await
        }
        "set_combined_views" => {
            accounts
                .set_combined(&account, argument(arguments, "shown")?)
                .await
        }
        "pause_account" => accounts.pause(&account).await,
        other => return Err(format!("There is no tool {other}.")),
    };
    done.map_err(|failure| failure.to_string())?;
    Ok(json!({ "done": true }))
}
