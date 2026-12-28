//! Plugin pawn-json Rust Fase 8 — pengganti Southclaws/pawn-json.
//!
//! Clean-room: ditulis dari `pawn/json.inc` (43 native + alias
//! PawnPlus) dan README repo aslinya. Source plugin asli (Rust)
//! tidak dibaca.
//!
//! Mesin JSON ditulis sendiri di file ini (parser penuh RFC 8259:
//! string+escape+surrogate pair, angka int/float, literal, nesting
//! berbatas kedalaman; serializer compact + pretty) dan dipakai
//! ulang crate `plugin-requests` + `plugin-sampson` lewat API
//! publik [`Json`]/[`NodeStore`].
//!
//! Konvensi return mengikuti README: fungsi `JSON_Get*`/`JSON_Set*`
//! mengembalikan 0 = sukses, bukan-0 = error (contoh README:
//! `if (ret) { err(...) }`). Node id mulai 0, `Node:-1` invalid.

#[cfg(feature = "export")]
use samp_plugin_sdk::export_plugin;
use samp_plugin_sdk::{Host, NativeCall, Plugin};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const JSON_NODE_NUMBER: i32 = 0;
pub const JSON_NODE_BOOLEAN: i32 = 1;
pub const JSON_NODE_STRING: i32 = 2;
pub const JSON_NODE_OBJECT: i32 = 3;
pub const JSON_NODE_ARRAY: i32 = 4;
pub const JSON_NODE_NULL: i32 = 5;

pub const MAX_DEPTH: usize = 512;

// ---------------------------------------------------------------------------
// Nilai JSON + parser + serializer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn node_type(&self) -> i32 {
        match self {
            Json::Int(_) | Json::Float(_) => JSON_NODE_NUMBER,
            Json::Bool(_) => JSON_NODE_BOOLEAN,
            Json::String(_) => JSON_NODE_STRING,
            Json::Object(_) => JSON_NODE_OBJECT,
            Json::Array(_) => JSON_NODE_ARRAY,
            Json::Null => JSON_NODE_NULL,
        }
    }

    pub fn get_key(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn set_key(&mut self, key: &str, value: Json) -> bool {
        match self {
            Json::Object(pairs) => {
                if let Some(slot) = pairs.iter_mut().find(|(k, _)| k == key) {
                    slot.1 = value;
                } else {
                    pairs.push((key.to_owned(), value));
                }
                true
            }
            _ => false,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Json::Int(i) => Some(*i),
            Json::Float(f) if f.is_finite() => Some(*f as i64),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        match self {
            Json::Int(i) => Some(*i as f64),
            Json::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn parse(input: &str) -> Result<Json, String> {
        let mut p = Parser {
            chars: input.chars().collect(),
            pos: 0,
        };
        p.skip_ws();
        let value = p.value(0)?;
        p.skip_ws();
        if p.pos != p.chars.len() {
            return Err(format!("karakter berlebih di posisi {}", p.pos));
        }
        Ok(value)
    }

    pub fn stringify(&self, pretty: bool) -> String {
        let mut out = String::new();
        self.write(&mut out, pretty, 0);
        out
    }

    fn write(&self, out: &mut String, pretty: bool, indent: usize) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => out.push_str(&i.to_string()),
            Json::Float(f) => out.push_str(&format_float(*f)),
            Json::String(s) => write_json_string(out, s),
            Json::Array(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                        out.push_str(&"  ".repeat(indent + 1));
                    }
                    item.write(out, pretty, indent + 1);
                }
                if pretty {
                    out.push('\n');
                    out.push_str(&"  ".repeat(indent));
                }
                out.push(']');
            }
            Json::Object(pairs) => {
                if pairs.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if pretty {
                        out.push('\n');
                        out.push_str(&"  ".repeat(indent + 1));
                    }
                    write_json_string(out, k);
                    out.push(':');
                    if pretty {
                        out.push(' ');
                    }
                    v.write(out, pretty, indent + 1);
                }
                if pretty {
                    out.push('\n');
                    out.push_str(&"  ".repeat(indent));
                }
                out.push('}');
            }
        }
    }
}

fn format_float(f: f64) -> String {
    if !f.is_finite() {
        return "null".to_owned();
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".to_owned()
        } else {
            "0.0".to_owned()
        };
    }
    let s = format!("{f}");
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        format!("{s}.0")
    }
}

fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("diharapkan '{c}' di posisi {}", self.pos))
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, String> {
        for c in word.chars() {
            self.expect(c)?;
        }
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err("nesting JSON terlalu dalam".into());
        }
        match self.peek() {
            Some('{') => {
                self.pos += 1;
                let mut pairs: Vec<(String, Json)> = Vec::new();
                self.skip_ws();
                if self.peek() == Some('}') {
                    self.pos += 1;
                    return Ok(Json::Object(pairs));
                }
                loop {
                    self.skip_ws();
                    let key = self.string()?;
                    self.skip_ws();
                    self.expect(':')?;
                    self.skip_ws();
                    let val = self.value(depth + 1)?;
                    // Kunci duplikat: nilai terakhir menang, posisi pertama.
                    if let Some(slot) = pairs.iter_mut().find(|(k, _)| *k == key) {
                        slot.1 = val;
                    } else {
                        pairs.push((key, val));
                    }
                    self.skip_ws();
                    match self.peek() {
                        Some(',') => self.pos += 1,
                        Some('}') => {
                            self.pos += 1;
                            return Ok(Json::Object(pairs));
                        }
                        _ => return Err(format!("diharapkan ',' atau '}}' di {}", self.pos)),
                    }
                }
            }
            Some('[') => {
                self.pos += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.peek() == Some(']') {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                loop {
                    self.skip_ws();
                    items.push(self.value(depth + 1)?);
                    self.skip_ws();
                    match self.peek() {
                        Some(',') => self.pos += 1,
                        Some(']') => {
                            self.pos += 1;
                            return Ok(Json::Array(items));
                        }
                        _ => return Err(format!("diharapkan ',' atau ']' di {}", self.pos)),
                    }
                }
            }
            Some('"') => Ok(Json::String(self.string()?)),
            Some('t') => self.literal("true", Json::Bool(true)),
            Some('f') => self.literal("false", Json::Bool(false)),
            Some('n') => self.literal("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            _ => Err(format!("nilai JSON tidak valid di posisi {}", self.pos)),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("string tidak tertutup")?;
            self.pos += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.peek().ok_or("escape tidak tertutup")?;
                    self.pos += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{08}'),
                        'f' => out.push('\u{0C}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // Surrogate pair wajib menyusul.
                                if self.peek() == Some('\\') {
                                    self.pos += 1;
                                    self.expect('u')?;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err("surrogate rendah tidak valid".into());
                                    }
                                    let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(cp).ok_or("code point tidak valid")?);
                                } else {
                                    return Err("surrogate tinggi tanpa pasangan".into());
                                }
                            } else if (0xDC00..0xE000).contains(&hi) {
                                return Err("surrogate rendah yatim".into());
                            } else {
                                out.push(char::from_u32(hi).ok_or("code point tidak valid")?);
                            }
                        }
                        _ => return Err(format!("escape tidak dikenal '\\{e}'")),
                    }
                }
                c if (c as u32) < 0x20 => {
                    return Err("karakter kontrol mentah di string".into());
                }
                c => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut v: u32 = 0;
        for _ in 0..4 {
            let c = self.peek().ok_or("\\u tidak lengkap")?;
            self.pos += 1;
            let d = c.to_digit(16).ok_or("\\u bukan hex")?;
            v = (v << 4) | d;
        }
        Ok(v)
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        match self.peek() {
            Some('0') => self.pos += 1,
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return Err("angka tidak valid".into()),
        }
        let mut is_float = false;
        if self.peek() == Some('.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err("fraksi angka kosong".into());
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err("eksponen angka kosong".into());
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        if !is_float {
            if let Ok(i) = text.parse::<i64>() {
                return Ok(Json::Int(i));
            }
        }
        text.parse::<f64>()
            .map(Json::Float)
            .map_err(|_| format!("angka tidak valid: {text}"))
    }
}

// ---------------------------------------------------------------------------
// Node store (handle Node: + GC toggle/cleanup)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct NodeEntry {
    pub value: Json,
    pub gc: bool,
}

#[derive(Debug, Default)]
pub struct NodeStore {
    pub nodes: HashMap<i32, NodeEntry>,
    next: i32,
}

impl NodeStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn alloc(&mut self, value: Json) -> i32 {
        let id = self.next;
        self.next += 1;
        self.nodes.insert(id, NodeEntry { value, gc: true });
        id
    }

    pub fn get(&self, id: i32) -> Option<&Json> {
        self.nodes.get(&id).map(|e| &e.value)
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut Json> {
        self.nodes.get_mut(&id).map(|e| &mut e.value)
    }

    pub fn take(&mut self, id: i32) -> Option<Json> {
        self.nodes.remove(&id).map(|e| e.value)
    }

    pub fn count(&self) -> i32 {
        self.nodes.len() as i32
    }

    /// `JSON_Cleanup(node, auto)`: auto=true menghormati ToggleGC.
    pub fn cleanup(&mut self, id: i32, auto: bool) -> i32 {
        match self.nodes.get(&id) {
            Some(entry) if auto && !entry.gc => 0,
            Some(_) => {
                self.nodes.remove(&id);
                0
            }
            None => 1,
        }
    }

    pub fn toggle_gc(&mut self, id: i32, toggle: bool) -> i32 {
        match self.nodes.get_mut(&id) {
            Some(entry) => {
                entry.gc = toggle;
                0
            }
            None => 1,
        }
    }

    /// Append b ke a (objek+objek / array+array); kedua input
    /// dihapus dari store persis komentar .inc. -1 bila gagal.
    pub fn append(&mut self, a: i32, b: i32) -> i32 {
        let (Some(va), Some(vb)) = (self.get(a).cloned(), self.get(b).cloned()) else {
            return -1;
        };
        let merged = match (va, vb) {
            (Json::Object(mut pa), Json::Object(pb)) => {
                for (k, v) in pb {
                    if let Some(slot) = pa.iter_mut().find(|(ek, _)| *ek == k) {
                        slot.1 = v;
                    } else {
                        pa.push((k, v));
                    }
                }
                Json::Object(pa)
            }
            (Json::Array(mut ia), Json::Array(ib)) => {
                ia.extend(ib);
                Json::Array(ia)
            }
            _ => return -1,
        };
        self.nodes.remove(&a);
        self.nodes.remove(&b);
        self.alloc(merged)
    }
}

pub type SharedStore = Arc<Mutex<NodeStore>>;

pub fn new_shared_store() -> SharedStore {
    Arc::new(Mutex::new(NodeStore::new()))
}

// ---------------------------------------------------------------------------
// Natives pawn-json (43 + alias PawnPlus JSON_array_append)
// ---------------------------------------------------------------------------

fn read_json_file(path: &str) -> Result<String, String> {
    // Path apa adanya dulu, lalu relatif scriptfiles/ (konvensi SA-MP).
    if let Ok(s) = std::fs::read_to_string(path) {
        return Ok(s);
    }
    std::fs::read_to_string(format!("scriptfiles/{path}")).map_err(|e| format!("baca {path}: {e}"))
}

#[derive(Default)]
pub struct JsonPlugin {
    store: SharedStore,
}

impl Plugin for JsonPlugin {
    fn name(&self) -> &'static str {
        "pawn-json"
    }
    fn version(&self) -> &'static str {
        "1.2.0"
    }

    fn on_load(&mut self, host: &Host) -> Result<(), String> {
        register_json_natives(host, &self.store, "JSON_")?;
        // Alias PawnPlus tanpa `= JSON_ArrayAppend` di .inc asli.
        let store = self.store.clone();
        host.register_native("JSON_array_append", "isi", move |call| {
            array_append(&store, call)
        })
        .map_err(|e| format!("JSON_array_append gagal daftar: {e}"))?;
        host.log_info("plugin-json siap (43 native pawn-json)");
        Ok(())
    }
}

/// Daftarkan native JSON berprefix `JSON_` (pawn-json) atau `Json`
/// (pawn-requests, subset). Prefix menentukan nama persis .inc.
pub fn register_json_natives(host: &Host, store: &SharedStore, prefix: &str) -> Result<(), String> {
    let pawn_json = prefix == "JSON_";
    macro_rules! reg {
        ($name:expr, $sig:expr, $body:expr) => {{
            let store = store.clone();
            let full = format!("{prefix}{}", $name);
            host.register_native(&full, $sig, move |call: &mut NativeCall| {
                let store = &store;
                $body(store, call)
            })
            .map_err(|e| format!("{full} gagal daftar: {e}"))?;
        }};
    }

    reg!(
        "Parse",
        "sr",
        |store: &SharedStore, call: &mut NativeCall| {
            match Json::parse(&call.string(0)) {
                Ok(value) => {
                    let id = store.lock().unwrap().alloc(value);
                    call.write_ref(1, id);
                    0
                }
                Err(_) => 1,
            }
        }
    );
    if pawn_json {
        reg!(
            "ParseFile",
            "sr",
            |store: &SharedStore, call: &mut NativeCall| {
                let text = match read_json_file(&call.string(0)) {
                    Ok(t) => t,
                    Err(_) => return 1,
                };
                match Json::parse(&text) {
                    Ok(value) => {
                        let id = store.lock().unwrap().alloc(value);
                        call.write_ref(1, id);
                        0
                    }
                    Err(_) => 1,
                }
            }
        );
        reg!(
            "SaveFile",
            "sii",
            |store: &SharedStore, call: &mut NativeCall| {
                let path = call.string(0);
                let node = call.cell(1);
                let pretty = call.cell(2) != 0;
                let text = {
                    let st = store.lock().unwrap();
                    match st.get(node) {
                        Some(v) => v.stringify(pretty),
                        None => return 1,
                    }
                };
                match std::fs::write(&path, text) {
                    Ok(()) => 0,
                    Err(_) => 1,
                }
            }
        );
    }
    reg!(
        "Stringify",
        if pawn_json { "iSi" } else { "iS" },
        |store: &SharedStore, call: &mut NativeCall| {
            let node = call.cell(0);
            let pretty = pawn_json && call.cell(2) != 0;
            let st = store.lock().unwrap();
            match st.get(node) {
                Some(v) => {
                    let text = v.stringify(pretty);
                    drop(st);
                    if call.write_string(1, &text) {
                        0
                    } else {
                        1
                    }
                }
                None => 1,
            }
        }
    );
    reg!(
        "NodeType",
        "i",
        |store: &SharedStore, call: &mut NativeCall| {
            store
                .lock()
                .unwrap()
                .get(call.cell(0))
                .map(|v| v.node_type())
                .unwrap_or(JSON_NODE_NULL)
        }
    );
    reg!(
        "Object",
        "v",
        |store: &SharedStore, call: &mut NativeCall| {
            // Pasangan key(string variadic), value(Node: cell variadic).
            let mut pairs: Vec<(String, Json)> = Vec::new();
            let mut st = store.lock().unwrap();
            let mut i = 0;
            while i + 1 < call.arg_count() {
                let key = call.string(i);
                let child = call.ref_value(i + 1);
                let value = st.get(child).cloned().unwrap_or(Json::Null);
                if let Some(slot) = pairs.iter_mut().find(|(k, _)| *k == key) {
                    slot.1 = value;
                } else {
                    pairs.push((key, value));
                }
                i += 2;
            }
            st.alloc(Json::Object(pairs))
        }
    );
    reg!("Int", "i", |store: &SharedStore, call: &mut NativeCall| {
        store.lock().unwrap().alloc(Json::Int(call.cell(0) as i64))
    });
    reg!("Bool", "i", |store: &SharedStore, call: &mut NativeCall| {
        store.lock().unwrap().alloc(Json::Bool(call.cell(0) != 0))
    });
    reg!(
        "Float",
        "f",
        |store: &SharedStore, call: &mut NativeCall| {
            store
                .lock()
                .unwrap()
                .alloc(Json::Float(call.float(0) as f64))
        }
    );
    reg!(
        "String",
        "s",
        |store: &SharedStore, call: &mut NativeCall| {
            store.lock().unwrap().alloc(Json::String(call.string(0)))
        }
    );
    reg!(
        "Array",
        "v",
        |store: &SharedStore, call: &mut NativeCall| {
            let mut items = Vec::new();
            let mut st = store.lock().unwrap();
            for i in 0..call.arg_count() {
                let child = call.ref_value(i);
                items.push(st.get(child).cloned().unwrap_or(Json::Null));
            }
            st.alloc(Json::Array(items))
        }
    );
    reg!(
        "Append",
        "ii",
        |store: &SharedStore, call: &mut NativeCall| {
            store.lock().unwrap().append(call.cell(0), call.cell(1))
        }
    );

    if pawn_json {
        reg!(
            "Remove",
            "is",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let key = call.string(1);
                let mut st = store.lock().unwrap();
                match st.get_mut(node) {
                    Some(Json::Object(pairs)) => {
                        let before = pairs.len();
                        pairs.retain(|(k, _)| *k != key);
                        if pairs.len() != before {
                            0
                        } else {
                            1
                        }
                    }
                    _ => 1,
                }
            }
        );
        reg!(
            "RemoveNode",
            "ii",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let input = call.cell(1);
                let mut st = store.lock().unwrap();
                let Some(target) = st.get(input).cloned() else {
                    return 1;
                };
                match st.get_mut(node) {
                    Some(Json::Array(items)) => match items.iter().position(|v| *v == target) {
                        Some(pos) => {
                            items.remove(pos);
                            0
                        }
                        None => 1,
                    },
                    _ => 1,
                }
            }
        );
        reg!(
            "RemoveIndex",
            "ii",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let index = call.cell(1);
                let mut st = store.lock().unwrap();
                match st.get_mut(node) {
                    Some(Json::Array(items)) if index >= 0 && (index as usize) < items.len() => {
                        items.remove(index as usize);
                        0
                    }
                    _ => 1,
                }
            }
        );
    }

    // Set*
    reg!(
        "SetObject",
        "isi",
        |store: &SharedStore, call: &mut NativeCall| { set_child(store, call) }
    );
    if pawn_json {
        reg!(
            "SetArray",
            "isi",
            |store: &SharedStore, call: &mut NativeCall| { set_child(store, call) }
        );
    }
    reg!(
        "SetInt",
        "isi",
        |store: &SharedStore, call: &mut NativeCall| {
            set_value(store, call, Json::Int(call.cell(2) as i64))
        }
    );
    reg!(
        "SetFloat",
        "isf",
        |store: &SharedStore, call: &mut NativeCall| {
            set_value(store, call, Json::Float(call.float(2) as f64))
        }
    );
    reg!(
        "SetBool",
        "isi",
        |store: &SharedStore, call: &mut NativeCall| {
            set_value(store, call, Json::Bool(call.cell(2) != 0))
        }
    );
    // (node, key, output[], len): string masuk + cell len diabaikan
    // ("isS" tidak bisa dibaca sebagai input lewat ABI).
    reg!(
        "SetString",
        "issi",
        |store: &SharedStore, call: &mut NativeCall| {
            let value = Json::String(call.string(2));
            set_value(store, call, value)
        }
    );

    // Get*
    reg!(
        "GetObject",
        "isr",
        |store: &SharedStore, call: &mut NativeCall| { get_child(store, call) }
    );
    reg!(
        "GetInt",
        "isr",
        |store: &SharedStore, call: &mut NativeCall| {
            match get_key_value(store, call).and_then(|v| v.as_int()) {
                Some(i) => {
                    call.write_ref(2, i as i32);
                    0
                }
                None => 1,
            }
        }
    );
    reg!(
        "GetFloat",
        "isr",
        |store: &SharedStore, call: &mut NativeCall| {
            match get_key_value(store, call).and_then(|v| v.as_float()) {
                Some(f) => {
                    call.write_ref(2, (f as f32).to_bits() as i32);
                    0
                }
                None => 1,
            }
        }
    );
    reg!(
        "GetBool",
        "isr",
        |store: &SharedStore, call: &mut NativeCall| {
            match get_key_value(store, call) {
                Some(Json::Bool(b)) => {
                    call.write_ref(2, b as i32);
                    0
                }
                _ => 1,
            }
        }
    );
    reg!(
        "GetString",
        "isS",
        |store: &SharedStore, call: &mut NativeCall| {
            match get_key_value(store, call) {
                Some(Json::String(s)) => {
                    if call.write_string(2, &s) {
                        0
                    } else {
                        1
                    }
                }
                _ => 1,
            }
        }
    );
    if pawn_json {
        reg!(
            "GetType",
            "is",
            |store: &SharedStore, call: &mut NativeCall| {
                get_key_value(store, call)
                    .map(|v| v.node_type())
                    .unwrap_or(JSON_NODE_NULL)
            }
        );
    }
    reg!(
        "GetArray",
        "isr",
        |store: &SharedStore, call: &mut NativeCall| { get_child(store, call) }
    );
    reg!(
        "ArrayLength",
        "ir",
        |store: &SharedStore, call: &mut NativeCall| {
            let st = store.lock().unwrap();
            match st.get(call.cell(0)) {
                Some(Json::Array(items)) => {
                    let len = items.len() as i32;
                    drop(st);
                    call.write_ref(1, len);
                    0
                }
                _ => 1,
            }
        }
    );
    reg!(
        "ArrayObject",
        "iir",
        |store: &SharedStore, call: &mut NativeCall| {
            let node = call.cell(0);
            let index = call.cell(1);
            let mut st = store.lock().unwrap();
            let child = match st.get(node) {
                Some(Json::Array(items)) if index >= 0 => items.get(index as usize).cloned(),
                _ => None,
            };
            match child {
                Some(value) => {
                    let id = st.alloc(value);
                    drop(st);
                    call.write_ref(2, id);
                    0
                }
                None => 1,
            }
        }
    );
    if pawn_json {
        reg!(
            "ArrayIterate",
            "irr",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let index = call.ref_value(1);
                let mut st = store.lock().unwrap();
                let child = match st.get(node) {
                    Some(Json::Array(items)) if index >= 0 => items.get(index as usize).cloned(),
                    _ => None,
                };
                match child {
                    Some(value) => {
                        let id = st.alloc(value);
                        drop(st);
                        call.write_ref(1, index + 1);
                        call.write_ref(2, id);
                        0
                    }
                    None => 1,
                }
            }
        );
        reg!(
            "ArrayAppend",
            "isi",
            |store: &SharedStore, call: &mut NativeCall| { array_append(store, call) }
        );
        reg!(
            "ArrayRemove",
            "isi",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let key = call.string(1);
                let input = call.cell(2);
                let mut st = store.lock().unwrap();
                let Some(target) = st.get(input).cloned() else {
                    return 1;
                };
                match st.get_mut(node).and_then(|v| match v {
                    Json::Object(pairs) => {
                        pairs.iter_mut().find(|(k, _)| *k == key).map(|(_, v)| v)
                    }
                    _ => None,
                }) {
                    Some(Json::Array(items)) => match items.iter().position(|v| *v == target) {
                        Some(pos) => {
                            items.remove(pos);
                            0
                        }
                        None => 1,
                    },
                    _ => 1,
                }
            }
        );
        reg!(
            "ArrayRemoveIndex",
            "isi",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let key = call.string(1);
                let index = call.cell(2);
                let mut st = store.lock().unwrap();
                match st.get_mut(node).and_then(|v| match v {
                    Json::Object(pairs) => {
                        pairs.iter_mut().find(|(k, _)| *k == key).map(|(_, v)| v)
                    }
                    _ => None,
                }) {
                    Some(Json::Array(items)) if index >= 0 && (index as usize) < items.len() => {
                        items.remove(index as usize);
                        0
                    }
                    _ => 1,
                }
            }
        );
        reg!(
            "ArrayClear",
            "is",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let key = call.string(1);
                let mut st = store.lock().unwrap();
                match st.get_mut(node).and_then(|v| match v {
                    Json::Object(pairs) => {
                        pairs.iter_mut().find(|(k, _)| *k == key).map(|(_, v)| v)
                    }
                    _ => None,
                }) {
                    Some(Json::Array(items)) => {
                        items.clear();
                        0
                    }
                    _ => 1,
                }
            }
        );
        reg!(
            "Keys",
            "iiS",
            |store: &SharedStore, call: &mut NativeCall| {
                let node = call.cell(0);
                let index = call.cell(1);
                let st = store.lock().unwrap();
                let key = match st.get(node) {
                    Some(Json::Object(pairs)) if index >= 0 => {
                        pairs.get(index as usize).map(|(k, _)| k.clone())
                    }
                    _ => None,
                };
                drop(st);
                match key {
                    Some(k) => {
                        if call.write_string(2, &k) {
                            0
                        } else {
                            1
                        }
                    }
                    None => 1,
                }
            }
        );
    }
    reg!(
        "GetNodeInt",
        "ir",
        |store: &SharedStore, call: &mut NativeCall| {
            let st = store.lock().unwrap();
            match st.get(call.cell(0)).and_then(|v| v.as_int()) {
                Some(i) => {
                    drop(st);
                    call.write_ref(1, i as i32);
                    0
                }
                None => 1,
            }
        }
    );
    reg!(
        "GetNodeFloat",
        "ir",
        |store: &SharedStore, call: &mut NativeCall| {
            let st = store.lock().unwrap();
            match st.get(call.cell(0)).and_then(|v| v.as_float()) {
                Some(f) => {
                    drop(st);
                    call.write_ref(1, (f as f32).to_bits() as i32);
                    0
                }
                None => 1,
            }
        }
    );
    reg!(
        "GetNodeBool",
        "ir",
        |store: &SharedStore, call: &mut NativeCall| {
            let st = store.lock().unwrap();
            match st.get(call.cell(0)) {
                Some(Json::Bool(b)) => {
                    let b = *b;
                    drop(st);
                    call.write_ref(1, b as i32);
                    0
                }
                _ => 1,
            }
        }
    );
    reg!(
        "GetNodeString",
        "iS",
        |store: &SharedStore, call: &mut NativeCall| {
            let st = store.lock().unwrap();
            match st.get(call.cell(0)) {
                Some(Json::String(s)) => {
                    let s = s.clone();
                    drop(st);
                    if call.write_string(1, &s) {
                        0
                    } else {
                        1
                    }
                }
                _ => 1,
            }
        }
    );
    reg!(
        "ToggleGC",
        "ii",
        |store: &SharedStore, call: &mut NativeCall| {
            store
                .lock()
                .unwrap()
                .toggle_gc(call.cell(0), call.cell(1) != 0)
        }
    );
    reg!(
        "Cleanup",
        "ii",
        |store: &SharedStore, call: &mut NativeCall| {
            store
                .lock()
                .unwrap()
                .cleanup(call.cell(0), call.cell(1) != 0)
        }
    );
    if pawn_json {
        reg!(
            "CountNodes",
            "",
            |store: &SharedStore, _call: &mut NativeCall| { store.lock().unwrap().count() }
        );
    }
    Ok(())
}

fn set_child(store: &SharedStore, call: &mut NativeCall) -> i32 {
    let node = call.cell(0);
    let key = call.string(1);
    let child = call.cell(2);
    let mut st = store.lock().unwrap();
    let Some(value) = st.get(child).cloned() else {
        return 1;
    };
    if let Some(target) = st.get_mut(node) {
        if target.set_key(&key, value) {
            return 0;
        }
    }
    1
}

fn set_value(store: &SharedStore, call: &mut NativeCall, value: Json) -> i32 {
    let node = call.cell(0);
    let key = call.string(1);
    let mut st = store.lock().unwrap();
    if let Some(target) = st.get_mut(node) {
        if target.set_key(&key, value) {
            return 0;
        }
    }
    1
}

fn get_key_value(store: &SharedStore, call: &NativeCall) -> Option<Json> {
    let node = call.cell(0);
    let key = call.string(1);
    let st = store.lock().unwrap();
    st.get(node).and_then(|v| v.get_key(&key).cloned())
}

fn get_child(store: &SharedStore, call: &mut NativeCall) -> i32 {
    match get_key_value(store, call) {
        Some(value) => {
            let id = store.lock().unwrap().alloc(value);
            call.write_ref(2, id);
            0
        }
        None => 1,
    }
}

fn array_append(store: &SharedStore, call: &mut NativeCall) -> i32 {
    let node = call.cell(0);
    let key = call.string(1);
    let input = call.cell(2);
    let mut st = store.lock().unwrap();
    let Some(value) = st.get(input).cloned() else {
        return 1;
    };
    let Some(target) = st.get_mut(node) else {
        return 1;
    };
    match target {
        Json::Object(pairs) => {
            if let Some((_, slot)) = pairs.iter_mut().find(|(k, _)| *k == key) {
                match slot {
                    Json::Array(items) => {
                        items.push(value);
                        0
                    }
                    _ => 1,
                }
            } else {
                pairs.push((key, Json::Array(vec![value])));
                0
            }
        }
        _ => 1,
    }
}

#[cfg(feature = "export")]
export_plugin!(JsonPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dan_stringify_roundtrip() {
        let src = r#"{"name":"Southclaws","score":45,"vip":true,"pi":1.5,"nil":null,"inv":[{"name":"M4","ammo":341},2],"esc":"a\nb\"c\\dA😀"}"#;
        let value = Json::parse(src).unwrap();
        assert_eq!(value.node_type(), JSON_NODE_OBJECT);
        assert_eq!(value.get_key("score"), Some(&Json::Int(45)));
        assert_eq!(value.get_key("pi"), Some(&Json::Float(1.5)));
        assert_eq!(
            value.get_key("esc"),
            Some(&Json::String("a\nb\"c\\dA\u{1F600}".into()))
        );
        let out = value.stringify(false);
        assert_eq!(Json::parse(&out).unwrap(), value);
        let pretty = value.stringify(true);
        assert!(pretty.contains("\n  \"name\": \"Southclaws\""), "{pretty}");
        assert_eq!(Json::parse(&pretty).unwrap(), value);
    }

    #[test]
    fn parse_angka_dan_literal() {
        assert_eq!(Json::parse("0").unwrap(), Json::Int(0));
        assert_eq!(Json::parse("-17").unwrap(), Json::Int(-17));
        assert_eq!(
            Json::parse("9223372036854775807").unwrap(),
            Json::Int(i64::MAX)
        );
        assert_eq!(Json::parse("1e3").unwrap(), Json::Float(1000.0));
        assert_eq!(Json::parse("-0.25").unwrap(), Json::Float(-0.25));
        assert_eq!(Json::parse("true").unwrap(), Json::Bool(true));
        assert_eq!(Json::parse(" null ").unwrap(), Json::Null);
        assert_eq!(Json::parse("\"\"").unwrap(), Json::String(String::new()));
        assert_eq!(Json::parse("[]").unwrap(), Json::Array(vec![]));
        assert_eq!(Json::parse("{}").unwrap(), Json::Object(vec![]));
        // Float integral tetap float saat stringify.
        assert_eq!(Json::Float(2.0).stringify(false), "2.0");
        assert_eq!(Json::Float(1.5).stringify(false), "1.5");
    }

    #[test]
    fn parse_error_ditolak() {
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\":}",
            "{\"a\" 1}",
            "'single'",
            "01",
            "1.",
            ".5",
            "+1",
            "tru",
            "nulll",
            "\"unterminated",
            "\"bad\\x\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "[1 2]",
            "{\"a\":1} extra",
            "NaN",
            "Infinity",
        ] {
            assert!(Json::parse(bad).is_err(), "harus error: {bad:?}");
        }
        let deep = "[".repeat(MAX_DEPTH + 10) + &"]".repeat(MAX_DEPTH + 10);
        assert!(Json::parse(&deep).is_err(), "nesting dalam ditolak");
    }

    #[test]
    fn store_append_gc_cleanup() {
        let mut st = NodeStore::new();
        let a = st.alloc(Json::parse(r#"{"k1":"v1","k2":1}"#).unwrap());
        let b = st.alloc(Json::parse(r#"{"k2":2,"k3":3}"#).unwrap());
        let c = st.append(a, b);
        assert!(c >= 0);
        assert_eq!(st.get(a), None, "input append dihapus");
        assert_eq!(st.get(b), None);
        assert_eq!(
            st.get(c).unwrap().stringify(false),
            r#"{"k1":"v1","k2":2,"k3":3}"#
        );
        let x = st.alloc(Json::parse("[1,2]").unwrap());
        let y = st.alloc(Json::parse("[3]").unwrap());
        let z = st.append(x, y);
        assert_eq!(st.get(z).unwrap().stringify(false), "[1,2,3]");
        assert_eq!(st.append(z, 9999), -1);
        // GC: toggle off melindungi dari cleanup auto.
        assert_eq!(st.toggle_gc(c, false), 0);
        assert_eq!(st.cleanup(c, true), 0);
        assert!(st.get(c).is_some());
        assert_eq!(st.cleanup(c, false), 0);
        assert!(st.get(c).is_none());
        assert_eq!(st.cleanup(4242, false), 1);
        assert_eq!(st.count(), 1);
    }

    #[test]
    fn set_get_key() {
        let mut v = Json::Object(vec![]);
        assert!(v.set_key("a", Json::Int(1)));
        assert!(v.set_key("a", Json::Int(2)));
        assert_eq!(v.get_key("a"), Some(&Json::Int(2)));
        assert_eq!(v.stringify(false), r#"{"a":2}"#);
        assert!(!Json::Int(1).set_key("a", Json::Null));
    }
}
