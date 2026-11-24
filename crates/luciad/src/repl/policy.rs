//! Code mode를 켜는 규칙과 세션 표식(결정 0070, 명세 7.4·8.3·8.4).
//!
//! - **기본은 꺼짐.** 켜는 값은 사용자 수준에서만 받는다: 호스트의 설정 파일(`[code_mode] enabled`), 데몬의 환경 변수
//!   (`LUCIA_CODE_MODE`), 관리 화면(저장소 설정). VM 안이나 작업 공간에서 쓸 수 있는 것은 아무것도 보지 않는다
//!   (Lucia가 스스로 켜지 못하게).
//! - **끄기가 이긴다.** 어느 곳이든 "끔"이 있으면 꺼진다. 설정 파일의 `false`는 관리 화면이 켤 수 없는 차단이다.
//! - **처음 켤 때 한 번 확인**: 관리 화면에서 재개 제약과 검사 방식을 보이고 확인을 받아 저장한다. 확인 전에는 다른
//!   곳에서 켜도 쓰지 않는다(사용 불가 까닭으로 보인다).
//! - CI·데모 환경 표식(`CI`, `IS_DEMO`)이 있으면 켜지 않는다.
//! - **세션 표식**: Code mode로 시작한 상주 세션의 ID를 저장소에 적는다. 그 세션은 Code mode가 켜져 있을 때만 잇고,
//!   꺼져 있으면 닫고 새 세션을 연다. 일반 세션은 Code mode가 켜져도 일반 세션으로 잇는다.

use chrono::{DateTime, Utc};
use lucia_store::Store;

/// 관리 화면의 선택(`on`·`off`).
pub const ENABLED_KEY: &str = "code_mode.enabled";
/// 처음 켤 때 받은 확인의 시각.
pub const CONFIRMED_KEY: &str = "code_mode.confirmed_at";
/// Code mode로 시작한 상주 세션 ID.
pub const SESSION_KEY: &str = "code_mode.session";
/// 데몬의 환경 변수.
pub const ENV: &str = "LUCIA_CODE_MODE";

/// 지금 상태.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct Activation {
    /// 새 Code mode 세션을 열 수 있다.
    pub on: bool,
    /// 어느 곳이 켜 달라고 했다.
    pub requested: bool,
    /// 켜 달라고 했는데 쓸 수 없거나 꺼진 까닭(사용자에게 보인다).
    pub reason: Option<String>,
    /// 설정 파일이 껐다(관리 화면이 켤 수 없다).
    pub blocked: bool,
    /// 처음 켤 때의 확인을 받았다.
    pub confirmed: bool,
}

/// 켜고 끄는 값 하나를 읽는다.
pub fn parse_flag(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// 상태를 계산한다. `config`는 설정 파일, `env`는 환경 변수 값, `ci`는 CI·데모 표식, `runtime`은 실행기 자가 점검.
pub fn activation(
    store: &Store,
    config: Option<bool>,
    env: Option<&str>,
    ci: bool,
    runtime: Result<(), String>,
) -> Activation {
    let admin = store
        .setting(ENABLED_KEY)
        .ok()
        .flatten()
        .and_then(|v| parse_flag(&v));
    let env = env.and_then(parse_flag);
    let confirmed = store.setting(CONFIRMED_KEY).ok().flatten().is_some();
    let sources = [
        ("설정 파일([code_mode] enabled)", config),
        ("환경 변수 LUCIA_CODE_MODE", env),
        ("관리 화면", admin),
    ];
    let requested = sources.iter().any(|(_, v)| *v == Some(true));
    let blocked = config == Some(false);
    let mut a = Activation {
        on: false,
        requested,
        reason: None,
        blocked,
        confirmed,
    };
    if let Some((who, _)) = sources.iter().find(|(_, v)| *v == Some(false)) {
        if requested {
            a.reason = Some(format!("{who}이(가) 껐다(끄기가 이긴다)"));
        }
        return a;
    }
    if !requested {
        return a;
    }
    if ci {
        a.reason = Some("CI·데모 환경 표식(CI, IS_DEMO)이 있어 켜지 않았다".into());
        return a;
    }
    if !confirmed {
        a.reason = Some("처음 켤 때 관리 화면에서 한 번 확인해야 한다".into());
        return a;
    }
    if let Err(why) = runtime {
        a.reason = Some(format!("프로그램 실행기를 쓸 수 없다: {why}"));
        return a;
    }
    a.on = true;
    a
}

/// CI·데모 표식.
pub fn ci_marker() -> bool {
    std::env::var_os("CI").is_some() || std::env::var_os("IS_DEMO").is_some()
}

/// 이 상주 세션이 Code mode로 시작했는가.
pub fn is_code_session(store: &Store, session: &str) -> bool {
    store
        .setting(SESSION_KEY)
        .ok()
        .flatten()
        .is_some_and(|s| s == session)
}

/// 새 상주 세션을 Code mode 세션으로 적는다.
pub fn mark_code_session(store: &Store, session: &str, now: DateTime<Utc>) {
    let _ = store.set_setting(SESSION_KEY, session, now);
    let _ = store.add_activity(
        "code_mode_session",
        &format!("Code mode 세션 시작: {session}"),
        None,
        now,
    );
}

/// 새 세션을 열 때 사용자에게 한 번 보이는 안내(명세 8.4).
pub const START_NOTICE: &str =
    "🧩 Code Mode(실험)가 켜져 있어요 · 이 대화 세션은 Code Mode가 켜진 상태에서만 이어집니다.";

/// 꺼진 상태에서 Code mode 세션을 만났을 때의 안내.
pub const CLOSED_NOTICE: &str = "🧩 Code Mode가 꺼져 있어 Code Mode로 시작한 대화 세션을 이어 가지 않고 새 세션으로 시작합니다(지난 대화는 기억과 최근 대화로 이어집니다).";

/// 켜 달라고 했는데 쓸 수 없을 때 세션 첫머리에 보이는 안내(명세 8.3).
pub fn unavailable_notice(reason: &str) -> String {
    format!("🧩 Code Mode 사용 불가: {reason}. 보통 도구 방식으로 진행합니다.")
}
