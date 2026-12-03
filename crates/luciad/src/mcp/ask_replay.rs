//! 승인한 묻기 카드의 호출을 같은 처리기로 다시 한다(결정 0078 A3). 실행 id·범위는 카드에 고정한 그 실행의 것이고
//! (사람 있음은 늘 끈다), 그 동안 틀은 그 항목만 열고 장부는 "사용자가 승인함"으로 적는다([`crate::asks::REPLAY`]).

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::Parameters;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{LuciaMcp, RunGrants, RunId};
use crate::asks::{Replay, Replayed, Replaying};
use crate::bounds::Item;
use crate::browser::BoxFut;

fn arg<T: DeserializeOwned>(args: &Value) -> Result<Parameters<T>, String> {
    serde_json::from_value(args.clone())
        .map(Parameters)
        .map_err(|e| format!("고정한 인자를 읽지 못했다: {e}"))
}

impl LuciaMcp {
    /// 도구 호출 하나를 묻기 카드에 고정할 모양으로 싣는다([`crate::asks::CALL`]).
    pub(super) fn ask_call(
        &self,
        tool: &str,
        args: Value,
        parts: Option<&Parts>,
    ) -> crate::asks::Call {
        crate::asks::Call::new(
            tool.to_owned(),
            // 인자가 없는 호출은 빈 객체로 싣는다(처리기가 받은 것과 같게).
            if args.is_null() {
                Value::Object(serde_json::Map::new())
            } else {
                args
            },
            parts.map(super::grants_of).and_then(|g| g.to_json()),
            self.memory.as_ref().and_then(|m| m.posts.clone()),
        )
    }

    pub(super) fn dispatch_replay(
        &self,
        tool: &str,
        args: &Value,
        parts: Parts,
    ) -> Result<String, String> {
        let p = Extension(parts);
        Ok(match tool {
            "file_create" => self.file_create(p, arg(args)?),
            "file_keep" => self.file_keep(p, arg(args)?),
            "situation_add" => self.situation_add(p, arg(args)?),
            "situation_update" => self.situation_update(p, arg(args)?),
            "situation_resolve" => self.situation_resolve(p, arg(args)?),
            "note_add" => self.note_add(p, arg(args)?),
            "note_update" => self.note_update(p, arg(args)?),
            "memory_archive" => self.memory_archive(p, arg(args)?),
            "skill_save" => self.skill_save(p, arg(args)?),
            "task_start" => self.task_start(p, arg(args)?),
            "followup_create" => self.followup_create(p, arg(args)?),
            "nudge_create" => self.nudge_create(p, arg(args)?),
            "nudge_done" => self.nudge_done(p, arg(args)?),
            "goal_create" => self.goal_create(p, arg(args)?),
            "goal_update" => self.goal_update(p, arg(args)?),
            "agenda_add" => self.agenda_add(p, arg(args)?),
            "agenda_update" => self.agenda_update(p, arg(args)?),
            other => return Err(format!("{other}은(는) 카드로 다시 하는 도구가 아니다")),
        })
    }
}

impl LuciaMcp {
    /// 카드 길을 낸 도구의 인자를 그 타입으로 읽어 본다(카드를 올리기 전에).
    pub(super) fn check_ask_args(&self, tool: &str, args: &Value) -> Result<(), String> {
        fn read<T: DeserializeOwned>(args: &Value) -> Result<(), String> {
            serde_json::from_value::<T>(args.clone())
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        use super::{
            FileCreate, FileKeep, FollowupCreate, MemoryArchive, NoteAdd, NoteUpdate, SituationAdd,
            SituationResolve, SituationUpdate, SkillSave, TaskStart,
        };
        match tool {
            "file_create" => read::<FileCreate>(args),
            "file_keep" => read::<FileKeep>(args),
            "situation_add" => read::<SituationAdd>(args),
            "situation_update" => read::<SituationUpdate>(args),
            "situation_resolve" => read::<SituationResolve>(args),
            "note_add" => read::<NoteAdd>(args),
            "note_update" => read::<NoteUpdate>(args),
            "memory_archive" => read::<MemoryArchive>(args),
            "skill_save" => read::<SkillSave>(args),
            "task_start" => read::<TaskStart>(args),
            "followup_create" => read::<FollowupCreate>(args),
            "nudge_create" => read::<crate::attention::NudgeCreate>(args),
            "nudge_done" => read::<crate::attention::NudgeDone>(args),
            "goal_create" => read::<crate::goals::GoalCreate>(args),
            "goal_update" => read::<crate::goals::GoalUpdate>(args),
            "agenda_add" => read::<crate::agenda::AgendaAdd>(args),
            "agenda_update" => read::<crate::agenda::AgendaUpdate>(args),
            other => Err(format!("{other}은(는) 카드로 다시 하는 도구가 아니다")),
        }
    }
}

impl Replay for LuciaMcp {
    fn check(&self, tool: &str, args: &Value) -> Result<(), String> {
        self.check_ask_args(tool, args)
    }

    fn replay<'a>(
        &'a self,
        tool: &'a str,
        args: &'a Value,
        run: &'a str,
        grants: &'a Value,
        item: Item,
    ) -> BoxFut<'a, Result<Replayed, String>> {
        Box::pin(async move {
            if crate::asks::askable(tool) != Some(item) {
                return Err(format!("{tool}은(는) 카드로 다시 하는 도구가 아니다"));
            }
            // 사람 없는 실행의 범위 그대로(카드로 사람 있음을 얻지 않는다).
            let mut grants: RunGrants =
                RunGrants::from_json(grants).ok_or("고정한 실행 범위를 읽지 못했다")?;
            grants.human = false;
            let (mut parts, ()) = axum::http::Request::builder()
                .body(())
                .map_err(|e| e.to_string())?
                .into_parts();
            parts.extensions.insert(RunId(run.to_owned()));
            parts.extensions.insert(grants);
            let actor = crate::bounds::Actor {
                run: Some(run.to_owned()),
                human: false,
                tz: self.tz(),
            };
            let caller = crate::delegation::Caller {
                run: run.to_owned(),
                human: false,
            };
            let work = async {
                let text = self.dispatch_replay(tool, args, parts)?;
                Ok::<_, String>(Replayed {
                    text,
                    wrote: crate::asks::written(),
                })
            };
            crate::asks::REPLAY
                .scope(
                    Replaying::new(item),
                    crate::bounds::ACTOR
                        .scope(actor, crate::delegation::CALLER.scope(caller, work)),
                )
                .await
        })
    }
}
