//! 애드온 도구의 등급과 실행 범위(제안 addons.md 4.9). 데몬은 애드온이 말한 효과를 믿지 않고, 사용자가 관리
//! 화면에서 확정한 등급만 쓴다. 확인 전(`Pending`)인 도구는 부르지 못한다.
//!
//! | 확정 등급 | 사람이 대화 중 | 맡긴 일 | 맡긴 일의 스크립트 | 사람 없는 실행(모델) | 사람 없는 스크립트 |
//! |---|---|---|---|---|---|
//! | 읽기 + 사람 없이도 | 부른다 | 부른다 | 부른다 | 부른다 | 부른다 |
//! | 읽기 | 부른다 | 부른다 | 부른다 | 거부 | 거부 |
//! | 쓰기·돈 + 자율 + 사람 없이도 | 바로 | 바로 | 거부 | 바로 | 거부 |
//! | 쓰기·돈 + 자율 | 바로 | 바로 | 거부 | 거부 | 거부 |
//! | 쓰기 | 카드 | 카드 | 거부 | 거부 | 거부 |
//! | 돈 | 카드(모드 무관) | 거부 | 거부 | 거부 | 거부 |
//! | 확인 전·끔 | 거부 | 거부 | 거부 | 거부 | 거부 |
//!
//! "자율"(결정 0075)은 선언이 `self_limited`인 도구에만 사용자가 켠다. 카드 대신 애드온의 한도가 경계다: 애드온이 한도를
//! 넘는 것은 거절하고, 한도 밖의 동작은 `proposal.confirm`으로 카드를 청한다. 엄격 모드에서는 자율이 꺼진다. 스크립트에서는
//! 쓰기·돈을 하지 않는다 [제안: 모델이 판단하는 실행만 자율로 행동한다].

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

/// 자율로 둘 수 있는가: 한도를 선언한(`self_limited`) 도구의 쓰기·돈 등급만.
pub fn allowed_autonomy(self_limited: bool, grade: Grade) -> bool {
    self_limited && matches!(grade, Grade::Write | Grade::Money)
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
    /// 카드 없이 실행한다(자율, 결정 0075): 준비 → 데몬이 기록을 남기고 바로 실행.
    Auto,
    Deny(String),
}

/// 도구 하나에 사용자가 정한 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    /// 사람 없는 실행에서도.
    pub unattended: bool,
    /// 카드 없이(자율).
    pub autonomous: bool,
}

/// 판정. `script`는 코드가 부르는 호출(스크립트 다리·루틴 스크립트, Code mode의 프로그램은 사람이 대화 중이면 대화로 본다).
pub fn verdict(grade: Grade, flags: Flags, column: Column, script: bool) -> Verdict {
    use Column::*;
    let unattended = flags.unattended;
    if flags.autonomous && matches!(grade, Grade::Write | Grade::Money) {
        return match column {
            _ if script && column != Human => Verdict::Deny(
                "바깥에 남는 애드온 동작은 스크립트에서 하지 않는다. Lucia가 직접 판단해서 부른다".into(),
            ),
            Human | Delegated => Verdict::Auto,
            Unattended if unattended => Verdict::Auto,
            Unattended => Verdict::Deny(
                "사람 없이 도는 실행에서는 이 애드온 동작을 하지 않는다(사용자가 관리 화면에서 \"사람 없이도\"를 켜야 한다)".into(),
            ),
            ScriptRead => Verdict::Deny(
                "바깥에 남는 애드온 동작은 스크립트에서 하지 않는다. Lucia가 직접 판단해서 부른다".into(),
            ),
        };
    }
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

    fn f(unattended: bool, autonomous: bool) -> Flags {
        Flags {
            unattended,
            autonomous,
        }
    }

    #[test]
    fn matrix() {
        use Column::*;
        let v = |g, fl, c| verdict(g, fl, c, false);
        for c in [Human, Delegated, ScriptRead, Unattended] {
            assert!(matches!(
                v(Grade::Pending, f(true, true), c),
                Verdict::Deny(_)
            ));
            assert!(matches!(v(Grade::Off, f(true, true), c), Verdict::Deny(_)));
        }
        assert_eq!(v(Grade::Read, f(false, false), Human), Verdict::Call);
        assert_eq!(v(Grade::Read, f(false, false), ScriptRead), Verdict::Call);
        assert!(matches!(
            v(Grade::Read, f(false, false), Unattended),
            Verdict::Deny(_)
        ));
        assert_eq!(v(Grade::Read, f(true, false), Unattended), Verdict::Call);
        assert_eq!(v(Grade::Write, f(false, false), Human), Verdict::Card);
        assert_eq!(v(Grade::Write, f(false, false), Delegated), Verdict::Card);
        assert!(matches!(
            v(Grade::Write, f(true, false), ScriptRead),
            Verdict::Deny(_)
        ));
        assert_eq!(v(Grade::Money, f(false, false), Human), Verdict::Card);
        for c in [Delegated, ScriptRead, Unattended] {
            assert!(matches!(
                v(Grade::Money, f(true, false), c),
                Verdict::Deny(_)
            ));
        }
    }

    #[test]
    fn autonomy_matrix() {
        use Column::*;
        for g in [Grade::Write, Grade::Money] {
            assert_eq!(verdict(g, f(false, true), Human, false), Verdict::Auto);
            assert_eq!(verdict(g, f(false, true), Delegated, false), Verdict::Auto);
            assert!(
                matches!(
                    verdict(g, f(false, true), Unattended, false),
                    Verdict::Deny(_)
                ),
                "사람 없이도가 꺼져 있다"
            );
            assert_eq!(
                verdict(g, f(true, true), Unattended, false),
                Verdict::Auto,
                "루틴이 깨운 실행·브리핑"
            );
            assert!(
                matches!(
                    verdict(g, f(true, true), ScriptRead, true),
                    Verdict::Deny(_)
                ),
                "대화의 스크립트"
            );
            assert!(
                matches!(
                    verdict(g, f(true, true), Unattended, true),
                    Verdict::Deny(_)
                ),
                "루틴 스크립트"
            );
            assert_eq!(
                verdict(g, f(true, true), Human, true),
                Verdict::Auto,
                "Code mode 포그라운드는 대화"
            );
        }
        assert_eq!(
            verdict(Grade::Read, f(true, true), Unattended, true),
            Verdict::Call,
            "읽기는 그대로"
        );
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
    fn autonomy_needs_a_self_limited_write_or_money_grade() {
        assert!(allowed_autonomy(true, Grade::Money));
        assert!(allowed_autonomy(true, Grade::Write));
        assert!(
            !allowed_autonomy(false, Grade::Money),
            "한도를 선언하지 않은 도구"
        );
        assert!(!allowed_autonomy(true, Grade::Read));
        assert!(!allowed_autonomy(true, Grade::Off));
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
