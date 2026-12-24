//! A fake Proton to run the apps against by hand, with an account that has
//! real keys and an empty drive. It prints its address and then reads
//! commands: `approve <sign-in link>` signs in as the browser would, `block`
//! makes the next call ask for a human check, and `end` ends every session.
//!
//! `CONNECTIVITY_TEST_PROTON=<address> CONNECTIVITY_SECRETS=files connectivity-accounts`

use proton_fake::Fault;
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let fake = proton_testkit::start().await;
    println!("{}", fake.base_url());
    let mut commands = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = commands.next_line().await? {
        match line.split_once(' ').unwrap_or((&line, "")) {
            ("approve", link) => proton_testkit::approve_sign_in(&fake, link),
            ("block", _) => fake.inject(Fault::ApiError {
                path: "core/v4/users".to_owned(),
                status: 422,
                code: 9001,
            }),
            ("end", _) => fake.revoke_sessions(),
            _ => println!("approve <sign-in link>, block or end"),
        }
    }
    Ok(())
}
