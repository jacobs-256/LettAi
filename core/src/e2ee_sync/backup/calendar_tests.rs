use std::collections::BTreeMap;
use std::sync::Arc;

use tempfile::TempDir;

use super::{export_backup_bytes, import_backup_bytes, preview_backup_bytes};
use crate::accounts::AccountService;
use crate::e2ee_sync::collector::{ProfileTransfer, collect_local_records};
use crate::e2ee_sync::crypto::{KdfParams, VaultDek, VaultUnlock};
use crate::e2ee_sync::model::{E2eeDocumentSource, E2eeMergeStrategy, E2eeSyncCategories};
use crate::secrets::test_support::MemorySecrets;
use crate::settings::SettingsStore;

const PASSPHRASE: &str = "synthetic-backup-test-passphrase";

#[test]
fn backup_roundtrip_keeps_calendar_subscriptions_and_not_local_calendars() {
    let src_dir = TempDir::new().unwrap();
    let src_secrets = Arc::new(MemorySecrets::default());
    let src = AccountService::open(src_dir.path(), src_secrets.clone()).unwrap();
    let src_settings = SettingsStore::open(src_dir.path()).unwrap();
    let now = "2026-12-22T00:00:00Z";
    src.storage().ensure_local_calendar(now).unwrap();
    src.storage().ensure_macos_calendar(now).unwrap();
    src.storage()
        .insert_calendar_source(
            "sub-work",
            "Work",
            "https://calendar.example/work.ics",
            "#2563eb",
            now,
        )
        .unwrap();
    src.storage()
        .set_calendar_visible("sub-work", false)
        .unwrap();

    let bytes = export_backup_bytes(
        &src,
        &src_settings,
        &*src_secrets,
        PASSPHRASE,
        false,
        E2eeDocumentSource::ManualBackup,
        Some(KdfParams::generate_fast_for_test().unwrap()),
    )
    .unwrap();
    let preview = preview_backup_bytes(&src, &bytes, VaultUnlock::Passphrase(PASSPHRASE)).unwrap();
    assert_eq!(preview.remote_calendar_subscription_count, 1);

    let dst_dir = TempDir::new().unwrap();
    let dst_secrets = Arc::new(MemorySecrets::default());
    let mut dst = AccountService::open(dst_dir.path(), dst_secrets.clone()).unwrap();
    let dst_settings = SettingsStore::open(dst_dir.path()).unwrap();
    import_backup_bytes(
        &mut dst,
        &dst_settings,
        &*dst_secrets,
        dst_dir.path(),
        &bytes,
        VaultUnlock::Passphrase(PASSPHRASE),
        PASSPHRASE,
        E2eeMergeStrategy::Merge,
    )
    .unwrap();
    let restored = dst.storage().export_calendar_subscriptions().unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].id, "sub-work");
    assert_eq!(restored[0].name, "Work");
    assert_eq!(restored[0].url, "https://calendar.example/work.ics");
    assert_eq!(restored[0].color, "#2563eb");
    assert!(!restored[0].visible);
    let stored = dst.storage().calendar_source("sub-work").unwrap().unwrap();
    assert!(stored.refreshed_at.is_none());
    assert!(dst.storage().calendar_source("macos").unwrap().is_none());

    let occupied_dir = TempDir::new().unwrap();
    let occupied_secrets = Arc::new(MemorySecrets::default());
    let mut occupied = AccountService::open(occupied_dir.path(), occupied_secrets.clone()).unwrap();
    let occupied_settings = SettingsStore::open(occupied_dir.path()).unwrap();
    occupied
        .storage()
        .insert_calendar_source(
            "already",
            "Mine",
            "https://calendar.example/work.ics",
            "#16a34a",
            now,
        )
        .unwrap();
    import_backup_bytes(
        &mut occupied,
        &occupied_settings,
        &*occupied_secrets,
        occupied_dir.path(),
        &bytes,
        VaultUnlock::Passphrase(PASSPHRASE),
        PASSPHRASE,
        E2eeMergeStrategy::PreferLocal,
    )
    .unwrap();
    let kept = occupied.storage().export_calendar_subscriptions().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, "already");
    assert_eq!(kept[0].name, "Mine");
    assert!(kept[0].visible);
}

#[test]
fn older_sync_config_keeps_calendar_subscriptions_on() {
    let parsed: E2eeSyncCategories = serde_json::from_str(
        r#"{"accounts":true,"secrets":false,"composeAssets":true,"organize":true,"preferences":false,"networkRoutes":false}"#,
    )
    .unwrap();
    assert!(parsed.calendars);
    assert!(!parsed.preferences);
}

#[test]
fn cloud_sync_collects_calendar_subscriptions_when_the_switch_is_on() {
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let service = AccountService::open(dir.path(), secrets.clone()).unwrap();
    let settings = SettingsStore::open(dir.path()).unwrap();
    service
        .storage()
        .insert_calendar_source(
            "sub-work",
            "Work",
            "https://calendar.example/work.ics",
            "#2563eb",
            "2026-12-22T00:00:00Z",
        )
        .unwrap();
    service
        .storage()
        .ensure_local_calendar("2026-12-22T00:00:00Z")
        .unwrap();
    let dek = VaultDek::generate().unwrap();
    let collect = |categories: E2eeSyncCategories| {
        collect_local_records(
            &service,
            &settings,
            &*secrets,
            &dek,
            "vault-test",
            &categories,
            &BTreeMap::new(),
            1_700_000_000_000,
            ProfileTransfer::Cloud(None),
        )
        .unwrap()
    };
    let synced = collect(E2eeSyncCategories::default());
    assert!(
        synced
            .records
            .contains_key("calendar_subscription:sub-work")
    );
    assert!(!synced.records.keys().any(|key| key.contains("local")));
    let without_calendars = E2eeSyncCategories {
        calendars: false,
        ..E2eeSyncCategories::default()
    };
    let skipped = collect(without_calendars);
    assert!(
        !skipped
            .records
            .keys()
            .any(|key| key.starts_with("calendar_subscription:"))
    );
}
