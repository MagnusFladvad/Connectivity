//! What is particular to a service, in words. Everything else here must fit any
//! service, so a new one needs its sentences in this file, its facts in
//! [`Service`] and its sign-in in the hub.

use accounts_client::Service;

/// What an app may do after a sign-in on the service's page.
pub(crate) fn access(service: Service) -> &'static str {
    match service {
        Service::Proton => "Proton has no smaller access for apps like these.",
        Service::ICloud => "iCloud has no smaller access for apps like these.",
    }
}

/// What becomes of the password that is typed here.
pub(crate) fn password_use(service: Service) -> &'static str {
    match service {
        Service::Proton => "Proton gets a proof of your password, not the password itself.",
        Service::ICloud => "No password is typed here.",
    }
}

/// When to sign in on the service's page.
pub(crate) fn why_its_page(service: Service) -> &'static str {
    match service {
        Service::Proton => "A security key works only on the Proton page in your browser.",
        Service::ICloud => "There is no sign-in on a page of iCloud.",
    }
}

/// What the user can do on the service's sign-in page.
pub(crate) fn sign_in_page(service: Service) -> &'static str {
    match service {
        Service::Proton => {
            "Name and password, code, security key, recovery code, second password, QR code and a \
             forgotten password."
        }
        Service::ICloud => "Sign in to iCloud in your browser.",
    }
}

/// What is changed at the service, and not here.
pub(crate) fn settings_there(service: Service) -> &'static str {
    match service {
        Service::Proton => {
            "Password, two-factor authentication, sessions, recovery, plan, preferences and import."
        }
        Service::ICloud => "Everything about the account itself.",
    }
}
