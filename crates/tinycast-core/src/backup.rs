use crate::notes::NoteDocument;
use crate::quicklinks::Quicklink;
use crate::search::LauncherRankingStore;
use crate::settings::AppSettings;
use crate::snippets::Snippet;
use crate::window_model::WindowLayout;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Portable Windows backup format (replaces macOS AppleArchive `.tinycast` bundle).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TinycastBackupBundle {
    pub schema_version: u32,
    pub platform: String,
    pub exported_at_secs: i64,
    pub settings: AppSettings,
    pub snippets: Vec<Snippet>,
    pub quicklinks: Vec<Quicklink>,
    pub window_layouts: Vec<WindowLayout>,
    pub notes: Vec<NoteDocument>,
    pub ranking: LauncherRankingStore,
}

impl TinycastBackupBundle {
    pub const CURRENT_SCHEMA: u32 = 1;

    pub fn new(
        exported_at_secs: i64,
        settings: AppSettings,
        snippets: Vec<Snippet>,
        quicklinks: Vec<Quicklink>,
        window_layouts: Vec<WindowLayout>,
        notes: Vec<NoteDocument>,
        ranking: LauncherRankingStore,
    ) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA,
            platform: "windows".to_string(),
            exported_at_secs,
            settings,
            snippets,
            quicklinks,
            window_layouts,
            notes,
            ranking,
        }
    }
}

/// Sync ledger for folder/WebDAV/S3/OneDrive sync (replaces Apple CloudKit `CKSyncEngine`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncLedger {
    pub device_id: String,
    pub records: HashMap<String, SyncRecordMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRecordMeta {
    pub key: String,
    pub updated_at_secs: i64,
    pub deleted: bool,
    pub content_hash: String,
}

impl SyncLedger {
    pub fn should_apply_remote(&self, remote: &SyncRecordMeta) -> bool {
        match self.records.get(&remote.key) {
            None => true,
            Some(local) => remote.updated_at_secs > local.updated_at_secs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_bundle_serializes_cleanly_and_lww_sync_resolves() {
        let bundle = TinycastBackupBundle::new(
            1700000000,
            AppSettings::default(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            LauncherRankingStore::default(),
        );
        let json = serde_json::to_string(&bundle).unwrap();
        let parsed: TinycastBackupBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.platform, "windows");

        let mut ledger = SyncLedger::default();
        ledger.records.insert(
            "snippet:1".into(),
            SyncRecordMeta {
                key: "snippet:1".into(),
                updated_at_secs: 200,
                deleted: false,
                content_hash: "a".into(),
            },
        );
        assert!(!ledger.should_apply_remote(&SyncRecordMeta {
            key: "snippet:1".into(),
            updated_at_secs: 150,
            deleted: false,
            content_hash: "b".into(),
        }));
        assert!(ledger.should_apply_remote(&SyncRecordMeta {
            key: "snippet:1".into(),
            updated_at_secs: 250,
            deleted: false,
            content_hash: "c".into(),
        }));
    }
}
