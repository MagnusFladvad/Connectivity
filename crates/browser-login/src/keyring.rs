//! The password that a Chromium browser keeps in the keyring. Only its own
//! entry is read, and nothing is written.

use zeroize::Zeroizing;

/// The passwords that an entry was found with.
pub(crate) type Passwords = Vec<Zeroizing<String>>;

/// What a browser's password is filed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SafeStorage {
    /// The `application` attribute in the Secret Service.
    pub application: &'static str,
    /// The folder in `KWallet`.
    pub folder: &'static str,
    /// The entry in that folder.
    pub entry: &'static str,
}

// Chromium: `components/os_crypt/sync/key_storage_linux.cc`.
pub(crate) const CHROME: SafeStorage = SafeStorage {
    application: "chrome",
    folder: "Chrome Keys",
    entry: "Chrome Safe Storage",
};
pub(crate) const CHROMIUM: SafeStorage = SafeStorage {
    application: "chromium",
    folder: "Chromium Keys",
    entry: "Chromium Safe Storage",
};
// brave-core: the patch of `freedesktop_secret_key_provider.h`.
pub(crate) const BRAVE: SafeStorage = SafeStorage {
    application: "brave",
    folder: "Brave Keys",
    entry: "Brave Safe Storage",
};

/// The passwords for an entry, none if there is no such entry, or `Err` if the
/// keyring is locked or refuses. It blocks.
#[cfg(target_os = "linux")]
pub(crate) fn passwords(wanted: SafeStorage) -> Result<Passwords, ()> {
    // A thread of its own, since the caller may be inside a runtime.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(drop)?;
                runtime.block_on(async {
                    let found = secret_service(wanted).await?;
                    if found.is_empty() {
                        kwallet(wanted).await
                    } else {
                        Ok(found)
                    }
                })
            })
            .join()
            .unwrap_or(Err(()))
    })
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn passwords(_: SafeStorage) -> Result<Passwords, ()> {
    Err(())
}

#[cfg(target_os = "linux")]
async fn secret_service(wanted: SafeStorage) -> Result<Passwords, ()> {
    use oo7::dbus::Service;

    let mut found = Passwords::new();
    // Without a Secret Service, `KWallet` may still have it.
    let Ok(service) = Service::new().await else {
        return Ok(found);
    };
    // Not `default_collection`, which would make one.
    let Ok(Some(collection)) = service.with_alias(Service::DEFAULT_COLLECTION).await else {
        return Ok(found);
    };
    for schema in [
        "chrome_libsecret_os_crypt_password_v2",
        "chrome_libsecret_os_crypt_password_v1",
    ] {
        let attributes = [("xdg:schema", schema), ("application", wanted.application)];
        for item in collection.search_items(&attributes).await.map_err(drop)? {
            if item.is_locked().await.map_err(drop)? {
                item.unlock(None).await.map_err(drop)?;
            }
            let secret = item.secret().await.map_err(drop)?;
            let password = std::str::from_utf8(secret.as_bytes()).map_err(drop)?;
            found.push(Zeroizing::new(password.to_owned()));
        }
    }
    Ok(found)
}

/// `KWallet`'s own interface, for a computer where it is no Secret Service.
#[cfg(target_os = "linux")]
async fn kwallet(wanted: SafeStorage) -> Result<Passwords, ()> {
    const APP: &str = "Connectivity";
    const INTERFACE: Option<&str> = Some("org.kde.KWallet");

    let Ok(connection) = zbus::Connection::session().await else {
        return Ok(Passwords::new());
    };
    for (service, path) in [
        ("org.kde.kwalletd6", "/modules/kwalletd6"),
        ("org.kde.kwalletd5", "/modules/kwalletd5"),
    ] {
        let service = Some(service);
        let Ok(reply) = connection
            .call_method(service, path, INTERFACE, "networkWallet", &())
            .await
        else {
            // Not there.
            continue;
        };
        let wallet: String = reply.body().deserialize().map_err(drop)?;
        let handle: i32 = connection
            .call_method(service, path, INTERFACE, "open", &(wallet, 0_i64, APP))
            .await
            .and_then(|reply| reply.body().deserialize())
            .map_err(drop)?;
        if handle < 0 {
            return Err(());
        }
        let password = connection
            .call_method(
                service,
                path,
                INTERFACE,
                "readPassword",
                &(handle, wanted.folder, wanted.entry, APP),
            )
            .await
            .and_then(|reply| reply.body().deserialize::<String>())
            .map(Zeroizing::new);
        // The wallet stays open for other programs.
        let _ = connection
            .call_method(service, path, INTERFACE, "close", &(handle, false, APP))
            .await;
        let password = password.map_err(drop)?;
        // A missing entry is answered with an empty password.
        return Ok((!password.is_empty())
            .then_some(password)
            .into_iter()
            .collect());
    }
    Ok(Passwords::new())
}
