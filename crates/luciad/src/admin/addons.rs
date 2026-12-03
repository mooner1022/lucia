//! 관리 화면 "애드온"(제안 addons.md 4.14): 설치본 검토, 켜기·끄기·다시 시작·이전 판·지우기, 도구 등급, 설정·비밀, 로그.
//!
//! 설치는 호스트의 `luciad addon install`로만 한다(관리 화면 업로드는 없다: 관리 화면은 공개 주소로도 열린다).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use serde::Serialize;

use super::{AdminState, Form, Tone, authorize, flash};
use crate::addons::manifest::{Effect, Manifest, SettingKind};
use crate::addons::policy::{Grade, allowed_grade};

/// 애드온 화면 전체.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AddonsView {
    /// 설정 파일이 애드온을 껐다(`[addons] enabled = false`). 관리 화면은 켤 수 없다.
    pub disabled_by_config: bool,
    /// 설치 명령 안내(호스트에서).
    pub install_hint: String,
    pub items: Vec<AddonView>,
}

/// 애드온 하나.
#[derive(Debug, Clone, Serialize)]
pub struct AddonView {
    pub id: String,
    pub enabled: bool,
    /// 쓰는 판(없으면 아직 설치 확인 전).
    pub active: Option<VersionView>,
    /// 검토를 기다리는 판(첫 설치나 업데이트).
    pub review: Option<VersionView>,
    /// [이전 판으로]로 돌아갈 판.
    pub previous: Option<String>,
    /// 지금 돌고 있는 판(쓰는 판과 다르면 다시 띄우는 중).
    pub running_version: Option<String>,
    /// 돈 동작의 하루 상한(카드와 자율 실행을 함께 센다).
    pub money_daily_max: usize,
    /// `stopped` | `starting` | `running` | `backoff` | `failed`.
    pub state: String,
    pub state_label: String,
    /// 멈춘 까닭이나 다시 띄울 때.
    pub state_detail: Option<String>,
    pub pid: Option<u32>,
    pub started_at: Option<DateTime<Utc>>,
    /// 애드온이 알린 인증 상태(`ok` | `failing`).
    pub auth: Option<String>,
    pub auth_detail: String,
    pub auth_at: Option<DateTime<Utc>>,
    pub last_ok: Option<DateTime<Utc>>,
    pub last_exit: Option<String>,
    /// 격리 보고 한 줄(예: "Landlock 전부, seccomp, 새 권한 없음").
    pub hardening: Option<String>,
    pub hardening_ok: bool,
    /// 표준 오류 로그(가린 것, 최근 것이 끝).
    pub log: Vec<String>,
    /// 쓰는 판의 도구와 확정 등급.
    pub tools: Vec<ToolView>,
    pub settings: Vec<SettingView>,
    pub secrets: Vec<SecretView>,
}

/// 판 하나.
#[derive(Debug, Clone, Serialize)]
pub struct VersionView {
    pub version: String,
    pub name: String,
    pub about: String,
    pub installed_at: DateTime<Utc>,
    pub reviewed_at: Option<DateTime<Utc>>,
    /// 설치본 해시 앞 16자.
    pub hash: String,
    pub dir: String,
    pub hosts: Vec<String>,
    pub python: Option<String>,
    /// 선언한 도구(검토 화면).
    pub tools: Vec<DeclView>,
    pub settings: Vec<String>,
    pub secrets: Vec<String>,
    /// 쓰는 판과 달라진 점(업데이트 검토). 첫 설치면 비어 있다.
    pub changes: Vec<String>,
}

/// 선언한 도구(검토 화면).
#[derive(Debug, Clone, Serialize)]
pub struct DeclView {
    pub name: String,
    pub description: String,
    pub effect: String,
    pub effect_label: String,
    pub private: bool,
    /// 인자 스키마(보기 좋게 편 JSON).
    pub params: String,
}

/// 쓰는 판의 도구와 확정 등급.
#[derive(Debug, Clone, Serialize)]
pub struct ToolView {
    pub name: String,
    pub description: String,
    pub effect: String,
    pub effect_label: String,
    pub private: bool,
    /// `pending` | `read` | `write` | `money` | `off`.
    pub grade: String,
    pub grade_label: String,
    /// 사람 없는 실행(브리핑·루틴, 루틴이 깨운 실행)에서도 부른다(읽기, 또는 자율로 둔 쓰기·돈).
    pub unattended: bool,
    /// 카드 없이 애드온의 한도 안에서 실행한다(결정 0075).
    pub autonomous: bool,
    /// 자율로 둘 수 있는 도구인가(애드온이 한도를 선언한 쓰기·돈 도구).
    pub can_autonomous: bool,
    /// 엄격 모드라 자율을 켜 두어도 카드로 돈다.
    pub autonomy_paused: bool,
    /// 자율 멈춤(관리 페이지 "자율")이라 자율을 켜 두어도 카드로 돈다.
    pub autonomy_held: bool,
    /// 확정한 뒤 선언이 바뀌어 다시 확인해야 한다.
    pub changed: bool,
    /// 둘 수 있는 등급(값, 이름).
    pub grades: Vec<(String, String)>,
    /// 애드온이 지금 이 도구를 내주는가(돌고 있고 시작 인사에 있었다).
    pub served: bool,
}

/// 설정 칸 하나.
#[derive(Debug, Clone, Serialize)]
pub struct SettingView {
    pub name: String,
    pub label: String,
    pub about: String,
    /// `text` | `textarea` | `number` | `decimal` | `toggle` | `select`.
    pub kind: String,
    /// 지금 값(글로). 토글은 `on`/빈 글.
    pub value: String,
    pub default: String,
    pub required: bool,
    pub options: Vec<(String, String)>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// 비밀 칸 하나(값은 보이지 않는다).
#[derive(Debug, Clone, Serialize)]
pub struct SecretView {
    pub name: String,
    pub label: String,
    pub about: String,
    pub required: bool,
    pub present: bool,
}

fn decl_views(m: &Manifest) -> Vec<DeclView> {
    m.tools
        .iter()
        .map(|t| DeclView {
            name: t.name.clone(),
            description: t.description.clone(),
            effect: t.effect.as_str().into(),
            effect_label: t.effect.label().into(),
            private: t.private,
            params: serde_json::to_string_pretty(&t.params).unwrap_or_default(),
        })
        .collect()
}

fn version_view(
    v: &lucia_store::AddonVersion,
    m: &Manifest,
    base: Option<&Manifest>,
) -> VersionView {
    VersionView {
        version: v.version.clone(),
        name: m.name.clone(),
        about: m.about.clone(),
        installed_at: v.installed_at,
        reviewed_at: v.reviewed_at,
        hash: v.hash.chars().take(16).collect(),
        dir: v.dir.clone(),
        hosts: m.hosts.clone(),
        python: m.python.clone(),
        tools: decl_views(m),
        settings: m.settings.iter().map(|s| s.label.clone()).collect(),
        secrets: m.secrets.iter().map(|s| s.label.clone()).collect(),
        changes: base.map(|b| changes(b, m)).unwrap_or_default(),
    }
}

/// 쓰는 판(`a`)과 새 판(`b`)의 달라진 점(사람이 읽을 줄).
pub fn changes(a: &Manifest, b: &Manifest) -> Vec<String> {
    let mut out = Vec::new();
    for h in b.hosts.iter().filter(|h| !a.hosts.contains(h)) {
        out.push(format!("바깥 호스트 추가: {h}"));
    }
    for h in a.hosts.iter().filter(|h| !b.hosts.contains(h)) {
        out.push(format!("바깥 호스트 뺌: {h}"));
    }
    for t in &b.tools {
        match a.tool(&t.name) {
            None => out.push(format!("도구 추가: {} [{}]", t.name, t.effect.label())),
            Some(old) if old.effect != t.effect => out.push(format!(
                "도구 효과 바뀜: {} {} → {}",
                t.name,
                old.effect.label(),
                t.effect.label()
            )),
            Some(old) if old.decl_hash() != t.decl_hash() => {
                out.push(format!("도구 설명·인자 바뀜(다시 확인): {}", t.name))
            }
            _ => {}
        }
    }
    for t in a.tools.iter().filter(|t| b.tool(&t.name).is_none()) {
        out.push(format!("도구 뺌: {}", t.name));
    }
    for s in b
        .secrets
        .iter()
        .filter(|s| !a.secrets.iter().any(|o| o.name == s.name))
    {
        out.push(format!("비밀 칸 추가: {}", s.label));
    }
    for s in b
        .settings
        .iter()
        .filter(|s| !a.settings.iter().any(|o| o.name == s.name))
    {
        out.push(format!("설정 칸 추가: {}", s.label));
    }
    out
}

fn kind_str(k: SettingKind) -> &'static str {
    match k {
        SettingKind::Text => "text",
        SettingKind::Textarea => "textarea",
        SettingKind::Number => "number",
        SettingKind::Decimal => "decimal",
        SettingKind::Toggle => "toggle",
        SettingKind::Select => "select",
    }
}

fn value_text(kind: SettingKind, v: Option<&serde_json::Value>) -> String {
    match (kind, v) {
        (SettingKind::Toggle, Some(serde_json::Value::Bool(true))) => "on".into(),
        (SettingKind::Toggle, _) => String::new(),
        (_, Some(serde_json::Value::String(s))) => s.clone(),
        (_, Some(serde_json::Value::Null)) | (_, None) => String::new(),
        (_, Some(other)) => other.to_string(),
    }
}

fn grade_options(effect: Effect) -> Vec<(String, String)> {
    [Grade::Read, Grade::Write, Grade::Money, Grade::Off]
        .into_iter()
        .filter(|g| allowed_grade(effect, *g))
        .map(|g| (g.as_str().to_owned(), g.label().to_owned()))
        .collect()
}

/// 화면 자료를 모은다.
pub fn view(state: &AdminState) -> AddonsView {
    let addons = state.addons.get();
    let strict = crate::security::mode(&state.store()) == crate::security::Mode::Strict;
    // 자율 멈춤이 걸려 있으면 자율로 둔 도구도 카드로 돈다(결정 0078 A2).
    let held = crate::bounds::paused(&state.store());
    let store = state.store();
    let mut items = Vec::new();
    for row in store.addons().unwrap_or_default() {
        let versions = store.addon_versions(&row.id).unwrap_or_default();
        let parse = |status: &str| {
            versions.iter().find(|v| v.status == status).and_then(|v| {
                Manifest::from_json(&v.manifest)
                    .ok()
                    .map(|m| (v.clone(), m))
            })
        };
        let active = parse("active");
        let review = parse("review");
        let previous = versions
            .iter()
            .find(|v| v.status == "previous")
            .map(|v| v.version.clone());
        let runtime = addons.map(|a| a.runtime(&row.id)).unwrap_or_default();
        let grades = store.addon_tool_grades(&row.id).unwrap_or_default();
        let saved: serde_json::Value = serde_json::from_str(&row.settings).unwrap_or_default();
        let (tools, settings, secrets) = match &active {
            Some((_, m)) => {
                let values = m.settings_with_defaults(&saved);
                (
                    m.tools
                        .iter()
                        .map(|t| {
                            let row = grades.iter().find(|g| g.name == t.name);
                            let current = row.filter(|g| g.decl_hash == t.decl_hash());
                            let grade = current
                                .map(|g| Grade::parse(&g.grade))
                                .unwrap_or(Grade::Pending);
                            ToolView {
                                name: t.name.clone(),
                                description: t.description.clone(),
                                effect: t.effect.as_str().into(),
                                effect_label: t.effect.label().into(),
                                private: t.private,
                                grade: grade.as_str().into(),
                                grade_label: grade.label().into(),
                                unattended: current.is_some_and(|g| g.unattended),
                                autonomous: current.is_some_and(|g| g.autonomous),
                                can_autonomous: t.self_limited && t.effect != Effect::Read,
                                autonomy_paused: strict && current.is_some_and(|g| g.autonomous),
                                autonomy_held: held && current.is_some_and(|g| g.autonomous),
                                changed: row.is_some() && current.is_none(),
                                grades: grade_options(t.effect),
                                served: runtime.tools.contains(&t.name),
                            }
                        })
                        .collect(),
                    m.settings
                        .iter()
                        .map(|s| SettingView {
                            name: s.name.clone(),
                            label: s.label.clone(),
                            about: s.about.clone(),
                            kind: kind_str(s.kind).into(),
                            value: value_text(s.kind, values.get(&s.name)),
                            default: value_text(s.kind, s.default.as_ref()),
                            required: s.required,
                            options: s
                                .options
                                .iter()
                                .map(|o| (o.value.clone(), o.label.clone()))
                                .collect(),
                            min: s.min,
                            max: s.max,
                        })
                        .collect(),
                    m.secrets
                        .iter()
                        .map(|s| SecretView {
                            name: s.name.clone(),
                            label: s.label.clone(),
                            about: s.about.clone(),
                            required: s.required,
                            present: addons.is_some_and(|a| a.secret_present(&row.id, &s.name)),
                        })
                        .collect(),
                )
            }
            None => (Vec::new(), Vec::new(), Vec::new()),
        };
        let (state_key, state_label, state_detail) = match &runtime.state {
            crate::addons::RunState::Stopped => ("stopped", "멈춤", None),
            crate::addons::RunState::Starting => ("starting", "시작하는 중", None),
            crate::addons::RunState::Running => ("running", "도는 중", None),
            crate::addons::RunState::Backoff { until } => (
                "backoff",
                "다시 띄우기를 기다리는 중",
                Some(format!("{} UTC에 다시 띄운다", until.format("%H:%M:%S"))),
            ),
            crate::addons::RunState::Failed { why } => ("failed", "멈춤(실패)", Some(why.clone())),
        };
        let hardening_ok = runtime
            .hardening
            .as_ref()
            .is_some_and(crate::addons::sandbox::fully_hardened);
        items.push(AddonView {
            id: row.id.clone(),
            enabled: row.enabled,
            active: active.as_ref().map(|(v, m)| version_view(v, m, None)),
            review: review
                .as_ref()
                .map(|(v, m)| version_view(v, m, active.as_ref().map(|(_, am)| am))),
            previous,
            running_version: runtime.version.clone(),
            // 저장소를 쥔 채라 애드온 묶음(같은 저장소를 잠근다)을 거치지 않고 읽는다.
            money_daily_max: crate::addons::money_daily_max_in(&store, &row.id),
            state: state_key.into(),
            state_label: state_label.into(),
            state_detail,
            pid: runtime.pid,
            started_at: runtime.started_at,
            auth: runtime.auth.auth.clone(),
            auth_detail: runtime.auth.detail.clone(),
            auth_at: runtime.auth.at,
            last_ok: runtime.last_ok,
            last_exit: runtime.last_exit.clone(),
            hardening: runtime.hardening.as_ref().map(hardening_line),
            hardening_ok,
            log: runtime.log.iter().rev().take(100).rev().cloned().collect(),
            tools,
            settings,
            secrets,
        });
    }
    AddonsView {
        disabled_by_config: !state.config.addons.enabled,
        install_hint: "luciad addon install <디렉터리|zip> --config <설정 파일>".into(),
        items,
    }
}

fn hardening_line(h: &serde_json::Value) -> String {
    let yes = |v: &serde_json::Value| v == true;
    format!(
        "Landlock {}, seccomp {}, 새 권한 없음 {}, 자원 한도 {}{}",
        h["landlock"].as_str().unwrap_or("?"),
        if yes(&h["seccomp"]) {
            "걸림"
        } else {
            "안 걸림"
        },
        if yes(&h["no_new_privs"]) {
            "걸림"
        } else {
            "안 걸림"
        },
        if yes(&h["rlimits"]) {
            "걸림"
        } else {
            "안 걸림"
        },
        if yes(&h["x32"]) {
            ", x32 커널(실행 안 함)"
        } else {
            ""
        },
    )
}

/// `POST /addons/{id}/{verb}`.
pub async fn action(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path((aid, verb)): Path<(String, String)>,
    Form(f): Form<BTreeMap<String, String>>,
) -> Response {
    let csrf = f.get("csrf").cloned().unwrap_or_default();
    let session = match authorize(&state, &headers, &csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = run(&state, &aid, &verb, &f).await;
    if result.is_ok() {
        let _ = state.store().add_activity(
            "addon_admin",
            &format!("애드온 {aid}: {verb}(관리 페이지)"),
            None,
            Utc::now(),
        );
    }
    let (tone, text) = match result {
        Ok(t) => (Tone::Ok, t),
        Err(e) => (Tone::Bad, e),
    };
    flash(&state, &session, tone, text);
    Redirect::to(super::Page::Addons.path()).into_response()
}

async fn run(
    state: &AdminState,
    aid: &str,
    verb: &str,
    f: &BTreeMap<String, String>,
) -> Result<String, String> {
    let addons = state
        .addons
        .get()
        .cloned()
        .ok_or("이 데몬은 애드온을 다루지 않습니다.")?;
    let field = |k: &str| f.get(k).map(|v| v.trim().to_owned()).unwrap_or_default();
    match verb {
        "confirm" => {
            if state.config.addons.enabled {
                let version = field("version");
                addons
                    .confirm(aid, &version, field("accept") == "1")
                    .await?;
                Ok(format!(
                    "{aid} {version} 설치를 확인했습니다.{}",
                    if field("accept") == "1" {
                        " 도구는 선언한 효과대로 확정했습니다."
                    } else {
                        " 도구 등급은 아래 표에서 하나씩 확정합니다."
                    }
                ))
            } else {
                Err("설정 파일이 애드온을 껐습니다([addons] enabled = false).".into())
            }
        }
        "reject" => {
            let version = field("version");
            addons.reject(aid, &version)?;
            Ok(format!("{aid} {version}: 설치를 받지 않았습니다."))
        }
        "enable" => {
            if !state.config.addons.enabled {
                return Err("설정 파일이 애드온을 껐습니다([addons] enabled = false).".into());
            }
            addons.set_enabled(aid, true).await?;
            Ok(format!("{aid}: 켰습니다."))
        }
        "disable" => {
            addons.set_enabled(aid, false).await?;
            Ok(format!("{aid}: 껐습니다."))
        }
        "restart" => {
            addons.restart(aid).await;
            Ok(format!("{aid}: 다시 띄웁니다."))
        }
        "rollback" => {
            addons.rollback(aid).await?;
            Ok(format!("{aid}: 앞 판으로 되돌렸습니다."))
        }
        "remove" => {
            if field("confirm") != aid {
                return Err(format!("지우려면 확인 칸에 {aid}을(를) 적습니다."));
            }
            let wipe = field("wipe") == "on" || field("wipe") == "1";
            addons.remove(aid, wipe).await?;
            Ok(format!(
                "{aid}: 지웠습니다.{}",
                if wipe {
                    " 데이터와 비밀도 지웠습니다."
                } else {
                    ""
                }
            ))
        }
        "settings" => {
            let values: BTreeMap<String, String> = f
                .iter()
                .filter_map(|(k, v)| k.strip_prefix("s_").map(|k| (k.to_owned(), v.clone())))
                .collect();
            addons.save_settings(aid, &values).await?;
            Ok(format!("{aid}: 설정을 저장했습니다."))
        }
        "secret" => {
            let name = field("name");
            // 비밀 값은 다듬지 않는다(앞뒤 공백도 값일 수 있다). 빈 값은 지우기다.
            let value = f.get("value").cloned().unwrap_or_default();
            let clear = field("clear") == "1";
            if value.is_empty() && !clear {
                return Err("값이 비었습니다. 지우려면 [지우기]를 누릅니다.".into());
            }
            addons
                .set_secret(aid, &name, if clear { "" } else { &value })
                .await?;
            Ok(if clear {
                format!("{aid}: 비밀 {name}을(를) 지웠습니다.")
            } else {
                format!("{aid}: 비밀 {name}을(를) 저장했습니다(다시 보이지 않습니다).")
            })
        }
        "tool" => {
            let tool = field("tool");
            let grade = field("grade");
            let unattended = field("unattended") == "on" || field("unattended") == "1";
            let autonomous = field("autonomous") == "on" || field("autonomous") == "1";
            addons.set_tool(aid, &tool, &grade, unattended, autonomous)?;
            Ok(format!(
                "{tool}: {}{}",
                Grade::parse(&grade).label(),
                if autonomous {
                    " · 자율(카드 없이, 애드온의 한도 안에서)"
                } else {
                    ""
                }
            ))
        }
        "limit" => {
            let n: usize = field("money_daily_max")
                .parse()
                .map_err(|_| "하루 상한은 수다".to_owned())?;
            addons.set_money_daily_max(aid, n)?;
            Ok(format!("{aid}: 돈 동작 하루 상한 {n}번"))
        }
        _ => Err("모르는 조작입니다.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_list_hosts_tools_and_secrets() {
        let a = crate::addons::manifest::parse(
            "id = \"tt\"\nname = \"t\"\nversion = \"1\"\nabout = \"t\"\nentry = \"m.py\"\nhosts = [\"a.example\"]\n\n[[tool]]\nname = \"tt.q\"\ndescription = \"q\"\neffect = \"read\"\n",
        )
        .unwrap();
        let b = crate::addons::manifest::parse(
            "id = \"tt\"\nname = \"t\"\nversion = \"2\"\nabout = \"t\"\nentry = \"m.py\"\nhosts = [\"b.example\"]\n\n[[secret]]\nname = \"k\"\nlabel = \"키\"\n\n[[tool]]\nname = \"tt.q\"\ndescription = \"q\"\neffect = \"money\"\n\n[[tool]]\nname = \"tt.r\"\ndescription = \"r\"\neffect = \"read\"\n",
        )
        .unwrap();
        let c = changes(&a, &b);
        assert!(
            c.contains(&"바깥 호스트 추가: b.example".to_owned()),
            "{c:?}"
        );
        assert!(c.contains(&"바깥 호스트 뺌: a.example".to_owned()));
        assert!(c.iter().any(|l| l.starts_with("도구 효과 바뀜: tt.q")));
        assert!(c.iter().any(|l| l.starts_with("도구 추가: tt.r")));
        assert!(c.contains(&"비밀 칸 추가: 키".to_owned()));
        assert_eq!(
            grade_options(Effect::Money),
            vec![
                ("money".to_owned(), Grade::Money.label().to_owned()),
                ("off".to_owned(), Grade::Off.label().to_owned())
            ]
        );
    }
}
