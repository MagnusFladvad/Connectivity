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
                    name: computer.old_name.unwrap_or_else(|| root.name.clone()),
                    id: computer.id,
                    root: computer.root_id,
                    system: computer.system,
                    last_sync: computer.last_sync,
                })
            })
            .collect())
    }
}
