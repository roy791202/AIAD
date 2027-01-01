//! PD-START-INVALID-TOOL-01: what the app starts with, whatever is in the settings file.
//! Nothing here writes, and no value of the file is in a message.

use eluslot_exec::{is_cli_path_activatable, is_mcp_endpoint_activatable, AgentSettingsDocument};
use eluslot_ports::{FileSystemPort, PortError};
use serde_json::{Map, Value};

use crate::settings::{HostSettings, HOST_SETTINGS_VERSION};

pub(crate) enum StoredSettings {
    Missing,
    /// As they are in the file.
    Good(HostSettings),
    /// Not all of the file could be used.
    Partly(HostSettings, String),
    /// It is there, but what is in it is not known.
    Unreadable(String),
}

pub(crate) fn read_settings(fs: &dyn FileSystemPort, path: &str) -> StoredSettings {
    let partly = |settings, reason: &str| {
        StoredSettings::Partly(
            settings,
            format!(
                "{reason}設定檔沒有被更動，位置：{path}。\
                 下次儲存設定時，會先在同一個資料夾留一份舊檔。"
            ),
        )
    };
    let bytes = match fs.read(path) {
        Ok(bytes) => bytes,
        Err(PortError::NotFound(_)) => return StoredSettings::Missing,
        Err(_) => {
            return StoredSettings::Unreadable(format!(
                "設定檔無法讀取，這次先用預設的設定，也不能儲存設定。請在它可以讀取後\
                 重新啟動程式。設定檔沒有被更動，位置：{path}。"
            ))
        }
    };
    // Some editors put this mark at the start of a file.
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let file = serde_json::from_slice(text);
    if let Some(settings) = serde_json::from_slice(text).ok().filter(is_usable) {
        return match file {
            Ok(file) if has_more(&file, &settings) => partly(settings, HAS_MORE),
            _ => StoredSettings::Good(settings),
        };
    }
    match file {
        Ok(Value::Object(file)) => {
            let (mut settings, wrong) = usable_part(&file);
            let was_live = settings.agent_active;
            if !was_live || !has_tool_settings(&file) {
                settings.revoke_agent_live();
            }
            let live = if was_live && !settings.agent_active { "Live 已先關閉。" } else { "" };
            if wrong.is_empty() {
                partly(
                    settings,
                    &format!("設定檔缺少一些項目，這次先用預設值補上。{live}"),
                )
            } else {
                let names = wrong.join("、");
                partly(
                    settings,
                    &format!("設定檔裡這些項目的值不能用，這次先用預設值：{names}。{live}"),
                )
            }
        }
        _ => partly(
            HostSettings::defaults(),
            "設定檔的內容已損壞，這次先用預設的設定。",
        ),
    }
}

const HAS_MORE: &str = "設定檔來自較新的版本，或有這個版本不認識的項目；\
    從這個版本儲存後，新的設定檔不會有那些項目。";

/// A save by this version would lose something of `file`, or mix two versions.
fn has_more(file: &Value, settings: &HostSettings) -> bool {
    settings.version > HOST_SETTINGS_VERSION
        || serde_json::to_value(settings).is_ok_and(|known| has_unknown(file, &known))
}

fn has_unknown(file: &Value, known: &Value) -> bool {
    let (Value::Object(file), Value::Object(known)) = (file, known) else {
        return false;
    };
    file.iter().any(|(key, value)| match known.get(key) {
        Some(part) => has_unknown(value, part),
        None => true,
    })
}

fn is_usable(settings: &HostSettings) -> bool {
    settings.validate().is_ok()
}

/// The defaults with every value of `file` that can be used, and the names of the others.
fn usable_part(file: &Map<String, Value>) -> (HostSettings, Vec<String>) {
    let mut all = serde_json::to_value(HostSettings::defaults()).unwrap_or_default();
    let mut wrong = Vec::new();
    take_usable(&mut all, "", file, &mut wrong);
    let settings = serde_json::from_value(all).unwrap_or_default();
    (settings, wrong)
}

fn take_usable(all: &mut Value, at: &str, file: &Map<String, Value>, wrong: &mut Vec<String>) {
    for (key, value) in file {
        let Some(part) = all.pointer_mut(at).and_then(Value::as_object_mut) else {
            return;
        };
        let default = part.insert(key.clone(), value.clone());
        if serde_json::from_value(all.clone()).is_ok_and(|s| is_usable(&s)) {
            continue;
        }
        if let (Some(part), Some(default)) = (all.pointer_mut(at), default) {
            part[key] = default;
        }
        let place = format!("{at}/{key}");
        match value {
            Value::Object(inner) if all.pointer(&place).is_some_and(Value::is_object) => {
                take_usable(all, &place, inner, wrong)
            }
            _ => wrong.push(place[1..].replace('/', ".")),
        }
    }
}

/// The tool settings are in the file, and all of them can be used.
fn has_tool_settings(file: &Map<String, Value>) -> bool {
    file.get("agent")
        .is_some_and(|agent| serde_json::from_value::<AgentSettingsDocument>(agent.clone()).is_ok())
}

/// Why Live cannot stay on with these settings.
pub(crate) fn live_problem(fs: &dyn FileSystemPort, settings: &HostSettings) -> Option<String> {
    let path = &settings.agent.cli.selected_config().path;
    if path.trim().is_empty() {
        Some(tool_problem(settings, "還沒有填路徑"))
    } else if !is_cli_path_activatable(path, fs) {
        Some(tool_problem(settings, "找不到這個檔案"))
    } else if !is_mcp_endpoint_activatable(&settings.agent.mcp.endpoint) {
        Some("MCP 端點不可空白，也不可為 :8788 或 :8787".into())
    } else {
        None
    }
}

pub(crate) fn tool_problem(settings: &HostSettings, reason: &str) -> String {
    format!("{} 執行檔：{reason}", settings.agent.cli.selected.label())
}
