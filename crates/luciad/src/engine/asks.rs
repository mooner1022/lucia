//! 이어 가기(결정 0078 A3): 묻기 카드를 기다리며 선 작업("카드 기다림")을 카드가 모두 정해지면 같은 세션으로 이어 연다.

use lucia_core::TaskStatus;

use super::{AgentRunner, ChannelAdapter, Engine};
use crate::tasks::TaskJob;

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// "카드 기다림"인 작업 가운데 카드가 모두 정해진 것을 작업 줄에 다시 넣는다(주기 점검에서). 카드 결과는 작업 줄이
    /// 이어 열 때 싣고 알린 것으로 적는다(넣은 뒤 데몬이 멈춰도 결과를 잃지 않게).
    pub fn resume_card_waits(&self) {
        let Some(jobs) = &self.task_jobs else {
            return;
        };
        let ready: Vec<String> = {
            let store = self.store();
            store
                .open_tasks()
                .unwrap_or_default()
                .into_iter()
                .filter(|t| t.status == TaskStatus::WaitingApproval)
                .filter(|t| crate::asks::task_ready(&store, &t.id))
                .map(|t| t.id)
                .collect()
        };
        for id in ready {
            if !crate::asks::queue_resume(&id) {
                continue;
            }
            tracing::info!(task = %id, "카드가 모두 정해져 작업을 이어 연다");
            let _ = jobs.send(TaskJob {
                id,
                input: Some(crate::asks::RESUME_MARK.to_owned()),
            });
        }
    }
}
