//! Proton refuses a key from the future (`docs/testing.md`). Alone in its
//! file, because it sets the clock of the whole program.

#![allow(
    clippy::large_futures,
    reason = "one test runs at a time, on a stack of its own"
)]

use chrono::{TimeDelta, Utc};
use proton_api::ApiError;
use proton_drive::DriveError;
use proton_testkit::in_test_folder;

/// Why keys are dated by Proton's clock: a computer's may be ahead.
#[tokio::test]
#[ignore = "calls Proton, on the test account"]
async fn a_key_from_the_future_is_refused() {
    in_test_folder(async |drive, folder| {
        drive.create_folder(folder, "now").await.expect("makes");
        let later = Utc::now() + TimeDelta::minutes(1);
        proton_crypto::proton_said(&later.to_rfc2822());
        let refused = drive.create_folder(folder, "later").await;
        let refused = refused.expect_err("a key from the future");
        let DriveError::Api(ApiError::Api {
            status,
            code,
            message,
            ..
        }) = refused
        else {
            panic!("{refused:?}");
        };
        eprintln!("ANSWER a key from the future: HTTP {status}, code {code}, {message}");
    })
    .await;
}
