//! 에이전트 줄(결정 0077 단계 3): 방의 상대 에이전트 차례를 돌린다. 작업 줄(`crate::engine::run_task_lane`)과
//! 같은 꼴이다. 에이전트 하나는 한 번에 한 차례, 모두 합쳐 [`LANE_TOTAL`]개까지 [제안]. 같은 방은 줄에 한 번만 선다.
//! 데몬이 멈추면(결정 0050) 새 차례를 시작하지 않고, 다시 뜨면 엔진이 끊긴 방을 정리하고 줄에 있던 방을 다시 세운다.

use std::collections::VecDeque;
use std::sync::Arc;

use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;
use lucia_channel::ChannelAdapter;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::rooms::{AgentJob, LANE_TOTAL, RoomStop};
use crate::agent::AgentRunner;
use crate::engine::Engine;

/// 줄. 끝난 차례마다 방이 다시 차례를 기다리면(그 사이 Lucia가 말을 더했다) 엔진이 다시 세운다.
pub async fn run_agent_lane<R: AgentRunner, C: ChannelAdapter>(
    engine: Arc<Engine<R, C>>,
    mut jobs: mpsc::UnboundedReceiver<AgentJob>,
    cancel: CancellationToken,
) {
    let mut pending: VecDeque<String> = engine.recover_agent_rooms().await.into();
    // (방, 에이전트)
    let mut running: Vec<(String, String)> = Vec::new();
    let mut turns = FuturesUnordered::new();
    loop {
        if cancel.is_cancelled() {
            return;
        }
        while let Ok(job) = jobs.try_recv() {
            push(&mut pending, job.room);
        }
        // 비어 있는 자리만큼 시작한다(돌고 있는 에이전트의 방은 건너뛴다).
        if !engine.stopping() {
            let mut i = 0;
            while running.len() < LANE_TOTAL && i < pending.len() {
                let room = pending[i].clone();
                let Some(agent) = engine.agent_of_room(&room) else {
                    pending.remove(i);
                    continue;
                };
                if running.iter().any(|(_, a)| *a == agent) {
                    i += 1;
                    continue;
                }
                pending.remove(i);
                running.push((room.clone(), agent));
                let engine = engine.clone();
                turns.push(async move {
                    if let Err(err) = engine.run_agent_job(&room).await {
                        tracing::error!(%err, room, "에이전트 차례 실패");
                        engine
                            .fail_agent_room(&room, &format!("차례를 돌리지 못했다: {err:#}"))
                            .await;
                    }
                    room
                });
            }
        }
        tokio::select! {
            _ = cancel.cancelled() => return,
            Some(room) = turns.next(), if !turns.is_empty() => {
                running.retain(|(r, _)| *r != room);
            }
            job = jobs.recv() => match job {
                Some(j) => push(&mut pending, j.room),
                None => {
                    if turns.is_empty() {
                        return;
                    }
                }
            },
        }
    }
}

/// 줄에 세운다. 이미 서 있으면 두지 않는다. 돌고 있는 방도 세워 둔다: 차례가 끝난 뒤 방이 다시 차례를 기다리면
/// 돌고, 아니면 엔진이 건너뛴다.
fn push(pending: &mut VecDeque<String>, room: String) {
    if !pending.contains(&room) {
        pending.push_back(room);
    }
}

/// 방 멈추기(`agent_cancel`, 작업 취소): 줄이 차례를 기다리는 동안에도 받도록 따로 돈다.
pub async fn run_agent_stops<R: AgentRunner, C: ChannelAdapter>(
    engine: Arc<Engine<R, C>>,
    mut stops: mpsc::UnboundedReceiver<RoomStop>,
    cancel: CancellationToken,
) {
    loop {
        let stop = tokio::select! {
            _ = cancel.cancelled() => return,
            stop = stops.recv() => match stop {
                Some(s) => s,
                None => return,
            },
        };
        engine.stop_agent_room(&stop.room, &stop.note).await;
    }
}
