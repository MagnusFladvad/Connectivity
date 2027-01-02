//! Checks what our own Rust code can read from a service with the login that
//! the user's browser holds. Only reads.
//!
//! `web-login-probe icloud | onedrive` reads each service once.
//! `web-login-probe google <number>` is for the account at `/u/<number>/`.
//! `web-login-probe signed-out` asks iCloud without any login.

mod caller;
mod google;
mod icloud;
mod onedrive;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["signed-out"] => icloud::signed_out(),
        ["icloud"] => icloud::read(),
        ["onedrive"] => onedrive::read(),
        ["google", number] => google::read(number),
        _ => println!("signed-out | icloud | onedrive | google <number>"),
    }
}
