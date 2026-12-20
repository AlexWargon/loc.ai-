use crate::service::{self, Event};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    hash::{Hash, Hasher},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Backend {
    Strata,
    LmStudio,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelChoice {
    pub key: String,
    pub label: String,
    pub backend: Backend,
    pub model_id: String,
    pub load_key: String,
    pub context: u64,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub mtp: bool,
    /// Largest context the model supports, 0 when unknown.
    #[serde(default)]
    pub max_context: u64,
}
impl ModelChoice {
    pub fn strata() -> Self {
        Self {
            key: "strata-heretic".into(),
            label: "Qwen4 Heretic v2 · IQ4_XS".into(),
            backend: Backend::Strata,
            model_id: service::MODEL.into(),
            load_key: String::new(),
            context: 32768,
            vision: false,
            mtp: false,
            max_context: 0,
        }
    }
    pub fn url(&self) -> &str {
        if self.backend == Backend::Strata {
            service::URL
        } else {
            "http://127.0.0.1:1234"
        }
    }
    pub fn engine_name(&self) -> &str {
        if self.backend == Backend::Strata {
            "Strata"
        } else {
            "LM Studio"
        }
    }
}
fn lms() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".lmstudio/bin/lms.exe")
}
fn command() -> Command {
    let mut c = Command::new(lms());
    c.creation_flags(0x08000000).stdin(Stdio::null());
    c
}
fn run(args: &[&str]) -> Result<String, String> {
    let out = command().args(args).output().map_err(|e| e.to_string())?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}
fn parse_array(text: &str) -> Result<Vec<Value>, String> {
    if let Ok(v) = serde_json::from_str::<Vec<Value>>(text.trim()) {
        return Ok(v);
    }
    for (i, c) in text.char_indices() {
        if c == '[' {
            if let Some(Ok(v)) = serde_json::Deserializer::from_str(&text[i..])
                .into_iter::<Vec<Value>>()
                .next()
            {
                return Ok(v);
            }
        }
    }
    Err("LM Studio вернул непонятный список моделей".into())
}
pub fn catalog_values(items: Vec<Value>) -> Vec<ModelChoice> {
    let mut result = vec![ModelChoice::strata()];
    for v in items {
        if v["type"] != "llm" {
            continue;
        }
        let Some(key) = v["modelKey"].as_str() else {
            continue;
        };
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hash);
        let quant = v["quantization"]["name"].as_str().unwrap_or("");
        let label = format!(
            "{}{}",
            v["displayName"].as_str().unwrap_or(key),
            if quant.is_empty() {
                String::new()
            } else {
                format!(" · {quant}")
            }
        );
        result.push(ModelChoice {
            mtp: false,
            vision: v["vision"].as_bool().unwrap_or(false),
            key: format!("lms:{key}"),
            label,
            backend: Backend::LmStudio,
            model_id: format!("strata-gui-{:x}", hash.finish()),
            load_key: key.into(),
            context: v["maxContextLength"].as_u64().unwrap_or(8192).min(8192),
            max_context: v["maxContextLength"].as_u64().unwrap_or(0),
        });
    }
    result
}
fn read_json(path: &Path) -> Option<Value> {
    std::fs::read(path)
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
}
/// The Strata launch config the runtime profile points at.
fn strata_config_path(root: &Path) -> PathBuf {
    read_json(&root.join("runtime/profiles/launch-heretic-chat-8k.json"))
        .as_ref()
        .and_then(|p| p["source_config"].as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runtime/localappdata/Strata/launch/heretic-chat-8k.json"))
}
/// Value following `--max-context` in the config's launch arguments.
fn max_context_arg(config: &Value) -> Option<u64> {
    let args = config["args"].as_array()?;
    let at = args.iter().position(|a| a == "--max-context")?;
    args.get(at + 1)?.as_str()?.parse().ok()
}
/// Rewrites every `--max-context N` in the Strata launch config (the runtime
/// keeps copies of the arguments in several lists). A one-time backup of the
/// original config is kept next to it.
pub fn set_strata_context(root: &Path, context: u64) -> Result<(), String> {
    fn rewrite(value: &mut Value, context: u64) {
        match value {
            Value::Array(items) => {
                if let Some(at) = items.iter().position(|a| a == "--max-context") {
                    if let Some(slot) = items.get_mut(at + 1) {
                        *slot = Value::String(context.to_string());
                    }
                }
                items.iter_mut().for_each(|v| rewrite(v, context));
            }
            Value::Object(fields) => fields.values_mut().for_each(|v| rewrite(v, context)),
            _ => {}
        }
    }
    let path = strata_config_path(root);
    let mut config = read_json(&path).ok_or("Конфигурация Strata не найдена или повреждена")?;
    if max_context_arg(&config).is_none() {
        return Err("В конфигурации Strata нет параметра --max-context".into());
    }
    rewrite(&mut config, context);
    if let Some(name) = config["display_name"].as_str() {
        if let Some(cut) = name.rfind(" (").filter(|_| name.ends_with("K)")) {
            config["display_name"] = serde_json::json!(format!("{} ({}K)", &name[..cut], context / 1024));
        }
    }
    save_launch(&path, &config, "json.before-context-setting.bak")
}
fn save_launch(path: &Path, config: &Value, suffix: &str) -> Result<(), String> {
    let backup = path.with_extension(suffix);
    if !backup.exists() {
        std::fs::copy(&path, &backup).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}
/// Keep the projector descriptor when disabled so Vision can be restored offline.
pub fn set_strata_features(root: &Path, mtp: bool, vision: bool) -> Result<ModelChoice, String> {
    let path = strata_config_path(root);
    let mut config = read_json(&path).ok_or("Конфигурация Strata не найдена или повреждена")?;
    let rt = root.join("Models/qwen4-35b-a3b/mtp-rt");
    if mtp && !["dense.bin", "dense.txt", "experts.bin", "experts.txt"].iter()
        .all(|name| rt.join(name).metadata().is_ok_and(|m| m.is_file() && m.len() > 0)) {
        return Err(crate::i18n::tr("Prepared MTP layer for Qwen4 was not found.").into());
    }
    if vision && !config["vision"]["mmproj"].as_str().is_some_and(|p| Path::new(p).is_file()) {
        return Err(crate::i18n::tr("Vision projector for Qwen4 was not found.").into());
    }
    if max_context_arg(&config).is_none() {
        return Err("В конфигурации Strata нет параметра --max-context".into());
    }
    for key in ["args", "args_written", "args_derived"] {
        let Some(args) = config[key].as_array_mut() else { continue };
        args.retain(|v| v != "--vision");
        for flag in ["--mtp", "--spec-min-p", "--spec"] {
            while let Some(i) = args.iter().position(|v| v == flag) {
                if args.get(i + 1).and_then(Value::as_str).is_none_or(|s| s.starts_with("--")) {
                    return Err(format!("Strata: {flag}"));
                }
                args.drain(i..=i + 1);
            }
        }
        args.extend([Value::from("--spec"), Value::from(if mtp { "3" } else { "2" })]);
        if vision {
            args.push("--vision".into());
        }
        if mtp {
            args.extend(["--mtp", &rt.to_string_lossy(), "--spec-min-p", "0.5"].map(Value::from));
        }
    }
    config["ui_vision_enabled"] = vision.into();
    config["drafting"] = (if mtp { "mtp" } else { "off" }).into();
    config["mtp"] = mtp.into();
    config["qwen4_mtp_mode"] = (if mtp { "on" } else { "off" }).into();
    if mtp {
        config["qwen4_mtp"] = rt.to_string_lossy().as_ref().into();
        config["qwen4_mtp_spec"] = 3.into();
    } else if let Some(obj) = config.as_object_mut() {
        obj.remove("qwen4_mtp");
        obj.remove("qwen4_mtp_spec");
    }
    save_launch(&path, &config, "json.before-features.bak")?;
    Ok(configured_strata(root))
}

pub fn configured_strata(root: &Path) -> ModelChoice {
    let mut choice = ModelChoice::strata();
    if let Some(config) = read_json(&strata_config_path(root)) {
        if let Some(context) = max_context_arg(&config) {
            choice.context = context;
        }
        choice.mtp = config["drafting"] == "mtp" && config["mtp"] != false
            && config["qwen4_mtp_mode"] != "off";
        choice.vision = config["ui_vision_enabled"] != false
            && config["args"]
                .as_array()
                .is_some_and(|args| args.iter().any(|a| a == "--vision"))
            && config["vision"]["mmproj"]
                .as_str()
                .is_some_and(|path| Path::new(path).is_file());
    }
    choice
}
pub fn model_vision(value: &Value, model: &str) -> Option<bool> {
    value["data"]
        .as_array()?
        .iter()
        .find(|m| m["id"] == model)?["architecture"]["input_modalities"]
        .as_array()
        .map(|items| items.iter().any(|v| v == "image"))
}
fn cache_path(root: &Path) -> PathBuf {
    root.join("runtime/native-gui/model-catalog.json")
}
pub fn startup_catalog(root: &Path) -> Vec<ModelChoice> {
    let mut models = vec![configured_strata(root)];
    models.extend(crate::strata_models::catalog(root));
    if let Some(cached) = std::fs::read(cache_path(root))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<ModelChoice>>(&bytes).ok())
    {
        for model in cached {
            if model.backend == Backend::LmStudio
                && model.key.starts_with("lms:")
                && !model.load_key.is_empty()
                && !models.iter().any(|m| m.key == model.key)
            {
                models.push(model);
            }
        }
    }
    models
}
fn cache_catalog(root: &Path, models: &[ModelChoice]) -> Result<(), String> {
    let path = cache_path(root);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_extension(format!("json.{stamp}.tmp"));
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(models).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}
// Explicit UI action only: lms ls may start the LM Studio service.
pub fn refresh_lm_studio(root: PathBuf, tx: Sender<Event>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let result = run(&["ls", "--json"])
            .and_then(|s| parse_array(&s))
            .map(catalog_values);
        match result {
            Ok(mut models) => {
                if let Some(model) = models.iter_mut().find(|m| m.backend == Backend::Strata) {
                    *model = configured_strata(&root);
                }
                models.extend(crate::strata_models::catalog(&root));
                if let Err(error) = cache_catalog(&root, &models) {
                    service::notify(
                        &tx,
                        &ctx,
                        Event::Notice(format!("Не удалось сохранить список моделей: {error}")),
                    );
                }
                service::notify(&tx, &ctx, Event::Catalog(models));
            }
            Err(e) => {
                service::notify(&tx, &ctx, Event::Catalog(startup_catalog(&root)));
                service::notify(
                    &tx,
                    &ctx,
                    Event::Notice(format!("Список LM Studio не прочитан: {e}")),
                );
            }
        }
    });
}
pub fn stop_choice(root: &Path, choice: &ModelChoice) -> Result<(), String> {
    if choice.backend == Backend::Strata {
        crate::strata_models::ensure_runtime_profile(root, choice)?;
        let out = service::runtime_profile(root, "stop", crate::strata_models::profile(choice))
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            if !s.contains("stopped") && !s.contains("not managed") {
                return Err(s.into());
            }
        }
        Ok(())
    } else {
        let loaded = parse_array(&run(&["ps", "--json"])?)?;
        if !loaded
            .iter()
            .any(|v| v["identifier"] == choice.model_id || v["id"] == choice.model_id)
        {
            return Ok(());
        }
        run(&["unload", &choice.model_id]).map(|_| ())
    }
}
pub fn stop_on_exit(root: &Path, choice: &ModelChoice) {
    // The child finishes independently after the GUI process exits.
    let result = if choice.backend == Backend::Strata {
        service::runtime_profile(root, "stop", crate::strata_models::profile(choice))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        command()
            .args(["unload", &choice.model_id])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    if let Err(e) = result {
        let _ = std::fs::write(root.join("runtime/native-gui/shutdown.log"), e.to_string());
    }
}
/// Reports the selected model as ready if it is already running with the
/// wanted context size. Never starts, loads or stops anything.
pub fn adopt_running(choice: ModelChoice, tx: Sender<Event>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        if let Some((choice, context)) = running(choice) {
            service::notify(&tx, &ctx, Event::Ready(choice, context));
        }
    });
}
fn running(mut choice: ModelChoice) -> Option<(ModelChoice, u64)> {
    match choice.backend {
        Backend::Strata => {
            let h = service::health().ok()?;
            let context = service::ready_context_for(&h, &choice.model_id).ok()??;
            if !adoptable(Some(context), choice.context) {
                return None;
            }
            choice.vision = strata_vision(&choice);
            choice.mtp = live_mtp(&choice).unwrap_or(false);
            Some((choice, context))
        }
        Backend::LmStudio => {
            // The API answers only while the LM Studio server runs; `ps`
            // tells which models are loaded.
            let v: Value = service::client(3)
                .ok()?
                .get(format!("{}/v1/models", choice.url()))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .ok()?;
            if !v["data"].as_array().is_some_and(|a| a.iter().any(|m| m["id"] == choice.model_id)) {
                return None;
            }
            let ps = run(&["ps", "--json"]).and_then(|s| parse_array(&s)).ok()?;
            let entry = ps.iter().find(|v| v["identifier"] == choice.model_id || v["id"] == choice.model_id)?;
            let loaded = entry["contextLength"].as_u64().or(entry["context_length"].as_u64());
            if loaded.is_some() && !adoptable(loaded, choice.context) {
                return None;
            }
            let context = choice.context;
            Some((choice, context))
        }
    }
}
/// A running model is reused only with the context size the user chose;
/// otherwise "Load model" restarts it as before.
fn adoptable(running: Option<u64>, wanted: u64) -> bool {
    running == Some(wanted)
}
fn live_mtp(choice: &ModelChoice) -> Option<bool> {
    let metrics: Value = service::client(3).ok()?
        .get(format!("{}/metrics", choice.url())).send().ok()?.error_for_status().ok()?.json().ok()?;
    Some(metrics["engine"]["drafting"].as_str()? == "mtp")
}
fn strata_vision(choice: &ModelChoice) -> bool {
    service::client(5)
        .and_then(|client| {
            client
                .get(format!("{}/v1/models", choice.url()))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json::<Value>())
                .map_err(|e| e.to_string())
        })
        .ok()
        .and_then(|v| model_vision(&v, &choice.model_id))
        .unwrap_or(false)
}
pub fn connect(
    root: PathBuf,
    mut choice: ModelChoice,
    previous: Option<ModelChoice>,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
    close_cleanup: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        service::notify(
            &tx,
            &ctx,
            Event::Status(format!("Загрузка {}…", choice.label)),
        );
        let result = (|| -> Result<u64, String> {
            if let Some(old) = previous.as_ref() {
                // A new context size needs the model reloaded.
                if old.key != choice.key || old.context != choice.context
                    || (choice.backend == Backend::Strata && (old.mtp != choice.mtp || old.vision != choice.vision))
                {
                    stop_choice(&root, old)?;
                }
            }
            if choice.backend == Backend::Strata {
                // An engine already running with another context size (left by
                // an earlier session, or before the setting changed) is restarted.
                if let Ok(h) = service::health() {
                    if let Ok(Some(running)) = service::ready_context_for(&h, &choice.model_id) {
                        if running != choice.context
                            || h["images"].as_bool().is_some_and(|v| v != choice.vision)
                            || live_mtp(&choice).is_some_and(|v| v != choice.mtp)
                        {
                            stop_choice(&root, &choice)?;
                        }
                    }
                }
                let context = service::ensure_strata_choice(&root, &choice)?;
                choice.vision = strata_vision(&choice);
                choice.mtp = live_mtp(&choice).unwrap_or(false);
                return Ok(context);
            }
            // A Strata server from a previous GUI session also occupies this GPU.
            if let Ok(h) = service::health() {
                if h["model"] == service::MODEL && h["loaded"] == true {
                    stop_choice(&root, &ModelChoice::strata())?;
                }
            }
            let ps = run(&["ps", "--json"]).and_then(|s| parse_array(&s))?;
            let already = ps
                .iter()
                .any(|v| v["identifier"] == choice.model_id || v["id"] == choice.model_id);
            if !already {
                run(&[
                    "load",
                    &choice.load_key,
                    "--identifier",
                    &choice.model_id,
                    "--context-length",
                    &choice.context.to_string(),
                    "--no-speculative-draft-mtp",
                    "--yes",
                ])?;
            }
            run(&["server", "start", "--port", "1234", "--bind", "127.0.0.1"])?;
            let v: Value = service::client(10)?
                .get(format!("{}/v1/models", choice.url()))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .map_err(|e| e.to_string())?;
            if !v["data"]
                .as_array()
                .is_some_and(|a| a.iter().any(|m| m["id"] == choice.model_id))
            {
                return Err("Модель загружена, но API LM Studio её пока не видит".into());
            }
            Ok(choice.context)
        })();
        if close_cleanup.load(Ordering::Relaxed) {
            if result.is_ok() {
                let _ = stop_choice(&root, &choice);
            }
            return;
        }
        match result {
            Ok(n) => service::notify(&tx, &ctx, Event::Ready(choice, n)),
            Err(e) => service::notify(
                &tx,
                &ctx,
                Event::Error(format!("Не удалось переключить модель: {e}")),
            ),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn running_model_is_adopted_only_with_the_chosen_context() {
        assert!(adoptable(Some(65536), 65536));
        assert!(!adoptable(Some(32768), 65536));
        assert!(!adoptable(None, 65536));
    }
    #[test]
    fn startup_reads_cached_choices_and_ignores_corrupt_cache_without_cli() {
        let root = std::env::temp_dir().join(format!(
            "lcl-catalog-cache-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        let initial = startup_catalog(&root);
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].backend, Backend::Strata);
        let models = catalog_values(vec![
            serde_json::json!({"type":"llm","modelKey":"cached-model","displayName":"Cached model","vision":true,"maxContextLength":32768}),
        ]);
        cache_catalog(&root, &models).unwrap();
        let loaded = startup_catalog(&root);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[1].key, "lms:cached-model");
        assert!(loaded[1].vision);
        assert_eq!(loaded[1].load_key, "cached-model");
        std::fs::write(cache_path(&root), b"broken cache").unwrap();
        let fallback = startup_catalog(&root);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].backend, Backend::Strata);
        assert_eq!(std::fs::read(cache_path(&root)).unwrap(), b"broken cache");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn strata_features_round_trip_without_losing_projector_or_context() {
        let root = std::env::temp_dir().join(format!("loc-ai-features-{}-{}", std::process::id(), crate::model::now()));
        let path = root.join("runtime/localappdata/Strata/launch/heretic-chat-8k.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let rt = root.join("Models/qwen4-35b-a3b/mtp-rt");
        std::fs::create_dir_all(&rt).unwrap();
        let args = serde_json::json!(["--max-context", "49152", "--spec", "2", "--vision"]);
        let projector = root.join("vision.gguf");
        let original = serde_json::json!({"args":args,"args_derived":args,"args_written":args,
            "vision":{"mmproj":projector},"port":8081});
        std::fs::write(&path, original.to_string()).unwrap();
        assert!(set_strata_features(&root, true, false).is_err());
        assert!(set_strata_features(&root, false, true).is_err());
        assert_eq!(read_json(&path).unwrap(), original);
        std::fs::write(&projector, "test").unwrap();
        for file in ["dense.bin", "dense.txt", "experts.bin", "experts.txt"] {
            std::fs::write(rt.join(file), "test").unwrap();
        }
        for (mtp, vision) in [(true, false), (true, true), (false, false), (false, true)] {
            let model = set_strata_features(&root, mtp, vision).unwrap();
            assert_eq!((model.mtp, model.vision, model.context), (mtp, vision, 49152));
            let saved = read_json(&path).unwrap();
            for key in ["args","args_written","args_derived"] {
                let a = saved[key].as_array().unwrap();
                for (flag, count) in [("--mtp", mtp as usize), ("--spec", 1), ("--vision", vision as usize)] {
                    assert_eq!(a.iter().filter(|v| *v == flag).count(), count);
                }
            }
            assert_eq!(saved["port"], 8081);
        }
        assert_eq!(read_json(&path.with_extension("json.before-features.bak")).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn context_size_is_rewritten_in_every_argument_list_and_read_back() {
        let root = std::env::temp_dir().join(format!(
            "loc-ai-context-size-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        let path = root.join("runtime/localappdata/Strata/launch/heretic-chat-8k.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let args = serde_json::json!(["--kv", "int8", "--max-context", "32768", "--vision"]);
        let config = serde_json::json!({
            "args": args, "args_written": args,
            "ui_effort_base": {"args": args},
            "display_name": "Heretic v2 IQ4_XS Chat (32K)", "port": 8081
        });
        std::fs::write(&path, config.to_string()).unwrap();
        assert_eq!(configured_strata(&root).context, 32768);
        set_strata_context(&root, 65536).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for list in [&saved["args"], &saved["args_written"], &saved["ui_effort_base"]["args"]] {
            assert_eq!(list, &serde_json::json!(["--kv", "int8", "--max-context", "65536", "--vision"]));
        }
        assert_eq!(saved["display_name"], "Heretic v2 IQ4_XS Chat (64K)");
        assert_eq!(saved["port"], 8081);
        assert_eq!(configured_strata(&root).context, 65536);
        // The first original is kept as a backup and not overwritten later.
        set_strata_context(&root, 16384).unwrap();
        let backup = path.with_extension("json.before-context-setting.bak");
        let original: Value = serde_json::from_slice(&std::fs::read(&backup).unwrap()).unwrap();
        assert_eq!(original["args"][3], "32768");
        std::fs::write(&path, r#"{"args":["--kv","int8"]}"#).unwrap();
        assert!(set_strata_context(&root, 8192).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn strata_vision_comes_from_config_then_actual_server_capabilities() {
        let root = std::env::temp_dir().join(format!(
            "lcl-strata-vision-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        let config_path = root.join("runtime/localappdata/Strata/launch/heretic-chat-8k.json");
        std::fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        let projector = root.join("mmproj.gguf");
        std::fs::write(&projector, b"test fixture").unwrap();
        let mut config = serde_json::json!({"args":["--vision"],"vision":{"mmproj":projector},"ui_vision_enabled":true});
        std::fs::write(&config_path, config.to_string()).unwrap();
        assert!(configured_strata(&root).vision);
        config["ui_vision_enabled"] = false.into();
        std::fs::write(&config_path, config.to_string()).unwrap();
        assert!(!configured_strata(&root).vision);
        let response = serde_json::json!({"data":[{"id":service::MODEL,"architecture":{"input_modalities":["text","image"]}}]});
        assert_eq!(model_vision(&response, service::MODEL), Some(true));
        assert_eq!(model_vision(&response, "wrong-model"), None);
        let response = serde_json::json!({"data":[{"id":service::MODEL,"architecture":{"input_modalities":["text"]}}]});
        assert_eq!(model_vision(&response, service::MODEL), Some(false));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "uses the currently loaded Qwen4 Strata model and its vision encoder"]
    fn real_qwen4_images_in_chat_and_agent() {
        use crate::{
            attachments,
            model::{GenerationStats, Message, Settings},
        };
        use std::{
            sync::{Arc, atomic::AtomicBool, mpsc},
            time::{Duration, Instant},
        };
        let api: Value = service::client(5)
            .unwrap()
            .get(format!("{}/v1/models", service::URL))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let mut choice = ModelChoice::strata();
        choice.vision = model_vision(&api, &choice.model_id).unwrap();
        assert!(choice.vision);
        let mut pixels = vec![];
        for _ in 0..96 {
            for x in 0..128 {
                pixels.extend_from_slice(if x < 64 {
                    &[0, 255, 0, 255]
                } else {
                    &[0, 0, 255, 255]
                });
            }
        }
        let image = attachments::from_rgba(128, 96, pixels).unwrap();
        let mut question=Message::new("user","Назови цвет левой и правой половин изображения, именно в таком порядке. Ответь коротко по-русски. Не используй файловые инструменты.".into());
        question.attachments.push(image);
        let mut settings = Settings::default();
        settings.max_tokens = 128;
        settings.temperature = 0.0;
        let fixture = crate::agent_tools::tests::Fixture::new();
        let mut reports = vec![];
        for agent in [false, true] {
            let (tx, rx) = mpsc::channel();
            let ctx = eframe::egui::Context::default();
            let flag = Arc::new(AtomicBool::new(false));
            if agent {
                let mut config = fixture.config.clone();
                config.read_only = true;
                crate::agent::generate(
                    choice.clone(),
                    99,
                    vec![question.clone()],
                    settings.clone(),
                    config,
                    flag.clone(),
                    tx,
                    ctx,
                );
            } else {
                service::generate(
                    choice.clone(),
                    99,
                    vec![question.clone()],
                    settings.clone(),
                    (0, 1.0),
                    flag.clone(),
                    tx,
                    ctx,
                );
            }
            let started = Instant::now();
            let mut text = String::new();
            let mut stats = GenerationStats::default();
            let mut finished = false;
            while started.elapsed() < Duration::from_secs(150) {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(Event::Chunk(chunk)) => text.push_str(&chunk),
                    Ok(Event::Stats(_, s, _)) => stats.merge(&s),
                    Ok(Event::Done(stopped)) => {
                        assert!(!stopped);
                        finished = true;
                        break;
                    }
                    Ok(Event::Error(error)) => panic!("Qwen4 image request failed: {error}"),
                    Ok(Event::AgentApproval(pending)) => {
                        let _ = pending.decision.send(false);
                    }
                    _ => {}
                }
            }
            if !finished {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            assert!(finished, "Qwen4 vision timed out");
            let lower = text.to_lowercase();
            let left = lower.find("зел").or_else(|| lower.find("green"));
            let right = lower.find("син").or_else(|| lower.find("blue"));
            assert!(
                left.is_some() && right.is_some() && left < right,
                "Unexpected visual answer: {text}"
            );
            reports.push(serde_json::json!({"mode":if agent{"agent"}else{"chat"},"response":text,"seconds":started.elapsed().as_secs_f64(),"stats":stats}));
        }
        let report = serde_json::json!({"ok":true,"model":choice.model_id,"vision_reported_by_api":true,"test":"unlabelled image, two colored halves","results":reports});
        std::fs::write(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("desktop/qwen4-vision-check.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
    #[test]
    #[ignore = "loads a local vision model and sends a synthetic image"]
    fn real_vision_attachment() {
        use crate::{
            attachments,
            model::{Message, Settings},
        };
        use std::time::{Duration, Instant};
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        assert!(
            !service::health().is_ok_and(|v| v["loaded"] == true),
            "Strata must be idle/off for this isolated test"
        );
        let choices = catalog_values(parse_array(&run(&["ls", "--json"]).unwrap()).unwrap());
        let mut choice = choices
            .into_iter()
            .find(|m| m.key == "lms:qwen3.5-9b-uncensored-hauhaucs-aggressive")
            .unwrap();
        assert!(choice.vision);
        choice.context = 4096;
        let was_loaded = parse_array(&run(&["ps", "--json"]).unwrap())
            .unwrap()
            .iter()
            .any(|m| m["identifier"] == choice.model_id || m["id"] == choice.model_id);
        let path =
            std::env::temp_dir().join(format!("lcl-vision-test-{}.png", crate::model::now()));
        image::RgbImage::from_pixel(128, 128, image::Rgb([255u8, 0, 0]))
            .save(&path)
            .unwrap();
        let file = attachments::load(&root, &path).unwrap();
        let mut message = Message::new(
            "user",
            "Какого цвета картинка? Ответь одним словом по-русски.".into(),
        );
        message.attachments.push(file);
        let ctx = eframe::egui::Context::default();
        let (tx, rx) = std::sync::mpsc::channel();
        connect(
            root.clone(),
            choice.clone(),
            None,
            tx.clone(),
            ctx.clone(),
            Arc::new(AtomicBool::new(false)),
        );
        let result = (|| -> Result<String, String> {
            let until = Instant::now() + Duration::from_secs(180);
            let mut ready = false;
            while Instant::now() < until {
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Event::Ready(_, _)) => {
                        ready = true;
                        break;
                    }
                    Ok(Event::Error(e)) => return Err(e),
                    _ => {}
                }
            }
            if !ready {
                return Err("Vision model load timeout".into());
            }
            let mut settings = Settings::default();
            settings.max_tokens = 64;
            settings.temperature = 0.1;
            service::generate(
                choice.clone(),
                1,
                vec![message],
                settings,
                (0, 1.0),
                Arc::new(AtomicBool::new(false)),
                tx,
                ctx,
            );
            let until = Instant::now() + Duration::from_secs(120);
            let mut response = String::new();
            while Instant::now() < until {
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Event::Chunk(t)) => response.push_str(&t),
                    Ok(Event::Done(_)) => {
                        return if response.is_empty() {
                            Err("Empty vision response".into())
                        } else {
                            Ok(response)
                        };
                    }
                    Ok(Event::Error(e)) => return Err(e),
                    _ => {}
                }
            }
            Err("Vision response timeout".into())
        })();
        let cleanup = if was_loaded {
            Ok(())
        } else {
            stop_choice(&root, &choice)
        };
        std::fs::write(
            root.join("desktop/vision-attachment-check.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"response":result,"cleanup":cleanup,"was_loaded":was_loaded}),
            )
            .unwrap(),
        )
        .unwrap();
        let response = result.unwrap();
        assert!(cleanup.is_ok(), "model cleanup failed");
        println!("Vision response: {response}");
        assert!(
            response.to_lowercase().contains("красн") || response.to_lowercase().contains("red"),
            "vision model did not identify the synthetic red image: {response}"
        );
    }
    #[test]
    #[ignore = "loads two local models on the real GPU"]
    fn real_model_switch_and_stream_stats() {
        use crate::model::{GenerationStats, Message, Settings};
        use std::sync::{Arc, atomic::AtomicBool, mpsc};
        use std::time::{Duration, Instant};
        fn wait_ready(rx: &mpsc::Receiver<Event>) -> Result<(), String> {
            let deadline = Instant::now() + Duration::from_secs(240);
            while Instant::now() < deadline {
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(Event::Ready(_, _)) => return Ok(()),
                    Ok(Event::Error(e)) => return Err(e),
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            Err("Model start timeout".into())
        }
        fn reply(m: ModelChoice) -> Result<GenerationStats, String> {
            let (tx, rx) = mpsc::channel();
            let mut settings = Settings::default();
            settings.max_tokens = 48;
            service::generate(
                m,
                99,
                vec![Message::new(
                    "user",
                    "Ответь по-русски одним предложением: что можно сделать вечером дома?".into(),
                )],
                settings,
                (0, 1.0),
                Arc::new(AtomicBool::new(false)),
                tx,
                eframe::egui::Context::default(),
            );
            let deadline = Instant::now() + Duration::from_secs(120);
            let mut text = String::new();
            let mut stats = GenerationStats::default();
            while Instant::now() < deadline {
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(Event::Chunk(t)) => text.push_str(&t),
                    Ok(Event::Stats(_, s, true)) => stats = s,
                    Ok(Event::Done(_)) => {
                        if text.is_empty() || stats.output_tokens.unwrap_or(0) == 0 {
                            return Err("No text or actual token count".into());
                        }
                        return Ok(stats);
                    }
                    Ok(Event::Error(e)) => return Err(e),
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            Err("Generation timeout".into())
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        let all = catalog_values(parse_array(&run(&["ls", "--json"]).unwrap()).unwrap());
        let other = all
            .iter()
            .find(|m| m.key == "lms:phi4-reasoner-uncensored")
            .expect("local Phi model")
            .clone();
        let (ctx, tx, rx) = {
            let (tx, rx) = mpsc::channel();
            (eframe::egui::Context::default(), tx, rx)
        };
        connect(
            root.clone(),
            other.clone(),
            Some(ModelChoice::strata()),
            tx.clone(),
            ctx.clone(),
            Arc::new(AtomicBool::new(false)),
        );
        let lm = wait_ready(&rx).and_then(|_| reply(other.clone()));
        // Always restore the user's Qwen4, including after a failed test.
        let _ = stop_choice(&root, &other);
        connect(
            root.clone(),
            ModelChoice::strata(),
            None,
            tx,
            ctx,
            Arc::new(AtomicBool::new(false)),
        );
        let strata = wait_ready(&rx).and_then(|_| reply(ModelChoice::strata()));
        let report = serde_json::json!({"lm_studio":lm,"strata":strata});
        std::fs::write(
            root.join("desktop/integration-check.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        assert!(report["lm_studio"]["Ok"].is_object(), "LM Studio: {report}");
        assert!(report["strata"]["Ok"].is_object(), "Strata: {report}");
    }
    #[test]
    fn parses_cli_with_startup_line() {
        assert_eq!(
            parse_array(
                "Starting service...\n[{\"type\":\"llm\"}]\nWarning: background service message\n"
            )
            .unwrap()
            .len(),
            1
        );
        assert_eq!(
            parse_array("Starting service...\n[{\"type\":\"llm\"}]\n")
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn catalog_excludes_embeddings_and_preserves_exact_load_key() {
        let c = catalog_values(vec![
            serde_json::json!({"type":"embedding","modelKey":"e"}),
            serde_json::json!({"type":"llm","modelKey":"a","displayName":"A","indexedModelIdentifier":"publisher/A.gguf","maxContextLength":4096}),
        ]);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].load_key, "a");
        assert_eq!(c[1].context, 4096);
        assert!(c[1].model_id.starts_with("strata-gui-"));
    }
}
