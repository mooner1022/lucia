//! 브라우저 화면 넘겨받기를 앱에서(결정 0063). 로그인 도중 사이트가 사람 확인(캡차 등)을 띄우면 사용자가 그
//! 화면을 직접 보고 푼다(결정 0017). 관리 페이지에만 있던 길을 접속 API로도 연다.
//!
//! 토큰을 가진 사람이 **로그인된 브라우저를 보고 조작할 수 있게** 되므로 범위 `browser_handover`가 있는
//! 클라이언트만 쓴다(기본 꺼짐, 관리 페이지 "연결"에서 켠다). 넣은 글과 누른 자리는 기록하지 않는다.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::methods::{AppMethod, CallContext, CallError, CallFuture};
use super::{Gateway, scopes};
use crate::browser::{BoxFut, Frame, HandInput, Tab};

/// 넘겨받을 수 있는 브라우저(실제는 [`crate::browser::tools::BrowserTools`]).
pub trait Handover: Send + Sync {
    /// 넘겨받는 중이면 남은 시간(최대 시간이 지난 것은 먼저 끝낸다).
    fn left(&self) -> BoxFut<'_, Option<Duration>>;
    fn begin(&self) -> BoxFut<'_, Result<(), String>>;
    fn end<'a>(&'a self, why: &'a str) -> BoxFut<'a, Result<(), String>>;
    fn tabs(&self) -> BoxFut<'_, Result<Vec<Tab>, String>>;
    fn frame<'a>(&'a self, tab: &'a str) -> BoxFut<'a, Result<Frame, String>>;
    fn input<'a>(&'a self, tab: &'a str, input: &'a HandInput) -> BoxFut<'a, Result<(), String>>;
    /// [연장](결정 0080 C4): 지금부터 다시 15분. 남은 연장 횟수.
    fn extend(&self) -> BoxFut<'_, Result<u32, String>> {
        Box::pin(async {
            Err("이 브라우저는 넘겨받기를 늘리지 못한다".to_owned())
        })
    }
    /// 남은 연장 횟수.
    fn extends_left(&self) -> u32 {
        0
    }
    /// 그 탭에서 넣을 수 있는 저장된 값(결정 0080 C4).
    fn fill_options<'a>(
        &'a self,
        tab: &'a str,
    ) -> BoxFut<'a, Option<crate::browser::logins::handover::FillOptions>> {
        let _ = tab;
        Box::pin(async { None })
    }
}

impl Handover for crate::browser::tools::BrowserTools {
    fn left(&self) -> BoxFut<'_, Option<Duration>> {
        Box::pin(async move {
            self.expire_handover().await;
            self.handover_left()
        })
    }
    fn begin(&self) -> BoxFut<'_, Result<(), String>> {
        Box::pin(self.begin_handover())
    }
    fn end<'a>(&'a self, why: &'a str) -> BoxFut<'a, Result<(), String>> {
        Box::pin(self.end_handover(why))
    }
    fn tabs(&self) -> BoxFut<'_, Result<Vec<Tab>, String>> {
        Box::pin(self.handover_tabs())
    }
    fn frame<'a>(&'a self, tab: &'a str) -> BoxFut<'a, Result<Frame, String>> {
        Box::pin(self.handover_frame(tab))
    }
    fn input<'a>(&'a self, tab: &'a str, input: &'a HandInput) -> BoxFut<'a, Result<(), String>> {
        Box::pin(self.handover_input(tab, input))
    }
    fn extend(&self) -> BoxFut<'_, Result<u32, String>> {
        Box::pin(async move { self.extend_handover() })
    }
    fn extends_left(&self) -> u32 {
        self.handover_extends_left()
    }
    fn fill_options<'a>(
        &'a self,
        tab: &'a str,
    ) -> BoxFut<'a, Option<crate::browser::logins::handover::FillOptions>> {
        Box::pin(self.handover_fill_options(tab))
    }
}

pub(super) fn register(gw: &Gateway) {
    gw.register(Arc::new(State));
    gw.register(Arc::new(Start));
    gw.register(Arc::new(Input));
    gw.register(Arc::new(End));
    gw.register(Arc::new(Extend));
}

fn browser(gw: &Gateway) -> Result<&Arc<dyn Handover>, CallError> {
    gw.handover()
        .ok_or_else(|| CallError::new("unavailable", "브라우저가 꺼져 있다"))
}

/// 지금 상태: 넘겨받는 중인지, 남은 시간, 탭 목록(주소·제목은 가림 필터를 거친다). 결정 0080 C4: 남은 연장
/// 횟수, 보낼 수 있는 키, `tab`(없으면 첫 탭)에서 넣을 수 있는 저장된 값.
async fn state(h: &Arc<dyn Handover>, tab: Option<&str>) -> Value {
    use crate::browser::handover::{EXTEND_MAX, HOLD_MAX_MS, HOLD_MIN_MS, KEYS};
    let left = h.left().await;
    let tabs = match left {
        Some(_) => h.tabs().await.unwrap_or_default(),
        None => Vec::new(),
    };
    let fill_tab = tab
        .filter(|t| tabs.iter().any(|x| x.id == *t))
        .map(str::to_owned)
        .or_else(|| tabs.first().map(|t| t.id.clone()));
    let fill = match &fill_tab {
        Some(t) => h.fill_options(t).await.map(|f| {
            json!({
                "tab": t,
                "account": f.account,
                "account_name": f.account_name,
                "kinds": f.kinds.iter().map(|k| k.as_str()).collect::<Vec<_>>(),
            })
        }),
        None => None,
    };
    let mask = crate::mask::global();
    let mut out = json!({
        "active": left.is_some(),
        "left_seconds": left.map(|d| d.as_secs()),
        "max_seconds": crate::browser::tools::HANDOVER_MAX.as_secs(),
        "tabs": tabs.iter().map(|t| json!({
            "id": t.id,
            "url": mask.mask(&t.url),
            "title": mask.mask(&t.title),
        })).collect::<Vec<_>>(),
    });
    out["extends_left"] = json!(if left.is_some() { h.extends_left() } else { 0 });
    out["extend_max"] = json!(EXTEND_MAX);
    out["keys"] = json!(KEYS.iter().map(|(k, _)| *k).collect::<Vec<_>>());
    out["hold_ms"] = json!({ "min": HOLD_MIN_MS, "max": HOLD_MAX_MS });
    out["fill"] = fill.unwrap_or(Value::Null);
    out
}

/// `browser.handover.state`: 상태만 본다(시작하지 않는다).
struct State;

impl AppMethod for State {
    fn name(&self) -> &'static str {
        "browser.handover.state"
    }
    fn scope(&self) -> Option<&'static str> {
        Some(scopes::BROWSER_HANDOVER)
    }
    fn call<'a>(&'a self, ctx: CallContext<'a>, params: Value) -> CallFuture<'a> {
        Box::pin(async move { Ok(state(browser(ctx.gateway)?, params["tab"].as_str()).await) })
    }
}

/// `browser.handover.start`: 넘겨받는다. 이미 넘겨받는 중이면 그대로 둔다(시간을 다시 재지 않는다).
struct Start;

impl AppMethod for Start {
    fn name(&self) -> &'static str {
        "browser.handover.start"
    }
    fn scope(&self) -> Option<&'static str> {
        Some(scopes::BROWSER_HANDOVER)
    }
    fn call<'a>(&'a self, ctx: CallContext<'a>, _params: Value) -> CallFuture<'a> {
        Box::pin(async move {
            let h = browser(ctx.gateway)?;
            if h.left().await.is_none() {
                h.begin()
                    .await
                    .map_err(|e| CallError::owned("failed", &crate::mask::global().mask(&e)))?;
                tracing::info!(client = %ctx.client.id, "앱: 브라우저 화면 넘겨받기 시작");
            }
            Ok(state(h, None).await)
        })
    }
}

/// `browser.handover.input {tab, kind, x?, y?, from?, to?, ms?, text?, key?, dy?, fill?}`: 넘겨받은 화면에 입력을
/// 보낸다. 넣은 글과 누른 자리는 기록하지 않는다. 종류와 한도는 관리 화면과 같은 함수가 읽는다(결정 0080 C4).
struct Input;

impl AppMethod for Input {
    fn name(&self) -> &'static str {
        "browser.handover.input"
    }
    fn scope(&self) -> Option<&'static str> {
        Some(scopes::BROWSER_HANDOVER)
    }
    fn call<'a>(&'a self, ctx: CallContext<'a>, params: Value) -> CallFuture<'a> {
        Box::pin(async move {
            let h = browser(ctx.gateway)?;
            let bad = |why: &str| CallError::new("bad_params", why);
            let tab = params["tab"]
                .as_str()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| bad("tab이 없다"))?;
            let kind = params["kind"].as_str().unwrap_or("");
            // 끌기는 from·to를 한 번에 받는다. 다른 종류는 x·y.
            let (x, y, to_x, to_y) = if kind == "drag" {
                (
                    params["from"]["x"].as_u64(),
                    params["from"]["y"].as_u64(),
                    params["to"]["x"].as_u64(),
                    params["to"]["y"].as_u64(),
                )
            } else {
                (params["x"].as_u64(), params["y"].as_u64(), None, None)
            };
            let fields = crate::browser::handover::Fields {
                kind,
                x,
                y,
                to_x,
                to_y,
                text: params["text"].as_str(),
                key: params["key"].as_str(),
                dy: params["dy"].as_i64(),
                ms: params["ms"].as_u64(),
                fill: params["fill"].as_str(),
            };
            let input = crate::browser::handover::parse(&fields).map_err(|e| bad(&e))?;
            if h.left().await.is_none() {
                return Err(CallError::new("not_active", "넘겨받은 상태가 아니다"));
            }
            h.input(tab, &input)
                .await
                .map_err(|e| CallError::owned("failed", &crate::mask::global().mask(&e)))?;
            Ok(json!({"sent": true}))
        })
    }
}

/// `browser.handover.extend`(결정 0080 C4): 넘겨받기 시간을 지금부터 다시 15분으로(세 번까지). 상태를 돌려준다.
struct Extend;

impl AppMethod for Extend {
    fn name(&self) -> &'static str {
        "browser.handover.extend"
    }
    fn scope(&self) -> Option<&'static str> {
        Some(scopes::BROWSER_HANDOVER)
    }
    fn call<'a>(&'a self, ctx: CallContext<'a>, _params: Value) -> CallFuture<'a> {
        Box::pin(async move {
            let h = browser(ctx.gateway)?;
            if h.left().await.is_none() {
                return Err(CallError::new("not_active", "넘겨받은 상태가 아니다"));
            }
            h.extend()
                .await
                .map_err(|e| CallError::owned("failed", &crate::mask::global().mask(&e)))?;
            tracing::info!(client = %ctx.client.id, "앱: 브라우저 화면 넘겨받기 연장");
            Ok(state(h, None).await)
        })
    }
}

/// `browser.handover.end`: 넘겨받기를 끝낸다(Lucia가 다시 브라우저를 쓴다). 하는 중이 아니어도 성공이다.
struct End;

impl AppMethod for End {
    fn name(&self) -> &'static str {
        "browser.handover.end"
    }
    fn scope(&self) -> Option<&'static str> {
        Some(scopes::BROWSER_HANDOVER)
    }
    fn call<'a>(&'a self, ctx: CallContext<'a>, _params: Value) -> CallFuture<'a> {
        Box::pin(async move {
            let h = browser(ctx.gateway)?;
            let was = h.left().await.is_some();
            // 탭 정리에 실패해도 넘겨받기는 끝난 것이다(관리 페이지와 같다).
            let warning = h.end("사용자가 앱에서 끝냄").await.err();
            if was {
                tracing::info!(client = %ctx.client.id, "앱: 브라우저 화면 넘겨받기 끝");
            }
            Ok(json!({
                "active": false,
                "warning": warning.map(|e| crate::mask::global().mask(&e)),
            }))
        })
    }
}
