//! 统一标准条目模型与事件类型（冻结 v1；键序与 legacy models.StandardEntry.to_dict 一致）。
//!
//! Layout note: the 9 string fields are packed into one contiguous buffer per
//! entry (with end offsets + presence mask). This keeps equality checks and
//! field diffing cache-friendly (one allocation per entry, byte-exact
//! comparison via a single memcmp) while the JSON surface is unchanged.

use organ_core::json::{py_str, JsonValue};

pub const SOURCE_GB: &str = "GB";
pub const SOURCE_HB: &str = "HB";
pub const PENDING: &str = "pending";

pub const EVENT_NEW: &str = "new";
pub const EVENT_FIELD_CHANGED: &str = "field_changed";
pub const EVENT_DISAPPEARED: &str = "disappeared";

pub const NFIELDS: usize = 9;
pub const F_STD_ID: usize = 0;
pub const F_SOURCE_LIB: usize = 1;
pub const F_STD_CODE: usize = 2;
pub const F_NAME_CN: usize = 3;
pub const F_NATURE: usize = 4;
pub const F_ISSUE_DATE: usize = 5;
pub const F_ACT_DATE: usize = 6;
pub const F_STATE: usize = 7;
pub const F_DEPT: usize = 8;

/// Inline byte capacity of the packed field buffer. Typical entries fit
/// entirely inside the struct (no per-field heap allocation); longer ones fall
/// back to a single boxed string.
pub const INLINE_CAP: usize = 96;

#[derive(Debug, Clone)]
pub struct StandardEntry {
    inline: [u8; INLINE_CAP],
    buf_len: u32,
    spill: Option<Box<str>>,
    ends: [u32; NFIELDS],
    present: u16,
    extra: Vec<(String, JsonValue)>,
}

impl PartialEq for StandardEntry {
    fn eq(&self, other: &Self) -> bool {
        self.present == other.present
            && self.buf_len == other.buf_len
            && self.ends == other.ends
            && self.data_bytes() == other.data_bytes()
            && self.extra == other.extra
    }
}

fn build_from_fields(fields: &[Option<&str>], extra: Vec<(String, JsonValue)>) -> StandardEntry {
    let mut buf: Vec<u8> = Vec::with_capacity(128);
    let mut ends = [0u32; NFIELDS];
    let mut present = 0u16;
    for (i, slot) in ends.iter_mut().enumerate() {
        if let Some(s) = fields.get(i).copied().flatten() {
            buf.extend_from_slice(s.as_bytes());
            present |= 1 << i;
        }
        *slot = buf.len() as u32;
    }
    let buf_len = buf.len() as u32;
    if buf.len() <= INLINE_CAP {
        let mut inline = [0u8; INLINE_CAP];
        inline[..buf.len()].copy_from_slice(&buf);
        StandardEntry {
            inline,
            buf_len,
            spill: None,
            ends,
            present,
            extra,
        }
    } else {
        let spill: Box<str> = String::from_utf8(buf)
            .expect("packed entry fields are valid UTF-8")
            .into_boxed_str();
        StandardEntry {
            inline: [0u8; INLINE_CAP],
            buf_len,
            spill: Some(spill),
            ends,
            present,
            extra,
        }
    }
}

impl StandardEntry {
    pub fn new(std_id: &str, source_lib: &str, std_code: &str, name_cn: &str) -> StandardEntry {
        let fields = [
            Some(std_id),
            Some(source_lib),
            Some(std_code),
            Some(name_cn),
            None,
            None,
            None,
            None,
            None,
        ];
        build_from_fields(&fields, Vec::new())
    }

    #[inline]
    fn data_bytes(&self) -> &[u8] {
        if self.buf_len as usize <= INLINE_CAP {
            &self.inline[..self.buf_len as usize]
        } else {
            self.spill.as_deref().unwrap_or("").as_bytes()
        }
    }

    #[inline]
    fn data(&self) -> &str {
        if self.buf_len as usize <= INLINE_CAP {
            // SAFETY: build_from_fields only ever copies bytes of valid &str
            // values into `inline`; the prefix `..buf_len` is therefore UTF-8.
            unsafe { std::str::from_utf8_unchecked(&self.inline[..self.buf_len as usize]) }
        } else {
            self.spill.as_deref().unwrap_or("")
        }
    }

    #[inline]
    fn start(&self, i: usize) -> usize {
        if i == 0 {
            0
        } else {
            self.ends[i - 1] as usize
        }
    }

    #[inline]
    fn get(&self, i: usize) -> Option<&str> {
        if self.present & (1 << i) == 0 {
            None
        } else {
            let d = self.data();
            Some(&d[self.start(i)..self.ends[i] as usize])
        }
    }

    #[inline]
    fn get_req(&self, i: usize) -> &str {
        let d = self.data();
        &d[self.start(i)..self.ends[i] as usize]
    }

    #[inline]
    pub fn std_id(&self) -> &str {
        self.get_req(F_STD_ID)
    }
    #[inline]
    pub fn source_lib(&self) -> &str {
        self.get_req(F_SOURCE_LIB)
    }
    #[inline]
    pub fn std_code(&self) -> &str {
        self.get_req(F_STD_CODE)
    }
    #[inline]
    pub fn name_cn(&self) -> &str {
        self.get_req(F_NAME_CN)
    }
    #[inline]
    pub fn nature(&self) -> Option<&str> {
        self.get(F_NATURE)
    }
    #[inline]
    pub fn issue_date(&self) -> Option<&str> {
        self.get(F_ISSUE_DATE)
    }
    #[inline]
    pub fn act_date(&self) -> Option<&str> {
        self.get(F_ACT_DATE)
    }
    #[inline]
    pub fn state(&self) -> Option<&str> {
        self.get(F_STATE)
    }
    #[inline]
    pub fn dept(&self) -> Option<&str> {
        self.get(F_DEPT)
    }

    pub fn extra(&self) -> &[(String, JsonValue)] {
        &self.extra
    }

    pub fn set_extra(&mut self, extra: Vec<(String, JsonValue)>) {
        self.extra = extra;
    }

    pub fn push_extra(&mut self, key: String, value: JsonValue) {
        self.extra.push((key, value));
    }

    pub fn has_extra(&self, key: &str) -> bool {
        self.extra.iter().any(|(k, _)| k == key)
    }

    pub fn extra_len(&self) -> usize {
        self.extra.len()
    }

    /// Exact content equality over the packed fields (one contiguous memcmp).
    #[inline]
    pub fn same_content(&self, other: &StandardEntry) -> bool {
        self.present == other.present
            && self.ends == other.ends
            && self.buf_len == other.buf_len
            && self.data_bytes() == other.data_bytes()
    }

    fn owned_fields(&self) -> Vec<Option<String>> {
        (0..NFIELDS)
            .map(|i| self.get(i).map(|s| s.to_string()))
            .collect()
    }

    fn apply_fields(&mut self, owned: &[Option<String>]) {
        let fields: Vec<Option<&str>> = owned.iter().map(|o| o.as_deref()).collect();
        let extra = std::mem::take(&mut self.extra);
        *self = build_from_fields(&fields, extra);
    }

    fn set_opt(&mut self, idx: usize, value: Option<&str>) {
        let mut owned = self.owned_fields();
        owned[idx] = value.map(|s| s.to_string());
        self.apply_fields(&owned);
    }

    fn set_req(&mut self, idx: usize, value: &str) {
        let mut owned = self.owned_fields();
        owned[idx] = Some(value.to_string());
        self.apply_fields(&owned);
    }

    pub fn set_std_code(&mut self, value: &str) {
        self.set_req(F_STD_CODE, value);
    }
    pub fn set_name_cn(&mut self, value: &str) {
        self.set_req(F_NAME_CN, value);
    }
    pub fn set_source_lib(&mut self, value: &str) {
        self.set_req(F_SOURCE_LIB, value);
    }
    pub fn set_nature(&mut self, value: Option<&str>) {
        self.set_opt(F_NATURE, value);
    }
    pub fn set_issue_date(&mut self, value: Option<&str>) {
        self.set_opt(F_ISSUE_DATE, value);
    }
    pub fn set_act_date(&mut self, value: Option<&str>) {
        self.set_opt(F_ACT_DATE, value);
    }
    pub fn set_state(&mut self, value: Option<&str>) {
        self.set_opt(F_STATE, value);
    }
    pub fn set_dept(&mut self, value: Option<&str>) {
        self.set_opt(F_DEPT, value);
    }

    /// 固定键序输出（快照落盘用）。
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "std_id".to_string(),
                JsonValue::Str(self.std_id().to_string()),
            ),
            (
                "source_lib".to_string(),
                JsonValue::Str(self.source_lib().to_string()),
            ),
            (
                "std_code".to_string(),
                JsonValue::Str(self.std_code().to_string()),
            ),
            (
                "name_cn".to_string(),
                JsonValue::Str(self.name_cn().to_string()),
            ),
            ("nature".to_string(), opt_json(self.nature())),
            ("issue_date".to_string(), opt_json(self.issue_date())),
            ("act_date".to_string(), opt_json(self.act_date())),
            ("state".to_string(), opt_json(self.state())),
            ("dept".to_string(), opt_json(self.dept())),
            ("extra".to_string(), JsonValue::Object(self.extra.clone())),
        ])
    }

    /// 从落盘字典还原；必需键缺失返回 Python 异常 repr（KeyError('std_id') 等）。
    pub fn from_json(data: &JsonValue) -> Result<StandardEntry, String> {
        let pairs = match data {
            JsonValue::Object(p) => p,
            other => {
                let msg = format!("'{}' object is not subscriptable", other.type_name());
                return Err(format!(
                    "TypeError({})",
                    organ_core::json::py_repr_str(&msg)
                ));
            }
        };
        let required = |key: &str| -> Result<String, String> {
            match pairs.iter().find(|(k, _)| k == key) {
                Some((_, v)) => Ok(py_str(v)),
                None => Err(format!("KeyError({})", organ_core::json::py_repr_str(key))),
            }
        };
        let std_id = required("std_id")?;
        let source_lib = required("source_lib")?;
        let std_code = required("std_code")?;
        let name_cn = required("name_cn")?;
        let opt = |key: &str| -> Option<String> {
            match pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v) {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::Str(s)) => Some(s.clone()),
                Some(other) => Some(py_str(other)),
            }
        };
        let nature = opt("nature");
        let issue_date = opt("issue_date");
        let act_date = opt("act_date");
        let state = opt("state");
        let dept = opt("dept");
        let extra = match pairs.iter().find(|(k, _)| k == "extra").map(|(_, v)| v) {
            Some(JsonValue::Object(p)) => p.clone(),
            _ => Vec::new(),
        };
        let fields = [
            Some(std_id.as_str()),
            Some(source_lib.as_str()),
            Some(std_code.as_str()),
            Some(name_cn.as_str()),
            nature.as_deref(),
            issue_date.as_deref(),
            act_date.as_deref(),
            state.as_deref(),
            dept.as_deref(),
        ];
        Ok(build_from_fields(&fields, extra))
    }
}

fn opt_json(v: Option<&str>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str(s.to_string()),
        None => JsonValue::Null,
    }
}
