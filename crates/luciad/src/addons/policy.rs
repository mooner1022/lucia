//! 애드온 도구의 등급과 실행 범위(제안 addons.md 4.9). 데몬은 애드온이 말한 효과를 믿지 않고, 사용자가 관리
//! 화면에서 확정한 등급만 쓴다. 확인 전(`Pending`)인 도구는 부르지 못한다.
//!
//! | 확정 등급 | 사람이 대화 중 | 맡긴 일 | 맡긴 일의 스크립트 | 사람 없는 실행 |
//! |---|---|---|---|---|
//! | 읽기 + 사람 없이도 | 부른다 | 부른다 | 부른다 | 부른다 |
//! | 읽기 | 부른다 | 부른다 | 부른다 | 거부 |
//! | 쓰기 | 카드 | 카드 | 거부 | 거부 |
//! | 돈 | 카드(모드 무관) | 거부 | 거부 | 거부 |
//! | 확인 전·끔 | 거부 | 거부 | 거부 | 거부 |

use super::manifest::Effect;
use crate::tools::{Group, Policy};

/// 사용자가 확정한 등급.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Pending,
    Read,
    Write,
    Money,
    Off,
}

impl Grade {
    pub fn parse(s: &str) -> Self {
        match s {
            "read" => Self::Read,
            "write" => Self::Write,
            "money" => Self::Money,
            "off" => Self::Off,
            _ => Self::Pending,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Read => "read",
            Self::Write => "write",
            Self::Money => "money",
            Self::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "확인 전",
            Self::Read => "읽기",
            Self::Write => "쓰기(카드)",
            Self::Money => "돈·계정(늘 카드)",
            Self::Off => "끔",
        }
    }

    pub fn from_effect(e: Effect) -> Self {
        match e {
            Effect::Read => Self::Read,
            Effect::Write => Self::Write,
            Effect::Money => Self::Money,
        }
    }
}

/// 사용자가 둘 수 있는 등급인가. 끄기는 늘 된다.
/// - 선언이 읽기면 읽기만: 쓰기·돈으로 올리면 애드온에 준비 단계가 없어 부를 수 없게 된다.
/// - 선언이 쓰기면 읽기(카드 없이)·쓰기·돈.
/// - 선언이 돈이면 돈만(내리지 못한다).
pub fn allowed_grade(declared: Effect, grade: Grade) -> bool {
    match (declared, grade) {
        (_, Grade::Pending) => false,
        (_, Grade::Off) => true,
        (Effect::Read, g) => g == Grade::Read,
        (Effect::Write, g) => matches!(g, Grade::Read | Grade::Write | Grade::Money),
        (Effect::Money, g) => g == Grade::Money,
    }
}

/// 부른 실행의 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// 사람이 지금 대화 중(채팅, Code mode 포그라운드).
    Human,
    /// 사람이 맡긴 일(작업, 대화에서 건 후속 조치, 루틴이 깨운 실행).
    Delegated,
    /// 맡긴 일이나 대화의 스크립트(`code_run`·스킬 스크립트): 읽기만.
    ScriptRead,
    /// 사람 없는 실행(브리핑, 루틴 스크립트, 목표 점검): "사람 없이도"를 켠 읽기만.
    Unattended,
}

/// 실행 범위에서 자리를 정한다. 애드온 갈래가 없으면 `None`.
pub fn column(p: &Policy) -> Option<Column> {
    if p.has_group(Group::Addons) {
        Some(if p.human {
            Column::Human
        } else if p.script {
            Column::ScriptRead
        } else {
            Column::Delegated
        })
    } else if p.has_group(Group::AddonReads) {
        Some(Column::Unattended)
    } else {
        None
    }
}

/// 판정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Call,
    Card,
    Deny(String),
}

pub fn verdict(grade: Grade, unattended: bool, column: Column) -> Verdict {
    use Column::*;
    match grade {
        Grade::Pending => Verdict::Deny(
            "이 애드온 도구는 사용자가 관리 화면 \"애드온\"에서 아직 확인하지 않아 부를 수 없다. 사용자에게 확인해 달라고 한다".into(),
        ),
        Grade::Off => Verdict::Deny("사용자가 이 애드온 도구를 꺼 두었다".into()),
        Grade::Read => match column {
            Human | Delegated | ScriptRead => Verdict::Call,
            Unattended if unattended => Verdict::Call,
            Unattended => Verdict::Deny(
                "사람 없이 도는 실행에서는 이 애드온 도구를 부를 수 없다(사용자가 관리 화면에서 \"사람 없이도\"를 켜야 한다)".into(),
            ),
        },
        Grade::Write => match column {
            Human | Delegated => Verdict::Card,
            ScriptRead | Unattended => Verdict::Deny(
                "바깥에 남는 애드온 동작은 스크립트나 사람 없는 실행에서 하지 않는다. Lucia가 직접(승인 카드로) 한다".into(),
            ),
        },
        Grade::Money => match column {
            Human => Verdict::Card,
            _ => Verdict::Deny(
                "돈이 오가는 애드온 동작은 사용자가 대화 중일 때만 승인 카드로 한다".into(),
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Grade as ToolGrade;

    #[test]
    fn matrix() {
        use Column::*;
        let all = [Human, Delegated, ScriptRead, Unattended];
        for c in all {
            assert!(matches!(verdict(Grade::Pending, true, c), Verdict::Deny(_)));
            assert!(matches!(verdict(Grade::Off, true, c), Verdict::Deny(_)));
        }
        assert_eq!(verdict(Grade::Read, false, Human), Verdict::Call);
        assert_eq!(verdict(Grade::Read, false, ScriptRead), Verdict::Call);
        assert!(matches!(
            verdict(Grade::Read, false, Unattended),
            Verdict::Deny(_)
        ));
        assert_eq!(verdict(Grade::Read, true, Unattended), Verdict::Call);
        assert_eq!(verdict(Grade::Write, false, Human), Verdict::Card);
        assert_eq!(verdict(Grade::Write, false, Delegated), Verdict::Card);
        assert!(matches!(
            verdict(Grade::Write, true, ScriptRead),
            Verdict::Deny(_)
        ));
        assert_eq!(verdict(Grade::Money, false, Human), Verdict::Card);
        for c in [Delegated, ScriptRead, Unattended] {
            assert!(matches!(verdict(Grade::Money, true, c), Verdict::Deny(_)));
        }
    }

    #[test]
    fn grade_changes_follow_the_declaration() {
        assert!(
            !allowed_grade(Effect::Read, Grade::Money),
            "읽기 선언에는 준비 단계가 없다"
        );
        assert!(
            allowed_grade(Effect::Write, Grade::Money),
            "쓰기는 돈으로 올릴 수 있다"
        );
        assert!(
            allowed_grade(Effect::Write, Grade::Read),
            "쓰기는 읽기로 내릴 수 있다"
        );
        assert!(
            !allowed_grade(Effect::Money, Grade::Write),
            "돈은 내리지 못한다"
        );
        assert!(!allowed_grade(Effect::Money, Grade::Read));
        assert!(allowed_grade(Effect::Money, Grade::Off));
        assert!(!allowed_grade(Effect::Read, Grade::Pending));
    }

    #[test]
    fn columns_from_run_scopes() {
        let chat = Policy::new(
            &[Group::Addons, Group::AddonReads],
            ToolGrade::ExternalWrite,
            true,
        );
        assert_eq!(column(&chat), Some(Column::Human));
        assert_eq!(
            column(&chat.for_repl()),
            Some(Column::Human),
            "Code mode는 대화 그대로"
        );
        assert_eq!(column(&chat.for_script()), Some(Column::ScriptRead));
        let task = Policy::new(
            &[Group::Addons, Group::AddonReads],
            ToolGrade::ExternalWrite,
            false,
        );
        assert_eq!(column(&task), Some(Column::Delegated));
        let briefing = Policy::new(&[Group::AddonReads], ToolGrade::LocalWrite, false);
        assert_eq!(column(&briefing), Some(Column::Unattended));
        assert_eq!(
            column(&crate::routines::script_policy()),
            Some(Column::Unattended)
        );
        assert_eq!(
            column(&Policy::new(&[Group::Memory], ToolGrade::Read, true)),
            None
        );
    }
}
