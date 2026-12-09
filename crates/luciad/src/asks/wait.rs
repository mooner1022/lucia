//! 카드의 답을 도구 호출 안에서 기다린다(결정 0084).
//!
//! 사람이 맡긴 작업의 실행이 도구를 부르다 확인 카드를 올리면(한 번에 묻기, 사이트 열기, 묻기 카드, 메일·글·일정·
//! 브라우저 동작 카드처럼 꼬리표가 붙는 것 모두) 데몬은 그 도구의 답을 돌려주기 전에 카드의 답을 [`CARD_WAIT`]까지
//! 기다렸다가 결과를 답 뒤에 붙인다. 예전에는 카드를 올리고 곧바로 답해, 모델이 "못 했다"로 마무리하는 사이에 승인이
//! 오면 결과가 버려졌다(2026-12-07 운영: 12초 만에 승인했는데 작업은 이미 막힌 것으로 보고하고 끝났다).
//!
//! - **누가 기다리나**: 사람이 맡긴 끝나지 않은 작업의 실행([`task_for`]). 스스로 만든 조용한 작업과 그 밖의 사람
//!   없는 실행은 기다리지 않는다(시간 한도가 짧고, 답을 볼 사람이 없을 수 있다).
//! - **얼마나**: 한 번에 [`CARD_WAIT`]. Claude Code는 소식 없는 MCP 호출을 300초에 끊으므로 그보다 짧다(실행기가 그
//!   실행에만 `MCP_TOOL_TIMEOUT`을 늘린다). 그 안에 답이 없으면 예전 길 그대로다: 모델은 나머지를 하고, 보고하면 작업이
//!   "카드 기다림"으로 서고, 답이 오면 같은 세션이 이어 간다. 한 번 기다려 답이 없었던 실행은 더 기다리지 않는다(사용자가
//!   자리에 없다).
//! - **늦게 온 답**: 기다리지 않은(또는 기다리다 만) 카드의 답이 실행 도중에 오면 그 작업의 다음 도구 호출의 답 뒤에
//!   붙는다. 마지막 도구 호출 뒤에 온 승인은 실행이 끝날 때 본다([`super::task_missed_approval`]).
//! - 방해 금지 시간이라 올리지 않고 미뤄 둔 카드, 카드 예산을 넘어 미룬 카드는 기다리지 않는다.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;
use lucia_store::{ApprovalStatus, Store};

/// 도구 호출 하나가 카드의 답을 기다리는 시간 [제안]. 운영 기록(2026-11-20~12-09)에서 작업이 올린 카드의 답은
/// 5초~3분 사이에 왔다.
pub const CARD_WAIT: Duration = Duration::from_secs(240);
/// 답이 왔는지 다시 보는 간격.
const POLL: Duration = Duration::from_millis(500);
/// 기억해 두는 "더 기다리지 않는 실행"의 수.
const GAVE_UP_KEEP: usize = 200;

/// 이 실행이 카드의 답을 기다리는 작업의 것이면 그 작업 id: 사람이 맡긴 끝나지 않은 작업(자식 실행 포함).
pub fn task_for(store: &Store, run: &str) -> Option<String> {
    crate::tasks::delegated_of_run(store, run).map(|t| t.id)
}

/// 이 작업이 올리고 답을 기다리는 카드들(도구 호출 전에 적어 둔다).
pub fn open_cards(store: &Store, task: &str) -> Vec<String> {
    store.asks_open_ids_in_scope(task).unwrap_or_default()
}

fn gave_up() -> &'static Mutex<(HashSet<String>, Vec<String>)> {
    static G: OnceLock<Mutex<(HashSet<String>, Vec<String>)>> = OnceLock::new();
    G.get_or_init(Mutex::default)
}

/// 이 실행은 한 번 기다려 답을 받지 못했다(더 기다리지 않는다).
fn has_given_up(run: &str) -> bool {
    gave_up().lock().is_ok_and(|g| g.0.contains(run))
}

fn give_up(run: &str) {
    if let Ok(mut g) = gave_up().lock() {
        if g.0.insert(run.to_owned()) {
            g.1.push(run.to_owned());
        }
        while g.1.len() > GAVE_UP_KEEP {
            let old = g.1.remove(0);
            g.0.remove(&old);
        }
    }
}

/// 아직 답을 기다릴 카드인가: 답이 없거나, 승인되어 데몬이 실행하는 중이다.
fn unsettled(store: &Store, id: &str) -> bool {
    store
        .approval(id)
        .ok()
        .flatten()
        .is_some_and(|a| a.status == ApprovalStatus::Pending || super::executing(&a, Utc::now()))
}

/// 도구 호출이 끝난 뒤: 이 호출이 올린 카드의 답을 `wait`까지 기다리고, 이 작업에 알리지 않은 카드 결과를 모델에게
/// 줄 글로 돌려준다(도구의 답 뒤에 붙인다). 붙일 것이 없으면 `None`. `before`는 호출 전의 [`open_cards`]다.
pub async fn after_call(
    store: &Arc<Mutex<Store>>,
    tz: chrono_tz::Tz,
    run: &str,
    task: &str,
    before: &[String],
    wait: Duration,
) -> Option<String> {
    // 이 호출이 올린 카드. 방해 금지 시간이라 아직 올리지 않은 카드는 답이 올 수 없으니 뺀다.
    let fresh: Vec<String> = {
        let s = store.lock().ok()?;
        let now = Utc::now();
        open_cards(&s, task)
            .into_iter()
            .filter(|id| !before.contains(id))
            .filter(|id| {
                s.approval(id)
                    .ok()
                    .flatten()
                    .is_some_and(|a| !crate::delegation::defer_now(&s, &a.payload, tz, now))
            })
            .collect()
    };
    let mut waited = None;
    if !fresh.is_empty() && !has_given_up(run) {
        let started = std::time::Instant::now();
        let settled = loop {
            tokio::time::sleep(POLL.min(wait)).await;
            let open = {
                let s = store.lock().ok()?;
                fresh.iter().any(|id| unsettled(&s, id))
            };
            if !open {
                break true;
            }
            if started.elapsed() >= wait {
                break false;
            }
        };
        if !settled {
            give_up(run);
            waited = Some(started.elapsed());
        }
    }
    let (lines, pending) = {
        let s = store.lock().ok()?;
        let lines = super::result_lines(&s, task, Utc::now());
        let pending = fresh.iter().filter(|id| unsettled(&s, id)).count();
        (lines, pending)
    };
    let mut out = String::new();
    if !lines.is_empty() {
        out.push_str(&format!(
            "[카드 결과] 이 작업이 올린 카드에 답이 왔다(앞에 \"카드를 올렸다\"·\"기다린다\"·\"보고한다\"는 안내가 있어도 이 결과를 따른다). {}\n{}",
            super::RESULT_RULE,
            lines.join("\n")
        ));
    }
    if let Some(waited) = waited
        && pending > 0
    {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!(
            "[카드] {}초 기다렸지만 카드 {pending}장에 아직 답이 없다. 그 부분은 접어 두고 나머지를 한다. 보고하면 작업은 카드 기다림으로 서고, 답이 오면 그 결과로 같은 세션에서 이어 간다(이 실행에서는 더 기다리지 않는다).",
            waited.as_secs()
        ));
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucia_store::{NewApproval, NewAskCard, NewTask};
    use serde_json::json;

    const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

    fn store_with_task(initiator: lucia_core::Initiator) -> (Arc<Mutex<Store>>, String) {
        let store = Store::open_in_memory().unwrap();
        let now = Utc::now();
        let id = "task-wait0001".to_owned();
        store
            .create_task(
                &NewTask {
                    id: &id,
                    title: "조사",
                    brief: "조사한다",
                    initiator,
                    source: "chat",
                    run_id: None,
                    cause: "",
                    tainted: false,
                },
                now,
            )
            .unwrap();
        (Arc::new(Mutex::new(store)), id)
    }

    fn card(store: &Store, task: &str, run: &str, id: &str, payload: serde_json::Value) {
        let now = Utc::now();
        store
            .create_approval(
                &NewApproval {
                    id: id.into(),
                    kind: crate::delegation::KIND_SITE_EGRESS.into(),
                    payload,
                    summary: format!("사이트 열기 → {id}.example"),
                    run_id: Some(run.into()),
                    expires_at: now + chrono::Duration::hours(12),
                },
                now,
            )
            .unwrap();
        store
            .add_ask_card(
                &NewAskCard {
                    approval_id: id,
                    item: "browse_other",
                    key: id,
                    tool: crate::delegation::KIND_SITE_EGRESS,
                    scope: task,
                    run_id: Some(run),
                    tainted: false,
                    deferred: false,
                },
                now,
            )
            .unwrap();
    }

    #[test]
    fn only_runs_of_delegated_open_tasks_wait() {
        let (store, task) = store_with_task(lucia_core::Initiator::Human);
        let s = store.lock().unwrap();
        assert_eq!(task_for(&s, "task-wait0001-r1"), Some(task.clone()));
        assert_eq!(
            task_for(&s, "task-wait0001-r1-code"),
            Some(task.clone()),
            "코드 다리의 실행도 그 작업의 실행이다"
        );
        assert_eq!(task_for(&s, "followup-1"), None);
        assert_eq!(task_for(&s, "task-other-r1"), None, "없는 작업");
        drop(s);
        let (store, _) = store_with_task(lucia_core::Initiator::Autonomous);
        assert_eq!(
            task_for(&store.lock().unwrap(), "task-wait0001-r1"),
            None,
            "스스로 만든 조용한 작업은 기다리지 않는다"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_during_the_wait_comes_back_with_the_tool_reply() {
        let (store, task) = store_with_task(lucia_core::Initiator::Human);
        let run = "task-wait0001-ra";
        let before = open_cards(&store.lock().unwrap(), &task);
        card(&store.lock().unwrap(), &task, run, "c1", json!({}));
        let answering = store.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(12)).await;
            let s = answering.lock().unwrap();
            s.decide_approval("c1", true, Utc::now()).unwrap();
            s.finish_approval("c1", true, "12시간 동안 열도록 했습니다.", Utc::now())
                .unwrap();
        });
        let started = tokio::time::Instant::now();
        let text = after_call(&store, TZ, run, &task, &before, CARD_WAIT)
            .await
            .expect("결과가 붙는다");
        assert!(
            started.elapsed() < Duration::from_secs(14),
            "답이 오면 곧 돌아온다"
        );
        assert!(text.starts_with("[카드 결과]"), "{text}");
        assert!(
            text.contains("승인되어 했다: 사이트 열기 → c1.example"),
            "{text}"
        );
        assert!(text.contains("막혔던 호출을 다시 한다"), "{text}");
        let s = store.lock().unwrap();
        assert!(
            s.asks_unreported_in_scope(&task).unwrap().is_empty(),
            "알린 것으로 적는다(실행이 끝날 때 다시 이어 열지 않게)"
        );
        assert!(!super::super::task_missed_approval(&s, &task, Utc::now()));
    }

    #[tokio::test(start_paused = true)]
    async fn no_answer_falls_back_and_the_run_stops_waiting() {
        let (store, task) = store_with_task(lucia_core::Initiator::Human);
        let run = "task-wait0001-rb";
        card(&store.lock().unwrap(), &task, run, "c2", json!({}));
        let started = tokio::time::Instant::now();
        let text = after_call(&store, TZ, run, &task, &[], Duration::from_secs(30))
            .await
            .expect("기다렸다는 안내");
        assert!(started.elapsed() >= Duration::from_secs(30));
        assert!(
            text.contains("아직 답이 없다") && text.contains("카드 기다림"),
            "{text}"
        );
        assert!(super::super::task_waits(&store.lock().unwrap(), &task));
        // 같은 실행의 다음 카드는 기다리지 않는다.
        let before = open_cards(&store.lock().unwrap(), &task);
        card(&store.lock().unwrap(), &task, run, "c3", json!({}));
        let started = tokio::time::Instant::now();
        assert_eq!(
            after_call(&store, TZ, run, &task, &before, Duration::from_secs(30)).await,
            None
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        // 늦게 온 답은 다음 도구 호출 뒤에 붙는다(새 카드가 없어도).
        {
            let s = store.lock().unwrap();
            s.decide_approval("c2", false, Utc::now()).unwrap();
        }
        let before = open_cards(&store.lock().unwrap(), &task);
        let text = after_call(&store, TZ, run, &task, &before, Duration::from_secs(30))
            .await
            .expect("늦은 답");
        assert!(
            text.contains("거절됐다(하지 않았다): 사이트 열기 → c2.example"),
            "{text}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn cards_held_for_quiet_hours_are_not_waited_for() {
        let (store, task) = store_with_task(lucia_core::Initiator::Human);
        let run = "task-wait0001-rc";
        {
            let s = store.lock().unwrap();
            // 지금을 덮는 방해 금지 시간(앞뒤 한 시간).
            let local = Utc::now().with_timezone(&TZ);
            let hours = format!(
                "{}-{}",
                (local - chrono::Duration::hours(1)).format("%H:%M"),
                (local + chrono::Duration::hours(1)).format("%H:%M")
            );
            s.set_setting(crate::autonomy::keys::QUIET_HOURS, &hours, Utc::now())
                .unwrap();
            card(&s, &task, run, "c4", json!({"defer_quiet": true}));
        }
        let started = tokio::time::Instant::now();
        assert_eq!(
            after_call(&store, TZ, run, &task, &[], CARD_WAIT).await,
            None
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn an_approval_still_being_carried_out_is_waited_for() {
        let (store, task) = store_with_task(lucia_core::Initiator::Human);
        let run = "task-wait0001-rd";
        card(&store.lock().unwrap(), &task, run, "c5", json!({}));
        let answering = store.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            answering
                .lock()
                .unwrap()
                .decide_approval("c5", true, Utc::now())
                .unwrap();
            // 데몬이 실행하는 동안(승인됨, 결과 없음).
            tokio::time::sleep(Duration::from_secs(5)).await;
            answering
                .lock()
                .unwrap()
                .finish_approval("c5", false, "보내지 못했습니다.", Utc::now())
                .unwrap();
        });
        let started = tokio::time::Instant::now();
        let text = after_call(&store, TZ, run, &task, &[], CARD_WAIT)
            .await
            .unwrap();
        assert!(
            started.elapsed() >= Duration::from_secs(8),
            "실행이 끝날 때까지"
        );
        assert!(
            text.contains("승인됐지만 하지 못했다") && text.contains("보내지 못했습니다"),
            "{text}"
        );
    }
}
