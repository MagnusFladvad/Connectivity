//! Computers that sync folders to the drive ("devices"), and their shares.

use serde::{Deserialize, Serialize};

use crate::{AddressId, ApiClient, ApiError, LinkId, ShareId, VolumeId};

/// The system a computer runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputerSystem {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Linux.
    Linux,
    /// A system this version doesn't know.
    Other,
}

/// A computer in the account's list.
#[derive(Clone, Debug)]
pub struct Computer {
    /// Its ID.
    pub id: String,
    /// The volume its folders are in.
    pub volume_id: VolumeId,
    /// The share that holds the key to its folders.
    pub share_id: ShareId,
    /// The folder that holds its synced folders.
    pub root_id: LinkId,
    /// Its system.
    pub system: ComputerSystem,
    /// When it last synced (Unix time).
    pub last_sync: Option<i64>,
    /// The name older Proton apps stored unencrypted. Newer ones use the
    /// encrypted name of the root folder instead.
    pub old_name: Option<String>,
}

/// A share: the way into a tree of files for whoever has its key.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Share {
    /// The share.
    #[serde(rename = "ShareID")]
    pub share_id: ShareId,
    /// The volume it's in.
    #[serde(rename = "VolumeID")]
    pub volume_id: VolumeId,
    /// The file or folder it opens.
    #[serde(rename = "LinkID")]
    pub link_id: LinkId,
    /// Who made it (and signed its passphrase).
    #[serde(rename = "Creator")]
    pub creator_email: String,
    /// Armored share key.
    pub key: String,
    /// The share key's passphrase, encrypted to the address key.
    pub passphrase: String,
    /// The creator's signature over the passphrase.
    pub passphrase_signature: String,
    /// The address the passphrase is encrypted to, if the account owns it.
    #[serde(rename = "AddressID")]
    pub address_id: Option<AddressId>,
    /// This account's memberships of it.
    #[serde(default)]
    pub memberships: Vec<ShareMembership>,
}

/// This account's membership of a share.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShareMembership {
    /// The membership.
    #[serde(rename = "MemberID")]
    pub member_id: String,
}

/// A computer to add: its share, and the folder for its synced folders.
#[derive(Clone, Debug)]
pub struct NewComputer {
    /// The share's half.
    pub share: NewComputerShare,
    /// The folder's half.
    pub folder: NewComputerFolder,
}

/// The share of a [`NewComputer`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewComputerShare {
    /// The address that signs.
    #[serde(rename = "AddressID")]
    pub address_id: AddressId,
    /// Its key.
    #[serde(rename = "AddressKeyID")]
    pub address_key_id: String,
    /// Armored share key.
    pub key: String,
    /// Its passphrase, encrypted to the address key.
    pub passphrase: String,
    /// Signature over the passphrase.
    pub passphrase_signature: String,
}

/// The top folder of a [`NewComputer`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NewComputerFolder {
    /// The computer's name, encrypted to the share key.
    pub name: String,
    /// Armored node key.
    pub node_key: String,
    /// Its passphrase, encrypted to the share key.
    pub node_passphrase: String,
    /// Signature over the passphrase.
    pub node_passphrase_signature: String,
    /// The key for its children's name hashes.
    pub node_hash_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MadeDevice {
    #[serde(rename = "DeviceID")]
    device_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MadeComputer {
    device: MadeDevice,
}

#[derive(Deserialize)]
struct Empty {}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedDevice {
    #[serde(rename = "DeviceID")]
    device_id: String,
    #[serde(rename = "VolumeID")]
    volume_id: VolumeId,
    #[serde(rename = "Type")]
    system: u8,
    last_sync_time: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedShare {
    #[serde(rename = "ShareID")]
    share_id: ShareId,
    #[serde(rename = "LinkID")]
    link_id: LinkId,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listed {
    device: ListedDevice,
    share: ListedShare,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedComputers {
    devices: Vec<Listed>,
}

impl ApiClient {
    /// `GET drive/devices`: the computers that sync to the drive.
    pub async fn computers(&self) -> Result<Vec<Computer>, ApiError> {
        let listed: ListedComputers = self.get("drive/devices").await?;
        Ok(listed
            .devices
            .into_iter()
            .map(|Listed { device, share }| Computer {
                id: device.device_id,
                volume_id: device.volume_id,
                share_id: share.share_id,
                root_id: share.link_id,
                system: match device.system {
                    1 => ComputerSystem::Windows,
                    2 => ComputerSystem::MacOs,
                    3 => ComputerSystem::Linux,
                    _ => ComputerSystem::Other,
                },
                last_sync: device.last_sync_time,
                old_name: share.name.filter(|name| !name.is_empty()),
            })
            .collect())
    }

    /// `POST drive/devices`: adds a Linux computer. Returns its ID.
    pub async fn create_computer(&self, computer: &NewComputer) -> Result<String, ApiError> {
        let body = serde_json::json!({
            "Device": { "Type": 3, "SyncState": 0 },
            "Share": computer.share,
            "Link": computer.folder,
        });
        let made: MadeComputer = self.post("drive/devices", &body).await?;
        Ok(made.device.device_id)
    }

    /// `PUT drive/devices/{id}`: clears the unencrypted name an older app gave
    /// a computer. Its name is the encrypted name of its root folder.
    pub async fn clear_old_computer_name(&self, id: &str) -> Result<(), ApiError> {
        let body = serde_json::json!({ "Share": { "Name": "" } });
        let _: Empty = self.put(&format!("drive/devices/{id}"), &body).await?;
        Ok(())
    }

    /// `DELETE drive/devices/{id}`: removes a computer and what it synced from
    /// the drive. The files on the computer itself stay.
    pub async fn remove_computer(&self, id: &str) -> Result<(), ApiError> {
        let _: Empty = self.delete(&format!("drive/devices/{id}")).await?;
        Ok(())
    }

    /// `GET drive/shares/{share}`: a share and its locked key.
    pub async fn share(&self, share: &ShareId) -> Result<Share, ApiError> {
        self.get(&format!("drive/shares/{share}")).await
    }
}
