//! A sign-in with the password, step by step. The password is only here, and is
//! wiped when the sign-in ends. Proton gets each answer once: only the user
//! tries again.

use account_guard::Refusal;
use accounts_client::{AccountId, Failure, Service, SignInState, Typed, Way};
use proton_api::{ApiClient, HumanCheck};
use proton_auth::{AuthError, KeyPassphrases, SIGN_IN_TIMEOUT, SignedIn, sign_in_with_password};
use tokio::sync::mpsc;

use crate::hub::{Hub, from_api, sign_in_failed};

/// How often one sign-in lets the user answer the same question.
const TRIES: usize = 3;

/// The user of a sign-in, who is asked for what it needs.
pub struct PasswordUser {
    /// The sign-in.
    pub id: String,
    /// What the user types.
    pub answers: mpsc::Receiver<Typed>,
}

impl PasswordUser {
    /// Asks the user, and waits.
    async fn ask(&mut self, hub: &Hub, question: SignInState) -> Result<Typed, Failure> {
        if !hub.show_sign_in(&self.id, question) {
            return Err(Failure::Gone);
        }
        match tokio::time::timeout(SIGN_IN_TIMEOUT, self.answers.recv()).await {
            Ok(answer) => answer.ok_or(Failure::Gone),
            Err(_) => Err(Failure::Service("The time ran out.".to_owned())),
        }
    }
}

/// Signs in, and adds the account.
pub async fn sign_in(
    hub: &Hub,
    mut user: PasswordUser,
    address: &str,
    password: Typed,
) -> Result<AccountId, Failure> {
    let (api, signed_in) = prove(hub, &mut user, address, &password).await?;
    let added = finish(hub, &mut user, &api, signed_in, password).await;
    if added.is_err() {
        // Nobody could use the session any more.
        let _ = api.logout().await;
    }
    added
}

/// Proves the password to Proton. If Proton wants to know that a person is
/// there, the user answers that on Proton's page.
async fn prove(
    hub: &Hub,
    user: &mut PasswordUser,
    address: &str,
    password: &Typed,
) -> Result<(ApiClient, SignedIn), Failure> {
    let mut check: Option<HumanCheck> = None;
    for _ in 0..TRIES {
        let api = hub.sign_in_client(Service::Proton, Way::Password)?;
        let error = match sign_in_with_password(&api, address, &password.0, check.as_ref()).await {
            Ok(signed_in) => return Ok((api, signed_in)),
            Err(error) => error,
        };
        check = match &error {
            AuthError::Api(error) => error.human_check(),
            _ => None,
        };
        let Some(check) = &check else {
            return Err(sign_in_failed(error));
        };
        let url = check.url();
        user.ask(hub, SignInState::HumanCheck { url }).await?;
    }
    Err(Failure::Service(
        "Proton still wants to know that you are a person. Try again later.".to_owned(),
    ))
}

/// The second step if there is one, the keys, and the account.
async fn finish(
    hub: &Hub,
    user: &mut PasswordUser,
    api: &ApiClient,
    signed_in: SignedIn,
    password: Typed,
) -> Result<AccountId, Failure> {
    if signed_in.second_step.is_needed() {
        if !signed_in.second_step.takes_code() {
            return Err(Failure::Service(
                "The second step of this account is a security key, which works only on the \
                 Proton page. Mail and Calendar can't use this account yet."
                    .to_owned(),
            ));
        }
        give_code(hub, user, api).await?;
    }
    let salts = api.key_salts().await.map_err(from_api)?;
    let owner = api.user().await.map_err(from_api)?;
    let addresses = api.addresses().await.map_err(from_api)?;
    let mut key_password = (!signed_in.has_second_password).then_some(password);
    let mut wrong = false;
    for _ in 0..TRIES {
        let typed = match key_password.take() {
            Some(password) => password,
            None => user.ask(hub, SignInState::SecondPassword { wrong }).await?,
        };
        let passphrases =
            KeyPassphrases::from_password(&salts, &typed.0).map_err(sign_in_failed)?;
        // Opens them here, without asking Proton.
        match proton_auth::unlock(&owner, &addresses, &passphrases) {
            Ok(_) => {
                let session = api.session().ok_or(Refusal::SignIn)?;
                return hub
                    .add(Way::Password, session, &owner, &addresses, passphrases)
                    .await;
            }
            Err(AuthError::KeysLocked) if signed_in.has_second_password => wrong = true,
            Err(error) => return Err(sign_in_failed(error)),
        }
    }
    Err(Failure::Service(
        "The second password did not open the account's keys.".to_owned(),
    ))
}

async fn give_code(hub: &Hub, user: &mut PasswordUser, api: &ApiClient) -> Result<(), Failure> {
    for tried in 0..TRIES {
        let wrong = tried > 0;
        let code = user.ask(hub, SignInState::Code { wrong }).await?;
        let digits: String = code.0.split_whitespace().collect();
        if api.second_step(&digits).await.map_err(from_api)? {
            return Ok(());
        }
    }
    Err(Failure::Service(
        "Proton did not accept the code.".to_owned(),
    ))
}
