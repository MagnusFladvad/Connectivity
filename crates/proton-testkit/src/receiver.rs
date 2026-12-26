//! Someone the test account shares with: a real account that only receives.
//!
//! It answers invitations from the tests and reads what they share. It is
//! never listed, written to or synced: everything here takes the ID of
//! something a test made, and there is no way to the account's other items.

use accounts_client::{Accounts, App};
use proton_drive::{Drive, DriveError, Node, ReceivedInvitation, SharedWithMe};

use crate::TestAccount;

const VARIABLE: &str = "CONNECTIVITY_TEST_RECEIVER";

/// The receiver's address, if one is named. Its owner agreed to get the tests'
/// invitations by email.
#[must_use]
pub fn receiver_address() -> Option<String> {
    let address = std::env::var(VARIABLE).ok();
    if address.is_none() {
        eprintln!("NOT TESTED: {VARIABLE} names nobody to share with");
    }
    address
}

/// The account that receives.
pub struct Receiver(Drive);

impl Receiver {
    /// Finds the account in Connectivity. Reads its keys and nothing else.
    ///
    /// # Panics
    ///
    /// If it isn't signed in, or is the test account itself.
    pub async fn find(address: &str, sender: &TestAccount) -> Self {
        assert_ne!(
            address, sender.info.email,
            "the receiver is another account"
        );
        let accounts = Accounts::connect(App::Drive)
            .await
            .expect("the Connectivity app is installed");
        let info = accounts
            .list()
            .await
            .expect("lists the accounts")
            .into_iter()
            .find(|account| account.email == address)
            .expect("the receiver is signed in, and Drive may use it");
        let receiver = TestAccount { accounts, info };
        Self(receiver.drive().await)
    }

    /// Reads one invitation from a test.
    pub async fn invitation(&self, id: &str) -> Result<ReceivedInvitation, DriveError> {
        self.0.received_invitation(id).await
    }

    /// Accepts one invitation from a test.
    pub async fn accept(&self, id: &str) -> Result<(), DriveError> {
        self.0.accept_invitation(id).await
    }

    /// Declines one invitation from a test.
    pub async fn decline(&self, id: &str) -> Result<(), DriveError> {
        self.0.decline_invitation(id).await
    }

    /// Opens one item that a test shares.
    pub async fn open(&self, item: &SharedWithMe) -> Result<Received, DriveError> {
        Ok(Received(self.0.open_shared(item).await?))
    }
}

/// A shared item, to read only.
pub struct Received(Drive);

impl Received {
    /// The item itself.
    #[must_use]
    pub fn item(&self) -> &Node {
        self.0.root()
    }

    /// What is in it.
    pub async fn inside(&self) -> Result<Vec<Node>, DriveError> {
        Ok(self.0.list_folder(&self.0.root().link_id).await?.nodes)
    }

    /// The content of a file in it, and whether its signature checks out.
    pub async fn read(&self, file: &Node) -> Result<(Vec<u8>, bool), DriveError> {
        let mut content = Vec::new();
        let report = self.0.download(file, &mut content).await?;
        Ok((content, report.verification.is_valid()))
    }
}
