//! PD-UIDESIGNER-FORMAT-01 / BUILD-01 — `.sgendesign` + preview HTML (communication only).
//!
//! Format is SGenAxis-owned (`sgenaxis.design`); not Qt `.ui`. Preview is not product PASS.

use serde::{Deserialize, Serialize};
use eluslot_ports::FileSystemPort;

use crate::document_save::{save_document, Replaces, SavedDocument};
use crate::error::HostError;

pub const DESIGN_FORMAT: &str = "sgenaxis.design";
pub const DESIGN_FORMAT_VERSION: u32 = 1;
/// The only folder of a project into which designs and previews are written.
pub const DESIGN_DIR: &str = "design";
pub const DEFAULT_REL_PATH: &str = "design/main.sgendesign";
pub const PREVIEW_BANNER: &str = "SGenAxis Design Preview · 溝通用 · 非產品／非正式 PASS";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignMeta {
    #[serde(default)]
    pub title: String,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: String,
    #[serde(default = "default_stack", rename = "targetStack")]
    pub target_stack: String,
    #[serde(default, rename = "gridSize", skip_serializing_if = "Option::is_none")]
    pub grid_size: Option<serde_json::Number>,
    #[serde(default, rename = "formSize", skip_serializing_if = "Option::is_none")]
    pub form_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guides: Option<DesignGuides>,
}

/// `/meta/guides` — ruler guide positions (order and duplicates preserved).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignGuides {
    pub v: Vec<serde_json::Number>,
    pub h: Vec<serde_json::Number>,
}

fn default_stack() -> String {
    "vanilla-tauri".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(default, rename = "parentId")]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub props: serde_json::Map<String, serde_json::Value>,
    /// The properties of the component kind: texts, numbers and flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub properties: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, rename = "bddHint")]
    pub bdd_hint: String,
    #[serde(default, rename = "tddHint")]
    pub tdd_hint: String,
    #[serde(default, rename = "behaviorHints")]
    pub behavior_hints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, rename = "uiExclusive", skip_serializing_if = "Option::is_none")]
    pub ui_exclusive: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignDoc {
    pub format: String,
    #[serde(rename = "formatVersion")]
    pub format_version: u32,
    #[serde(default)]
    pub meta: DesignMeta,
    #[serde(default)]
    pub nodes: Vec<DesignNode>,
    #[serde(default)]
    pub selection: Option<String>,
    /// Always false for design artifacts (never product acceptance).
    #[serde(default)]
    pub product_pass: bool,
}

impl Default for DesignMeta {
    fn default() -> Self {
        Self {
            title: "Untitled Form".into(),
            updated_at: String::new(),
            target_stack: default_stack(),
            grid_size: None,
            form_size: None,
            guides: None,
        }
    }
}

impl DesignDoc {
    pub fn new_blank() -> Self {
        let form_id = "node-form-root";
        Self {
            format: DESIGN_FORMAT.into(),
            format_version: DESIGN_FORMAT_VERSION,
            meta: DesignMeta::default(),
            nodes: vec![DesignNode {
                id: form_id.into(),
                node_type: "Form".into(),
                parent_id: None,
                props: serde_json::Map::from_iter([
                    ("name".into(), serde_json::json!("Form")),
                    ("x".into(), serde_json::json!(0)),
                    ("y".into(), serde_json::json!(0)),
                    ("w".into(), serde_json::json!(800)),
                    ("h".into(), serde_json::json!(600)),
                    ("zIndex".into(), serde_json::json!(0)),
                    ("layout".into(), serde_json::json!("none")),
                ]),
                properties: None,
                bdd_hint: String::new(),
                tdd_hint: String::new(),
                behavior_hints: vec![],
                scope: None,
                ui_exclusive: None,
            }],
            selection: Some(form_id.into()),
            product_pass: false,
        }
    }

    pub fn validate(&self) -> Result<(), HostError> {
        if self.format != DESIGN_FORMAT {
            return Err(HostError::Settings(format!(
                "invalid design format {:?} — expected {DESIGN_FORMAT}",
                self.format
            )));
        }
        if self.format_version != DESIGN_FORMAT_VERSION {
            return Err(HostError::Settings(format!(
                "unsupported formatVersion {} — expected {DESIGN_FORMAT_VERSION}",
                self.format_version
            )));
        }
        if self.product_pass {
            return Err(HostError::Settings(
                "design artifact must not set product_pass=true".into(),
            ));
        }
        Ok(())
    }
}

pub fn parse_design_json(raw: &str) -> Result<DesignDoc, HostError> {
    let tree = codec::parse_guarded(raw)?;
    codec::check_envelope(&tree)?;
    codec::check_schema(&tree)?;
    let value = codec::to_json_value(&tree)?;
    let doc: DesignDoc = serde_json::from_value(value)
        .map_err(|e| HostError::Settings(format!(".sgendesign JSON parse error: {e}")))?;
    doc.validate()?;
    Ok(doc)
}

/// A design that did not come from a file; content that a file could not have is refused too,
/// so that a save loses nothing without saying so.
pub fn design_from_value(value: &serde_json::Value) -> Result<DesignDoc, HostError> {
    parse_design_json(&value.to_string())
}

pub fn serialize_design(doc: &DesignDoc) -> Result<String, HostError> {
    doc.validate()?;
    codec::check_output_limits(doc)?;
    let mut out = doc.clone();
    out.product_pass = false;
    let json = serde_json::to_string_pretty(&out)
        .map_err(|e| HostError::Settings(format!("serialize design: {e}")))?;
    if json.len() > codec::MAX_OUTPUT_BYTES {
        return Err(codec::resource_error("", "output_bytes"));
    }
    Ok(json)
}

/// C1 codec internals (M03): guarded source-order parse, schema/number checks, output limits.
/// Everything here is private to the HOST design codec.
mod codec {
    use super::{DesignDoc, DESIGN_FORMAT, DESIGN_FORMAT_VERSION};
    use crate::error::HostError;
    use serde_json::{Map, Number, Value};
    use std::collections::HashSet;

    const MAX_INPUT_BYTES: usize = 16_777_216;
    pub(super) const MAX_OUTPUT_BYTES: usize = 16_777_216;
    const MAX_DEPTH: usize = 64;
    const MAX_VALUE_NODES: usize = 100_000;
    const MAX_STRING_BYTES: usize = 1_048_576;
    const MAX_NUMBER_TOKEN_BYTES: usize = 4_096;
    const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
    const MAX_SAFE_DIGITS: usize = 16;
    const EXPONENT_CLAMP: i64 = 1 << 40;
    const PARSE_PREFIX: &str = ".sgendesign JSON parse error:";

    // ---- errors -------------------------------------------------------------------------

    pub(super) fn resource_error(pointer: &str, resource: &str) -> HostError {
        HostError::Settings(format!("DESIGN_CODEC_RESOURCE_LIMIT:{pointer}:{resource}"))
    }

    fn coded(code: &str, pointer: &str) -> HostError {
        HostError::Settings(format!("{code}:{pointer}"))
    }

    fn generic(detail: String) -> HostError {
        HostError::Settings(format!("{PARSE_PREFIX} {detail}"))
    }

    fn escape_token(token: &str) -> String {
        token.replace('~', "~0").replace('/', "~1")
    }

    fn child(base: &str, token: &str) -> String {
        format!("{base}/{}", escape_token(token))
    }

    fn render_path(path: &[String]) -> String {
        path.iter().map(|t| format!("/{}", escape_token(t))).collect()
    }

    // ---- raw tree + guarded parser --------------------------------------------------------

    pub(super) enum Raw {
        Null,
        Bool(bool),
        Number(String),
        Str(String),
        Array(Vec<Raw>),
        Object(Vec<(String, Raw)>),
    }

    struct Parser<'a> {
        src: &'a str,
        pos: usize,
        value_nodes: usize,
        path: Vec<String>,
    }

    pub(super) fn parse_guarded(raw: &str) -> Result<Raw, HostError> {
        if raw.len() > MAX_INPUT_BYTES {
            return Err(resource_error("", "input_bytes"));
        }
        let mut p = Parser { src: raw, pos: 0, value_nodes: 0, path: Vec::new() };
        let root = p.value(0)?;
        p.skip_ws();
        if p.pos < raw.len() {
            return Err(p.syntax("trailing characters"));
        }
        Ok(root)
    }

    impl Parser<'_> {
        fn syntax(&self, msg: &str) -> HostError {
            generic(format!("{msg} at byte {}", self.pos))
        }

        fn limit(&self, resource: &str) -> HostError {
            resource_error(&render_path(&self.path), resource)
        }

        fn peek(&self) -> Option<u8> {
            self.src.as_bytes().get(self.pos).copied()
        }

        fn skip_ws(&mut self) {
            while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.pos += 1;
            }
        }

        fn eat(&mut self, byte: u8) -> Result<(), HostError> {
            if self.peek() == Some(byte) {
                self.pos += 1;
                return Ok(());
            }
            Err(self.syntax(&format!("expected `{}`", byte as char)))
        }

        fn literal(&mut self, word: &str) -> Result<(), HostError> {
            if self.src[self.pos..].starts_with(word) {
                self.pos += word.len();
                return Ok(());
            }
            Err(self.syntax("invalid literal"))
        }

        /// Guard order per value: grammar start -> depth -> value_nodes -> body.
        fn value(&mut self, depth: usize) -> Result<Raw, HostError> {
            self.skip_ws();
            let first = self.peek().ok_or_else(|| self.syntax("unexpected end of input"))?;
            if !matches!(first, b'{' | b'[' | b'"' | b't' | b'f' | b'n' | b'-' | b'0'..=b'9') {
                return Err(self.syntax("expected a JSON value"));
            }
            if depth > MAX_DEPTH {
                return Err(self.limit("depth"));
            }
            self.value_nodes += 1;
            if self.value_nodes > MAX_VALUE_NODES {
                return Err(self.limit("value_nodes"));
            }
            match first {
                b'{' => self.object(depth),
                b'[' => self.array(depth),
                b'"' => self.string_value(),
                b't' => self.literal("true").map(|_| Raw::Bool(true)),
                b'f' => self.literal("false").map(|_| Raw::Bool(false)),
                b'n' => self.literal("null").map(|_| Raw::Null),
                _ => self.number(),
            }
        }

        fn array(&mut self, depth: usize) -> Result<Raw, HostError> {
            self.pos += 1;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(Raw::Array(items));
            }
            loop {
                self.path.push(items.len().to_string());
                items.push(self.value(depth + 1)?);
                self.path.pop();
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        return Ok(Raw::Array(items));
                    }
                    _ => return Err(self.syntax("expected `,` or `]`")),
                }
            }
        }

        fn object(&mut self, depth: usize) -> Result<Raw, HostError> {
            self.pos += 1;
            let mut members: Vec<(String, Raw)> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(Raw::Object(members));
            }
            loop {
                self.skip_ws();
                let key = self.member_key(&mut seen)?;
                self.skip_ws();
                self.eat(b':')?;
                let value = self.value(depth + 1)?;
                self.path.pop();
                members.push((key, value));
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        return Ok(Raw::Object(members));
                    }
                    _ => return Err(self.syntax("expected `,` or `}`")),
                }
            }
        }

        /// Decodes a key, checks its size and duplicate identity; leaves the key on `path`.
        fn member_key(&mut self, seen: &mut HashSet<String>) -> Result<String, HostError> {
            if self.peek() != Some(b'"') {
                return Err(self.syntax("expected object key"));
            }
            let key = self.string_body()?;
            self.path.push(key.clone());
            if key.len() > MAX_STRING_BYTES {
                return Err(self.limit("string_bytes"));
            }
            if !seen.insert(key.clone()) {
                return Err(coded("DESIGN_CODEC_DUPLICATE_KEY", &render_path(&self.path)));
            }
            Ok(key)
        }

        fn string_value(&mut self) -> Result<Raw, HostError> {
            let s = self.string_body()?;
            if s.len() > MAX_STRING_BYTES {
                return Err(self.limit("string_bytes"));
            }
            Ok(Raw::Str(s))
        }

        fn string_body(&mut self) -> Result<String, HostError> {
            self.pos += 1;
            let mut out = String::new();
            loop {
                let run_start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'"' || b == b'\\' || b < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                out.push_str(&self.src[run_start..self.pos]);
                match self.peek() {
                    Some(b'"') => {
                        self.pos += 1;
                        return Ok(out);
                    }
                    Some(b'\\') => self.escape(&mut out)?,
                    Some(_) => return Err(self.syntax("control character in string")),
                    None => return Err(self.syntax("unterminated string")),
                }
            }
        }

        fn escape(&mut self, out: &mut String) -> Result<(), HostError> {
            self.pos += 1;
            let c = self.peek().ok_or_else(|| self.syntax("unterminated escape"))?;
            self.pos += 1;
            let decoded = match c {
                b'"' => '"',
                b'\\' => '\\',
                b'/' => '/',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => self.unicode_escape()?,
                _ => return Err(self.syntax("invalid escape")),
            };
            out.push(decoded);
            Ok(())
        }

        fn hex4(&mut self) -> Result<u32, HostError> {
            let digits = self
                .src
                .get(self.pos..self.pos + 4)
                .ok_or_else(|| self.syntax("short \\u escape"))?;
            if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(self.syntax("invalid \\u escape"));
            }
            self.pos += 4;
            u32::from_str_radix(digits, 16).map_err(|_| self.syntax("invalid \\u escape"))
        }

        fn unicode_escape(&mut self) -> Result<char, HostError> {
            let first = self.hex4()?;
            let code = match first {
                0xD800..=0xDBFF => {
                    if !self.src[self.pos..].starts_with("\\u") {
                        return Err(self.syntax("lone surrogate"));
                    }
                    self.pos += 2;
                    let low = self.hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return Err(self.syntax("invalid surrogate pair"));
                    }
                    0x10000 + ((first - 0xD800) << 10) + (low - 0xDC00)
                }
                0xDC00..=0xDFFF => return Err(self.syntax("lone surrogate")),
                other => other,
            };
            char::from_u32(code).ok_or_else(|| self.syntax("invalid code point"))
        }

        fn digits(&mut self) -> usize {
            let start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            self.pos - start
        }

        fn number(&mut self) -> Result<Raw, HostError> {
            let start = self.pos;
            if self.peek() == Some(b'-') {
                self.pos += 1;
            }
            match self.peek() {
                Some(b'0') => self.pos += 1,
                Some(b'1'..=b'9') => {
                    self.digits();
                }
                _ => return Err(self.syntax("invalid number")),
            }
            if self.peek() == Some(b'.') {
                self.pos += 1;
                if self.digits() == 0 {
                    return Err(self.syntax("invalid number fraction"));
                }
            }
            if matches!(self.peek(), Some(b'e' | b'E')) {
                self.pos += 1;
                if matches!(self.peek(), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                if self.digits() == 0 {
                    return Err(self.syntax("invalid number exponent"));
                }
            }
            let token = &self.src[start..self.pos];
            if token.len() > MAX_NUMBER_TOKEN_BYTES {
                return Err(self.limit("number_token_bytes"));
            }
            Ok(Raw::Number(token.to_owned()))
        }
    }

    // ---- format / version ------------------------------------------------------------------

    fn member<'a>(members: &'a [(String, Raw)], key: &str) -> Option<&'a Raw> {
        members.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn root_members(root: &Raw) -> Result<&[(String, Raw)], HostError> {
        match root {
            Raw::Object(m) => Ok(m),
            _ => Err(generic("invalid type at /: expected object".into())),
        }
    }

    fn missing(pointer: &str, field: &str) -> HostError {
        generic(format!("missing field `{field}` at {pointer}/"))
    }

    fn wrong_type(pointer: &str, expected: &str) -> HostError {
        generic(format!("invalid type at {pointer}: expected {expected}"))
    }

    pub(super) fn check_envelope(root: &Raw) -> Result<(), HostError> {
        let members = root_members(root)?;
        match member(members, "format") {
            Some(Raw::Str(f)) if f == DESIGN_FORMAT => {}
            Some(Raw::Str(f)) => {
                return Err(HostError::Settings(format!(
                    "invalid design format {f:?} — expected {DESIGN_FORMAT}"
                )))
            }
            Some(_) => return Err(wrong_type("/format", "string")),
            None => return Err(missing("", "format")),
        }
        match member(members, "formatVersion") {
            Some(Raw::Number(t)) => check_version_token(t),
            Some(_) => Err(wrong_type("/formatVersion", "unsigned integer")),
            None => Err(missing("", "formatVersion")),
        }
    }

    fn check_version_token(token: &str) -> Result<(), HostError> {
        if !token.bytes().all(|b| b.is_ascii_digit()) {
            return Err(wrong_type("/formatVersion", "unsigned integer"));
        }
        match token.parse::<u32>() {
            Ok(DESIGN_FORMAT_VERSION) => Ok(()),
            _ => Err(HostError::Settings(format!(
                "unsupported formatVersion {token} — expected {DESIGN_FORMAT_VERSION}"
            ))),
        }
    }

    // ---- schema: unknown members + field types, source order --------------------------------

    fn invalid_field(pointer: &str) -> HostError {
        coded("DESIGN_CODEC_INVALID_FIELD", pointer)
    }

    fn unknown_field(pointer: &str) -> HostError {
        coded("DESIGN_CODEC_UNKNOWN_FIELD", pointer)
    }

    fn require_object<'a>(v: &'a Raw, pointer: &str) -> Result<&'a [(String, Raw)], HostError> {
        match v {
            Raw::Object(m) => Ok(m),
            _ => Err(wrong_type(pointer, "object")),
        }
    }

    fn require_str(v: &Raw, pointer: &str) -> Result<(), HostError> {
        match v {
            Raw::Str(_) => Ok(()),
            _ => Err(wrong_type(pointer, "string")),
        }
    }

    pub(super) fn check_schema(root: &Raw) -> Result<(), HostError> {
        for (key, value) in root_members(root)? {
            let ptr = child("", key);
            match key.as_str() {
                "format" | "formatVersion" => {}
                "meta" => check_meta(value, &ptr)?,
                "nodes" => check_nodes(value, &ptr)?,
                "selection" if matches!(value, Raw::Null) => {}
                "selection" => require_str(value, &ptr)?,
                "product_pass" if matches!(value, Raw::Bool(_)) => {}
                "product_pass" => return Err(wrong_type(&ptr, "boolean")),
                _ => return Err(unknown_field(&ptr)),
            }
        }
        Ok(())
    }

    fn check_meta(meta: &Raw, base: &str) -> Result<(), HostError> {
        for (key, value) in require_object(meta, base)? {
            let ptr = child(base, key);
            match (key.as_str(), value) {
                ("title" | "updatedAt" | "targetStack", _) => require_str(value, &ptr)?,
                ("gridSize", Raw::Number(_)) | ("formSize", Raw::Str(_)) => {}
                ("guides", _) => check_guides(value, &ptr)?,
                ("gridSize" | "formSize", _) => return Err(invalid_field(&ptr)),
                _ => return Err(unknown_field(&ptr)),
            }
        }
        Ok(())
    }

    fn check_guides(guides: &Raw, base: &str) -> Result<(), HostError> {
        let members = match guides {
            Raw::Object(m) => m,
            _ => return Err(invalid_field(base)),
        };
        for (key, value) in members {
            let ptr = child(base, key);
            match key.as_str() {
                "v" | "h" => check_number_array(value, &ptr)?,
                _ => return Err(unknown_field(&ptr)),
            }
        }
        if member(members, "v").is_none() || member(members, "h").is_none() {
            return Err(invalid_field(base));
        }
        Ok(())
    }

    fn check_number_array(v: &Raw, base: &str) -> Result<(), HostError> {
        let items = match v {
            Raw::Array(a) => a,
            _ => return Err(invalid_field(base)),
        };
        match items.iter().position(|i| !matches!(i, Raw::Number(_))) {
            Some(i) => Err(invalid_field(&child(base, &i.to_string()))),
            None => Ok(()),
        }
    }

    fn check_nodes(nodes: &Raw, base: &str) -> Result<(), HostError> {
        let items = match nodes {
            Raw::Array(a) => a,
            _ => return Err(wrong_type(base, "array")),
        };
        items
            .iter()
            .enumerate()
            .try_for_each(|(i, node)| check_node(node, &child(base, &i.to_string())))
    }

    fn check_node(node: &Raw, base: &str) -> Result<(), HostError> {
        let members = require_object(node, base)?;
        for (key, value) in members {
            let ptr = child(base, key);
            match (key.as_str(), value) {
                ("id" | "type" | "bddHint" | "tddHint", _) => require_str(value, &ptr)?,
                ("parentId", Raw::Null) => {}
                ("parentId", _) => require_str(value, &ptr)?,
                ("props", _) => {
                    require_object(value, &ptr)?;
                }
                ("properties", _) => check_properties(value, &ptr)?,
                ("behaviorHints", _) => check_string_array(value, &ptr)?,
                ("scope", Raw::Str(_)) | ("uiExclusive", Raw::Bool(_)) => {}
                ("scope" | "uiExclusive", _) => return Err(invalid_field(&ptr)),
                _ => return Err(unknown_field(&ptr)),
            }
        }
        for required in ["id", "type"] {
            if member(members, required).is_none() {
                return Err(missing(base, required));
            }
        }
        Ok(())
    }

    fn check_properties(v: &Raw, base: &str) -> Result<(), HostError> {
        let Raw::Object(members) = v else {
            return Err(invalid_field(base));
        };
        let simple = |v: &Raw| matches!(v, Raw::Str(_) | Raw::Number(_) | Raw::Bool(_));
        match members.iter().find(|(_, value)| !simple(value)) {
            Some((key, _)) => Err(invalid_field(&child(base, key))),
            None => Ok(()),
        }
    }

    fn check_string_array(v: &Raw, base: &str) -> Result<(), HostError> {
        let items = match v {
            Raw::Array(a) => a,
            _ => return Err(wrong_type(base, "array")),
        };
        items
            .iter()
            .enumerate()
            .try_for_each(|(i, item)| require_str(item, &child(base, &i.to_string())))
    }

    // ---- exact numeric representation --------------------------------------------------------

    /// Decimal value as `digits x 10^exp10` with no leading/trailing zeros; `digits` empty = zero.
    struct Decimal {
        negative: bool,
        digits: String,
        exp10: i64,
    }

    fn decompose(token: &str) -> Option<Decimal> {
        let (negative, rest) = match token.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, token),
        };
        let (mantissa, exp_text) = match rest.find(['e', 'E']) {
            Some(i) => (&rest[..i], Some(&rest[i + 1..])),
            None => (rest, None),
        };
        let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let exponent = match exp_text {
            Some(t) => parse_clamped_exponent(t)?,
            None => 0,
        };
        let all = format!("{int_part}{frac_part}");
        let lead_trimmed = all.trim_start_matches('0');
        let trimmed = lead_trimmed.trim_end_matches('0');
        let stripped = (lead_trimmed.len() - trimmed.len()) as i64;
        Some(Decimal {
            negative,
            digits: trimmed.to_owned(),
            exp10: exponent - frac_part.len() as i64 + stripped,
        })
    }

    fn parse_clamped_exponent(text: &str) -> Option<i64> {
        let (negative, digits) = match text.as_bytes().first()? {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        let magnitude = digits.bytes().try_fold(0i64, |acc, b| {
            b.is_ascii_digit()
                .then(|| (acc * 10 + i64::from(b - b'0')).min(EXPONENT_CLAMP))
        })?;
        Some(if negative { -magnitude } else { magnitude })
    }

    fn exact_number(token: &str) -> Option<Number> {
        let dec = decompose(token)?;
        if dec.digits.is_empty() {
            return Some(Number::from(0));
        }
        if dec.exp10 >= 0 {
            return exact_integer(&dec);
        }
        exact_fraction(token, &dec)
    }

    fn exact_integer(dec: &Decimal) -> Option<Number> {
        let zeros = usize::try_from(dec.exp10).ok()?;
        if zeros + dec.digits.len() > MAX_SAFE_DIGITS {
            return None;
        }
        let magnitude: u64 = format!("{}{}", dec.digits, "0".repeat(zeros)).parse().ok()?;
        if magnitude > MAX_SAFE_INTEGER {
            return None;
        }
        let signed = i64::try_from(magnitude).ok()?;
        Some(Number::from(if dec.negative { -signed } else { signed }))
    }

    /// Accept only when the spelling the serializer will actually emit is the same decimal value.
    fn exact_fraction(token: &str, dec: &Decimal) -> Option<Number> {
        let candidate = Number::from_f64(token.parse().ok()?)?;
        let emitted = decompose(&candidate.to_string())?;
        let same = emitted.digits == dec.digits
            && emitted.exp10 == dec.exp10
            && emitted.negative == dec.negative;
        same.then_some(candidate)
    }

    fn number_error(path: &[String]) -> HostError {
        coded("DESIGN_NUMBER_UNREPRESENTABLE", &render_path(path))
    }

    // ---- raw -> serde_json::Value with numeric checks -----------------------------------------

    pub(super) fn to_json_value(root: &Raw) -> Result<Value, HostError> {
        convert(root, &mut Vec::new())
    }

    fn convert(raw: &Raw, path: &mut Vec<String>) -> Result<Value, HostError> {
        Ok(match raw {
            Raw::Null => Value::Null,
            Raw::Bool(b) => Value::Bool(*b),
            Raw::Str(s) => Value::String(s.clone()),
            Raw::Number(t) => Value::Number(exact_number(t).ok_or_else(|| number_error(path))?),
            Raw::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    path.push(i.to_string());
                    out.push(convert(item, path)?);
                    path.pop();
                }
                Value::Array(out)
            }
            Raw::Object(members) => {
                let mut out = Map::new();
                for (key, item) in members {
                    path.push(key.clone());
                    out.insert(key.clone(), convert(item, path)?);
                    path.pop();
                }
                Value::Object(out)
            }
        })
    }

    // ---- serialize-only limits (typed document, emitted field order) ----------------------------

    struct OutputWalk {
        value_nodes: usize,
        path: Vec<String>,
    }

    pub(super) fn check_output_limits(doc: &DesignDoc) -> Result<(), HostError> {
        OutputWalk { value_nodes: 0, path: Vec::new() }.document(doc)
    }

    impl OutputWalk {
        fn enter(&mut self, depth: usize) -> Result<(), HostError> {
            if depth > MAX_DEPTH {
                return Err(resource_error(&render_path(&self.path), "depth"));
            }
            self.value_nodes += 1;
            if self.value_nodes > MAX_VALUE_NODES {
                return Err(resource_error(&render_path(&self.path), "value_nodes"));
            }
            Ok(())
        }

        fn text(&self, s: &str) -> Result<(), HostError> {
            if s.len() > MAX_STRING_BYTES {
                return Err(resource_error(&render_path(&self.path), "string_bytes"));
            }
            Ok(())
        }

        fn field<F>(&mut self, key: &str, f: F) -> Result<(), HostError>
        where
            F: FnOnce(&mut Self) -> Result<(), HostError>,
        {
            self.path.push(key.to_owned());
            let result = self.text(key).and_then(|_| f(self));
            self.path.pop();
            result
        }

        fn string(&mut self, depth: usize, s: &str) -> Result<(), HostError> {
            self.enter(depth)?;
            self.text(s)
        }

        fn optional_string(&mut self, depth: usize, s: &Option<String>) -> Result<(), HostError> {
            match s {
                Some(s) => self.string(depth, s),
                None => self.enter(depth),
            }
        }

        fn number(&mut self, depth: usize, n: &Number) -> Result<(), HostError> {
            self.enter(depth)?;
            if n.to_string().len() > MAX_NUMBER_TOKEN_BYTES {
                return Err(resource_error(&render_path(&self.path), "number_token_bytes"));
            }
            if !is_safe_number(n) {
                return Err(number_error(&self.path));
            }
            Ok(())
        }

        fn list<T, F>(&mut self, depth: usize, items: &[T], each: F) -> Result<(), HostError>
        where
            F: Fn(&mut Self, &T) -> Result<(), HostError>,
        {
            self.enter(depth)?;
            for (i, item) in items.iter().enumerate() {
                self.field(&i.to_string(), |w| each(w, item))?;
            }
            Ok(())
        }

        fn json(&mut self, depth: usize, v: &Value) -> Result<(), HostError> {
            match v {
                Value::Null | Value::Bool(_) => self.enter(depth),
                Value::Number(n) => self.number(depth, n),
                Value::String(s) => self.string(depth, s),
                Value::Array(items) => self.list(depth, items, |w, item| w.json(depth + 1, item)),
                Value::Object(map) => {
                    self.enter(depth)?;
                    map.iter().try_for_each(|(k, item)| self.field(k, |w| w.json(depth + 1, item)))
                }
            }
        }

        fn document(&mut self, doc: &DesignDoc) -> Result<(), HostError> {
            self.enter(0)?;
            self.field("format", |w| w.string(1, &doc.format))?;
            self.field("formatVersion", |w| w.enter(1))?;
            self.field("meta", |w| w.meta(&doc.meta))?;
            self.field("nodes", |w| w.list(1, &doc.nodes, |w, n| w.node(n)))?;
            self.field("selection", |w| w.optional_string(1, &doc.selection))?;
            self.field("product_pass", |w| w.enter(1))
        }

        fn meta(&mut self, meta: &super::DesignMeta) -> Result<(), HostError> {
            self.enter(1)?;
            self.field("title", |w| w.string(2, &meta.title))?;
            self.field("updatedAt", |w| w.string(2, &meta.updated_at))?;
            self.field("targetStack", |w| w.string(2, &meta.target_stack))?;
            if let Some(n) = &meta.grid_size {
                self.field("gridSize", |w| w.number(2, n))?;
            }
            if let Some(s) = &meta.form_size {
                self.field("formSize", |w| w.string(2, s))?;
            }
            match &meta.guides {
                Some(g) => self.field("guides", |w| w.guides(g)),
                None => Ok(()),
            }
        }

        fn guides(&mut self, guides: &super::DesignGuides) -> Result<(), HostError> {
            self.enter(2)?;
            self.field("v", |w| w.list(3, &guides.v, |w, n| w.number(4, n)))?;
            self.field("h", |w| w.list(3, &guides.h, |w, n| w.number(4, n)))
        }

        fn node(&mut self, node: &super::DesignNode) -> Result<(), HostError> {
            self.enter(2)?;
            self.field("id", |w| w.string(3, &node.id))?;
            self.field("type", |w| w.string(3, &node.node_type))?;
            self.field("parentId", |w| w.optional_string(3, &node.parent_id))?;
            self.field("props", |w| {
                w.enter(3)?;
                node.props.iter().try_for_each(|(k, v)| w.field(k, |w| w.json(4, v)))
            })?;
            if let Some(properties) = &node.properties {
                self.field("properties", |w| {
                    w.enter(3)?;
                    properties.iter().try_for_each(|(k, v)| w.field(k, |w| w.json(4, v)))
                })?;
            }
            self.field("bddHint", |w| w.string(3, &node.bdd_hint))?;
            self.field("tddHint", |w| w.string(3, &node.tdd_hint))?;
            self.field("behaviorHints", |w| w.list(3, &node.behavior_hints, |w, h| w.string(4, h)))?;
            if node.scope.is_some() {
                self.field("scope", |w| w.optional_string(3, &node.scope))?;
            }
            match node.ui_exclusive {
                Some(_) => self.field("uiExclusive", |w| w.enter(3)),
                None => Ok(()),
            }
        }
    }

    fn is_safe_number(n: &Number) -> bool {
        if let Some(i) = n.as_i64() {
            return i.unsigned_abs() <= MAX_SAFE_INTEGER;
        }
        if let Some(u) = n.as_u64() {
            return u <= MAX_SAFE_INTEGER;
        }
        n.as_f64()
            .is_some_and(|f| f.is_finite() && (f.fract() != 0.0 || f.abs() <= MAX_SAFE_INTEGER as f64))
    }
}

pub fn join_project_rel(project_root: &str, rel: &str) -> Result<String, HostError> {
    let root = project_root.trim();
    if root.is_empty() {
        return Err(HostError::Settings(
            "project_root unbound — bind a project before save/load/build design".into(),
        ));
    }
    if root == "/demo/root" {
        return Err(HostError::Settings(
            "project_root must not be /demo/root".into(),
        ));
    }
    let rel = rel.trim();
    // Validate before pushing: Windows drive components can replace the project root.
    // Colons also introduce NTFS alternate streams, which are not document paths.
    if rel.starts_with(['/', '\\']) || rel.contains(':') {
        return Err(HostError::Settings(
            "design path must be project-relative without a root or drive prefix".into(),
        ));
    }
    if rel.is_empty() {
        return Err(HostError::Settings("relative design path empty".into()));
    }
    let mut p = std::path::PathBuf::from(root);
    for part in rel.replace('\\', "/").split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(HostError::Settings(
                "design path must not contain ..".into(),
            ));
        }
        p.push(part);
    }
    Ok(p.to_string_lossy().into_owned())
}

/// Also gives the text that was written.
pub fn save_design_file(
    fs: &dyn FileSystemPort,
    project_root: &str,
    rel_path: &str,
    replaces: Replaces,
    doc: &DesignDoc,
) -> Result<(SavedDocument, String), HostError> {
    let rel_path = design_rel(rel_path)?;
    let json = serialize_design(doc)?;
    let saved = save_document(fs, project_root, &rel_path, replaces, &json)?;
    Ok((saved, json))
}

/// `rel` with `/`, if it names a design file in the design folder.
fn design_rel(rel: &str) -> Result<String, HostError> {
    let rel = rel.trim().replace('\\', "/");
    let mut parts = rel.split('/');
    let in_folder = parts.next() == Some(DESIGN_DIR);
    // Windows takes a dot or a space at the end of a name as not written.
    let exact = parts.all(|part| !part.is_empty() && part.trim_end_matches(['.', ' ']) == part);
    let name = rel.rsplit('/').next().unwrap_or_default();
    let is_design = name
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("sgendesign"));
    if in_folder && exact && is_design {
        return Ok(rel);
    }
    Err(HostError::Settings(
        "設計檔只能存在專案的 design 資料夾，副檔名是 .sgendesign。".into(),
    ))
}

/// The design as it is in the file, and its path.
pub fn load_design_text(
    fs: &dyn FileSystemPort,
    project_root: &str,
    rel_path: &str,
) -> Result<(String, String), HostError> {
    let path = join_project_rel(project_root, rel_path)?;
    let raw = fs
        .read_to_string(&path)
        .map_err(|e| HostError::Settings(format!("read .sgendesign: {e}")))?;
    Ok((raw, path))
}

pub fn load_design_file(
    fs: &dyn FileSystemPort,
    project_root: &str,
    rel_path: &str,
) -> Result<(DesignDoc, String), HostError> {
    let (raw, path) = load_design_text(fs, project_root, rel_path)?;
    let doc = parse_design_json(&raw)?;
    Ok((doc, path))
}

/// Build a self-contained interactive HTML preview for communication.
pub fn build_preview_html(doc: &DesignDoc) -> Result<String, HostError> {
    doc.validate()?;
    let title = if doc.meta.title.trim().is_empty() {
        "SGenAxis Design Preview"
    } else {
        doc.meta.title.trim()
    };
    fn prop_num(n: &DesignNode, key: &str, default: i64) -> i64 {
        n.props
            .get(key)
            .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
            .unwrap_or(default)
    }
    let mut cards = String::new();
    for n in &doc.nodes {
        let name = n
            .props
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(n.node_type.as_str());
        let bdd = html_escape(&n.bdd_hint);
        let tdd = html_escape(&n.tdd_hint);
        let id = html_escape(&n.id);
        let ty = html_escape(&n.node_type);
        let name_e = html_escape(name);
        let x = prop_num(n, "x", 0);
        let y = prop_num(n, "y", 0);
        let w = prop_num(n, "w", 120);
        let h = prop_num(n, "h", 32);
        let beh = html_escape(&n.behavior_hints.join(", "));
        let style = if n.parent_id.is_none() {
            String::new()
        } else {
            format!("left:{x}px;top:{y}px;width:{w}px;height:{h}px;")
        };
        cards.push_str(&format!(
            r#"<button type="button" class="node" style="{style}" data-id="{id}" data-type="{ty}" data-name="{name_e}" data-bdd="{bdd}" data-tdd="{tdd}" data-beh="{beh}" data-geom="{x},{y},{w},{h}"><span class="tag">{ty}</span><span class="nm">{name_e}</span></button>"#
        ));
    }
    Ok(format!(
        r#"<!DOCTYPE html>
<html lang="zh-Hant">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width, initial-scale=1"/>
<title>{title_e} — communication preview</title>
<style>
body{{margin:0;font:14px/1.45 Segoe UI,Microsoft JhengHei,sans-serif;background:#12141a;color:#e8eaef}}
.banner{{position:sticky;top:0;z-index:9;background:#252117;color:#f2b544;border-bottom:1px solid #5b4b29;padding:8px 12px}}
.wrap{{display:grid;grid-template-columns:1fr 280px;gap:12px;padding:12px;min-height:70vh}}
.stage{{background:#1a1d24;border:1px solid #2a3140;border-radius:8px;padding:16px;min-height:360px}}
.form{{border:1px dashed #5b6a82;border-radius:6px;padding:16px;min-height:280px;background:#0f1218;position:relative}}
.nodes{{position:relative;min-height:260px;margin-top:12px}}
.node{{appearance:none;position:absolute;border:1px solid #3a4558;background:#222833;color:#e8eaef;border-radius:6px;padding:8px 10px;cursor:pointer;text-align:left;box-sizing:border-box;overflow:hidden}}
.node[data-type="Form"]{{position:relative;left:auto;top:auto;width:auto;height:auto;display:block;margin-bottom:8px}}
.node:hover,.node:focus{{border-color:#6ea8fe;outline:none}}
.node.is-on{{border-color:#f2b544;box-shadow:0 0 0 1px #f2b54455}}
.tag{{display:block;font-size:11px;color:#9aa3b2}}
.nm{{font-weight:600}}
.side{{background:#1a1d24;border:1px solid #2a3140;border-radius:8px;padding:12px}}
.side h2{{margin:0 0 8px;font-size:13px;color:#9aa3b2;text-transform:uppercase}}
.kv{{margin:6px 0;font-size:13px}}
.kv b{{color:#9aa3b2;font-weight:500;display:inline-block;min-width:4.5rem}}
.hint{{margin-top:10px;padding:8px;background:#141820;border-radius:6px;white-space:pre-wrap;font-size:12px;color:#c5cad3}}
.foot{{padding:8px 12px;color:#9aa3b2;font-size:12px}}
</style>
</head>
<body>
<div class="banner" role="note">{banner}</div>
<div class="wrap">
  <main class="stage">
    <div class="form" id="form">
      <div><strong>{title_e}</strong> <span style="color:#9aa3b2">· {stack}</span></div>
      <div class="nodes" id="nodes">{cards}</div>
    </div>
  </main>
  <aside class="side" aria-label="選取摘要">
    <h2>選取</h2>
    <div class="kv"><b>Name</b> <span id="pName">—</span></div>
    <div class="kv"><b>Type</b> <span id="pType">—</span></div>
    <div class="kv"><b>Id</b> <span id="pId">—</span></div>
    <div class="hint" id="pBdd">點選左側控件檢視 BDD／需求註記</div>
    <div class="hint" id="pTdd" hidden></div>
  </aside>
</div>
<p class="foot">format={fmt} v{ver} · product_pass=false · 非 VERIFY／GA 證據</p>
<script>
(function(){{
  var nodes=document.getElementById('nodes');
  function sel(btn){{
    nodes.querySelectorAll('.node').forEach(function(b){{b.classList.remove('is-on');}});
    btn.classList.add('is-on');
    document.getElementById('pName').textContent=btn.getAttribute('data-name')||'—';
    document.getElementById('pType').textContent=btn.getAttribute('data-type')||'—';
    document.getElementById('pId').textContent=btn.getAttribute('data-id')||'—';
    var bdd=btn.getAttribute('data-bdd')||'';
    var tdd=btn.getAttribute('data-tdd')||'';
    document.getElementById('pBdd').textContent=bdd?('BDD: '+bdd):'（無 BDD 註記）';
    var t=document.getElementById('pTdd');
    var beh=btn.getAttribute('data-beh')||'';
    var geom=btn.getAttribute('data-geom')||'';
    var extra=(geom?('geom '+geom):'')+(beh?(' · behavior '+beh):'');
    if(tdd||extra){{t.hidden=false;t.textContent=(tdd?('TDD: '+tdd+'\n'):'')+extra;}} else {{t.hidden=true;}}
  }}
  nodes.addEventListener('click',function(ev){{
    var btn=ev.target.closest('.node');
    if(!btn) return;
    sel(btn);
  }});
  var first=nodes.querySelector('.node');
  if(first) sel(first);
}})();
</script>
</body>
</html>
"#,
        title_e = html_escape(title),
        banner = html_escape(PREVIEW_BANNER),
        stack = html_escape(&doc.meta.target_stack),
        cards = cards,
        fmt = DESIGN_FORMAT,
        ver = doc.format_version,
    ))
}

pub fn build_preview_file(
    fs: &dyn FileSystemPort,
    project_root: &str,
    doc: &DesignDoc,
    name: &str,
) -> Result<String, HostError> {
    let safe = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let safe = if safe.is_empty() { "main".into() } else { safe };
    let rel = format!("design/build/{safe}.preview.html");
    let path = join_project_rel(project_root, &rel)?;
    let html = build_preview_html(doc)?;
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let parent_s = parent.to_string_lossy();
        if !parent_s.is_empty() {
            fs.create_dir_all(&parent_s)
                .map_err(|e| HostError::Settings(format!("mkdir preview: {e}")))?;
        }
    }
    fs.write_atomic(&path, html.as_bytes())
        .map_err(|e| HostError::Settings(format!("write preview: {e}")))?;
    Ok(path)
}

/// Local draft for Ask Agent (no product PASS). Used when DryRun／offline.
pub fn ask_agent_draft(node: &DesignNode, user_note: &str) -> (String, String) {
    let name = node
        .props
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(node.node_type.as_str());
    let title = format!("UI·{ty}「{name}」需求", ty = node.node_type);
    let mut bdd = format!(
        "BDD-UI-{id}: Given 設計節點 {ty}「{name}」已選取, When 使用者描述需求, Then 系統應滿足可觀察行為（草稿）。",
        id = node.id,
        ty = node.node_type,
        name = name
    );
    if !node.bdd_hint.trim().is_empty() {
        bdd.push_str("\n既有 bdd_hint: ");
        bdd.push_str(node.bdd_hint.trim());
    }
    if !user_note.trim().is_empty() {
        bdd.push_str("\n使用者註記: ");
        bdd.push_str(user_note.trim());
    }
    bdd.push_str("\n（設計草稿≠產品驗收 PASS）");
    (title, bdd)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use eluslot_adapters::FakeFileSystem;

    #[test]
    fn project_paths_reject_drive_prefixes_and_absolute_paths() {
        for rel in [
            "scene/C:/outside.ess",
            "scene/C:outside.ess",
            "C:/outside.ess",
            "/outside.ess",
            r"\\server\share\outside.ess",
            "design/main.sgendesign:stream",
        ] {
            assert!(
                join_project_rel("C:/work/project", rel).is_err(),
                "accepted {rel:?}"
            );
        }
        let normal = join_project_rel("C:/work/project", "design/nested/main.sgendesign").unwrap();
        assert!(normal
            .replace('\\', "/")
            .ends_with("/design/nested/main.sgendesign"));
    }

    #[test]
    fn roundtrip_sgendesign() {
        let doc = DesignDoc::new_blank();
        let json = serialize_design(&doc).unwrap();
        let again = parse_design_json(&json).unwrap();
        assert_eq!(again.format, DESIGN_FORMAT);
        assert_eq!(again.nodes.len(), 1);
        assert!(!again.product_pass);
    }

    #[test]
    fn rejects_wrong_format() {
        let err =
            parse_design_json(r#"{"format":"qt.ui","formatVersion":1,"nodes":[]}"#).unwrap_err();
        assert!(err.to_string().contains("sgenaxis.design"), "{err}");
    }

    #[test]
    fn rejects_product_pass_true() {
        let mut doc = DesignDoc::new_blank();
        doc.product_pass = true;
        assert!(serialize_design(&doc).is_err());
    }

    #[test]
    fn preview_contains_banner_and_node() {
        let doc = DesignDoc::new_blank();
        let html = build_preview_html(&doc).unwrap();
        assert!(html.contains(PREVIEW_BANNER));
        assert!(html.contains("product_pass=false"));
        assert!(html.contains("data-id=\"node-form-root\""));
        assert!(html.contains("class=\"node\""));
    }

    #[test]
    fn preview_includes_geometry_for_child() {
        let mut doc = DesignDoc::new_blank();
        doc.nodes.push(DesignNode {
            id: "n-btn".into(),
            node_type: "Button".into(),
            parent_id: Some("node-form-root".into()),
            props: serde_json::Map::from_iter([
                ("name".into(), serde_json::json!("Go")),
                ("x".into(), serde_json::json!(40)),
                ("y".into(), serde_json::json!(50)),
                ("w".into(), serde_json::json!(100)),
                ("h".into(), serde_json::json!(28)),
            ]),
            properties: None,
            bdd_hint: String::new(),
            tdd_hint: String::new(),
            behavior_hints: vec!["click".into()],
            scope: None,
            ui_exclusive: None,
        });
        let html = build_preview_html(&doc).unwrap();
        assert!(html.contains("data-geom=\"40,50,100,28\""));
        assert!(html.contains("left:40px;top:50px;width:100px;height:28px;"));
        assert!(html.contains("data-beh=\"click\""));
    }

    #[test]
    fn save_load_via_fake_fs() {
        let fs = FakeFileSystem::new();
        let doc = DesignDoc::new_blank();
        let none = Replaces::default();
        let (saved, text) =
            save_design_file(&fs, "/work/proj", DEFAULT_REL_PATH, none, &doc).unwrap();
        assert_eq!(fs.read_to_string(&saved.path).unwrap(), text);
        assert!(saved.path.replace('\\', "/").ends_with("design/main.sgendesign"));
        let (loaded, _) = load_design_file(&fs, "/work/proj", DEFAULT_REL_PATH).unwrap();
        assert_eq!(loaded.nodes[0].node_type, "Form");
    }

    #[test]
    fn a_design_is_saved_only_as_a_design_file_in_the_design_folder() {
        let doc = DesignDoc::new_blank();
        let save = |fs: &FakeFileSystem, rel: &str| {
            save_design_file(fs, "/work/proj", rel, Replaces::default(), &doc)
        };
        for rel in [
            "",
            "main.sgendesign",
            "scene/main.sgendesign",
            "designs/main.sgendesign",
            "Design/main.sgendesign",
            "design",
            "design/",
            "design/.sgendesign",
            "design/sub/.sgendesign",
            "design/main",
            "design/main.json",
            "design/main.sgendesign.ps1",
            "design/main.sgendesign/",
            "design/main.sgendesign/x",
            "design/../main.sgendesign",
            "design/../design/main.sgendesign",
            "design/.. /main.sgendesign",
            "design/sub./main.sgendesign",
            "design//main.sgendesign",
            "design/./main.sgendesign",
            "./design/main.sgendesign",
            "/design/main.sgendesign",
            "\\design\\main.sgendesign",
            "C:/work/proj/design/main.sgendesign",
            "design/main.txt:x.sgendesign",
        ] {
            let fs = FakeFileSystem::new();
            assert!(save(&fs, rel).is_err(), "{rel:?}");
            assert_eq!(fs.write_count(), 0, "{rel:?}");
        }
        for rel in [
            "design/main.sgendesign",
            "design\\main.sgendesign",
            " design/main.sgendesign ",
        ] {
            let (saved, _) = save(&FakeFileSystem::new(), rel).unwrap();
            let main = join_project_rel("/work/proj", DEFAULT_REL_PATH).unwrap();
            assert_eq!(saved.path, main, "{rel:?}");
        }
        for rel in ["design/sub/b.SGENDESIGN", "design/設計 1.v2.sgendesign"] {
            save(&FakeFileSystem::new(), rel).unwrap();
        }
    }

    #[test]
    fn the_copy_of_a_design_stays_beside_it() {
        let fs = FakeFileSystem::new();
        let doc = DesignDoc::new_blank();
        let root = "/work/proj";
        fs.seed(&join_project_rel(root, DEFAULT_REL_PATH).unwrap(), "old");
        let replaces = Replaces {
            expected: Some("old"),
            backup: true,
        };
        let (saved, _) =
            save_design_file(&fs, root, "design\\main.sgendesign", replaces, &doc).unwrap();
        assert_eq!(saved.backup.as_deref(), Some("design/main.backup-1.sgendesign"));
    }

    #[test]
    fn build_preview_file_writes() {
        let fs = FakeFileSystem::new();
        let doc = DesignDoc::new_blank();
        let path = build_preview_file(&fs, "/work/proj", &doc, "demo").unwrap();
        let html = fs.read_to_string(&path).unwrap();
        assert!(html.contains(PREVIEW_BANNER));
    }

    #[test]
    fn ask_draft_mentions_not_pass() {
        let n = &DesignDoc::new_blank().nodes[0];
        let (title, bdd) = ask_agent_draft(n, "要播放列");
        assert!(title.contains("Form"));
        assert!(bdd.contains("≠產品驗收 PASS") || bdd.contains("設計草稿"));
    }
}
