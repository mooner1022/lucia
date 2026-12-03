//! 로그인 레시피의 실행기(결정 0080 C2): 정해진 단계를 하나씩 한다. 일반 규칙(`do_login`)은 그대로 두고, 그 부품
//! (`Surface`, `eval_at`, `login_focus_at`, `type_text_in`, `value_len_at`, 칸 찾기, 새 창 따라가기)을 불러 쓴다.
//!
//! 단계마다 하는 검사: 지금 문서(최상위·프레임·로그인 창)의 주소가 영역 안이다. 비밀번호는 보이는
//! `input[type=password]`에만, 아이디는 글·이메일·전화 칸에만 넣고, 넣은 뒤 글자 수를 다시 본다. 비밀번호 폼이 보내는
//! 곳이 영역 안이다. 제출 뒤 닿은 곳이 영역 안이다. 페이지 글·주소에 비밀번호가 보이면 성공이 아니다. 요소는 이름이
//! 보이는 요소 하나로 정해질 때만 쓴다(짐작하지 않는다).

use std::sync::atomic::AtomicUsize;

use super::super::Pointer;
use super::super::recipe::{self, CheckError, Ctx, FrameSel, StepEnd, Target};
use super::*;

/// 재생 한 번의 전체 시간(입력 로그인과 같다).
const PLAY_TOTAL: Duration = Duration::from_secs(150);
/// 녹화의 단계 하나에 주는 시간.
const STEP_TOTAL: Duration = Duration::from_secs(60);
/// 프레임이 나타나기를 기다리는 시간.
const FRAME_WAIT: Duration = Duration::from_secs(10);
/// 로그인됨을 확인하며 기다리는 시간.
const LOGGED_WAIT: Duration = Duration::from_secs(10);
/// 처음에만 나오는 단추(`optional`)를 기다리는 시간(결정 0080 C4).
const OPTIONAL_WAIT: Duration = Duration::from_secs(recipe::OPTIONAL_WAIT_SECS);

fn mark_sel(mark: &str) -> String {
    format!("[{AUTO_ATTR}=\"{mark}\"]")
}

/// 길이 깨졌다(단계 번호는 부른 쪽이 채운다).
fn broken(why: impl Into<String>) -> Result<StepEnd, BrowserError> {
    Ok(StepEnd::End(LoginResult::RecipeFailed {
        step: 0,
        why: why.into(),
    }))
}

/// 요소의 오래 가는 이름을 만든다(`el`에 대해). 쓸 만한 id → tag[name] → 시험용 속성 → tag[type] → 조상 넷까지의
/// nth-of-type 길. 만든 선택자가 그 요소 하나만 고르는지 다시 본다.
const NAME_JS: &str = r#"
const cssQ = s => '"' + String(s).replace(/["\\]/g, '\\$&').replace(/\n/g, ' ') + '"';
const uniqOf = (sel, el) => { try { const all = deepAll(sel); return all.length === 1 && all[0] === el; } catch (e) { return false; } };
const nameOf = el => {
  const tag = tagOf(el), low = tag.toLowerCase();
  const cands = [];
  const id = attr(el, 'id');
  if (id && !/\d{6,}/.test(id) && /^[A-Za-z_][\w-]*$/.test(id)) cands.push('#' + id);
  const name = attr(el, 'name');
  if (name && !/\d{6,}/.test(name)) cands.push(low + '[name=' + cssQ(name) + ']');
  for (const a of ['data-testid', 'data-test', 'data-qa', 'data-cy', 'data-test-id']) { const v = attr(el, a); if (v) cands.push('[' + a + '=' + cssQ(v) + ']'); }
  const type = attr(el, 'type');
  if (type) cands.push(low + '[type=' + cssQ(type) + ']');
  let path = '';
  let x = el;
  for (let i = 0; i < 5 && x && x.nodeType === 1; i++) {
    const p = x.parentElement;
    let seg = tagOf(x).toLowerCase();
    if (p) { const same = [...D.kids.call(p)].filter(c => tagOf(c) === tagOf(x)); if (same.length > 1) seg += ':nth-of-type(' + (same.indexOf(x) + 1) + ')'; }
    path = path ? seg + ' > ' + path : seg;
    if (uniqOf(path, el)) { cands.push(path); break; }
    x = p;
  }
  const css = cands.find(c => c.length <= 200 && uniqOf(c, el));
  if (!css) return { ok: false, why: '이 요소에 오래 가는 이름을 붙이지 못했다', url: location.href };
  return { ok: true, css, tag, kind: kindOf(el), label: clip(labelOf(el), 80), url: location.href };
};
"#;

/// 화면 읽기의 참조로 짚은 요소의 이름.
fn name_by_ref_js(r: &str) -> String {
    format!(
        "(() => {{ {PRELUDE}\n{NAME_JS}\nconst el = byRef({}); if (!el) return JSON.stringify({{ ok: false, why: '그 요소가 없다(화면이 바뀌었다)' }}); return JSON.stringify(nameOf(el)); }})()",
        js_str(r)
    )
}

/// 좌표로 짚은 노드(`this`)에서 누를 수 있는 가장 가까운 조상의 이름.
fn name_fn() -> String {
    format!(
        r#"function() {{
{PRELUDE}
{NAME_JS}
const n = this && this.nodeType === 1 ? this : (this ? this.parentElement : null);
if (!n) return JSON.stringify({{ ok: false, why: '그 자리에 요소가 없다' }});
if (['IFRAME', 'FRAME'].includes(tagOf(n))) return JSON.stringify({{ ok: false, why: '프레임의 테두리다' }});
let act = n.closest(SEL);
const lab = n.closest('label');
if (lab && lab.control && (!act || act.contains(lab))) act = lab.control;
return JSON.stringify(nameOf(act || n));
}}"#
    )
}

#[derive(Deserialize)]
struct NameJs {
    ok: bool,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    css: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    url: String,
}

impl NameJs {
    fn target(self) -> Result<(Target, String), BrowserError> {
        if !self.ok {
            return Err(BrowserError::Failed(
                self.why
                    .unwrap_or_else(|| "요소의 이름을 만들지 못했다".into()),
            ));
        }
        Ok((
            Target {
                css: self.css,
                tag: self.tag,
                kind: self.kind,
                label: self.label,
            },
            self.url,
        ))
    }
}

/// 이름으로 요소를 찾아 `mark`를 붙인다: 선택자가 보이는 요소 하나에 맞고 태그가 같으면 그것, 아니면 같은 태그·종류에
/// 이름이 같은 보이는 요소가 하나뿐일 때 그것.
fn resolve_js(t: &Target, mark: &str) -> String {
    format!(
        r#"(() => {{
{PRELUDE}
const A = {a};
const M = {m};
for (const e of deepAll('[' + A + '="' + M + '"]')) P.remAttr.call(e, A);
const css = {css}, tag = {tag}, kind = {kind}, label = {label};
let els = [];
try {{ els = deepAll(css).filter(vis); }} catch (e) {{}}
let el = els.length === 1 && tagOf(els[0]) === tag ? els[0] : null;
if (!el && label) {{
  const same = deepAll(SEL + ', input').filter(e => vis(e) && tagOf(e) === tag && kindOf(e) === kind && clip(labelOf(e), 80) === label);
  if (same.length === 1) el = same[0];
  else if (same.length > 1) return JSON.stringify({{ ok: false, why: '이름이 같은 요소가 여럿이다' }});
}}
if (!el) return JSON.stringify({{ ok: false, why: els.length > 1 ? '맞는 요소가 여럿이다' : '요소가 보이지 않는다' }});
P.setAttr.call(el, A, M);
const f = el.form || null;
return JSON.stringify({{ ok: true, tag: tagOf(el), type: typeOf(el), disabled: !!el.disabled, action: f ? resolve(attr(f, 'action') || location.href) : '' }});
}})()"#,
        a = js_str(AUTO_ATTR),
        m = js_str(mark),
        css = js_str(&t.css),
        tag = js_str(&t.tag),
        kind = js_str(&t.kind),
        label = js_str(&t.label),
    )
}

/// 표시된 칸의 종류와 그 폼이 보내는 곳.
fn field_js(selector: &str) -> String {
    format!(
        r#"(() => {{
{PRELUDE}
const el = deepOne({sel});
if (!el) return JSON.stringify({{ ok: false, why: '칸이 없다' }});
const f = el.form || null;
return JSON.stringify({{ ok: vis(el) && !el.disabled && !el.readOnly, why: '칸이 보이지 않거나 막혀 있다', tag: tagOf(el), type: typeOf(el), disabled: !!el.disabled, action: f ? resolve(attr(f, 'action') || location.href) : '' }});
}})()"#,
        sel = js_str(selector)
    )
}

#[derive(Deserialize)]
struct FieldJs {
    ok: bool,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    tag: String,
    #[serde(default, rename = "type")]
    ty: String,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    action: String,
}

/// 고르기: 선택 상자는 그 선택지를, 체크·라디오는 켠다.
fn choose_js(selector: &str, option: Option<&str>) -> String {
    format!(
        r#"(() => {{
{PRELUDE}
const el = deepOne({sel});
if (!el) return JSON.stringify({{ ok: false, why: '요소가 없다' }});
const want = {want};
if (tagOf(el) === 'SELECT') {{
  if (want === null) return JSON.stringify({{ ok: false, why: '고를 선택지를 주지 않았다' }});
  const w = one(want).toLowerCase();
  const opts = [...el.options];
  const opt = opts.find(o => one(o.label).toLowerCase() === w) || opts.find(o => String(o.value).toLowerCase() === w);
  if (!opt) return JSON.stringify({{ ok: false, why: '그런 선택지가 없다' }});
  el.value = opt.value;
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  return JSON.stringify({{ ok: true }});
}}
if (tagOf(el) === 'INPUT' && ['checkbox', 'radio'].includes(typeOf(el))) {{ if (!el.checked) el.click(); return JSON.stringify({{ ok: !!el.checked, why: '켜지지 않았다' }}); }}
const role = (attr(el, 'role') || '').toLowerCase();
if (['checkbox', 'switch', 'radio'].includes(role)) {{ if (attr(el, 'aria-checked') !== 'true') el.click(); return JSON.stringify({{ ok: true }}); }}
return JSON.stringify({{ ok: false, why: '고를 수 있는 요소가 아니다' }});
}})()"#,
        sel = js_str(selector),
        want = option.map_or_else(|| "null".to_owned(), js_str),
    )
}

/// 아이디를 넣을 수 있는 칸.
fn texty(f: &FieldJs) -> bool {
    f.tag == "INPUT" && matches!(f.ty.as_str(), "text" | "email" | "tel")
}

impl Live {
    /// 프레임 하나(최상위 바로 아래, 주소가 그 이름에 맞고 영역 안이며 화면에 자리를 차지하는 것). 하나로 정해질 때만.
    async fn recipe_frame(&self, site: &SiteProfile, sel: &FrameSel) -> Option<Surface> {
        let fits = |url: Option<&str>| {
            url.and_then(|u| Url::parse(u).ok())
                .is_some_and(|u| sel.matches(&u) && site.allows(&u))
        };
        let mut candidates = Vec::new();
        if let Ok(tree) = self.call("Page.getFrameTree", json!({})).await {
            for c in tree["frameTree"]["childFrames"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(id) = c["frame"]["id"].as_str()
                    && fits(c["frame"]["url"].as_str())
                {
                    candidates.push(Surface {
                        session: self.session.clone(),
                        frame: id.to_owned(),
                        place: Place::Frame,
                    });
                }
            }
        }
        let children = self.children.lock().expect("children lock").clone();
        for c in children.iter().filter(|c| c.parent_session == self.session) {
            if let Ok(tree) = self
                .call_in(&c.session, "Page.getFrameTree", json!({}))
                .await
                && fits(tree["frameTree"]["frame"]["url"].as_str())
            {
                candidates.push(Surface {
                    session: c.session.clone(),
                    frame: c.frame.clone(),
                    place: Place::Frame,
                });
            }
        }
        let mut found = Vec::new();
        for at in candidates.into_iter().take(FRAMES_SCAN) {
            if self
                .owner_box(&self.session, &at.frame)
                .await
                .is_some_and(|(_, _, w, h)| w >= 1.0 && h >= 1.0)
            {
                found.push(at);
            }
        }
        if found.len() == 1 { found.pop() } else { None }
    }

    /// 자리(`ctx`)의 문서. 프레임은 나타나기를 잠깐 기다린다.
    async fn recipe_surface(&self, site: &SiteProfile, ctx: &Ctx) -> Result<Surface, String> {
        if ctx.popup {
            let popup = self.login_popup.lock().expect("login popup lock").clone();
            return match popup {
                Some((target, session)) => Ok(Surface {
                    session,
                    frame: target,
                    place: Place::Popup,
                }),
                None => Err("로그인 창이 닫혔다".into()),
            };
        }
        let Some(sel) = &ctx.frame else {
            return Ok(self.main_surface());
        };
        let started = Instant::now();
        loop {
            if let Some(at) = self.recipe_frame(site, sel).await {
                return Ok(at);
            }
            if started.elapsed() >= FRAME_WAIT {
                return Err(format!("프레임 {}{}이(가) 없다", sel.host, sel.path));
            }
            tokio::time::sleep(STEP_POLL).await;
        }
    }

    /// 그 문서의 지금 주소.
    async fn surface_url(&self, at: &Surface) -> Result<String, String> {
        if at.place == Place::Main {
            return self.nav_url().await;
        }
        self.eval_json_at::<String>(at, "JSON.stringify(location.href)", false)
            .await
    }

    /// 좌표의 노드(세션, 프레임, 노드). 다른 사이트 iframe이면 그 안으로 내려간다.
    fn recipe_locate(
        &self,
        session: String,
        v: (f64, f64),
        scroll: (f64, f64),
        depth: u8,
    ) -> BoxFut<'_, Result<(String, String, i64), String>> {
        Box::pin(async move {
            let r = self
                .call_in(
                    &session,
                    "DOM.getNodeForLocation",
                    json!({"x": (v.0 + scroll.0).round() as i64, "y": (v.1 + scroll.1).round() as i64,
                           "includeUserAgentShadowDOM": false, "ignorePointerEventsNone": false}),
                )
                .await?;
            let (Some(node), Some(frame)) = (r["backendNodeId"].as_i64(), r["frameId"].as_str())
            else {
                return Err("그 자리를 읽지 못했다".into());
            };
            let frame = frame.to_owned();
            // 다른 사이트 iframe 요소면 그 iframe 세션으로.
            let child = self
                .children
                .lock()
                .expect("children lock")
                .iter()
                .filter(|c| c.parent_session == session)
                .cloned()
                .collect::<Vec<_>>();
            for c in child {
                let owner = self
                    .call_in(&session, "DOM.getFrameOwner", json!({"frameId": c.frame}))
                    .await;
                if owner.ok().and_then(|o| o["backendNodeId"].as_i64()) != Some(node) {
                    continue;
                }
                if depth >= 2 {
                    return Err("iframe이 너무 깊이 겹쳐 있다".into());
                }
                let (x, y, w, h) = self
                    .owner_box(&session, &c.frame)
                    .await
                    .ok_or("iframe 위치를 읽지 못했다")?;
                let local = (v.0 - x, v.1 - y);
                if local.0 < 0.0 || local.1 < 0.0 || local.0 >= w || local.1 >= h {
                    return Err("iframe의 테두리다".into());
                }
                #[derive(Deserialize)]
                struct Inner(f64, f64, f64, f64);
                let s: Inner = self
                    .eval_json_in(
                        &c.session,
                        &c.frame,
                        "JSON.stringify([scrollX, scrollY, innerWidth, innerHeight])",
                    )
                    .await?;
                if (s.2 - w).abs() > 2.0 || (s.3 - h).abs() > 2.0 {
                    return Err("iframe이 늘이거나 줄여 그려져 좌표를 맞출 수 없다".into());
                }
                return self
                    .recipe_locate(c.session.clone(), local, (s.0, s.1), depth + 1)
                    .await;
            }
            Ok((session, frame, node))
        })
    }

    /// 그 프레임이 최상위 문서 바로 아래인가.
    async fn directly_under_top(&self, session: &str, frame: &str) -> bool {
        if session == self.session {
            return self
                .call("Page.getFrameTree", json!({}))
                .await
                .ok()
                .is_some_and(|tree| {
                    tree["frameTree"]["childFrames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|c| c["frame"]["id"].as_str() == Some(frame))
                });
        }
        self.children
            .lock()
            .expect("children lock")
            .iter()
            .any(|c| c.session == session && c.frame == frame && c.parent_session == self.session)
    }

    /// 넣은 값을 비운다(최상위 문서와 그 자리의 문서). 로그인 창이면 닫는다.
    async fn recipe_clear(&self, at: Option<&Surface>) {
        let sels = [mark_sel("user"), mark_sel("pw"), mark_sel("step")];
        let list: Vec<&str> = sels.iter().map(String::as_str).collect();
        let _ = self
            .eval_at(&self.main_surface(), &clear_js(&list), false)
            .await;
        if let Some(at) = at
            && at.place != Place::Main
        {
            let _ = self.eval_at(at, &clear_js(&list), false).await;
        }
        self.close_login_popup().await;
    }
}

impl SbxBrowser {
    /// 그 문서의 주소가 영역 안인가. 아니면 그 단계의 끝.
    async fn recipe_guard(
        &self,
        live: &Live,
        site: &SiteProfile,
        ctx: &Ctx,
        at: &Surface,
    ) -> Result<Option<LoginResult>, BrowserError> {
        let url = live.surface_url(at).await.map_err(BrowserError::Failed)?;
        let Ok(u) = Url::parse(&url) else {
            return Ok(Some(LoginResult::RecipeFailed {
                step: 0,
                why: "지금 주소를 읽지 못했다".into(),
            }));
        };
        if site.allows(&u) {
            return Ok(None);
        }
        let host = u.host_str().unwrap_or("?").to_owned();
        if at.place == Place::Main {
            let _ = live.navigate("about:blank").await;
        } else if at.place == Place::Popup {
            live.close_login_popup().await;
        }
        if !ctx.typed
            && let Some(host) = elsewhere(site, &u)
        {
            return Ok(Some(LoginResult::Elsewhere { host }));
        }
        Ok(Some(LoginResult::RecipeFailed {
            step: 0,
            why: if ctx.typed {
                format!("비밀번호를 넣은 뒤 영역 밖({host})으로 넘어갔다")
            } else {
                format!("영역 밖의 주소({host})라 멈췄다(비밀은 넣지 않았다)")
            },
        }))
    }

    /// 칸 하나에 넣는다: 다시 확인 → 넣기 → 글자 수 확인.
    async fn recipe_fill(
        &self,
        live: &Live,
        site: &SiteProfile,
        at: &Surface,
        selector: &str,
        text: &str,
        password: bool,
    ) -> Result<(), String> {
        live.login_focus_at(site, at, selector, password, true)
            .await?;
        live.type_text_in(live.input_session(at), text).await?;
        let len = live.value_len_at(at, selector).await?;
        if len != text.chars().count() {
            return Err("넣은 글자 수가 맞지 않는다".into());
        }
        Ok(())
    }

    /// 아이디·비밀번호·코드 칸을 정한다: 이름이 있으면 그 요소, 없으면 일반 규칙. 표시한 선택자.
    async fn recipe_field(
        &self,
        live: &Live,
        at: &Surface,
        target: Option<&Target>,
        mark: &str,
    ) -> Result<Result<String, String>, BrowserError> {
        let fail = BrowserError::Failed;
        if let Some(t) = target {
            let found: OkJs = live
                .eval_json_at(at, &resolve_js(t, mark), false)
                .await
                .map_err(fail)?;
            if !found.ok {
                return Ok(Err(format!(
                    "‘{}’ 칸: {}",
                    t.label,
                    found.why.unwrap_or_default()
                )));
            }
            return Ok(Ok(mark_sel(mark)));
        }
        let general: DetectJs = live
            .eval_json_at(at, &detect_login_js(), false)
            .await
            .map_err(fail)?;
        if general.ok {
            return Ok(Ok(mark_sel(mark)));
        }
        if at.place == Place::Main {
            let step = if mark == "user" {
                detect_username_step_js()
            } else {
                detect_password_step_js()
            };
            let found: DetectJs = live.eval_json(&step).await.map_err(fail)?;
            if found.ok {
                return Ok(Ok(mark_sel(mark)));
            }
        }
        Ok(Err(general
            .why
            .unwrap_or_else(|| "로그인 칸을 찾지 못했다".into())))
    }

    /// 누르기: 사용자 동작으로 누르고, 새 창(로그인 창)이 열리면 따라가고, 이동이 있으면 기다린다.
    async fn recipe_click(
        &self,
        live: &Live,
        site: &SiteProfile,
        ctx: &Ctx,
        at: &Surface,
        password: &str,
    ) -> Result<StepEnd, BrowserError> {
        let fail = BrowserError::Failed;
        let mut events = live.cdp.subscribe();
        live.kept_popups.lock().expect("kept lock").clear();
        let keep = KeepPopups::on(&live.keep_popups);
        let clicked = live
            .eval_at(at, &click_js(&mark_sel("step")), true)
            .await
            .map_err(fail)?;
        if clicked != Value::Bool(true) {
            drop(keep);
            return broken("누를 요소가 없다");
        }
        let frame = (at.place == Place::Frame).then_some(at.frame.as_str());
        if at.place == Place::Popup {
            // 로그인 창 안을 눌렀다: 그 창이 넘어가거나 닫히기를 기다린다.
            let _ = wait_for(&mut events, SUBMIT, |e| {
                (e.method == "Page.loadEventFired"
                    && e.session.as_deref() == Some(at.session.as_str()))
                    || (e.method == "Target.targetDestroyed"
                        && e.params["targetId"].as_str() == Some(at.frame.as_str()))
            })
            .await;
            tokio::time::sleep(Duration::from_millis(700)).await;
        } else {
            live.settle_in(&mut events, frame).await;
        }
        let mut next = ctx.clone();
        let popup = live.kept_popups.lock().expect("kept lock").first().cloned();
        drop(keep);
        if let Some(popup) = popup {
            live.close_kept(Some(&popup)).await;
            match live.popup_surface(site, &popup).await? {
                Opened::At(_) => {
                    next.popup = true;
                    next.frame = None;
                }
                Opened::Elsewhere(host) if !ctx.typed => {
                    return Ok(StepEnd::End(LoginResult::Elsewhere { host }));
                }
                Opened::Elsewhere(host) => {
                    return broken(format!("새 창이 영역 밖({host})이다"));
                }
                Opened::Nothing | Opened::Main => {}
            }
        } else {
            live.close_kept(None).await;
        }
        if ctx.popup {
            let alive = live
                .login_popup
                .lock()
                .expect("login popup lock")
                .clone()
                .map(|(target, _)| target);
            let gone = match alive {
                Some(target) => live
                    .cdp
                    .call(
                        None,
                        "Target.getTargetInfo",
                        json!({"targetId": target}),
                        CALL,
                    )
                    .await
                    .is_err(),
                None => true,
            };
            if gone {
                live.login_popup.lock().expect("login popup lock").take();
                live.forget_world();
                next.popup = false;
                live.settle(&mut events).await;
            }
        }
        live.forget_world();
        // 닿은 곳이 영역 안인가(최상위 문서).
        let main = live.main_surface();
        if let Some(end) = self.recipe_guard(live, site, &next, &main).await? {
            return Ok(StepEnd::End(end));
        }
        if ctx.typed {
            // 비밀번호 뒤: 인증 코드 칸이나 사람 확인 화면이 나왔으면 그 단계에 둔다.
            if let Ok(state) = live
                .eval_json::<StateJs>(&login_state_js("input[type=password]"))
                .await
                && !state.pw_any
            {
                if let Ok(code) = live.eval_json::<CodeJs>(&detect_code_js()).await
                    && code.ok
                {
                    return Ok(StepEnd::End(LoginResult::NeedsCode {
                        hint: scrub(&code.hint, password),
                    }));
                }
                if !state.challenge.is_empty() && !next.popup {
                    return Ok(StepEnd::End(LoginResult::NeedsHuman {
                        why: scrub(&state.challenge, password),
                    }));
                }
                if !state.approval.is_empty() && !next.popup {
                    return Ok(StepEnd::End(LoginResult::NeedsApproval {
                        why: scrub(&state.approval, password),
                        qr: state.qr,
                    }));
                }
            }
        }
        Ok(StepEnd::Next(next))
    }

    /// 로그인됨 확인: 잠깐 기다리며 본다.
    async fn recipe_logged_in(
        &self,
        live: &Live,
        site: &SiteProfile,
        ctx: &Ctx,
        check: (Option<&str>, Option<&Target>, Option<&str>),
        password: &str,
    ) -> Result<StepEnd, BrowserError> {
        let fail = BrowserError::Failed;
        let (cookie, target, url_has) = check;
        let started = Instant::now();
        loop {
            // 로그인 창이 아직 열려 있고 로그인 칸이 그대로면 거절이다.
            let popup = live.login_popup.lock().expect("login popup lock").clone();
            let mut popup_pw = false;
            if ctx.popup
                && let Some((target, session)) = &popup
                && let Ok(p) = live
                    .eval_json_in::<PopupJs>(session, target, &popup_state_js())
                    .await
            {
                if password.chars().count() >= 3
                    && (p.state.url.contains(password) || p.state.body.contains(password))
                {
                    live.recipe_clear(None).await;
                    return broken("로그인 창에 넣은 값이 드러나 그 창을 닫았다");
                }
                popup_pw = p.state.pw_any;
            }
            let mut state: StateJs = live
                .eval_json(&login_state_js("input[type=password]"))
                .await
                .map_err(fail)?;
            let mut at = live.main_surface();
            if let Some(sel) = &ctx.frame
                && let Some(frame) = live.recipe_frame(site, sel).await
                && let Ok(f) = live
                    .eval_json_at::<StateJs>(&frame, &login_state_js("input[type=password]"), false)
                    .await
            {
                state.pw_any |= f.pw_any;
                state.body.push('\n');
                state.body.push_str(&f.body);
                if !f.err.trim().is_empty() {
                    state.err = format!("{} {}", state.err, f.err);
                }
                at = frame;
            }
            let exposed = password.chars().count() >= 3
                && (state.url.contains(password) || state.body.contains(password));
            if exposed {
                live.recipe_clear(Some(&at)).await;
                let _ = live.navigate("about:blank").await;
                tracing::warn!(site = %site.id, "레시피 재생 뒤 페이지에 입력값이 보여 페이지를 닫았다");
                return broken("페이지에 넣은 값이 드러나 그 페이지를 닫았다");
            }
            let Ok(arrived) = Url::parse(&state.url) else {
                return broken("지금 주소를 읽지 못했다");
            };
            if !site.allows(&arrived) {
                let main = live.main_surface();
                if let Some(end) = self.recipe_guard(live, site, ctx, &main).await? {
                    return Ok(StepEnd::End(end));
                }
            }
            let pw_any = state.pw_any || popup_pw;
            if !pw_any {
                if let Ok(code) = live.eval_json::<CodeJs>(&detect_code_js()).await
                    && code.ok
                {
                    return Ok(StepEnd::End(LoginResult::NeedsCode {
                        hint: scrub(&code.hint, password),
                    }));
                }
                if !state.challenge.is_empty() {
                    return Ok(StepEnd::End(LoginResult::NeedsHuman {
                        why: scrub(&state.challenge, password),
                    }));
                }
                if !state.approval.is_empty() {
                    return Ok(StepEnd::End(LoginResult::NeedsApproval {
                        why: scrub(&state.approval, password),
                        qr: state.qr,
                    }));
                }
            }
            let ok = if let Some(c) = cookie {
                live.has_cookie(&state.url, c).await || live.has_cookie(&site.login.url, c).await
            } else if let Some(t) = target {
                live.eval_json_at::<OkJs>(&at, &resolve_js(t, "step"), false)
                    .await
                    .is_ok_and(|r| r.ok)
                    || (at.place != Place::Main
                        && live
                            .eval_json::<OkJs>(&resolve_js(t, "step"))
                            .await
                            .is_ok_and(|r| r.ok))
            } else if let Some(u) = url_has {
                state.url.contains(u)
            } else {
                !(pw_any || (site.is_builtin() && site.is_login_path(&arrived)))
            };
            if ok && !popup_pw {
                if popup.is_some() {
                    live.close_login_popup().await;
                }
                return Ok(StepEnd::End(LoginResult::LoggedIn));
            }
            if started.elapsed() >= LOGGED_WAIT {
                if pw_any {
                    live.recipe_clear(Some(&at)).await;
                    let dialog = live.dialogs.lock().expect("dialogs lock").join(" / ");
                    let reason = [dialog, state.err]
                        .into_iter()
                        .filter(|s| !s.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join(" / ");
                    return Ok(StepEnd::End(LoginResult::Rejected(if reason.is_empty() {
                        "로그인 칸이 그대로 있다(아이디나 비밀번호를 확인)".to_owned()
                    } else {
                        scrub(&reason, password)
                    })));
                }
                return broken("로그인됨을 확인하지 못했다");
            }
            tokio::time::sleep(STEP_POLL).await;
        }
    }

    /// 단계 하나를 한다(재생과 녹화가 같이 쓴다).
    async fn recipe_run_step(
        &self,
        live: &Live,
        site: &SiteProfile,
        ctx: &Ctx,
        step: &recipe::Step,
        username: &str,
        password: &str,
    ) -> Result<StepEnd, BrowserError> {
        use recipe::Step;
        let fail = BrowserError::Failed;
        if let Step::Open { url } = step {
            let u = Url::parse(url).map_err(|e| fail(format!("주소: {e}")))?;
            if !site.allows(&u) {
                return broken("열 주소가 이 계정의 사이트가 아니다");
            }
            self.egress
                .check_url(url)
                .map_err(BrowserError::NotAllowed)?;
            live.close_login_popup().await;
            live.navigate(url).await.map_err(fail)?;
            let next = Ctx {
                frame: None,
                popup: false,
                typed: ctx.typed,
            };
            let main = live.main_surface();
            if let Some(end) = self.recipe_guard(live, site, &next, &main).await? {
                return Ok(StepEnd::End(end));
            }
            if !ctx.typed {
                let at = live.nav_url().await.unwrap_or_default();
                let before = live.cookie_names(&at).await;
                *self.login_marks.lock().expect("login marks lock") = LoginMarks {
                    url: at,
                    before,
                    fresh: Vec::new(),
                };
            }
            return Ok(StepEnd::Next(next));
        }
        if let Step::Frame { frame } = step {
            let mut next = ctx.clone();
            next.frame = frame.clone();
            if frame.is_some() {
                if ctx.popup {
                    return broken("로그인 창 안의 프레임은 다루지 않는다");
                }
                if let Err(e) = live.recipe_surface(site, &next).await {
                    return broken(e);
                }
            }
            return Ok(StepEnd::Next(next));
        }
        if let Step::Approval { .. } = step {
            // 결정 0080 C4: 그 화면에 두고 데몬이 따로 기다린다(로그인됨 표지를 지켜본다).
            return Ok(StepEnd::End(LoginResult::NeedsApproval {
                why: "앱·QR 승인을 기다리는 단계".into(),
                qr: false,
            }));
        }
        // 로그인됨 확인은 프레임·로그인 창이 사라진 뒤에도 본다(로그인하면 그 문서가 바뀌거나 닫힌다).
        if let Step::LoggedIn {
            cookie,
            target,
            url_has,
        } = step
        {
            return self
                .recipe_logged_in(
                    live,
                    site,
                    ctx,
                    (cookie.as_deref(), target.as_ref(), url_has.as_deref()),
                    password,
                )
                .await;
        }
        let at = match live.recipe_surface(site, ctx).await {
            Ok(at) => at,
            Err(e) => return broken(e),
        };
        if let Some(end) = self.recipe_guard(live, site, ctx, &at).await? {
            return Ok(StepEnd::End(end));
        }
        match step {
            Step::Click { target, optional } => {
                let mut found: FieldJs = live
                    .eval_json_at(&at, &resolve_js(target, "step"), false)
                    .await
                    .map_err(fail)?;
                if !found.ok && *optional {
                    // 처음에만 나오는 화면(결정 0080 C4): 짧게 기다려 보이지 않으면 건너뛴다.
                    let started = Instant::now();
                    while !found.ok && started.elapsed() < OPTIONAL_WAIT {
                        tokio::time::sleep(STEP_POLL).await;
                        found = live
                            .eval_json_at(&at, &resolve_js(target, "step"), false)
                            .await
                            .map_err(fail)?;
                    }
                    if !found.ok {
                        return Ok(StepEnd::Next(ctx.clone()));
                    }
                }
                if !found.ok {
                    return broken(format!(
                        "‘{}’: {}",
                        target.label,
                        found.why.unwrap_or_default()
                    ));
                }
                if found.disabled {
                    return broken(format!("‘{}’이(가) 막혀 있다", target.label));
                }
                self.recipe_click(live, site, ctx, &at, password).await
            }
            Step::Choose { target, option } => {
                let found: OkJs = live
                    .eval_json_at(&at, &resolve_js(target, "step"), false)
                    .await
                    .map_err(fail)?;
                if !found.ok {
                    return broken(format!(
                        "‘{}’: {}",
                        target.label,
                        found.why.unwrap_or_default()
                    ));
                }
                let chose: OkJs = live
                    .eval_json_at(&at, &choose_js(&mark_sel("step"), option.as_deref()), true)
                    .await
                    .map_err(fail)?;
                if !chose.ok {
                    return broken(format!(
                        "‘{}’: {}",
                        target.label,
                        chose.why.unwrap_or_default()
                    ));
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                Ok(StepEnd::Next(ctx.clone()))
            }
            Step::Username { target } | Step::Password { target } => {
                let is_pw = matches!(step, Step::Password { .. });
                let mark = if is_pw { "pw" } else { "user" };
                let sel = match self.recipe_field(live, &at, target.as_ref(), mark).await? {
                    Ok(sel) => sel,
                    Err(why) => return broken(why),
                };
                let field: FieldJs = live
                    .eval_json_at(&at, &field_js(&sel), false)
                    .await
                    .map_err(fail)?;
                if !field.ok {
                    return broken(field.why.unwrap_or_else(|| "칸이 보이지 않는다".into()));
                }
                if is_pw {
                    if !(field.tag == "INPUT" && field.ty == "password") {
                        return broken("비밀번호 칸이 아니다");
                    }
                    // 비밀번호 폼이 보내는 곳이 영역 안인가(스크립트로 보내는 폼은 그대로 둔다).
                    if let Ok(action) = Url::parse(&field.action)
                        && matches!(action.scheme(), "http" | "https")
                        && !site.allows(&action)
                    {
                        return broken(format!(
                            "비밀번호 폼이 영역 밖({})으로 보낸다",
                            action.host_str().unwrap_or("?")
                        ));
                    }
                } else if !texty(&field) {
                    return broken("아이디는 글·이메일·전화 칸에만 넣는다");
                }
                let text = if is_pw { password } else { username };
                if let Err(e) = self.recipe_fill(live, site, &at, &sel, text, is_pw).await {
                    live.recipe_clear(Some(&at)).await;
                    return broken(format!(
                        "{} 칸: {}",
                        if is_pw { "비밀번호" } else { "아이디" },
                        scrub(&e, password)
                    ));
                }
                let mut next = ctx.clone();
                next.typed |= is_pw;
                Ok(StepEnd::Next(next))
            }
            Step::Code { target } => {
                if let Some(t) = target {
                    let found: OkJs = live
                        .eval_json_at(&at, &resolve_js(t, "step"), false)
                        .await
                        .map_err(fail)?;
                    if !found.ok {
                        return broken(format!("인증 코드 칸: {}", found.why.unwrap_or_default()));
                    }
                }
                match live.eval_json::<CodeJs>(&detect_code_js()).await {
                    Ok(code) if code.ok => Ok(StepEnd::End(LoginResult::NeedsCode {
                        hint: scrub(&code.hint, password),
                    })),
                    _ => broken("인증 코드 칸을 찾지 못했다"),
                }
            }
            Step::Wait {
                target,
                url_has,
                secs,
            } => {
                let limit = Duration::from_secs(u64::from((*secs).min(recipe::WAIT_MAX_SECS)));
                let started = Instant::now();
                loop {
                    let ok = match (target, url_has) {
                        (Some(t), _) => live
                            .eval_json_at::<OkJs>(&at, &resolve_js(t, "step"), false)
                            .await
                            .is_ok_and(|r| r.ok),
                        (None, Some(u)) => live
                            .surface_url(&at)
                            .await
                            .is_ok_and(|now| now.contains(u.as_str())),
                        (None, None) => true,
                    };
                    if ok {
                        return Ok(StepEnd::Next(ctx.clone()));
                    }
                    if started.elapsed() >= limit {
                        return broken(format!("{secs}초를 기다렸지만 나타나지 않았다"));
                    }
                    tokio::time::sleep(STEP_POLL).await;
                }
            }
            Step::Open { .. }
            | Step::Frame { .. }
            | Step::Approval { .. }
            | Step::LoggedIn { .. } => broken("처리하지 못한 단계"),
        }
    }

    /// 레시피를 처음부터 재생한다(한 번만 시도한다).
    pub(super) async fn do_play_recipe(
        &self,
        site: &SiteProfile,
        steps: &[recipe::Step],
        username: &str,
        password: &str,
    ) -> Result<LoginResult, BrowserError> {
        match recipe::check_play(steps, site) {
            Ok(()) => {}
            Err(CheckError::Outside(host)) => return Ok(LoginResult::Elsewhere { host }),
            Err(CheckError::Bad(why)) => return Ok(LoginResult::RecipeFailed { step: 0, why }),
        }
        let mut slot = self.live.lock().await;
        self.touch();
        let live = self.ensure(&mut slot).await?;
        live.close_login_popup().await;
        live.dialogs.lock().expect("dialogs lock").clear();
        let at = AtomicUsize::new(0);
        let last = Mutex::new(Ctx::default());
        let run = async {
            let mut ctx = Ctx::default();
            for (i, s) in steps.iter().enumerate() {
                at.store(i + 1, Ordering::SeqCst);
                match self
                    .recipe_run_step(live, site, &ctx, s, username, password)
                    .await?
                {
                    StepEnd::Next(c) => {
                        ctx = c;
                        *last.lock().expect("ctx lock") = ctx.clone();
                    }
                    StepEnd::End(r) => return Ok(r),
                }
            }
            Ok(LoginResult::RecipeFailed {
                step: steps.len(),
                why: "로그인됨 확인 없이 끝났다".into(),
            })
        };
        let got = match tokio::time::timeout(PLAY_TOTAL, run).await {
            Ok(r) => r,
            Err(_) => Ok(LoginResult::RecipeFailed {
                step: 0,
                why: "150초 안에 끝나지 않았다".into(),
            }),
        };
        let n = at.load(Ordering::SeqCst);
        let got = match got {
            Ok(LoginResult::RecipeFailed { step: 0, why }) => {
                Ok(LoginResult::RecipeFailed { step: n, why })
            }
            other => other,
        };
        if matches!(
            got,
            Err(_) | Ok(LoginResult::RecipeFailed { .. } | LoginResult::Rejected(_))
        ) {
            let ctx = last.lock().expect("ctx lock").clone();
            let at = live.recipe_surface(site, &ctx).await.ok();
            live.recipe_clear(at.as_ref()).await;
        }
        self.touch();
        got
    }

    /// 녹화: 단계 하나를 한다.
    pub(super) async fn do_recipe_step(
        &self,
        site: &SiteProfile,
        ctx: &Ctx,
        step: &recipe::Step,
        username: &str,
        password: &str,
    ) -> Result<StepEnd, BrowserError> {
        let mut slot = self.live.lock().await;
        self.touch();
        let live = self.ensure(&mut slot).await?;
        let run = self.recipe_run_step(live, site, ctx, step, username, password);
        let got = match tokio::time::timeout(STEP_TOTAL, run).await {
            Ok(r) => r,
            Err(_) => broken("단계가 시간 안에 끝나지 않았다"),
        };
        self.touch();
        got
    }

    /// 녹화: 짚은 요소의 이름과 그 요소가 있는 프레임.
    pub(super) async fn do_recipe_target(
        &self,
        ctx: &Ctx,
        pointer: &Pointer,
    ) -> Result<(Target, Option<FrameSel>), BrowserError> {
        let fail = BrowserError::Failed;
        let slot = self.live.lock().await;
        self.touch();
        let live = Self::current(&slot)?;
        match pointer {
            Pointer::Ref(r) => {
                if !valid_ref(r) {
                    return Err(fail(format!("요소 참조가 아니다: {r}")));
                }
                let at = if ctx.popup {
                    let popup = live.login_popup.lock().expect("login popup lock").clone();
                    match popup {
                        Some((target, session)) => Surface {
                            session,
                            frame: target,
                            place: Place::Popup,
                        },
                        None => return Err(fail("로그인 창이 닫혔다".into())),
                    }
                } else {
                    live.main_surface()
                };
                let name: NameJs = live
                    .eval_json_at(&at, &name_by_ref_js(r), false)
                    .await
                    .map_err(fail)?;
                name.target().map(|(t, _)| (t, None))
            }
            Pointer::At(p) => {
                if ctx.popup {
                    return Err(fail("로그인 창 안은 요소 참조로 짚는다".into()));
                }
                let (x, y) = (p.x, p.y);
                let m = live
                    .call("Page.getLayoutMetrics", json!({}))
                    .await
                    .map_err(fail)?;
                let vv = &m["cssVisualViewport"];
                let scroll = (
                    vv["pageX"].as_f64().unwrap_or(0.0),
                    vv["pageY"].as_f64().unwrap_or(0.0),
                );
                let (w, h) = (
                    vv["clientWidth"].as_f64().unwrap_or(0.0),
                    vv["clientHeight"].as_f64().unwrap_or(0.0),
                );
                if x < 0 || y < 0 || f64::from(x) >= w || f64::from(y) >= h {
                    return Err(fail("화면 밖이다".into()));
                }
                let (session, frame, node) = live
                    .recipe_locate(
                        live.session.clone(),
                        (f64::from(x), f64::from(y)),
                        scroll,
                        0,
                    )
                    .await
                    .map_err(fail)?;
                let main = live.is_main(&session, &frame);
                if !main && !live.directly_under_top(&session, &frame).await {
                    return Err(fail(
                        "프레임 안의 프레임이다(최상위 문서 바로 아래 프레임만 다룬다)".into(),
                    ));
                }
                let world = live.world_in(&session, &frame).await.map_err(fail)?;
                let obj = live
                    .call_in(
                        &session,
                        "DOM.resolveNode",
                        json!({"backendNodeId": node, "executionContextId": world}),
                    )
                    .await
                    .map_err(fail)?;
                let oid = obj["object"]["objectId"]
                    .as_str()
                    .ok_or_else(|| fail("노드를 읽지 못했다".into()))?
                    .to_owned();
                let out = live
                    .call_in(
                        &session,
                        "Runtime.callFunctionOn",
                        json!({"objectId": oid, "functionDeclaration": name_fn(), "returnByValue": true}),
                    )
                    .await;
                let _ = live
                    .call_in(&session, "Runtime.releaseObject", json!({"objectId": oid}))
                    .await;
                let out = out.map_err(fail)?;
                let text = out["result"]["value"]
                    .as_str()
                    .ok_or_else(|| fail("그 자리를 읽지 못했다".into()))?;
                let name: NameJs = serde_json::from_str(text).map_err(|e| fail(e.to_string()))?;
                let (target, url) = name.target()?;
                if main {
                    return Ok((target, None));
                }
                let frame = Url::parse(&url)
                    .ok()
                    .and_then(|u| FrameSel::of(&u))
                    .ok_or_else(|| fail("프레임 주소를 읽지 못했다".into()))?;
                Ok((target, Some(frame)))
            }
        }
    }

    /// 녹화: 지금 자리의 화면(로그인 창이면 그 창).
    pub(super) async fn do_recipe_view(&self, ctx: &Ctx) -> Result<PageView, BrowserError> {
        let slot = self.live.lock().await;
        self.touch();
        let live = Self::current(&slot)?;
        let popup = live.login_popup.lock().expect("login popup lock").clone();
        if ctx.popup
            && let Some((target, session)) = popup
        {
            let v: ViewJs = live
                .eval_json_in(&session, &target, &view_js())
                .await
                .map_err(BrowserError::Failed)?;
            return Ok(PageView {
                frames: Vec::new(),
                viewport: (v.vw as i32, v.scroll.1 as i32),
                url: v.url,
                title: v.title,
                text: v.text,
                element_total: v.total,
                elements: v.elements,
                login_form: v.login_form,
                scroll: v.scroll,
                dialogs: std::mem::take(&mut *live.dialogs.lock().expect("dialogs lock")),
                popups: Vec::new(),
                login_redirect: false,
            });
        }
        self.view_checked(live).await
    }

    /// 녹화를 그만둔다: 넣은 값을 비우고 로그인 창을 닫는다.
    pub(super) async fn do_recipe_abort(&self, site: &SiteProfile, ctx: &Ctx) {
        let slot = self.live.lock().await;
        let Ok(live) = Self::current(&slot) else {
            return;
        };
        let at = live.recipe_surface(site, ctx).await.ok();
        live.recipe_clear(at.as_ref()).await;
    }
}

/// 넘겨받기 녹화(결정 0080 C4): 이 문서에서 초점이 있는 요소(그림자 DOM 안까지)의 이름.
fn focus_name_js() -> String {
    format!(
        "(() => {{ {PRELUDE}\n{NAME_JS}\nconst a = deepActive(); if (!a || a === document.body || a === document.documentElement) return JSON.stringify({{ ok: false, why: '초점이 있는 칸이 없다' }}); if (['IFRAME', 'FRAME'].includes(tagOf(a))) return JSON.stringify({{ ok: false, why: '초점이 프레임 안에 있다' }}); return JSON.stringify(nameOf(a)); }})()"
    )
}

impl Live {
    /// 넘겨받기 녹화(결정 0080 C4): 그 문서(세션, 프레임)에서 초점이 있는 요소의 오래 가는 이름과, 최상위 문서가
    /// 아니면 그 프레임. 최상위 바로 아래 프레임만 다룬다(좌표로 짚을 때와 같다).
    pub(super) async fn focus_name(
        &self,
        session: &str,
        frame: &str,
    ) -> Result<(Target, Option<FrameSel>), BrowserError> {
        let fail = BrowserError::Failed;
        let main = self.is_main(session, frame);
        if !main && !self.directly_under_top(session, frame).await {
            return Err(fail(
                "프레임 안의 프레임이다(최상위 문서 바로 아래 프레임만 다룬다)".into(),
            ));
        }
        let name: NameJs = self
            .eval_json_in(session, frame, &focus_name_js())
            .await
            .map_err(fail)?;
        let (target, url) = name.target()?;
        if main {
            return Ok((target, None));
        }
        let sel = Url::parse(&url)
            .ok()
            .and_then(|u| FrameSel::of(&u))
            .ok_or_else(|| fail("프레임 주소를 읽지 못했다".into()))?;
        Ok((target, Some(sel)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_quote_names_and_keep_the_mark() {
        let t = Target {
            css: "input[name=\"a'b\"]".into(),
            tag: "INPUT".into(),
            kind: "text".into(),
            label: "아이디 </script>".into(),
        };
        let js = resolve_js(&t, "user");
        assert!(js.contains(&js_str(&t.css)));
        assert!(js.contains(&js_str(&t.label)));
        assert!(js.contains("const M = \"user\""));
        let js = choose_js(&mark_sel("step"), Some("시험 \"학교\""));
        assert!(js.contains(&js_str("시험 \"학교\"")));
        assert!(choose_js("x", None).contains("const want = null"));
        assert!(name_by_ref_js("e12").contains("byRef(\"e12\")"));
        assert!(name_fn().starts_with("function()"));
    }
}
