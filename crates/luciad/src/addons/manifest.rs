//! 애드온 선언(`addon.toml`)을 읽고 확인한다(제안 addons.md 4.2).
//!
//! 선언은 코드를 돌리기 전에 검토하려고 둔다: 이름, 판, 나가는 호스트, 설정·비밀 칸, 도구(효과·인자·비공개)가 모두
//! 여기 있다. 애드온이 실행 중에 알리는 도구는 이 목록의 부분집합이어야 한다.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// 데몬이 아는 프로토콜 판. 선언의 `api`가 이보다 크면 받지 않는다.
pub const API: u32 = 1;
pub const FILE: &str = "addon.toml";

pub const MAX_TOOLS: usize = 64;
pub const MAX_SETTINGS: usize = 32;
pub const MAX_SECRETS: usize = 8;
pub const MAX_HOSTS: usize = 16;
pub const MAX_PARAMS_BYTES: usize = 4096;
pub const DESCRIPTION_MAX: usize = 300;
/// 답 시간(초) 기본과 상한(앱 기능과 같다).
pub const TIMEOUT_DEFAULT: u64 = 40;
pub const TIMEOUT_MAX: u64 = 120;
/// 카드 수명(초): 돈은 기본 5분·최대 30분, 쓰기는 기본 30분·최대 하루 [제안].
pub const MONEY_TTL_DEFAULT: u64 = 300;
pub const MONEY_TTL_MAX: u64 = 1800;
pub const WRITE_TTL_DEFAULT: u64 = 1800;
pub const WRITE_TTL_MAX: u64 = 86_400;
pub const TTL_MIN: u64 = 60;

/// 도구의 효과(애드온이 말한 것. 데몬은 이것을 믿지 않고 사용자가 확정한 등급을 쓴다).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Read,
    Write,
    Money,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Money => "money",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "읽기",
            Self::Write => "쓰기(바깥에 남는다)",
            Self::Money => "돈·계정",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Text,
    Textarea,
    Number,
    Decimal,
    Toggle,
    Select,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingSpec {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub about: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub options: Vec<SelectOption>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecretSpec {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDecl {
    pub name: String,
    pub description: String,
    /// JSON Schema(객체). 선언 파일에는 TOML 표나 JSON 글로 쓴다.
    #[serde(default = "empty_object")]
    pub params: Value,
    pub effect: Effect,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub approval_ttl: Option<u64>,
    /// 쓰기·돈 도구가 스스로 한도를 지킨다고 선언한다(예: 토스 애드온의 루시아 몫 원금 상한). 이 선언이 있는 도구만
    /// 사용자가 관리 화면에서 "자율"(카드 없이 실행)로 둘 수 있다(결정 0075). 한도를 넘거나 한도 밖의 동작은 애드온이
    /// 준비 단계에서 거절하거나 `proposal.confirm`으로 카드를 청한다.
    #[serde(default)]
    pub self_limited: bool,
}

fn empty_object() -> Value {
    json!({"type": "object", "properties": {}})
}

impl ToolDecl {
    pub fn timeout(&self) -> u64 {
        self.timeout
            .unwrap_or(TIMEOUT_DEFAULT)
            .clamp(1, TIMEOUT_MAX)
    }

    /// 카드 수명(초). 읽기 도구는 카드가 없다.
    pub fn ttl(&self) -> u64 {
        match self.effect {
            Effect::Read => 0,
            Effect::Write => self
                .approval_ttl
                .unwrap_or(WRITE_TTL_DEFAULT)
                .clamp(TTL_MIN, WRITE_TTL_MAX),
            Effect::Money => self
                .approval_ttl
                .unwrap_or(MONEY_TTL_DEFAULT)
                .clamp(TTL_MIN, MONEY_TTL_MAX),
        }
    }

    /// 선언의 지문: 사용자가 등급을 확정한 뒤 이것이 바뀌면(효과·인자·설명·비공개) 다시 확인한다.
    pub fn decl_hash(&self) -> String {
        let mut canon = json!({
            "description": self.description,
            "params": self.params,
            "effect": self.effect,
            "private": self.private,
        });
        // 한도 선언은 있을 때만 지문에 넣는다(없는 도구의 지문이 판마다 바뀌지 않게).
        if self.self_limited {
            canon["self_limited"] = json!(true);
        }
        hex(&Sha256::digest(canon.to_string().as_bytes()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    #[serde(default = "one")]
    pub api: u32,
    #[serde(default = "python")]
    pub runtime: String,
    /// 필요한 python3 판(예: ">=3.12").
    #[serde(default)]
    pub python: Option<String>,
    pub entry: String,
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default, rename = "setting")]
    pub settings: Vec<SettingSpec>,
    #[serde(default, rename = "secret")]
    pub secrets: Vec<SecretSpec>,
    #[serde(default, rename = "tool")]
    pub tools: Vec<ToolDecl>,
}

fn one() -> u32 {
    1
}

fn python() -> String {
    "python".into()
}

impl Manifest {
    pub fn tool(&self, name: &str) -> Option<&ToolDecl> {
        self.tools.iter().find(|t| t.name == name)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("저장된 선언을 읽지 못했다: {e}"))
    }

    /// 설정 칸의 기본값으로 채운 설정(저장된 값이 우선, 선언에 없는 칸은 버린다).
    pub fn settings_with_defaults(&self, saved: &Value) -> Value {
        let mut out = serde_json::Map::new();
        for s in &self.settings {
            if let Some(v) = saved.get(&s.name).filter(|v| !v.is_null()) {
                out.insert(s.name.clone(), v.clone());
            } else if let Some(d) = &s.default {
                out.insert(s.name.clone(), d.clone());
            }
        }
        Value::Object(out)
    }
}

/// 디렉터리의 `addon.toml`을 읽어 확인한다.
pub fn load(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}을(를) 읽지 못했다: {e}", path.display()))?;
    let m = parse(&text)?;
    let entry = dir.join(&m.entry);
    if !entry.is_file() {
        return Err(format!("진입 파일이 없다: {}", m.entry));
    }
    Ok(m)
}

/// 글을 읽어 확인한다.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let raw: toml::Value = toml::from_str(text).map_err(|e| format!("addon.toml: {e}"))?;
    let mut value = serde_json::to_value(raw).map_err(|e| format!("addon.toml: {e}"))?;
    // 인자 스키마는 TOML 표나 JSON 글(`params = '''{…}'''`) 둘 다 받는다.
    if let Some(tools) = value.get_mut("tool").and_then(Value::as_array_mut) {
        for t in tools {
            if let Some(Value::String(s)) = t.get("params").cloned() {
                let parsed: Value = serde_json::from_str(&s).map_err(|e| {
                    format!(
                        "도구 {}의 params(JSON 글)를 읽지 못했다: {e}",
                        t["name"].as_str().unwrap_or("?")
                    )
                })?;
                t["params"] = parsed;
            }
        }
    }
    let m: Manifest = serde_json::from_value(value).map_err(|e| format!("addon.toml: {e}"))?;
    validate(&m)?;
    Ok(m)
}

fn ident(s: &str, max: usize) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && s.len() <= max
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn one_line(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.contains('\n')
}

/// 선언을 확인한다. 틀린 곳을 사람이 읽을 글로.
pub fn validate(m: &Manifest) -> Result<(), String> {
    if !(ident(&m.id, 24) && m.id.len() >= 2) {
        return Err(format!(
            "id {:?}: 영문 소문자로 시작하고 소문자·숫자·밑줄로 2~24자",
            m.id
        ));
    }
    if !one_line(&m.name, 40) {
        return Err("name: 한 줄, 40자까지".into());
    }
    if !one_line(&m.about, 200) {
        return Err("about: 한 줄, 200자까지".into());
    }
    if m.version.is_empty()
        || m.version.len() > 32
        || !m
            .version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+-_".contains(c))
    {
        return Err(format!("version {:?}: 영문·숫자·.+-_ 32자까지", m.version));
    }
    if m.api == 0 || m.api > API {
        return Err(format!(
            "api {}: 이 데몬은 프로토콜 판 {API}까지 안다(데몬을 올리거나 애드온의 api를 낮춘다)",
            m.api
        ));
    }
    if m.runtime != "python" {
        return Err(format!("runtime {:?}: 지금은 python만 받는다", m.runtime));
    }
    if let Some(p) = &m.python {
        parse_python_req(p)?;
    }
    let entry = Path::new(&m.entry);
    if m.entry.is_empty()
        || entry.is_absolute()
        || entry
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        || !m.entry.ends_with(".py")
    {
        return Err(format!(
            "entry {:?}: 패키지 안의 .py 파일(상대 경로, .. 없이)",
            m.entry
        ));
    }
    if m.hosts.len() > MAX_HOSTS {
        return Err(format!("hosts: {MAX_HOSTS}개까지"));
    }
    for h in &m.hosts {
        let ok = !h.is_empty()
            && h.len() <= 253
            && h.contains('.')
            && h.parse::<std::net::IpAddr>().is_err()
            && h.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
            && !h.starts_with('.')
            && !h.ends_with('.');
        if !ok {
            return Err(format!(
                "hosts {h:?}: 소문자 호스트 이름(점 포함, IP·포트·와일드카드 없이)"
            ));
        }
    }
    let mut names = BTreeSet::new();
    if m.settings.len() > MAX_SETTINGS {
        return Err(format!("setting: {MAX_SETTINGS}개까지"));
    }
    if m.secrets.len() > MAX_SECRETS {
        return Err(format!("secret: {MAX_SECRETS}개까지"));
    }
    for s in &m.settings {
        if !ident(&s.name, 32) || !names.insert(s.name.clone()) {
            return Err(format!(
                "setting {:?}: 소문자로 시작하는 32자 이내 이름, 겹치지 않게",
                s.name
            ));
        }
        if !one_line(&s.label, 40) || s.about.chars().count() > 200 {
            return Err(format!("setting {}: label 40자, about 200자까지", s.name));
        }
        if s.kind == SettingKind::Select && s.options.is_empty() {
            return Err(format!(
                "setting {}: select는 options가 있어야 한다",
                s.name
            ));
        }
        if let Some(d) = &s.default {
            check_setting_value(s, d).map_err(|e| format!("setting {} 기본값: {e}", s.name))?;
        }
    }
    for s in &m.secrets {
        if !ident(&s.name, 32) || !names.insert(s.name.clone()) {
            return Err(format!(
                "secret {:?}: 소문자로 시작하는 32자 이내 이름, 설정 칸과 겹치지 않게",
                s.name
            ));
        }
        if !one_line(&s.label, 40) || s.about.chars().count() > 200 {
            return Err(format!("secret {}: label 40자, about 200자까지", s.name));
        }
    }
    if m.tools.is_empty() || m.tools.len() > MAX_TOOLS {
        return Err(format!("tool: 1~{MAX_TOOLS}개"));
    }
    let mut tools = BTreeSet::new();
    for t in &m.tools {
        let ok_name = t
            .name
            .split_once('.')
            .is_some_and(|(id, action)| id == m.id && ident(action, 40));
        if !ok_name || !tools.insert(t.name.clone()) {
            return Err(format!(
                "tool {:?}: 이름은 \"{}.<동작>\"(동작은 소문자로 시작, 40자), 겹치지 않게",
                t.name, m.id
            ));
        }
        if !one_line(&t.description, DESCRIPTION_MAX) {
            return Err(format!(
                "tool {}: description은 한 줄, {DESCRIPTION_MAX}자까지(언제 쓰는지와 무엇이 돌아오는지)",
                t.name
            ));
        }
        if !t.params.is_object() || t.params.get("type").is_some_and(|ty| ty != "object") {
            return Err(format!(
                "tool {}: params는 JSON Schema 객체(type = \"object\")",
                t.name
            ));
        }
        if t.params.to_string().len() > MAX_PARAMS_BYTES {
            return Err(format!(
                "tool {}: params가 {MAX_PARAMS_BYTES}바이트를 넘는다",
                t.name
            ));
        }
        if let Some(sec) = t.timeout
            && !(1..=TIMEOUT_MAX).contains(&sec)
        {
            return Err(format!("tool {}: timeout은 1~{TIMEOUT_MAX}초", t.name));
        }
        if t.self_limited && t.effect == Effect::Read {
            return Err(format!(
                "tool {}: self_limited는 쓰기·돈 도구에만 쓴다",
                t.name
            ));
        }
        if let Some(ttl) = t.approval_ttl {
            let max = match t.effect {
                Effect::Read => {
                    return Err(format!(
                        "tool {}: 읽기 도구에는 approval_ttl이 없다",
                        t.name
                    ));
                }
                Effect::Write => WRITE_TTL_MAX,
                Effect::Money => MONEY_TTL_MAX,
            };
            if !(TTL_MIN..=max).contains(&ttl) {
                return Err(format!("tool {}: approval_ttl은 {TTL_MIN}~{max}초", t.name));
            }
        }
    }
    Ok(())
}

/// 설정 값 하나가 칸에 맞는가.
pub fn check_setting_value(s: &SettingSpec, v: &Value) -> Result<(), String> {
    let in_range = |n: f64| -> Result<(), String> {
        if s.min.is_some_and(|m| n < m) || s.max.is_some_and(|m| n > m) {
            return Err(format!(
                "범위({}~{}) 밖",
                s.min.map(|m| m.to_string()).unwrap_or_default(),
                s.max.map(|m| m.to_string()).unwrap_or_default()
            ));
        }
        Ok(())
    };
    match s.kind {
        SettingKind::Text | SettingKind::Textarea => {
            let t = v.as_str().ok_or("글이어야 한다")?;
            let max = if s.kind == SettingKind::Text {
                500
            } else {
                8000
            };
            if t.chars().count() > max {
                return Err(format!("{max}자까지"));
            }
            Ok(())
        }
        SettingKind::Number => {
            let n = v.as_f64().ok_or("수여야 한다")?;
            in_range(n)
        }
        SettingKind::Decimal => {
            // 금액 같은 값: 글로 보관한다(부동소수점으로 바꾸지 않는다).
            let t = match v {
                Value::String(t) => t.clone(),
                Value::Number(n) => n.to_string(),
                _ => return Err("소수 글이어야 한다(예: \"1000000\", \"12.5\")".into()),
            };
            let ok = !t.is_empty()
                && t.len() <= 40
                && t.trim_start_matches('-').split_once('.').map_or(
                    t.trim_start_matches('-')
                        .chars()
                        .all(|c| c.is_ascii_digit()),
                    |(a, b)| {
                        a.chars().all(|c| c.is_ascii_digit())
                            && !b.is_empty()
                            && b.chars().all(|c| c.is_ascii_digit())
                    },
                );
            if !ok {
                return Err("소수 글이어야 한다(예: \"1000000\", \"12.5\")".into());
            }
            if let Ok(n) = t.parse::<f64>() {
                in_range(n)?;
            }
            Ok(())
        }
        SettingKind::Toggle => v
            .as_bool()
            .map(|_| ())
            .ok_or_else(|| "참·거짓이어야 한다".into()),
        SettingKind::Select => {
            let t = v.as_str().ok_or("글이어야 한다")?;
            if s.options.iter().any(|o| o.value == t) {
                Ok(())
            } else {
                Err("선택지에 없는 값".into())
            }
        }
    }
}

/// `>=3.12` 꼴만 받는다. (큰 판, 작은 판).
pub fn parse_python_req(req: &str) -> Result<(u32, u32), String> {
    let v = req
        .trim()
        .strip_prefix(">=")
        .ok_or_else(|| format!("python {req:?}: \">=3.12\" 꼴만 받는다"))?;
    let (a, b) = v
        .trim()
        .split_once('.')
        .ok_or_else(|| format!("python {req:?}: \">=3.12\" 꼴만 받는다"))?;
    Ok((
        a.parse().map_err(|_| format!("python {req:?}: 판 번호"))?,
        b.parse().map_err(|_| format!("python {req:?}: 판 번호"))?,
    ))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
id = "echo"
name = "에코"
version = "0.1.0"
about = "시험용 애드온"
entry = "main.py"
hosts = ["example.com"]

[[setting]]
name = "greeting"
label = "인사말"
type = "text"
default = "안녕"

[[setting]]
name = "limit"
label = "한 건 상한"
type = "decimal"
default = "1000000"

[[secret]]
name = "api_key"
label = "API 키"
required = true

[[tool]]
name = "echo.say"
description = "받은 글을 그대로 돌려준다"
effect = "read"
[tool.params]
type = "object"
required = ["text"]
[tool.params.properties.text]
type = "string"

[[tool]]
name = "echo.buy"
description = "가짜 구매"
effect = "money"
params = '{"type": "object", "properties": {"qty": {"type": "integer"}}}'
"#;

    #[test]
    fn parses_tables_and_json_params() {
        let m = parse(GOOD).unwrap();
        assert_eq!(m.id, "echo");
        assert_eq!(m.tools.len(), 2);
        assert_eq!(m.tools[0].params["properties"]["text"]["type"], "string");
        assert_eq!(m.tools[1].params["properties"]["qty"]["type"], "integer");
        assert_eq!(m.tools[1].ttl(), MONEY_TTL_DEFAULT);
        assert_eq!(m.tools[0].ttl(), 0);
        assert_eq!(m.tools[0].timeout(), TIMEOUT_DEFAULT);
        let s = m.settings_with_defaults(&json!({"greeting": "hi", "other": 1}));
        assert_eq!(s, json!({"greeting": "hi", "limit": "1000000"}));
        // JSON으로 저장했다 다시 읽어도 같다.
        assert_eq!(Manifest::from_json(&m.to_json()).unwrap(), m);
    }

    #[test]
    fn decl_hash_follows_meaningful_fields() {
        let m = parse(GOOD).unwrap();
        let mut t = m.tools[0].clone();
        let h = t.decl_hash();
        t.timeout = Some(5);
        assert_eq!(t.decl_hash(), h, "답 시간은 등급 확인과 상관없다");
        t.effect = Effect::Write;
        assert_ne!(t.decl_hash(), h);
    }

    #[test]
    fn rejects_bad_declarations() {
        let bad = |from: &str, to: &str| {
            let text = GOOD.replacen(from, to, 1);
            parse(&text)
                .err()
                .unwrap_or_else(|| panic!("받으면 안 된다: {to}"))
        };
        assert!(bad("id = \"echo\"", "id = \"Echo\"").contains("id"));
        assert!(bad("name = \"echo.say\"", "name = \"other.say\"").contains("tool"));
        assert!(bad("entry = \"main.py\"", "entry = \"../x.py\"").contains("entry"));
        assert!(bad("entry = \"main.py\"", "entry = \"/abs.py\"").contains("entry"));
        assert!(bad("hosts = [\"example.com\"]", "hosts = [\"*.example.com\"]").contains("hosts"));
        assert!(bad("hosts = [\"example.com\"]", "hosts = [\"1.2.3.4\"]").contains("hosts"));
        assert!(bad("version = \"0.1.0\"", "version = \"0 1\"").contains("version"));
        assert!(bad("about = \"시험용 애드온\"", "api = 99\nabout = \"x\"").contains("api"));
        assert!(bad("default = \"1000000\"", "default = \"1e6\"").contains("limit"));
        assert!(
            bad("effect = \"read\"", "effect = \"read\"\napproval_ttl = 100")
                .contains("approval_ttl")
        );
        assert!(
            bad(
                "effect = \"money\"",
                "effect = \"money\"\napproval_ttl = 99999"
            )
            .contains("approval_ttl")
        );
        assert!(bad("name = \"api_key\"", "name = \"greeting\"").contains("secret"));
    }

    #[test]
    fn setting_values_are_checked() {
        let s = SettingSpec {
            name: "n".into(),
            label: "n".into(),
            about: String::new(),
            kind: SettingKind::Decimal,
            default: None,
            required: false,
            min: Some(0.0),
            max: Some(100.0),
            options: vec![],
        };
        assert!(check_setting_value(&s, &json!("12.5")).is_ok());
        assert!(check_setting_value(&s, &json!("12.")).is_err());
        assert!(check_setting_value(&s, &json!("101")).is_err());
        assert!(check_setting_value(&s, &json!(true)).is_err());
        assert_eq!(parse_python_req(">=3.12").unwrap(), (3, 12));
        assert!(parse_python_req("3.12").is_err());
    }
}
