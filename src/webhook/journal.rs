//! A cursor and the remaining deliveries for one JMAP page form one atomic record.
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use acton_service::prelude::{anyhow, tokio};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::jmap::EmailId;

#[derive(Clone, Copy, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub(super) enum Kind {
    Received,
    Updated,
    Deleted,
}

impl Kind {
    pub(super) fn event(self) -> &'static str {
        match self {
            Self::Received => "email.received",
            Self::Updated => "email.updated",
            Self::Deleted => "email.deleted",
        }
    }
}

#[derive(Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub(super) struct Delivery {
    pub kind: Kind,
    pub id: EmailId,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Checkpoint {
    pub state: String,
    pub pending: VecDeque<Delivery>,
}

impl Checkpoint {
    pub(super) fn page(
        state: &str,
        created: &[String],
        updated: &[String],
        destroyed: &[String],
    ) -> Self {
        let mut seen = HashSet::new();
        let mut pending = VecDeque::new();
        for (kind, ids) in [
            (Kind::Received, created),
            (Kind::Updated, updated),
            (Kind::Deleted, destroyed),
        ] {
            for id in ids {
                if seen.insert((kind, id)) {
                    pending.push_back(Delivery {
                        kind,
                        id: EmailId::from(id.as_str()),
                    });
                }
            }
        }
        Self {
            state: state.to_owned(),
            pending,
        }
    }
}

pub(super) struct Journal {
    path: PathBuf,
    scope: String,
    lock: std::sync::Arc<File>,
}

impl Journal {
    pub(super) fn open(
        dir: &Path,
        source: &str,
        account: &str,
        target: &str,
    ) -> anyhow::Result<Self> {
        let scope = hex::encode(Sha256::digest(serde_json::to_vec(&(
            source, account, target,
        ))?));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(dir)?;
        let lock = File::options()
            .create(true)
            .append(true)
            .open(dir.join(format!("{scope}.lock")))?;
        lock.try_lock()?;
        Ok(Self {
            path: dir.join(format!("{scope}.json")),
            scope,
            lock: lock.into(),
        })
    }

    pub(super) fn key(&self, state: &str, delivery: &Delivery) -> serde_json::Result<String> {
        let bytes = serde_json::to_vec(&(&self.scope, state, delivery.kind.event(), &delivery.id))?;
        Ok(hex::encode(Sha256::digest(bytes)))
    }

    pub(super) fn load(&self) -> anyhow::Result<Option<Checkpoint>> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) async fn save(&self, checkpoint: &Checkpoint) -> anyhow::Result<()> {
        let bytes = serde_json::to_vec(checkpoint)?;
        let path = self.path.clone();
        let lock = self.lock.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = lock;
            write_atomic(&path, &bytes)
        })
        .await??;
        Ok(())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // The exclusive lock permits cleanup of a partial write left by a crash.
    let temporary = path.with_extension("tmp");
    if let Err(error) = fs::remove_file(&temporary)
        && error.kind() != ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.create_new(true).write(true).open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn checkpoint_is_private_scoped_and_exclusive() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let open = |account, target| Journal::open(dir.path(), "source", account, target);
        let journal = open("account", "sensitive-url")?;
        assert!(open("account", "sensitive-url").is_err());
        assert!(journal.load()?.is_none());
        let page = Checkpoint::page("s1", &["id".into()], &[], &[]);
        journal.save(&page).await?;
        assert!(open("other", "sensitive-url")?.load()?.is_none());
        assert!(open("account", "other")?.load()?.is_none());
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&journal.path)?)?;
        assert_eq!(
            value,
            serde_json::json!({
                "state": "s1", "pending": [{"id":"id", "kind":"Received"}]
            })
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&journal.path)?.permissions().mode() & 0o777,
                0o600
            );
        }
        fs::write(journal.path.with_extension("tmp"), b"incomplete")?;
        journal.save(&page).await?;
        fs::write(&journal.path, b"incomplete")?;
        assert!(journal.load().is_err());
        Ok(())
    }

    #[test]
    fn duplicate_ids_collapse_within_one_change_only() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let journal = Journal::open(dir.path(), "source", "account", "target")?;
        let page = Checkpoint::page("s1", &["id".into(), "id".into()], &["id".into()], &[]);
        assert_eq!(page.pending.len(), 2);
        let first = journal.key(&page.state, &page.pending[0])?;
        assert_ne!(first, journal.key(&page.state, &page.pending[1])?);
        assert_ne!(first, journal.key("s2", &page.pending[0])?);
        Ok(())
    }
}
