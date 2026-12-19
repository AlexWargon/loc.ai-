use crate::{
    layout::Layout,
    model::{Chat, Mode, ModelSettings, Settings, Store},
    window_state::WindowState,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

// chats.json is a small index/settings file. Each chat is a complete, standalone
// JSON document, including its draft, attachments, and answer versions.
#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    chats: Vec<u64>,
    trash: Vec<u64>,
    active: u64,
    settings: Settings,
    model_settings: BTreeMap<String, ModelSettings>,
    layout: Layout,
    window: WindowState,
    #[serde(default)]
    last_mode: Mode,
}
fn chat_dir(path: &Path, deleted: bool) -> PathBuf {
    path.parent()
        .unwrap_or(Path::new("."))
        .join(if deleted { "trash" } else { "chats" })
}
pub(crate) fn ensure_chats_dir(path: &Path) -> std::io::Result<PathBuf> {
    let dir = chat_dir(path, false);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn chat_path(path: &Path, id: u64, deleted: bool) -> PathBuf {
    chat_dir(path, deleted).join(format!("{id}.json"))
}
fn validate_ids(store: &Store) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for chat in store.chats.iter().chain(&store.trash) {
        if !ids.insert(chat.id) {
            return Err(format!("Повторяющийся ID чата: {}", chat.id));
        }
    }
    Ok(())
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::read(path) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    let tmp = path.with_extension("json.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}
fn backup_legacy(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut backup = path.with_extension("before-split.json");
    let mut suffix = 0;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
        {
            Ok(mut file) => {
                return file
                    .write_all(bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(|e| e.to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // Do not rely on an incomplete backup left by an interrupted copy.
                let saved = fs::read(&backup).map_err(|e| e.to_string())?;
                if saved == bytes {
                    return Ok(());
                }
                suffix += 1;
                backup = path.with_extension(format!("before-split-{suffix}.json"));
            }
            Err(e) => return Err(format!("{}: {e}", backup.display())),
        }
    }
}
pub fn load(path: &Path) -> Result<Store, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let root = path.parent().unwrap_or(Path::new("."));
            for folder in ["chats", "trash"] {
                let dir = root.join(folder);
                if dir.exists()
                    && fs::read_dir(&dir).map_err(|e| e.to_string())?.any(|entry| {
                        entry.is_ok_and(|e| e.path().extension().is_some_and(|ext| ext == "json"))
                    })
                {
                    return Err("Отсутствует список чатов chats.json. Отдельные файлы чатов сохранены без изменений.".into());
                }
            }
            return Ok(Store::new());
        }
        Err(e) => return Err(e.to_string()),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("История повреждена. Файл оставлен без изменений: {e}"))?;
    match value["version"].as_u64() {
        Some(1) => {
            let store: Store = serde_json::from_value(value).map_err(|e| e.to_string())?;
            validate_ids(&store)?;
            backup_legacy(path, &bytes)?;
            save(&store, path)?;
            Ok(store)
        }
        Some(2) => {
            let index: Index = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let read_chats = |ids: Vec<u64>, deleted| -> Result<Vec<Chat>, String> {
                ids.into_iter()
                    .map(|id| {
                        let file = chat_path(path, id, deleted);
                        let bytes = fs::read(&file).map_err(|e| {
                            format!("Не удалось прочитать чат {}: {e}", file.display())
                        })?;
                        let chat: Chat = serde_json::from_slice(&bytes)
                            .map_err(|e| format!("Повреждён файл чата {}: {e}", file.display()))?;
                        if chat.id != id {
                            return Err(format!(
                                "ID не совпадает с файлом чата: {}",
                                file.display()
                            ));
                        }
                        Ok(chat)
                    })
                    .collect()
            };
            let store = Store {
                version: 1,
                chats: read_chats(index.chats, false)?,
                trash: read_chats(index.trash, true)?,
                active: index.active,
                settings: index.settings,
                model_settings: index.model_settings,
                layout: index.layout,
                window: index.window,
                last_mode: index.last_mode,
            };
            validate_ids(&store)?;
            Ok(store)
        }
        _ => Err("Неизвестная версия файла истории; файл оставлен без изменений".into()),
    }
}
fn index_for(store: &Store) -> Index {
    Index {
        version: 2,
        chats: store.chats.iter().map(|c| c.id).collect(),
        trash: store.trash.iter().map(|c| c.id).collect(),
        active: store.active,
        settings: store.settings.clone(),
        model_settings: store.model_settings.clone(),
        layout: store.layout.clone(),
        window: store.window.clone(),
        last_mode: store.last_mode,
    }
}

/// Periodic saves take a snapshot of only the mutable chats. Membership
/// changes, migrations, and explicit saves still use the full transaction.
pub struct Autosave {
    index: Index,
    chats: Vec<Chat>,
}
impl Autosave {
    pub fn snapshot(store: &Store, reply_chat: u64) -> Self {
        Self {
            index: index_for(store),
            chats: store.chats.iter().filter(|c| c.id == store.active || c.id == reply_chat)
                .cloned().collect(),
        }
    }
    pub fn write(self, path: &Path) -> Result<(), String> {
        let old: Index = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if old.version != 2 || old.chats != self.index.chats || old.trash != self.index.trash {
            return Err("Chat index changed during autosave".into());
        }
        for chat in self.chats {
            let data = serde_json::to_vec_pretty(&chat).map_err(|e| e.to_string())?;
            atomic_write(&chat_path(path, chat.id, false), &data)?;
        }
        atomic_write(path, &serde_json::to_vec_pretty(&self.index).map_err(|e| e.to_string())?)
    }
}

pub fn save(store: &Store, path: &Path) -> Result<(), String> {
    validate_ids(store)?;
    // Also protect callers saving a legacy store without explicitly loading it.
    match fs::read(path) {
        Ok(bytes) => {
            let value: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|e| format!("История повреждена. Файл оставлен без изменений: {e}"))?;
            match value["version"].as_u64() {
                Some(1) => backup_legacy(path, &bytes)?,
                Some(2) => {}
                _ => {
                    return Err(
                        "Неизвестная версия файла истории; файл оставлен без изменений".into(),
                    );
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let root = path.parent().unwrap_or(Path::new("."));
    ensure_chats_dir(path).map_err(|e| e.to_string())?;
    fs::create_dir_all(root.join("trash")).map_err(|e| e.to_string())?;
    for (chats, deleted) in [(&store.chats, false), (&store.trash, true)] {
        for chat in chats {
            atomic_write(
                &chat_path(path, chat.id, deleted),
                &serde_json::to_vec_pretty(chat).map_err(|e| e.to_string())?,
            )?;
        }
    }
    let index = index_for(store);
    // Commit membership only after every referenced file exists. Deletion and
    // restore keep the old copy until this atomic index replacement succeeds.
    atomic_write(
        path,
        &serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?,
    )?;
    for (chats, deleted) in [(&store.chats, false), (&store.trash, true)] {
        for chat in chats {
            let opposite = chat_path(path, chat.id, !deleted);
            // A stale duplicate after a crash is harmless: only the index is
            // authoritative. Leave unrelated or unindexed files alone.
            if opposite.is_file() {
                let _ = fs::remove_file(opposite);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Message;
    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!("lcl-storage-{tag}-{nanos}"));
            fs::create_dir_all(&root).unwrap();
            Self(root.join("chats.json"))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap());
        }
    }
    fn fixture() -> Store {
        let mut store = Store::new();
        let chat = &mut store.chats[0];
        chat.title = "Привет 😊 / question?".into();
        chat.pinned = true;
        chat.draft = "Неотправленное сообщение".into();
        let mut answer = Message::new("assistant", "Первый ответ".into());
        answer.save_version();
        answer.content = "Второй ответ".into();
        answer.save_version();
        chat.messages.push(answer);
        chat.draft_attachments
            .push(crate::attachments::from_rgba(1, 1, vec![255, 0, 0, 128]).unwrap());
        let second = chat.fork_before(1);
        store.insert_chat(second);
        let mut deleted = Chat::new();
        deleted.id = store.active + 1;
        deleted.draft = "Черновик удалённого чата".into();
        store.trash.push(deleted);
        store.settings.language = crate::i18n::Language::English;
        store.settings.system_prompt = "Инструкция".into();
        store.layout.inspector.width = 350.0;
        store
    }
    #[test]
    fn last_mode_round_trips_and_defaults_to_gui() {
        let temp = Temp::new("last_mode");
        let mut store = Store::new();
        store.last_mode = Mode::Tui;
        save(&store, &temp.0).unwrap();
        let loaded = load(&temp.0).unwrap();
        assert_eq!(loaded.last_mode, Mode::Tui);
        // Remove the last_mode key from the index and reload: should default to Gui.
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&temp.0).unwrap()).unwrap();
        value.as_object_mut().unwrap().remove("last_mode");
        fs::write(&temp.0, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
        let loaded = load(&temp.0).unwrap();
        assert_eq!(loaded.last_mode, Mode::Gui);
    }
    #[test]
    fn autosave_only_snapshots_active_and_pending_reply() {
        let temp = Temp::new("autosave");
        let mut store = Store::new();
        let reply = store.active;
        store.insert_chat(Chat::new());
        store.insert_chat(Chat::new());
        save(&store, &temp.0).unwrap();
        store.chats[0].draft = "changed".into();
        store.chats[2].draft = "reply".into();
        let snapshot = Autosave::snapshot(&store, reply);
        assert_eq!(snapshot.chats.len(), 2);
        snapshot.write(&temp.0).unwrap();
        let restored = load(&temp.0).unwrap();
        assert_eq!(restored.chats[0].draft, "changed");
        assert_eq!(restored.chats[2].draft, "reply");
        store.delete_chat(reply);
        assert!(Autosave::snapshot(&store, reply).write(&temp.0).is_err());
        assert_eq!(load(&temp.0).unwrap().chats.len(), 3);
    }
    #[test]
    fn folder_button_targets_active_chats_even_before_first_save() {
        let temp = Temp::new("folder");
        let dir = ensure_chats_dir(&temp.0).unwrap();
        assert!(dir.is_dir());
        assert_eq!(dir.join("7.json"), chat_path(&temp.0, 7, false));
        assert_ne!(dir.join("7.json"), chat_path(&temp.0, 7, true));
    }
    #[test]
    fn migrates_full_history_to_individual_files_and_keeps_exact_backup() {
        let temp = Temp::new("migration");
        let store = fixture();
        let legacy = serde_json::to_vec_pretty(&store).unwrap();
        fs::write(&temp.0, &legacy).unwrap();
        let loaded = load(&temp.0).unwrap();
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            serde_json::to_value(&store).unwrap()
        );
        assert_eq!(
            fs::read(temp.0.with_extension("before-split.json")).unwrap(),
            legacy
        );
        let index: serde_json::Value = serde_json::from_slice(&fs::read(&temp.0).unwrap()).unwrap();
        assert_eq!(index["version"], 2);
        assert!(index["chats"][0].is_u64());
        for (chats, deleted) in [(&store.chats, false), (&store.trash, true)] {
            for chat in chats {
                let copy: Chat = serde_json::from_slice(
                    &fs::read(chat_path(&temp.0, chat.id, deleted)).unwrap(),
                )
                .unwrap();
                assert_eq!(
                    serde_json::to_value(copy).unwrap(),
                    serde_json::to_value(chat).unwrap()
                );
            }
        }
        assert_eq!(
            serde_json::to_value(load(&temp.0).unwrap()).unwrap(),
            serde_json::to_value(store).unwrap()
        );
    }
    #[test]
    fn interrupted_delete_keeps_old_index_readable_then_restore_moves_file_back() {
        let temp = Temp::new("delete");
        let mut store = fixture();
        save(&store, &temp.0).unwrap();
        let id = store.active;
        let old = fs::read(&temp.0).unwrap();
        store.delete_chat(id);
        let blocker = temp.0.with_extension("json.tmp");
        fs::create_dir(&blocker).unwrap();
        assert!(save(&store, &temp.0).is_err());
        assert_eq!(fs::read(&temp.0).unwrap(), old);
        assert!(load(&temp.0).unwrap().chats.iter().any(|c| c.id == id));
        fs::remove_dir(&blocker).unwrap();
        save(&store, &temp.0).unwrap();
        assert!(!chat_path(&temp.0, id, false).exists());
        assert!(chat_path(&temp.0, id, true).exists());
        let mut loaded = load(&temp.0).unwrap();
        loaded.restore_chat();
        assert_eq!(loaded.active, id);
        save(&loaded, &temp.0).unwrap();
        assert!(chat_path(&temp.0, id, false).exists());
        assert!(!chat_path(&temp.0, id, true).exists());
    }
    #[test]
    fn missing_or_corrupt_chat_is_not_silently_replaced_or_lost() {
        let temp = Temp::new("corrupt");
        let store = fixture();
        save(&store, &temp.0).unwrap();
        let file = chat_path(&temp.0, store.active, false);
        let index = fs::read(&temp.0).unwrap();
        fs::write(&file, b"broken").unwrap();
        assert!(load(&temp.0).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"broken");
        assert_eq!(fs::read(&temp.0).unwrap(), index);
        fs::remove_file(&file).unwrap();
        assert!(load(&temp.0).is_err());
        assert!(!file.exists());
        fs::remove_file(&temp.0).unwrap();
        assert!(load(&temp.0).is_err());
        assert!(!temp.0.exists());
    }
    #[test]
    fn unchanged_chat_is_not_rewritten_when_only_other_chat_changes() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = Temp::new("independent");
        let mut store = fixture();
        save(&store, &temp.0).unwrap();
        let stable = chat_path(&temp.0, store.chats[0].id, false);
        // Deny writes to the unchanged file: saving a different chat must still work.
        let _locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&stable)
            .unwrap();
        store.chats[1].draft = "Изменён только этот чат".into();
        save(&store, &temp.0).unwrap();
        assert_eq!(
            load(&temp.0).unwrap().chats[1].draft,
            "Изменён только этот чат"
        );
    }
    #[test]
    fn failed_migration_keeps_original_file_and_backup() {
        let temp = Temp::new("failed-migration");
        let legacy = serde_json::to_vec(&fixture()).unwrap();
        fs::write(&temp.0, &legacy).unwrap();
        fs::write(temp.0.parent().unwrap().join("chats"), b"blocking file").unwrap();
        assert!(load(&temp.0).is_err());
        assert_eq!(fs::read(&temp.0).unwrap(), legacy);
        assert_eq!(
            fs::read(temp.0.with_extension("before-split.json")).unwrap(),
            legacy
        );
    }
}
