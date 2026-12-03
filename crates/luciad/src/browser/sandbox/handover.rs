//! 화면 넘겨받기의 브라우저 쪽(결정 0080 C4, PoC PR6): 끌기·오른쪽 누르기·길게 누르기, 초점 칸 확인과 저장된 값
//! 넣기, 원래 탭의 좌표·초점을 레시피의 오래 가는 이름으로. 브라우저 점검(`devcheck/handover.rs`)만 쓰는 원시 CDP
//! 재기(화면 밀어 주기, 가상 인증기)도 여기에 둔다. 넣은 값은 어디에도 남기지 않는다(오류 글에도).

use std::time::{SystemTime, UNIX_EPOCH};

use super::super::handover::{HOLD_MAX_MS, HOLD_MIN_MS};
use super::super::recipe::{Ctx, FrameSel, Target};
use super::super::{HandFocus, Point, Pointer};
use super::*;

/// 끌기 걸음 수의 범위. 거리 20px마다 한 걸음에 0~4걸음을 더한다.
const DRAG_STEPS_MIN: usize = 8;
const DRAG_STEPS_MAX: usize = 40;
/// 끌기 걸음 사이 간격(밀리초).
const DRAG_GAP_MS: (u64, u64) = (10, 30);
/// 누른 뒤 움직이기 전, 다 옮긴 뒤 떼기 전에 쉬는 시간(밀리초).
const DRAG_REST_MS: (u64, u64) = (60, 140);
/// 걸음이 옆으로 흔들리는 폭(CSS 픽셀). 끝점은 흔들지 않는다.
const DRAG_WOBBLE: f64 = 1.5;
/// 초점을 찾으며 볼 프레임 수(화면 읽기와 같다).
const FOCUS_FRAMES: usize = FRAMES_SCAN * 8;
/// 글을 넣을 수 있는 input 종류.
const TEXT_TYPES: &str = "['text', 'password', 'email', 'tel', 'number', 'search', 'url']";

/// 끌기 한 걸음: 화면 좌표(CSS 픽셀)와 이 걸음 뒤 쉬는 시간.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DragStep {
    pub x: f64,
    pub y: f64,
    pub pause: Duration,
}

/// 작은 의사 난수(xorshift). 사람 손처럼 흩뜨리는 데만 쓴다(보안과 무관).
struct Jitter(u64);

impl Jitter {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// [lo, hi] 안의 정수.
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }

    /// [-1, 1) 안의 실수.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    fn pause(&mut self, (lo, hi): (u64, u64)) -> Duration {
        Duration::from_millis(self.range(lo, hi))
    }
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

/// 끌기의 걸음들(시작점 다음부터 끝점까지). 걸음 수와 간격을 조금씩 다르게 하고, 천천히 떠나 빨라졌다 다시
/// 느려지며, 가운데쯤에서 옆으로 살짝 흔들린다. 마지막 걸음은 정확히 끝점이다.
pub(super) fn drag_path(from: (u32, u32), to: (u32, u32), seed: u64) -> Vec<DragStep> {
    let mut j = Jitter::new(seed);
    let (fx, fy) = (f64::from(from.0), f64::from(from.1));
    let (dx, dy) = (f64::from(to.0) - fx, f64::from(to.1) - fy);
    let dist = dx.hypot(dy);
    let base = ((dist / 20.0).round() as usize).clamp(DRAG_STEPS_MIN, DRAG_STEPS_MAX - 4);
    let n = base + j.range(0, 4) as usize;
    // 끄는 방향에 수직인 단위 벡터.
    let (nx, ny) = if dist > 0.0 {
        (-dy / dist, dx / dist)
    } else {
        (0.0, 0.0)
    };
    (1..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let e = t * t * (3.0 - 2.0 * t);
            let w = if i == n {
                0.0
            } else {
                j.unit() * DRAG_WOBBLE * (std::f64::consts::PI * t).sin()
            };
            DragStep {
                x: (fx + dx * e + nx * w).max(0.0),
                y: (fy + dy * e + ny * w).max(0.0),
                pause: j.pause(DRAG_GAP_MS),
            }
        })
        .collect()
}

/// 저장된 값을 넣어도 되는 칸인가: 초점 문서의 호스트가 `host`이고 글을 넣을 수 있는 칸이며, 비밀번호면
/// 비밀번호 칸이어야 한다. 값은 받지 않는다(오류 글에 들어갈 일이 없게).
pub(super) fn check_fill(focus: &HandFocus, host: &str, password: bool) -> Result<(), String> {
    let at = Url::parse(&focus.url).ok().and_then(|u| {
        u.host_str()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
    });
    let want = host.trim_end_matches('.').to_ascii_lowercase();
    if at.as_deref() != Some(want.as_str()) {
        return Err(format!(
            "초점이 있는 칸이 {host}의 문서에 있지 않다({})",
            at.as_deref().unwrap_or("주소 없음")
        ));
    }
    if !focus.editable {
        return Err("초점이 글을 넣을 수 있는 칸에 있지 않다(칸을 먼저 누른다)".into());
    }
    if password && !focus.password {
        return Err(
            "초점이 비밀번호 칸(type=password)이 아니다. 비밀번호는 비밀번호 칸에만 넣는다".into(),
        );
    }
    Ok(())
}

/// 이 문서의 초점(그림자 DOM 안까지): 글을 넣을 수 있는지, 비밀번호 칸인지. 격리된 실행 공간에서 돌므로 페이지가
/// 바꿔 둔 접근자에 속지 않는다.
fn hand_focus_js() -> String {
    format!(
        r#"(() => {{
let a = document.activeElement;
while (a && a.shadowRoot && a.shadowRoot.activeElement) a = a.shadowRoot.activeElement;
const has = document.hasFocus(), url = location.href;
if (a === document.body && (document.designMode === 'on' || a.isContentEditable))
  return JSON.stringify({{ state: 'el', has, url, editable: true, password: false }});
if (!a || a === document.body || a === document.documentElement) return JSON.stringify({{ state: 'none', has, url }});
const tag = String(a.tagName).toUpperCase();
if (tag === 'IFRAME' || tag === 'FRAME') return JSON.stringify({{ state: 'frame', has, url }});
let editable = false, password = false;
if (tag === 'INPUT') {{
  const t = String(a.type || 'text').toLowerCase();
  password = t === 'password';
  editable = !a.disabled && !a.readOnly && {TEXT_TYPES}.includes(t);
}} else if (tag === 'TEXTAREA') editable = !a.disabled && !a.readOnly;
else editable = !!a.isContentEditable;
return JSON.stringify({{ state: 'el', has, url, editable, password }});
}})()"#
    )
}

#[derive(Clone, Deserialize)]
struct FocusAt {
    state: String,
    has: bool,
    url: String,
    #[serde(default)]
    editable: bool,
    #[serde(default)]
    password: bool,
}

/// 마우스 이벤트 하나.
async fn mouse(live: &Live, session: &str, p: Value) -> Result<(), BrowserError> {
    live.call_in(session, "Input.dispatchMouseEvent", p)
        .await
        .map(|_| ())
        .map_err(BrowserError::Failed)
}

/// 왼쪽 단추를 뗀다(끌기 도중 실패해도 눌린 채 남지 않게).
async fn release(live: &Live, session: &str, (x, y): (f64, f64)) -> Result<(), BrowserError> {
    mouse(
        live,
        session,
        json!({"type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1}),
    )
    .await
}

/// 끌기: 시작점에서 누르고 여러 걸음으로 옮겨 끝점에서 뗀다(pointer 이벤트가 사람 손처럼 이어진다).
pub(super) async fn drag(
    live: &Live,
    session: &str,
    from: (u32, u32),
    to: (u32, u32),
) -> Result<(), BrowserError> {
    let mut j = Jitter::new(seed());
    let start = (f64::from(from.0), f64::from(from.1));
    mouse(
        live,
        session,
        json!({"type": "mouseMoved", "x": start.0, "y": start.1}),
    )
    .await?;
    mouse(
        live,
        session,
        json!({"type": "mousePressed", "x": start.0, "y": start.1, "button": "left", "buttons": 1, "clickCount": 1}),
    )
    .await?;
    tokio::time::sleep(j.pause(DRAG_REST_MS)).await;
    let mut at = start;
    for step in drag_path(from, to, j.next()) {
        let moved = mouse(
            live,
            session,
            json!({"type": "mouseMoved", "x": step.x, "y": step.y, "button": "left", "buttons": 1}),
        )
        .await;
        if let Err(e) = moved {
            let _ = release(live, session, at).await;
            return Err(e);
        }
        at = (step.x, step.y);
        tokio::time::sleep(step.pause).await;
    }
    tokio::time::sleep(j.pause(DRAG_REST_MS)).await;
    release(live, session, (f64::from(to.0), f64::from(to.1))).await
}

/// 오른쪽 누르기(페이지의 contextmenu가 뜬다).
pub(super) async fn right_click(
    live: &Live,
    session: &str,
    (x, y): (u32, u32),
) -> Result<(), BrowserError> {
    mouse(live, session, json!({"type": "mouseMoved", "x": x, "y": y})).await?;
    mouse(
        live,
        session,
        json!({"type": "mousePressed", "x": x, "y": y, "button": "right", "buttons": 2, "clickCount": 1}),
    )
    .await?;
    tokio::time::sleep(Jitter::new(seed()).pause((40, 90))).await;
    mouse(
        live,
        session,
        json!({"type": "mouseReleased", "x": x, "y": y, "button": "right", "buttons": 0, "clickCount": 1}),
    )
    .await
}

/// 길게 누르기: 누르고 `ms`(300~3000) 기다렸다 뗀다.
pub(super) async fn hold(
    live: &Live,
    session: &str,
    (x, y): (u32, u32),
    ms: u32,
) -> Result<(), BrowserError> {
    let ms = ms.clamp(HOLD_MIN_MS, HOLD_MAX_MS);
    mouse(live, session, json!({"type": "mouseMoved", "x": x, "y": y})).await?;
    mouse(
        live,
        session,
        json!({"type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1}),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(u64::from(ms))).await;
    release(live, session, (f64::from(x), f64::from(y))).await
}

impl Live {
    /// 그 탭에서 초점이 있는 칸과 그 문서(세션, 프레임). 원래 탭이면 다른 사이트 iframe(별도 프로세스)까지, 넘겨받기에서
    /// 열린 새 창이면 그 창과 같은 프로세스의 프레임까지 본다. 초점이 없으면 탭 주소에 넣을 수 없는 칸으로 답한다.
    async fn hand_focus(
        &self,
        tab: &str,
        session: &str,
    ) -> Result<(HandFocus, Option<(String, String)>), String> {
        let frames = if tab == self.target {
            self.all_frames().await
        } else {
            fn walk(node: &Value, session: &str, out: &mut Vec<(String, String)>) {
                if let Some(id) = node["frame"]["id"].as_str() {
                    out.push((session.to_owned(), id.to_owned()));
                }
                for c in node["childFrames"].as_array().into_iter().flatten() {
                    walk(c, session, out);
                }
            }
            let tree = self
                .call_in(session, "Page.getFrameTree", json!({}))
                .await?;
            let mut out = Vec::new();
            walk(&tree["frameTree"], session, &mut out);
            out
        };
        let js = hand_focus_js();
        let mut top: Option<FocusAt> = None;
        let mut found: Vec<(FocusAt, (String, String))> = Vec::new();
        for (s, f) in frames.into_iter().take(FOCUS_FRAMES) {
            let Ok(at) = self.eval_json_in::<FocusAt>(&s, &f, &js).await else {
                continue;
            };
            let is_top = s == session && f == tab;
            if at.state == "el" {
                found.push((at.clone(), (s, f)));
            }
            if is_top {
                top = Some(at);
            }
        }
        if found.len() > 1 {
            found.retain(|(at, _)| at.has);
        }
        let top_url = top.as_ref().map(|t| t.url.clone()).unwrap_or_default();
        match found.len() {
            1 => {
                let (at, place) = found.remove(0);
                Ok((
                    HandFocus {
                        url: at.url,
                        editable: at.editable,
                        password: at.password,
                    },
                    Some(place),
                ))
            }
            0 if top.as_ref().is_some_and(|t| t.state == "frame") => {
                Err("초점이 읽지 못하는 프레임 안에 있다".into())
            }
            0 => Ok((
                HandFocus {
                    url: top_url,
                    editable: false,
                    password: false,
                },
                None,
            )),
            _ => Err("초점이 있는 칸을 하나로 정하지 못했다".into()),
        }
    }
}

impl SbxBrowser {
    /// 넘겨받은 상태의 브라우저와 그 탭의 세션.
    async fn hand_live<'a>(
        &self,
        slot: &'a Option<Live>,
        tab: &str,
    ) -> Result<(&'a Live, String), BrowserError> {
        let live = Self::current(slot)?;
        if !live.handover.load(Ordering::SeqCst) {
            return Err(BrowserError::Failed("넘겨받은 상태가 아니다".into()));
        }
        let session = self.tab_session(live, tab).await?;
        Ok((live, session))
    }

    pub(super) async fn do_handover_focus(&self, tab: &str) -> Result<HandFocus, BrowserError> {
        let slot = self.live.lock().await;
        self.touch();
        let (live, session) = self.hand_live(&slot, tab).await?;
        live.hand_focus(tab, &session)
            .await
            .map(|(f, _)| f)
            .map_err(BrowserError::Failed)
    }

    /// 저장된 값을 초점 칸에 넣는다. 넣기 직전에 칸을 다시 본다. 값은 오류 글·기록에 넣지 않는다.
    pub(super) async fn do_handover_fill(
        &self,
        tab: &str,
        host: &str,
        text: &str,
        password: bool,
    ) -> Result<(), BrowserError> {
        let slot = self.live.lock().await;
        self.touch();
        let (live, session) = self.hand_live(&slot, tab).await?;
        let (focus, _) = live
            .hand_focus(tab, &session)
            .await
            .map_err(BrowserError::Failed)?;
        check_fill(&focus, host, password).map_err(BrowserError::Failed)?;
        // 원래 탭은 페이지 세션에 보낸다(브라우저가 초점이 있는 프레임으로 넘긴다).
        let input = if tab == live.target {
            live.session.clone()
        } else {
            session
        };
        let put = live.insert_in(&input, text).await;
        live.forget_world();
        put.map_err(|_| BrowserError::Failed("값을 넣지 못했다".into()))
    }

    /// 넘겨받기 녹화: 원래 탭의 좌표를 레시피 이름으로(레시피 녹화와 같은 길).
    pub(super) async fn do_handover_target(
        &self,
        tab: &str,
        at: Point,
    ) -> Result<(Target, Option<FrameSel>), BrowserError> {
        {
            let slot = self.live.lock().await;
            let (live, _) = self.hand_live(&slot, tab).await?;
            if tab != live.target {
                return Err(BrowserError::Failed(
                    "넘겨받기에서 열린 새 창의 누르기는 순서로 남기지 못한다".into(),
                ));
            }
        }
        self.do_recipe_target(&Ctx::default(), &Pointer::At(at))
            .await
    }

    /// 넘겨받기 녹화: 원래 탭에서 초점이 있는 요소의 레시피 이름.
    pub(super) async fn do_handover_focus_target(
        &self,
        tab: &str,
    ) -> Result<(Target, Option<FrameSel>), BrowserError> {
        let slot = self.live.lock().await;
        self.touch();
        let (live, session) = self.hand_live(&slot, tab).await?;
        if tab != live.target {
            return Err(BrowserError::Failed(
                "넘겨받기에서 열린 새 창의 칸은 순서로 남기지 못한다".into(),
            ));
        }
        let (_, place) = live
            .hand_focus(tab, &session)
            .await
            .map_err(BrowserError::Failed)?;
        let (s, f) = place.ok_or_else(|| BrowserError::Failed("초점이 있는 칸이 없다".into()))?;
        live.focus_name(&s, &f).await
    }
}

// ----- 브라우저 점검 전용(PoC PR6): 재기만 한다 -----

/// 화면 밀어 주기(`Page.startScreencast`)를 잰 값.
#[derive(Debug, Clone, Default)]
pub struct CastProbe {
    /// 시작에서 첫 프레임까지(밀리초).
    pub first_ms: Option<u64>,
    /// 가만히 있는 동안 온 프레임 수와 그 시간(초).
    pub idle_frames: usize,
    pub idle_secs: u64,
    /// 누르기를 보낸 때부터 다음 프레임까지(밀리초).
    pub after_input_ms: Option<u64>,
    /// 받은 프레임 크기의 평균(바이트).
    pub frame_bytes: usize,
}

/// 가상 인증기(`WebAuthn` 도메인)로 패스키 만들기·쓰기를 해 본 결과.
#[derive(Debug, Clone)]
pub struct PasskeyProbe {
    /// `WebAuthn.enable` + `addVirtualAuthenticator`의 결과(오류면 그 글).
    pub authenticator: Result<(), String>,
    /// 페이지 스크립트가 돌려준 JSON(안전한 출처인지, create·get 결과).
    pub page: String,
    /// 인증기에 남은 자격 증명 수.
    pub credentials: Option<usize>,
}

/// 그 세션의 다음 화면 프레임(받으면 바로 응답한다). 크기(바이트).
async fn next_cast_frame(
    rx: &mut broadcast::Receiver<Event>,
    live: &Live,
    session: &str,
    wait: Duration,
) -> Option<usize> {
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Ok(ev))
                if ev.method == "Page.screencastFrame"
                    && ev.session.as_deref() == Some(session) =>
            {
                let _ = live
                    .call_in(
                        session,
                        "Page.screencastFrameAck",
                        json!({"sessionId": ev.params["sessionId"]}),
                    )
                    .await;
                return Some(ev.params["data"].as_str().map_or(0, |d| d.len() * 3 / 4));
            }
            Ok(Ok(_)) | Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(broadcast::error::RecvError::Closed)) | Err(_) => return None,
        }
    }
}

/// 루프백(시험 서버)만 연다.
fn loopback(url: &str) -> Result<(), BrowserError> {
    let host = Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned));
    match host.as_deref() {
        Some("127.0.0.1" | "localhost") => Ok(()),
        _ => Err(BrowserError::NotAllowed(format!(
            "점검은 루프백만 연다: {url}"
        ))),
    }
}

impl SbxBrowser {
    /// 점검 전용: 탭의 최상위 문서(격리된 실행 공간)에서 JSON 문자열을 돌려주는 식을 평가한다.
    pub async fn probe_eval<T: for<'de> Deserialize<'de>>(
        &self,
        tab: &str,
        expression: &str,
    ) -> Result<T, BrowserError> {
        let slot = self.live.lock().await;
        let live = Self::current(&slot)?;
        let session = self.tab_session(live, tab).await?;
        live.eval_json_in(&session, tab, expression)
            .await
            .map_err(BrowserError::Failed)
    }

    /// 점검 전용(PR6): 탭의 화면 밀어 주기를 켜고 첫 프레임까지의 시간, 가만히 있을 때의 프레임 수, `poke`를
    /// 누른 뒤 다음 프레임까지의 시간을 잰 뒤 끈다.
    pub async fn probe_screencast(
        &self,
        tab: &str,
        poke: (u32, u32),
        idle: Duration,
    ) -> Result<CastProbe, BrowserError> {
        let slot = self.live.lock().await;
        self.touch();
        let live = Self::current(&slot)?;
        let session = self.tab_session(live, tab).await?;
        let mut rx = live.cdp.subscribe();
        let started = Instant::now();
        live.call_in(
            &session,
            "Page.startScreencast",
            json!({"format": "jpeg", "quality": 60, "everyNthFrame": 1}),
        )
        .await
        .map_err(BrowserError::Failed)?;
        let mut probe = CastProbe {
            idle_secs: idle.as_secs(),
            ..CastProbe::default()
        };
        let mut sizes = Vec::new();
        if let Some(n) = next_cast_frame(&mut rx, live, &session, Duration::from_secs(5)).await {
            probe.first_ms = Some(started.elapsed().as_millis() as u64);
            sizes.push(n);
        }
        // 첫 그리기가 가라앉기를 기다린다(그동안 온 프레임은 세지 않는다).
        let settle = Instant::now() + Duration::from_secs(1);
        while let Some(n) = next_cast_frame(
            &mut rx,
            live,
            &session,
            settle.saturating_duration_since(Instant::now()),
        )
        .await
        {
            sizes.push(n);
        }
        let quiet = Instant::now() + idle;
        while let Some(n) = next_cast_frame(
            &mut rx,
            live,
            &session,
            quiet.saturating_duration_since(Instant::now()),
        )
        .await
        {
            probe.idle_frames += 1;
            sizes.push(n);
        }
        let pressed = Instant::now();
        let (x, y) = poke;
        let mut clicked = mouse(
            live,
            &session,
            json!({"type": "mouseMoved", "x": x, "y": y}),
        )
        .await;
        for kind in ["mousePressed", "mouseReleased"] {
            if clicked.is_ok() {
                clicked = mouse(
                    live,
                    &session,
                    json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1}),
                )
                .await;
            }
        }
        if clicked.is_ok()
            && let Some(n) = next_cast_frame(&mut rx, live, &session, Duration::from_secs(5)).await
        {
            probe.after_input_ms = Some(pressed.elapsed().as_millis() as u64);
            sizes.push(n);
        }
        let _ = live
            .call_in(&session, "Page.stopScreencast", json!({}))
            .await;
        live.forget_world();
        clicked?;
        probe.frame_bytes = sizes.iter().sum::<usize>() / sizes.len().max(1);
        Ok(probe)
    }

    /// 점검 전용(PR6): 원래 탭을 루프백 주소로 옮기고, 가상 인증기(ctap2, 내장, resident key, 사용자 확인)를 붙인 뒤
    /// 페이지의 식(`navigator.credentials.create`/`get`을 해 보고 JSON 문자열을 돌려주는 promise)을 돌린다. 끝나면
    /// 인증기를 떼고 끈다. 패스키 기능이 아니라 되는지 재기만 한다.
    pub async fn probe_webauthn(
        &self,
        url: &str,
        script: &str,
    ) -> Result<PasskeyProbe, BrowserError> {
        loopback(url)?;
        let mut slot = self.live.lock().await;
        self.touch();
        let live = self.ensure(&mut slot).await?;
        let s = live.session.clone();
        let fail = BrowserError::Failed;
        live.call("Page.navigate", json!({"url": url}))
            .await
            .map_err(fail)?;
        // 문서가 바뀔 때까지(최대 5초).
        let loaded = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            live.forget_world();
            let ready: Result<String, String> = live
                .eval_json("JSON.stringify(document.readyState + ' ' + location.href)")
                .await;
            if ready.is_ok_and(|r| r.starts_with("complete ") && r.ends_with(url))
                || loaded.elapsed() > Duration::from_secs(5)
            {
                break;
            }
        }
        let mut probe = PasskeyProbe {
            authenticator: Ok(()),
            page: String::new(),
            credentials: None,
        };
        let added = async {
            live.call_in(&s, "WebAuthn.enable", json!({"enableUI": false}))
                .await?;
            let r = live
                .call_in(
                    &s,
                    "WebAuthn.addVirtualAuthenticator",
                    json!({"options": {"protocol": "ctap2", "transport": "internal",
                        "hasResidentKey": true, "hasUserVerification": true,
                        "isUserVerified": true, "automaticPresenceSimulation": true}}),
                )
                .await?;
            r["authenticatorId"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "인증기 ID가 없다".to_owned())
        }
        .await;
        let id = match added {
            Ok(id) => id,
            Err(e) => {
                probe.authenticator = Err(e);
                let _ = live.call_in(&s, "WebAuthn.disable", json!({})).await;
                return Ok(probe);
            }
        };
        let r = live
            .cdp
            .call(
                Some(&s),
                "Runtime.evaluate",
                json!({"expression": script, "awaitPromise": true, "returnByValue": true,
                       "userGesture": true}),
                Duration::from_secs(40),
            )
            .await;
        probe.page = match r {
            Ok(v) if v.get("exceptionDetails").is_none() => {
                v["result"]["value"].as_str().unwrap_or("").to_owned()
            }
            Ok(v) => format!("페이지 스크립트 오류: {}", v["exceptionDetails"]["text"]),
            Err(e) => e,
        };
        probe.credentials = live
            .call_in(
                &s,
                "WebAuthn.getCredentials",
                json!({"authenticatorId": id}),
            )
            .await
            .ok()
            .and_then(|v| v["credentials"].as_array().map(Vec::len));
        let _ = live
            .call_in(
                &s,
                "WebAuthn.removeVirtualAuthenticator",
                json!({"authenticatorId": id}),
            )
            .await;
        let _ = live.call_in(&s, "WebAuthn.disable", json!({})).await;
        live.forget_world();
        Ok(probe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_path_ends_exactly_and_varies() {
        let a = drag_path((60, 140), (330, 140), 7);
        let b = drag_path((60, 140), (330, 140), 99);
        for p in [&a, &b] {
            assert!(
                (DRAG_STEPS_MIN..=DRAG_STEPS_MAX).contains(&p.len()),
                "{}",
                p.len()
            );
            let last = p.last().unwrap();
            assert_eq!((last.x, last.y), (330.0, 140.0));
            // 한 방향으로만 나아가고(되돌아가지 않는다) 옆으로는 조금만 흔들린다.
            assert!(p.windows(2).all(|w| w[1].x >= w[0].x - 0.01));
            assert!(p.iter().all(|s| (s.y - 140.0).abs() <= DRAG_WOBBLE + 0.01));
            assert!(p.iter().all(|s| {
                let ms = s.pause.as_millis() as u64;
                (DRAG_GAP_MS.0..=DRAG_GAP_MS.1).contains(&ms)
            }));
        }
        // 씨앗이 다르면 걸음이 다르다(사람 손처럼 고르지 않다).
        assert_ne!(a, b);
        let gaps: std::collections::HashSet<_> = a.iter().map(|s| s.pause).collect();
        assert!(gaps.len() > 1);
    }

    #[test]
    fn drag_path_handles_short_and_zero_drags() {
        let p = drag_path((10, 10), (10, 10), 3);
        assert!(p.len() >= DRAG_STEPS_MIN);
        assert!(p.iter().all(|s| (s.x, s.y) == (10.0, 10.0)));
        // 화면 가장자리에서 흔들려도 음수 좌표가 되지 않는다.
        let p = drag_path((0, 0), (0, 500), 5);
        assert!(p.iter().all(|s| s.x >= 0.0 && s.y >= 0.0));
        let long = drag_path((0, 0), (5000, 0), 11);
        assert!(long.len() <= DRAG_STEPS_MAX);
    }

    #[test]
    fn fill_needs_the_same_host_and_the_right_field() {
        let user = HandFocus {
            url: "https://Login.Example.com/form?x=1".into(),
            editable: true,
            password: false,
        };
        assert_eq!(check_fill(&user, "login.example.com", false), Ok(()));
        let other = check_fill(&user, "example.com", false).unwrap_err();
        assert!(other.contains("login.example.com"), "{other}");
        assert!(check_fill(&user, "login.example.com", true).is_err());
        let pw = HandFocus {
            password: true,
            ..user.clone()
        };
        assert_eq!(check_fill(&pw, "login.example.com", true), Ok(()));
        let button = HandFocus {
            editable: false,
            ..user.clone()
        };
        assert!(check_fill(&button, "login.example.com", false).is_err());
        let none = HandFocus::default();
        assert!(check_fill(&none, "login.example.com", false).is_err());
    }

    #[test]
    fn focus_script_and_loopback_guard() {
        let js = hand_focus_js();
        assert!(js.contains("'password'") && js.contains("readOnly"));
        assert!(loopback("http://127.0.0.1:8000/webauthn").is_ok());
        assert!(loopback("http://localhost:8002/webauthn").is_ok());
        assert!(loopback("https://example.com/").is_err());
    }
}
