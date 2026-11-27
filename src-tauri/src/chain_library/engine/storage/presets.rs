use super::*;
use std::collections::HashSet;

fn validate_ids(dir: &Path, ids: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    let root = dir.join(CARDS_DIR_NAME);
    for id in ids {
        if !seen.insert(id) {
            return Err(error(format!("名单中卡编号重复：{id}")));
        }
        guard_card(dir, id)?;
        card_store::resolve_card_dir(&root, id).map_err(map_card_error)?;
    }
    Ok(())
}

fn persist(dir: &Path, p: PresetFile) -> Result<EnginePresetView> {
    write(
        &dir.join(PRESETS_DIR_NAME).join(&p.id),
        PRESET_FILE_NAME,
        &p,
    )?;
    Ok(EnginePresetView {
        id: p.id,
        name: p.name,
        card_ids: p.card_ids,
    })
}

impl ChainLibraryStore {
    pub fn create_engine_preset(&self, name: String, ids: Vec<String>) -> Result<EnginePresetView> {
        self.with_library(|dir| {
            let name = name.trim();
            if name.is_empty() {
                return Err(error("预设名称不能为空"));
            }
            ensure_native(dir)?;
            validate_ids(dir, &ids)?;
            let id = crate::chain_library::new_id("preset");
            guard_preset(dir, &id)?;
            let now = Utc::now();
            persist(
                dir,
                PresetFile {
                    id,
                    name: name.into(),
                    card_ids: ids,
                    created_at: now,
                    updated_at: now,
                },
            )
        })
    }
    pub fn set_engine_preset_cards(
        &self,
        id: &str,
        baseline: &[String],
        ids: Vec<String>,
    ) -> Result<EnginePresetView> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            guard_preset(dir, id)?;
            let mut p = read_preset_file(dir, id)?.ok_or_else(|| error("预设不存在"))?;
            if p.id != id || p.card_ids != baseline {
                return Err(error("预设名单已变化，请重新确认"));
            }
            validate_ids(dir, &ids)?;
            p.card_ids = ids;
            p.updated_at = Utc::now();
            persist(dir, p)
        })
    }
}

#[derive(Serialize)]
pub struct DeletedList {
    records: Vec<DeletedPreset>,
}

#[tauri::command]
pub async fn preset_create(
    app: tauri::AppHandle,
    name: String,
    card_ids: Vec<String>,
) -> std::result::Result<EnginePresetView, String> {
    ipc::run(app, move |s| s.create_engine_preset(name, card_ids)).await
}
#[tauri::command]
pub async fn preset_set_cards(
    app: tauri::AppHandle,
    preset_id: String,
    baseline_card_ids: Vec<String>,
    card_ids: Vec<String>,
) -> std::result::Result<EnginePresetView, String> {
    ipc::run(app, move |s| {
        s.set_engine_preset_cards(&preset_id, &baseline_card_ids, card_ids)
    })
    .await
}
#[tauri::command]
pub async fn preset_delete(
    app: tauri::AppHandle,
    preset_id: String,
) -> std::result::Result<(), String> {
    ipc::run(app, move |s| s.delete_preset_confirmed(&preset_id)).await
}
#[tauri::command]
pub async fn preset_deleted_list(
    app: tauri::AppHandle,
) -> std::result::Result<DeletedList, String> {
    ipc::run(app, |s| {
        s.with_library(|dir| {
            Ok(DeletedList {
                records: index(dir, DELETED_PRESETS)?,
            })
        })
    })
    .await
}
