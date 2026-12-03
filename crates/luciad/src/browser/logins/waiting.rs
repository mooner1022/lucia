//! 기다리는 로그인(결정 0080 C4, 계획서 6.8): 로그인 제출 뒤 다른 기기의 승인(앱에서 승인, QR, 휴대폰 확인)을
//! 기다리는 화면이 나오면, 사람이 있을 때만 알리고 따로 도는 작업으로 그 계정의 "로그인됨" 표지를 지켜본다.
//!
//! - 사람이 없거나(위임된 재로그인인데 부른 실행이 사람과 대화 중이 아님) 밤 점검이면 기다리지도 알리지도 않는다:
//!   계정을 "사람 필요"(까닭 [`APPROVAL_NOTE`])로 적고 끝낸다.
//! - 기다림은 부른 쪽(승인 카드 실행, 도구 호출)을 붙잡지 않는다: 따로 도는 작업으로 띄우고 바로 답한다. 한 번에
//!   하나만 기다리고, 기다리는 동안 브라우저를 그 화면에 붙잡는다(코드 대기와 같은 장치, [`SiteLogins::code_pending`]).
//!   넘겨받기가 시작돼도 기다림은 이어 가고 쿠키만 읽는다(화면을 건드리지 않는다).
//! - 표지가 나타나면 로그인됨으로 적고 알린다. 시간이 지나면 "사람 필요"로 적고 넘겨받기 안내를 보낸다(사람 확인
//!   단계와 같은 길).
//! - QR 그림은 메신저로 보내지 않는다: QR은 그 자체가 로그인 권한인데 보낸 메시지를 지우는 길이 채널 계약에 없다.
//!   QR이면 넘겨받기 화면에서 보라고 링크만 보낸다.

use std::sync::Weak;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// 승인을 기다리는 시간(초) [제안].
pub const APPROVAL_WAIT_SECS: u64 = 180;
/// 표지를 다시 보는 간격(초) [제안].
pub const APPROVAL_POLL_SECS: u64 = 3;
/// 사람이 없어 기다리지 않은 계정의 상태 글.
pub const APPROVAL_NOTE: &str = "다른 기기의 승인이 필요함";
/// 시간 안에 승인이 오지 않았을 때 사람 확인 단계로 넘기는 까닭.
const APPROVAL_TIMEOUT_WHY: &str = "다른 기기의 승인이 시간 안에 오지 않음";

/// 기다리는 로그인의 상태(하나만).
pub struct WaitState {
    slot: Arc<Mutex<Option<Wait>>>,
    /// 기다리는 작업을 띄우려고 건 자기 자신([`SiteLogins::bind`]).
    me: std::sync::OnceLock<Weak<SiteLogins>>,
    wait_secs: AtomicU64,
    poll_secs: AtomicU64,
    next_id: AtomicU64,
}

impl Default for WaitState {
    fn default() -> Self {
        Self {
            slot: Arc::default(),
            me: std::sync::OnceLock::new(),
            wait_secs: AtomicU64::new(APPROVAL_WAIT_SECS),
            poll_secs: AtomicU64::new(APPROVAL_POLL_SECS),
            next_id: AtomicU64::new(1),
        }
    }
}

#[derive(Debug, Clone)]
struct Wait {
    id: u64,
    account: String,
    name: String,
    until: DateTime<Utc>,
}

/// 기다리는 시간을 사람이 읽을 꼴로(3분, 20초).
fn span(secs: u64) -> String {
    if secs >= 60 && secs.is_multiple_of(60) {
        format!("{}분", secs / 60)
    } else {
        format!("{secs}초")
    }
}

impl SiteLogins {
    /// 기다리는 로그인의 작업을 띄울 수 있게 자기 자신을 건다(결정 0080 C4). 데몬이 `Arc`로 만든 뒤 한 번 부른다.
    /// 걸지 않았으면 승인 대기 화면에서 기다리지 않고 "사람 필요"로 남긴다.
    pub fn bind(self: &Arc<Self>) {
        let _ = self.approval.me.set(Arc::downgrade(self));
    }

    /// 기다리는 시간과 간격(초)을 바꾼다(브라우저 점검·시험이 짧게 한다).
    pub fn set_approval_timing(&self, wait_secs: u64, poll_secs: u64) {
        self.approval
            .wait_secs
            .store(wait_secs.max(1), Ordering::SeqCst);
        self.approval
            .poll_secs
            .store(poll_secs.max(1), Ordering::SeqCst);
    }

    fn approval_now(&self) -> Option<Wait> {
        self.approval.slot.lock().expect("approval lock").clone()
    }

    /// 다른 기기의 승인을 기다리는 중인가(브라우저를 그 화면에 붙잡는다).
    pub fn approval_waiting(&self) -> bool {
        self.approval_now().is_some()
    }

    /// 이 계정이 승인을 기다리는 중이면 남은 초(관리 화면).
    pub fn approval_left(&self, id: &str) -> Option<i64> {
        self.approval_now()
            .filter(|w| w.account == id)
            .map(|w| (w.until - Utc::now()).num_seconds().max(0))
    }

    /// 이미 승인을 기다리는 중이면 그 안내(다른 로그인이 그 화면을 건드리지 않게).
    pub(super) fn approval_busy(&self) -> Option<String> {
        self.approval_now().map(|w| {
            format!(
                "이미 {}의 다른 기기 승인을 기다리는 중입니다(남은 {}초). 승인되거나 시간이 지난 뒤에 다시 해 주세요.",
                w.name,
                (w.until - Utc::now()).num_seconds().max(0)
            )
        })
    }

    /// 계정을 잊었다: 그 계정의 기다림을 그친다(기다리는 작업은 다음 차례에 끝난다).
    pub(super) fn approval_cancel(&self, id: &str) {
        let mut slot = self.approval.slot.lock().expect("approval lock");
        if slot.as_ref().is_some_and(|w| w.account == id) {
            *slot = None;
        }
    }

    /// 로그인이 다른 기기의 승인을 기다리는 화면에서 멈췄다(결정 0080 C4). 사람이 있으면 기다림을 따로 띄우고 `Ok(안내)`,
    /// 사람이 없거나 밤이면 기다리지 않고 "사람 필요"로 적은 뒤 `Err(까닭)`.
    pub(super) async fn approval_step(
        &self,
        site: &SiteProfile,
        why: &str,
        qr: bool,
        human: bool,
    ) -> Result<String, String> {
        let attended = human && !super::super::session_check::quiet();
        let me = self.approval.me.get().and_then(Weak::upgrade);
        if attended && me.is_none() {
            tracing::warn!(site = %site.id, "승인 대기 화면을 기다릴 작업을 띄우지 못했다(SiteLogins::bind 없음)");
        }
        let Some(me) = me.filter(|_| attended) else {
            self.mark(site, SessionState::NeedsHuman, APPROVAL_NOTE, false);
            self.activity(
                "login_challenge",
                &format!(
                    "{} 로그인: 다른 기기의 승인이 필요함({why}). 사람이 없어 기다리지 않음",
                    site.name
                ),
                None,
            );
            self.episode(&format!(
                "[로그인] {}이(가) 다른 기기의 승인({why})을 요구했다. 사람이 없어 기다리지 않았다(사람 필요). 사람이 대화 중일 때 다시 로그인을 요청하면 승인을 기다린다.",
                site.name
            ));
            return Err(format!(
                "{}이(가) 다른 기기의 승인을 요구해 로그인하지 못했습니다. 사람이 없어 기다리지 않고 \"사람 필요\"로 남겼습니다.",
                site.name
            ));
        };
        if let Some(busy) = self.approval_busy() {
            return Ok(busy);
        }
        let before = self
            .browser
            .cookie_names(&site.login.url)
            .await
            .unwrap_or_default();
        let wait = self.approval.wait_secs.load(Ordering::SeqCst);
        let poll = self.approval.poll_secs.load(Ordering::SeqCst);
        let id = self.approval.next_id.fetch_add(1, Ordering::SeqCst);
        {
            let mut slot = self.approval.slot.lock().expect("approval lock");
            if let Some(w) = slot.as_ref() {
                return Ok(format!(
                    "이미 {}의 다른 기기 승인을 기다리는 중입니다.",
                    w.name
                ));
            }
            *slot = Some(Wait {
                id,
                account: site.id.clone(),
                name: site.name.clone(),
                until: Utc::now() + Duration::seconds(wait as i64),
            });
        }
        self.activity(
            "login_approval",
            &format!(
                "{} 로그인: 다른 기기의 승인을 기다림({}, {why})",
                site.name,
                span(wait)
            ),
            None,
        );
        let mut note = format!(
            "{}: 휴대폰에서 승인해 주세요. {} 동안 지켜봅니다.",
            site.name,
            span(wait)
        );
        if qr {
            note.push_str(&format!(
                " QR은 브라우저 화면 넘겨받기에서 보입니다: {}",
                self.handover_link()
            ));
        }
        self.notifier
            .notify(crate::mask::global().mask(&format!("📱 {note}")))
            .await;
        let site = site.clone();
        tokio::spawn(async move { me.watch_approval(site, before, id, wait, poll).await });
        Ok(note)
    }

    /// 기다리는 작업: 간격마다 그 계정의 "로그인됨" 표지를 본다.
    async fn watch_approval(
        self: Arc<Self>,
        site: SiteProfile,
        before: Vec<String>,
        id: u64,
        wait: u64,
        poll: u64,
    ) {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(wait);
        let ok = loop {
            tokio::time::sleep(std::time::Duration::from_secs(poll)).await;
            if self.approval_now().is_none_or(|w| w.id != id) {
                // 그쳤다(계정을 잊음).
                return;
            }
            if self.approval_seen(&site, &before).await {
                break true;
            }
            if tokio::time::Instant::now() >= deadline {
                break false;
            }
        };
        {
            let mut slot = self.approval.slot.lock().expect("approval lock");
            if slot.as_ref().is_some_and(|w| w.id == id) {
                *slot = None;
            }
        }
        if ok {
            self.mark(&site, SessionState::Ok, "다른 기기에서 승인함", true);
            self.activity(
                "login_ok",
                &format!("{} 로그인(다른 기기에서 승인)", site.name),
                None,
            );
            self.episode(&format!(
                "[로그인] 사용자가 다른 기기에서 승인해 {} 로그인을 마쳤다. 멈췄던 일을 이어서 할 수 있다.",
                site.name
            ));
            self.notifier
                .notify(format!(
                    "✅ {}: 로그인됐습니다. 하던 일을 다시 말씀해 주세요.",
                    site.name
                ))
                .await;
        } else {
            // 사람 확인 단계와 같은 길: "사람 필요"로 적고 넘겨받기 안내를 보낸다(넘겨받기가 끝나면 다시 가린다).
            self.human_step(&site, APPROVAL_TIMEOUT_WHY).await;
        }
    }

    /// 로그인됐는가: 표지가 있으면 그 쿠키, 없으면 기다리기 전에 없던 세션 쿠키(찾으면 표지로 적는다).
    async fn approval_seen(&self, site: &SiteProfile, before: &[String]) -> bool {
        let Ok(names) = self.browser.cookie_names(&site.login.url).await else {
            return false;
        };
        match &site.login.marker_cookie {
            Some(marker) => names.contains(marker),
            None => {
                let fresh: Vec<String> =
                    names.into_iter().filter(|n| !before.contains(n)).collect();
                match marker_candidate(&fresh) {
                    Some(name) => {
                        let _ =
                            self.store()
                                .set_site_account_marker(&site.id, Some(&name), Utc::now());
                        true
                    }
                    None => false,
                }
            }
        }
    }
}
