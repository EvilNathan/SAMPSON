//! Plugin SAMPSON Rust Fase 8 — pengganti Hual/SAMPSON (JSON).
//!
//! Clean-room: ditulis dari `pawn/a_json.inc` (16 native, konstanta
//! tipe + error) dan README repo aslinya. Source C++ plugin asli
//! tidak dibaca. Mesin JSON memakai crate `plugin-json`.
//!
//! Handle `JSONNode:`/`JSONArray:` mulai dari 1 (README:
//! `json_get_node` mengembalikan 0 bila node tidak ada). Path
//! memakai delimiter (default '/'), segmen numerik mengindeks
//! array. File dibaca dari `scriptfiles/` (README).

use plugin_json::Json;
use samp_plugin_sdk::{Host, NativeCall, Plugin};
#[cfg(feature = "export")]
use samp_plugin_sdk::export_plugin;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const JSON_NULL: i32 = 0;
pub const JSON_STRING: i32 = 1;
pub const JSON_NUMBER: i32 = 2;
pub const JSON_BOOL: i32 = 3;
pub const JSON_ARRAY: i32 = 4;
pub const JSON_NODE: i32 = 5;

pub const JSON_ERROR_NONE: i32 = 0;
pub const JSON_ERROR_SCRIPTFILES_PATH_NOT_FOUND: i32 = 1;
pub const JSON_ERROR_FAILED_READING_FILE: i32 = 2;
pub const JSON_ERROR_INVALID_JSON_PATH: i32 = 3;

pub fn sampson_type(value: &Json) -> i32 {
    match value {
        Json::Null => JSON_NULL,
        Json::String(_) => JSON_STRING,
        Json::Int(_) | Json::Float(_) => JSON_NUMBER,
        Json::Bool(_) => JSON_BOOL,
        Json::Array(_) => JSON_ARRAY,
        Json::Object(_) => JSON_NODE,
    }
}

/// Ikuti path berdelimiter dari root. Path kosong = root sendiri.
/// Mengembalikan (nilai, nama kunci terakhir).
pub fn resolve_path<'a>(
    root: &'a Json,
    path: &str,
    delim: char,
) -> Option<(&'a Json, Option<String>)> {
    let path = path.trim_matches('\0');
    if path.is_empty() {
        return Some((root, None));
    }
    let mut current = root;
    let mut name: Option<String> = None;
    for segment in path.split(delim) {
        if segment.is_empty() {
            continue;
        }
        match current {
            Json::Object(_) => {
                current = current.get_key(segment)?;
                name = Some(segment.to_owned());
            }
            Json::Array(items) => {
                let index: usize = segment.parse().ok()?;
                current = items.get(index)?;
                name = None;
            }
            _ => return None,
        }
    }
    Some((current, name))
}

#[derive(Debug, Clone)]
pub struct SampsonEntry {
    pub value: Json,
    pub name: Option<String>,
}

#[derive(Debug, Default)]
pub struct SampsonState {
    pub nodes: HashMap<i32, SampsonEntry>,
    next: i32,
    pub last_error: i32,
    pub last_error_extra: i32,
    pub last_error_detail: String,
}

impl SampsonState {
    pub fn new() -> Self {
        SampsonState {
            next: 1,
            ..Default::default()
        }
    }

    pub fn alloc(&mut self, value: Json, name: Option<String>) -> i32 {
        let id = self.next;
        self.next += 1;
        self.nodes.insert(id, SampsonEntry { value, name });
        id
    }

    pub fn set_error(&mut self, code: i32, extra: i32, detail: &str) {
        self.last_error = code;
        self.last_error_extra = extra;
        self.last_error_detail = detail.to_owned();
    }

    pub fn clear_error(&mut self) {
        self.set_error(JSON_ERROR_NONE, 0, "");
    }

    pub fn parse_string(&mut self, text: &str) -> i32 {
        match Json::parse(text) {
            Ok(value) => {
                self.clear_error();
                self.alloc(value, None)
            }
            Err(e) => {
                self.set_error(JSON_ERROR_FAILED_READING_FILE, 0, &e);
                0
            }
        }
    }

    pub fn parse_file(&mut self, path: &str) -> i32 {
        // README: file di direktori scriptfiles.
        let candidates = [format!("scriptfiles/{path}"), path.to_owned()];
        let mut last_err = String::new();
        for candidate in &candidates {
            match std::fs::read_to_string(candidate) {
                Ok(text) => return self.parse_string(&text),
                Err(e) => last_err = format!("{candidate}: {e}"),
            }
        }
        if !std::path::Path::new("scriptfiles").is_dir() {
            self.set_error(
                JSON_ERROR_SCRIPTFILES_PATH_NOT_FOUND,
                0,
                "scriptfiles tidak ditemukan",
            );
        } else {
            self.set_error(JSON_ERROR_FAILED_READING_FILE, 0, &last_err);
        }
        0
    }

    fn resolve(&mut self, node: i32, path: &str, delim: char) -> Option<(Json, Option<String>)> {
        let entry = self.nodes.get(&node)?;
        let root = entry.value.clone();
        let root_name = entry.name.clone();
        match resolve_path(&root, path, delim) {
            Some((value, name)) => {
                self.clear_error();
                Some((value.clone(), name.or(root_name)))
            }
            None => {
                self.set_error(
                    JSON_ERROR_INVALID_JSON_PATH,
                    0,
                    &format!("path tidak ada: {path}"),
                );
                None
            }
        }
    }
}

fn delim_of(call: &NativeCall, index: usize) -> char {
    let cell = call.cell(index);
    if cell == 0 {
        '/'
    } else {
        char::from_u32(cell as u32).unwrap_or('/')
    }
}

#[derive(Default)]
pub struct SampsonPlugin {
    state: Arc<Mutex<SampsonState>>,
}

impl Plugin for SampsonPlugin {
    fn name(&self) -> &'static str {
        "SAMPSON"
    }
    fn version(&self) -> &'static str {
        "0.2.0"
    }

    fn on_load(&mut self, host: &Host) -> Result<(), String> {
        macro_rules! reg {
            ($name:expr, $sig:expr, $body:expr) => {{
                let state = self.state.clone();
                host.register_native($name, $sig, move |call: &mut NativeCall| {
                    let state = &state;
                    $body(state, call)
                })
                .map_err(|e| format!("{} gagal daftar: {e}", $name))?;
            }};
        }
        type State = Arc<Mutex<SampsonState>>;

        reg!(
            "json_parse_file",
            "s",
            |state: &State, call: &mut NativeCall| {
                state.lock().unwrap().parse_file(&call.string(0))
            }
        );
        reg!(
            "json_parse_string",
            "s",
            |state: &State, call: &mut NativeCall| {
                state.lock().unwrap().parse_string(&call.string(0))
            }
        );
        reg!("json_close", "i", |state: &State, call: &mut NativeCall| {
            let mut st = state.lock().unwrap();
            if st.nodes.remove(&call.cell(0)).is_some() {
                st.clear_error();
                1
            } else {
                0
            }
        });
        reg!(
            "json_get_type",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((value, _)) => sampson_type(&value),
                    None => JSON_NULL,
                }
            }
        );
        reg!(
            "json_get_node",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((value, name)) => st.alloc(value, name),
                    None => 0,
                }
            }
        );
        reg!(
            "json_get_bool",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((Json::Bool(b), _)) => b as i32,
                    _ => 0,
                }
            }
        );
        reg!(
            "json_get_int",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((value, _)) => value.as_int().unwrap_or(0) as i32,
                    None => 0,
                }
            }
        );
        reg!(
            "json_get_float",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((value, _)) => (value.as_float().unwrap_or(0.0) as f32).to_bits() as i32,
                    None => 0,
                }
            }
        );
        // (node, dst[], len, path[], packed, path_delim)
        reg!(
            "json_get_string",
            "iSisi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                let text = match st.resolve(call.cell(0), &call.string(2), delim_of(call, 4)) {
                    Some((Json::String(s), _)) => s,
                    Some((value, _)) => match value {
                        Json::Int(i) => i.to_string(),
                        Json::Float(f) => f.to_string(),
                        Json::Bool(b) => b.to_string(),
                        _ => String::new(),
                    },
                    None => String::new(),
                };
                drop(st);
                // packed=true tidak didukung ABI (tulis unpacked).
                call.write_string(1, &text);
                1
            }
        );
        // (node, dst[], len, packed)
        reg!(
            "json_get_name",
            "iSi",
            |state: &State, call: &mut NativeCall| {
                let st = state.lock().unwrap();
                let name = st.nodes.get(&call.cell(0)).and_then(|e| e.name.clone());
                drop(st);
                match name {
                    Some(name) => {
                        call.write_string(1, &name);
                        1
                    }
                    None => {
                        call.write_string(1, "");
                        0
                    }
                }
            }
        );
        reg!(
            "json_get_array",
            "isi",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                match st.resolve(call.cell(0), &call.string(1), delim_of(call, 2)) {
                    Some((value @ Json::Array(_), name)) => st.alloc(value, name),
                    _ => 0,
                }
            }
        );
        reg!(
            "json_array_count",
            "i",
            |state: &State, call: &mut NativeCall| {
                let st = state.lock().unwrap();
                match st.nodes.get(&call.cell(0)) {
                    Some(entry) => match &entry.value {
                        Json::Array(items) => items.len() as i32,
                        _ => 0,
                    },
                    None => 0,
                }
            }
        );
        reg!(
            "json_array_at",
            "ii",
            |state: &State, call: &mut NativeCall| {
                let mut st = state.lock().unwrap();
                let child = match st.nodes.get(&call.cell(0)) {
                    Some(entry) => match &entry.value {
                        Json::Array(items) if call.cell(1) >= 0 => {
                            items.get(call.cell(1) as usize).cloned()
                        }
                        _ => None,
                    },
                    None => None,
                };
                match child {
                    Some(value) => st.alloc(value, None),
                    None => {
                        st.set_error(JSON_ERROR_INVALID_JSON_PATH, call.cell(1), "indeks array");
                        0
                    }
                }
            }
        );
        reg!(
            "json_get_last_error",
            "",
            |state: &State, _call: &mut NativeCall| { state.lock().unwrap().last_error }
        );
        reg!(
            "json_get_last_error_extra",
            "",
            |state: &State, _call: &mut NativeCall| { state.lock().unwrap().last_error_extra }
        );
        // (errno, dst[], len)
        reg!(
            "json_get_error_extra_string",
            "iS",
            |state: &State, call: &mut NativeCall| {
                let st = state.lock().unwrap();
                let text = if call.cell(0) == st.last_error && !st.last_error_detail.is_empty() {
                    st.last_error_detail.clone()
                } else {
                    match call.cell(0) {
                        JSON_ERROR_NONE => "None".to_owned(),
                        JSON_ERROR_SCRIPTFILES_PATH_NOT_FOUND => {
                            "Could not get scriptfiles path".to_owned()
                        }
                        JSON_ERROR_FAILED_READING_FILE => "Could not read input file.".to_owned(),
                        JSON_ERROR_INVALID_JSON_PATH => {
                            "Invalid JSON path given. Node does not exist.".to_owned()
                        }
                        _ => String::new(),
                    }
                };
                drop(st);
                if call.write_string(1, &text) {
                    1
                } else {
                    0
                }
            }
        );

        host.log_info("plugin-sampson siap (16 native)");
        Ok(())
    }
}

#[cfg(feature = "export")]
export_plugin!(SampsonPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_path_dan_tipe() {
        let mut st = SampsonState::new();
        let root = st.parse_string(
            r#"{"player":{"name":"Alex","score":10,"vip":true,"pos":1.5},"items":[7,8,9],"nil":null}"#,
        );
        assert!(root >= 1);
        let (value, name) = st.resolve(root, "player/name", '/').unwrap();
        assert_eq!(value, Json::String("Alex".into()));
        assert_eq!(name.as_deref(), Some("name"));
        assert_eq!(sampson_type(&value), JSON_STRING);
        let (score, _) = st.resolve(root, "player/score", '/').unwrap();
        assert_eq!(score.as_int(), Some(10));
        let (item, _) = st.resolve(root, "items/1", '/').unwrap();
        assert_eq!(item, Json::Int(8));
        let (nil, _) = st.resolve(root, "nil", '/').unwrap();
        assert_eq!(sampson_type(&nil), JSON_NULL);
        // Delimiter lain.
        let (vip, _) = st.resolve(root, "player.vip", '.').unwrap();
        assert_eq!(vip, Json::Bool(true));
        // Path kosong = root.
        let (whole, _) = st.resolve(root, "", '/').unwrap();
        assert_eq!(sampson_type(&whole), JSON_NODE);
        // Path tidak ada → error 3.
        assert!(st.resolve(root, "player/missing", '/').is_none());
        assert_eq!(st.last_error, JSON_ERROR_INVALID_JSON_PATH);
    }

    #[test]
    fn parse_error_dan_close() {
        let mut st = SampsonState::new();
        assert_eq!(st.parse_string("{rusak"), 0);
        assert_eq!(st.last_error, JSON_ERROR_FAILED_READING_FILE);
        let root = st.parse_string("[1,2,3]");
        assert!(root >= 1);
        assert_eq!(st.last_error, JSON_ERROR_NONE);
        assert!(st.nodes.remove(&root).is_some());
        assert!(st.nodes.remove(&root).is_none());
    }
}
