//! The computers that sync folders to the drive.

use proton_api::{ComputerSystem, LinkId};

use crate::{Drive, DriveError};

/// A computer with folders in the drive.
#[derive(Clone, Debug)]
pub struct Computer {
    /// Its ID.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The folder that holds its synced folders; list it as any other.
    pub root: LinkId,
    /// Its system.
    pub system: ComputerSystem,
    /// When it last synced (Unix time).
    pub last_sync: Option<i64>,
    /// An older app stored its name unencrypted.
    old_name: bool,
}

impl Drive {
    /// The computers that sync to the drive. One that can't be opened is left
    /// out, with a warning in the log. Calls: 1, plus one details call and one
    /// call per computer not opened before.
    pub async fn computers(&self) -> Result<Vec<Computer>, DriveError> {
        let mut listed = self.api().computers().await?;
        // A computer in another volume (photos, someone else's) isn't ours to open.
        listed.retain(|computer| computer.volume_id == *self.volume_id());
        for computer in &listed {
            if !self.knows_root(&computer.root_id) {
                let share = self.api().share(&computer.share_id).await?;
                if let Err(error) = self.open_share(&share).await {
                    tracing::warn!(computer = %computer.id, %error, "can't open a computer");
                }
            }
        }
        listed.retain(|computer| self.knows_root(&computer.root_id));
        let roots: Vec<LinkId> = listed.iter().map(|c| c.root_id.clone()).collect();
        let loaded = self.load_nodes(&roots).await?;
        Ok(listed
            .into_iter()
            .filter_map(|computer| {
                let root = loaded
                    .nodes
                    .iter()
                    .find(|node| node.link_id == computer.root_id)?;
                Some(Computer {
                    old_name: computer.old_name.is_some(),
                    name: computer.old_name.unwrap_or_else(|| root.name.clone()),
                    id: computer.id,
                    root: computer.root_id,
                    system: computer.system,
                    last_sync: computer.last_sync,
                })
            })
            .collect())
    }

    /// Gives a computer another name. Calls: 1, or 2 if an older app named it.
    pub async fn rename_computer(
        &self,
        computer: &Computer,
        new_name: &str,
    ) -> Result<(), DriveError> {
        if computer.old_name {
            self.api().clear_old_computer_name(&computer.id).await?;
        }
        let keys = self.link_keys(&computer.root).await?;
        let share_key = self.root_parent_key(&computer.root);
        self.rename_under(&computer.root, new_name, &keys, share_key, None)
            .await
    }

    /// Removes a computer and the copies of its folders from the drive. The
    /// files on the computer itself stay. This can't be undone. Calls: 1.
    pub async fn remove_computer(&self, computer: &Computer) -> Result<(), DriveError> {
        Ok(self.api().remove_computer(&computer.id).await?)
    }
}
