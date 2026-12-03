//! 화면 넘겨받기의 덧붙인 조작(결정 0080 C4): [연장], 관리 화면의 두 번 누르는 끌기, 저장된 값 넣기,
//! 넘겨받기 순서 적기. 한도는 [`crate::browser::handover`]에 있다.

use std::sync::Mutex;
use std::time::Instant;

use super::BrowserTools;
use crate::browser::handover::{DRAG_WAIT, EXTEND_MAX};
use crate::browser::logins::handover::{FillOptions, HandNote};
use crate::browser::{HandInput, Point};

/// 넘겨받기 하나에 딸린 상태(넘겨받기를 시작할 때 비운다).
#[derive(Default)]
pub(super) struct HandState {
    /// [연장]을 누른 횟수.
    extends: Mutex<u32>,
    /// 관리 화면의 끌기: 누른 시작점(탭, x, y, 때).
    drag: Mutex<Option<(String, u32, u32, Instant)>>,
}

/// 관리 화면의 끌기 한 번 누르기의 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragStep {
    /// 시작점을 기억했다(끝점을 기다린다).
    Started,
    /// 끝점이 와서 끌었다.
    Dragged,
}

impl HandState {
    pub(super) fn reset(&self) {
        *self.extends.lock().expect("extends lock") = 0;
        *self.drag.lock().expect("drag lock") = None;
    }
}

impl BrowserTools {
    /// [연장]을 더 누를 수 있는 횟수.
    pub fn handover_extends_left(&self) -> u32 {
        EXTEND_MAX.saturating_sub(*self.hand.extends.lock().expect("extends lock"))
    }

    /// [연장]: 넘겨받기 시간을 지금부터 다시 15분으로 잰다(세 번까지). 남은 횟수.
    pub fn extend_handover(&self) -> Result<u32, String> {
        self.require_handover()?;
        let mut extends = self.hand.extends.lock().expect("extends lock");
        if *extends >= EXTEND_MAX {
            return Err(format!(
                "이미 {EXTEND_MAX}번 늘렸다(더 쓰려면 끝내고 다시 넘겨받는다)"
            ));
        }
        *extends += 1;
        *self.handover.lock().expect("handover lock") = Some(Instant::now());
        self.activity(
            "handover_extend",
            &format!("화면 넘겨받기 연장({}/{EXTEND_MAX})", *extends),
            None,
        );
        Ok(EXTEND_MAX - *extends)
    }

    /// 관리 화면의 끌기에서 기다리는 시작점(탭, x, y). 60초가 지났으면 잊는다.
    pub fn drag_pending(&self) -> Option<(String, u32, u32)> {
        let mut drag = self.hand.drag.lock().expect("drag lock");
        if drag.as_ref().is_some_and(|d| d.3.elapsed() >= DRAG_WAIT) {
            *drag = None;
        }
        drag.as_ref().map(|(t, x, y, _)| (t.clone(), *x, *y))
    }

    /// 관리 화면의 끌기: 첫 누르기는 시작점, 같은 탭의 다음 누르기(60초 안)는 끝점이다. 끝점이 오면 끈다.
    pub async fn drag_point(&self, tab: &str, x: u32, y: u32) -> Result<DragStep, String> {
        self.require_handover()?;
        let from = match self.drag_pending() {
            Some((t, fx, fy)) if t == tab => Some((fx, fy)),
            _ => None,
        };
        let Some(from) = from else {
            *self.hand.drag.lock().expect("drag lock") =
                Some((tab.to_owned(), x, y, Instant::now()));
            return Ok(DragStep::Started);
        };
        *self.hand.drag.lock().expect("drag lock") = None;
        self.hand_input(tab, &HandInput::Drag { from, to: (x, y) })
            .await?;
        Ok(DragStep::Dragged)
    }

    /// 넘겨받기 녹화 중이면 그 상태.
    pub fn handover_recording(&self) -> Option<crate::browser::logins::handover::RecordState> {
        self.handover_left()?;
        self.logins.handover_recording()
    }

    /// 넘겨받기 녹화의 계정 선택지(ID, 이름).
    pub fn handover_record_choices(&self) -> Vec<(String, String)> {
        self.logins.handover_record_choices()
    }

    /// 넘겨받기 순서를 레시피 초안으로 남기기를 켜거나 끈다(넘겨받는 중에만).
    pub fn handover_record(&self, account: &str, on: bool) -> Result<(), String> {
        self.require_handover()?;
        self.logins.handover_record(account, on)
    }

    /// 시험용: 끌기 시작점을 그만큼 앞당긴다(60초 잊기).
    #[cfg(test)]
    pub(super) fn backdate_drag(&self, by: std::time::Duration) {
        if let Some(d) = self.hand.drag.lock().expect("drag lock").as_mut() {
            d.3 = d.3.checked_sub(by).unwrap_or(d.3);
        }
    }

    /// 관리 화면의 끌기를 그만둔다(시작점을 잊는다).
    pub fn drag_cancel(&self) {
        *self.hand.drag.lock().expect("drag lock") = None;
    }

    /// 지금 탭에서 보일 저장된 값 넣기 단추(초점 문서의 주소, 없으면 탭의 주소로 계정을 찾는다).
    pub async fn handover_fill_options(&self, tab: &str) -> Option<FillOptions> {
        self.handover_left()?;
        let url = match self.browser().handover_focus(tab).await {
            Ok(f) if !f.url.is_empty() => f.url,
            _ => {
                self.browser()
                    .handover_tabs()
                    .await
                    .ok()?
                    .into_iter()
                    .find(|t| t.id == tab)?
                    .url
            }
        };
        self.logins.handover_fill_options(&url)
    }

    /// 넘겨받은 화면에 입력 하나: 저장된 값 넣기는 데몬이 값을 읽어 넣고, 녹화 중이면 누르기 전에 좌표를 이름으로
    /// 바꿔 적는다. 넣은 글과 누른 자리는 기록하지 않는다.
    pub(super) async fn hand_input(&self, tab: &str, input: &HandInput) -> Result<(), String> {
        self.require_handover()?;
        let recording = self.logins.handover_recording().is_some();
        let browser = self.browser();
        match input {
            HandInput::Fill(kind) => {
                let focus = browser
                    .handover_focus(tab)
                    .await
                    .map_err(|e| e.to_string())?;
                let target = if recording {
                    Some(
                        browser
                            .handover_focus_target(tab)
                            .await
                            .map_err(|e| e.to_string()),
                    )
                } else {
                    None
                };
                let value = self.logins.handover_fill_value(&focus, *kind).await?;
                browser
                    .handover_fill(tab, &value.host, &value.value, value.password)
                    .await
                    .map_err(|e| e.to_string())?;
                self.logins.handover_filled(&value);
                if let Some(target) = target {
                    self.logins.handover_note(HandNote::Fill(*kind, target));
                }
                return Ok(());
            }
            HandInput::Click { x, y } if recording => {
                let at = Point {
                    x: i32::try_from(*x).unwrap_or(i32::MAX),
                    y: i32::try_from(*y).unwrap_or(i32::MAX),
                };
                let target = browser
                    .handover_target(tab, at)
                    .await
                    .map_err(|e| e.to_string());
                self.logins.handover_note(HandNote::Click(target));
            }
            HandInput::Text(_) if recording => self.logins.handover_note(HandNote::Text),
            _ => {}
        }
        browser
            .handover_input(tab, input)
            .await
            .map_err(|e| e.to_string())
    }
}
