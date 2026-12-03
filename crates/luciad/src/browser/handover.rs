//! 화면 넘겨받기의 입력 종류와 한도(결정 0017·0063, 결정 0080 C4). 관리 화면(`admin`의 `HandoverAct`)과
//! 접속 API(`gateway/handover.rs`의 `browser.handover.input`)가 같은 함수를 부른다.

use std::time::Duration;

use super::{FillKind, HandInput};

/// 한 번에 넣는 글의 상한(문자 수).
pub const TEXT_MAX: usize = 2000;
/// 한 번에 굴리는 양의 상한(CSS 픽셀). 넘으면 이 값으로 줄인다.
pub const SCROLL_MAX: i32 = 3000;
/// 화면 좌표의 상한(CSS 픽셀). 이보다 큰 화면은 없다.
pub const COORD_MAX: u32 = 20_000;
/// 길게 누르기의 길이(밀리초).
pub const HOLD_MIN_MS: u32 = 300;
pub const HOLD_MAX_MS: u32 = 3000;
/// 길게 누르기의 길이를 주지 않았을 때.
pub const HOLD_DEFAULT_MS: u32 = 1000;
/// 넘겨받기를 다시 15분으로 늘릴 수 있는 횟수 [제안]. 모두 60분.
pub const EXTEND_MAX: u32 = 3;
/// 관리 화면의 끌기: 시작점을 누른 뒤 끝점을 기다리는 시간.
pub const DRAG_WAIT: Duration = Duration::from_secs(60);

/// 넘겨받기에서 보낼 수 있는 키(브라우저 드라이버가 받는 이름, 단추에 적는 글).
pub const KEYS: [(&str, &str); 10] = [
    ("enter", "Enter"),
    ("tab", "Tab"),
    ("backspace", "⌫"),
    ("escape", "Esc"),
    ("up", "↑"),
    ("down", "↓"),
    ("left", "←"),
    ("right", "→"),
    ("home", "Home"),
    ("end", "End"),
];

/// 관리 화면의 누르기 방식(화면 그림을 누를 때 보내는 종류, 고르는 글).
pub const MODES: [(&str, &str); 4] = [
    ("click", "누르기"),
    ("right_click", "오른쪽 누르기"),
    ("hold", "길게 누르기"),
    ("drag", "끌기"),
];

/// 입력 하나의 칸(폼이나 JSON에서 꺼낸 그대로).
#[derive(Debug, Clone, Default)]
pub struct Fields<'a> {
    pub kind: &'a str,
    pub x: Option<u64>,
    pub y: Option<u64>,
    /// 끌기의 끝점.
    pub to_x: Option<u64>,
    pub to_y: Option<u64>,
    pub text: Option<&'a str>,
    pub key: Option<&'a str>,
    pub dy: Option<i64>,
    /// 길게 누르기의 길이.
    pub ms: Option<u64>,
    /// 저장된 값 넣기의 종류(username, password, code).
    pub fill: Option<&'a str>,
}

fn coord(v: Option<u64>) -> Option<u32> {
    v.and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v <= COORD_MAX)
}

fn point(x: Option<u64>, y: Option<u64>) -> Option<(u32, u32)> {
    Some((coord(x)?, coord(y)?))
}

/// 칸을 입력 하나로 읽는다. 한도 밖이면 사람에게 보일 까닭.
pub fn parse(f: &Fields<'_>) -> Result<HandInput, String> {
    let at = || point(f.x, f.y);
    match f.kind {
        "click" => at()
            .map(|(x, y)| HandInput::Click { x, y })
            .ok_or_else(|| "click에는 x와 y가 있어야 한다".into()),
        "right_click" => at()
            .map(|(x, y)| HandInput::RightClick { x, y })
            .ok_or_else(|| "right_click에는 x와 y가 있어야 한다".into()),
        "hold" => {
            let (x, y) = at().ok_or("hold에는 x와 y가 있어야 한다")?;
            let ms = match f.ms {
                None => HOLD_DEFAULT_MS,
                Some(ms) => u32::try_from(ms)
                    .ok()
                    .filter(|ms| (HOLD_MIN_MS..=HOLD_MAX_MS).contains(ms))
                    .ok_or_else(|| format!("ms는 {HOLD_MIN_MS}~{HOLD_MAX_MS}다"))?,
            };
            Ok(HandInput::Hold { x, y, ms })
        }
        "drag" => match (at(), point(f.to_x, f.to_y)) {
            (Some(from), Some(to)) => Ok(HandInput::Drag { from, to }),
            _ => Err("drag에는 시작점과 끝점이 있어야 한다".into()),
        },
        "text" => match f.text {
            Some(t) if !t.is_empty() && t.chars().count() <= TEXT_MAX => {
                Ok(HandInput::Text(t.to_owned()))
            }
            _ => Err(format!("text는 1~{TEXT_MAX}자다")),
        },
        "key" => match f.key {
            Some(k) if KEYS.iter().any(|(name, _)| *name == k) => Ok(HandInput::Key(k.to_owned())),
            _ => Err(format!(
                "key는 {} 가운데 하나다",
                KEYS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")
            )),
        },
        "scroll" => {
            f.dy.map(|dy| {
                HandInput::Scroll(dy.clamp(i64::from(-SCROLL_MAX), i64::from(SCROLL_MAX)) as i32)
            })
            .ok_or_else(|| "scroll에는 dy가 있어야 한다".into())
        }
        "fill" => f
            .fill
            .and_then(FillKind::parse)
            .map(HandInput::Fill)
            .ok_or_else(|| "fill은 username, password, code 가운데 하나다".into()),
        _ => Err(
            "kind는 click, right_click, hold, drag, text, key, scroll, fill 가운데 하나다".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(kind: &str) -> Fields<'_> {
        Fields {
            kind,
            ..Fields::default()
        }
    }

    #[test]
    fn parse_keeps_the_limits() {
        let click = Fields {
            x: Some(10),
            y: Some(20),
            ..kind("click")
        };
        assert_eq!(parse(&click), Ok(HandInput::Click { x: 10, y: 20 }));
        let far = Fields {
            x: Some(u64::from(COORD_MAX) + 1),
            ..click.clone()
        };
        assert!(parse(&far).is_err());
        let right = Fields {
            kind: "right_click",
            ..click.clone()
        };
        assert_eq!(parse(&right), Ok(HandInput::RightClick { x: 10, y: 20 }));
        let hold = Fields {
            kind: "hold",
            ..click.clone()
        };
        assert_eq!(
            parse(&hold),
            Ok(HandInput::Hold {
                x: 10,
                y: 20,
                ms: HOLD_DEFAULT_MS
            })
        );
        for (ms, ok) in [(299, false), (300, true), (3000, true), (3001, false)] {
            let h = Fields {
                ms: Some(ms),
                ..hold.clone()
            };
            assert_eq!(parse(&h).is_ok(), ok, "{ms}");
        }
        let drag = Fields {
            kind: "drag",
            to_x: Some(300),
            to_y: Some(20),
            ..click.clone()
        };
        assert_eq!(
            parse(&drag),
            Ok(HandInput::Drag {
                from: (10, 20),
                to: (300, 20)
            })
        );
        assert!(parse(&Fields { to_y: None, ..drag }).is_err());
        let long = "가".repeat(TEXT_MAX + 1);
        assert!(
            parse(&Fields {
                text: Some(&long),
                ..kind("text")
            })
            .is_err()
        );
        assert!(
            parse(&Fields {
                text: Some(""),
                ..kind("text")
            })
            .is_err()
        );
        assert!(
            parse(&Fields {
                text: Some("ab"),
                ..kind("text")
            })
            .is_ok()
        );
        for k in ["left", "right", "home", "end", "enter"] {
            assert_eq!(
                parse(&Fields {
                    key: Some(k),
                    ..kind("key")
                }),
                Ok(HandInput::Key(k.into()))
            );
        }
        assert!(
            parse(&Fields {
                key: Some("f5"),
                ..kind("key")
            })
            .is_err()
        );
        assert_eq!(
            parse(&Fields {
                dy: Some(99_999),
                ..kind("scroll")
            }),
            Ok(HandInput::Scroll(SCROLL_MAX))
        );
        assert_eq!(
            parse(&Fields {
                fill: Some("password"),
                ..kind("fill")
            }),
            Ok(HandInput::Fill(FillKind::Password))
        );
        assert!(
            parse(&Fields {
                fill: Some("pin"),
                ..kind("fill")
            })
            .is_err()
        );
        assert!(parse(&kind("type")).is_err());
    }
}
