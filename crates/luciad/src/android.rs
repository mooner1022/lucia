//! 안드로이드 기기의 화면 요소와 막기(결정 0073): 기기가 `ui` 명령으로 준 화면을 읽고, 동작마다 [`gate`]가 정한다.
//!
//! - **화면 요소**: 기기는 믿지 않는 쪽이다. 개수(300)·글자 수(200)·좌표를 데몬이 다시 잡고, 비밀번호 칸의 글은 기기가
//!   실어 보냈어도 버린다([`Ui::parse`]).
//! - **이름**: 요소의 이름은 글 + 설명 + 리소스 ID의 `id/` 뒤([`Node::label`]). 막기와 승인 뒤 같은 요소인지 확인하는 데 쓴다.
//! - **좌표**: 좌표로 누르면 그 점을 덮는 요소 가운데 가장 작은 누를 수 있는 요소로 본다([`resolve_point`]).
//! - **막기**: 결정 0073의 표를 한 함수([`gate`])에 둔다. 브라우저의 [`Gate`]를 그대로 쓴다. 쓰임:
//!   `Free` 그냥, `Approval` 가벼운 확인(권한 모드 해제에서 사람이 대화 중이면 묻지 않는다), `Publish` 바깥에 남는 쓰기
//!   (해제에서도 카드), `Critical` 돈(위험 표시를 단 카드), `HumanOnly` 사람이 대화 중일 때만(카드), `Forbidden` 할 수 없는 동작.
//!   모르는 것은 늘 `Approval`이다(닫는 쪽으로 기운다). 사람·권한 모드에 따른 풀이는 [`decide`]가 한다.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::browser::tools::{Gate, WRITE_WORDS};
use crate::security::Mode;

/// 한 화면의 요소 수 상한(사양 4장).
pub const MAX_NODES: usize = 300;
/// 요소의 글·설명 최대 글자 수.
const TEXT_MAX: usize = 200;
/// 좌표로 받는 값의 범위(픽셀).
const COORD_MAX: i64 = 100_000;

/// 돈이 오가는 요소의 이름에 든 말(결정 0073).
const PAY_WORDS: &[&str] = &[
    "결제",
    "구매",
    "주문",
    "송금",
    "이체",
    "충전",
    "구독",
    "선물하기",
    "후원",
    "입금",
    "출금",
    "환전",
    "기부",
    "pay",
    "buy",
    "purchase",
    "checkout",
    "subscribe",
    "order",
    "donate",
    "transfer",
];
/// 바깥에 남는 쓰기에 더하는 말(브라우저의 [`WRITE_WORDS`]에 더해).
const EXTRA_WRITE_WORDS: &[&str] = &[
    "설치",
    "제거",
    "수락",
    "차단",
    "신고",
    "install",
    "uninstall",
    "accept",
    "block",
    "report",
];
/// 사람이 대화 중일 때만 하는 요소의 이름에 든 말(로그아웃, 탈퇴, 계정 지우기). 쓰는 말 순서보다 먼저 본다
/// (`delete account`에는 쓰기 말 `delete`가 들어 있다).
const HUMAN_WORDS: &[&str] = &[
    "로그아웃",
    "탈퇴",
    "계정 삭제",
    "계정삭제",
    "logout",
    "log out",
    "log-out",
    "sign out",
    "signout",
    "sign-out",
    "delete account",
    "deleteaccount",
];
/// 이 앱이 앞에 있을 때의 누르기는 묻는다(권한 창, 앱 설치기, 설정 앱).
const SYSTEM_PACKAGES: &[&str] = &[
    "com.google.android.permissioncontroller",
    "com.android.permissioncontroller",
    "com.android.packageinstaller",
    "com.google.android.packageinstaller",
    "com.android.settings",
];
/// 비밀번호 칸으로 보는 이름(기기가 `password` 표시를 빠뜨려도 가린다).
const PASSWORD_WORDS: &[&str] = &["password", "passwd", "pwd", "비밀번호", "패스워드", "암호"];
/// 검색 칸으로 보는 말(Enter가 검색일 뿐이다).
const SEARCH_WORDS: &[&str] = &["search", "검색"];
/// 결제 화면에서 묻는 말을 되받는 단추(`결제하시겠습니까? [취소] [확인]`).
const CONFIRM_WORDS: &[&str] = &[
    "확인", "예", "네", "동의", "계속", "완료", "ok", "yes", "confirm", "continue", "agree",
];
/// 키 이름.
pub const KEYS: &[&str] = &["back", "home", "recents", "enter", "notifications"];

/// 화면 요소 하나(기기가 준 것을 다듬은 것). 좌표는 화면 픽셀이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// 이번 `ui` 답 안에서만 쓰는 기기의 ID.
    pub id: String,
    pub text: String,
    pub desc: String,
    /// 리소스 ID(`com.kakao.talk:id/send`).
    pub res: String,
    pub class: String,
    /// `[왼쪽, 위, 오른쪽, 아래]`.
    pub bounds: [i32; 4],
    pub clickable: bool,
    pub long_clickable: bool,
    pub editable: bool,
    pub focused: bool,
    pub password: bool,
    pub checked: Option<bool>,
    pub scrollable: bool,
    pub enabled: bool,
}

/// 기기가 준 화면 하나.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ui {
    /// 앞에 있는 앱의 패키지.
    pub package: String,
    pub activity: String,
    pub nodes: Vec<Node>,
    /// 요소가 많아 기기나 데몬이 잘랐다.
    pub truncated: bool,
}

/// 요소의 모습(승인 카드에 고정해 두고, 승인 뒤 화면과 견준다).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub label: String,
    pub res: String,
    pub bounds: [i32; 4],
}

fn one_line(text: &str, max: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

fn coord(v: &Value) -> Option<i32> {
    let n = v.as_i64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && f.fract() == 0.0)
            .map(|f| f as i64)
    })?;
    (-COORD_MAX..=COORD_MAX).contains(&n).then_some(n as i32)
}

impl Node {
    fn parse(v: &Value) -> Option<Self> {
        let b = v["bounds"].as_array().filter(|b| b.len() == 4)?;
        let bounds = [coord(&b[0])?, coord(&b[1])?, coord(&b[2])?, coord(&b[3])?];
        // 화면에 닿지 못하는(넓이가 없는) 요소는 누를 수도 가릴 수도 없다.
        if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
            return None;
        }
        let flag = |key: &str| v[key].as_bool().unwrap_or(false);
        let text = |key: &str| one_line(v[key].as_str().unwrap_or(""), TEXT_MAX);
        let mut node = Self {
            id: one_line(v["id"].as_str().unwrap_or(""), 40),
            text: text("text"),
            desc: text("desc"),
            res: one_line(v["res"].as_str().unwrap_or(""), 200),
            class: one_line(v["class"].as_str().unwrap_or(""), 200),
            bounds,
            clickable: flag("clickable"),
            long_clickable: flag("long_clickable"),
            editable: flag("editable"),
            focused: flag("focused"),
            password: flag("password"),
            checked: v["checked"].as_bool(),
            scrollable: flag("scrollable"),
            enabled: v["enabled"].as_bool().unwrap_or(true),
        };
        // 비밀번호 칸의 글은 기기가 실었어도 쓰지 않는다(모델에게도 승인 카드에도 가지 않는다).
        if node.is_password() {
            node.text.clear();
            node.desc.clear();
        }
        Some(node)
    }

    /// 요소의 이름: 글 + 설명 + 리소스 ID의 `id/` 뒤(같은 것은 한 번). 글 넣는 칸의 글은 내용(또는 힌트)이라 이름에 넣지
    /// 않는다: 글을 넣으면 이름이 바뀌어 같은 칸을 다시 찾지 못하고, 카드에 앞에 든 글이 이름으로 보인다.
    pub fn label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let text = if self.editable {
            ""
        } else {
            self.text.as_str()
        };
        for part in [text, self.desc.as_str(), self.res_tail()] {
            if !part.is_empty() && !parts.contains(&part) {
                parts.push(part);
            }
        }
        parts.join(" ")
    }

    /// 리소스 ID의 `id/` 뒤(`com.kakao.talk:id/send` → `send`).
    pub fn res_tail(&self) -> &str {
        self.res.rsplit_once("id/").map_or("", |(_, tail)| tail)
    }

    pub fn area(&self) -> i64 {
        i64::from(self.bounds[2] - self.bounds[0]) * i64::from(self.bounds[3] - self.bounds[1])
    }

    pub fn center(&self) -> (i32, i32) {
        (
            self.bounds[0] + (self.bounds[2] - self.bounds[0]) / 2,
            self.bounds[1] + (self.bounds[3] - self.bounds[1]) / 2,
        )
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.bounds[0] && x < self.bounds[2] && y >= self.bounds[1] && y < self.bounds[3]
    }

    /// 비밀번호 칸인가: 기기의 표시, 또는 글 넣는 칸의 이름·종류·설명이 비밀번호를 가리킨다(기기가 표시를 빠뜨려도 가린다.
    /// 글 넣는 칸이 아니면 "비밀번호 보기" 단추 같은 것이라 칸으로 보지 않는다).
    pub fn is_password(&self) -> bool {
        self.password
            || (self.editable
                && has_any(
                    &format!("{} {} {}", self.res, self.class, self.desc),
                    PASSWORD_WORDS,
                ))
    }

    /// 검색 칸인가(리소스 ID·설명·종류가 검색을 가리킨다). 칸 안의 글은 보지 않는다: 메시지에 "검색"이 들어 있다고
    /// Enter를 그냥 보내지 않게.
    pub fn is_search(&self) -> bool {
        has_any(
            &format!("{} {} {}", self.res, self.desc, self.class),
            SEARCH_WORDS,
        )
    }

    pub fn target(&self) -> Target {
        Target {
            label: self.label(),
            res: self.res.clone(),
            bounds: self.bounds,
        }
    }
}

impl Ui {
    /// 기기의 `ui` 답을 읽는다. 틀린 요소는 버리고, 300개를 넘으면 자른다.
    pub fn parse(data: &Value) -> Result<Self, String> {
        let list = data["nodes"]
            .as_array()
            .ok_or("ui 답에 nodes 목록이 없다")?;
        let mut nodes: Vec<Node> = list.iter().filter_map(Node::parse).collect();
        let truncated = data["truncated"].as_bool().unwrap_or(false) || nodes.len() > MAX_NODES;
        nodes.truncate(MAX_NODES);
        Ok(Self {
            package: one_line(data["package"].as_str().unwrap_or(""), 200),
            activity: one_line(data["activity"].as_str().unwrap_or(""), 200),
            nodes,
            truncated,
        })
    }

    /// 초점이 있는 글 칸(없으면 `None`).
    pub fn focused_field(&self) -> Option<&Node> {
        self.nodes.iter().find(|n| n.focused && n.editable)
    }

    /// 이 화면에 돈 말이 든 요소가 있는가(결제 화면으로 본다).
    pub fn mentions_payment(&self) -> bool {
        self.nodes.iter().any(|n| has_any(&n.label(), PAY_WORDS))
    }
}

/// 이 좌표를 덮는 요소 가운데 가장 작은 누를 수 있는(길게 누를 수 있는) 요소. 없으면 `None`.
/// 넓이가 같으면 나중 것(화면 순서에서 더 안쪽·위에 그려진 것).
pub fn resolve_point(ui: &Ui, x: i32, y: i32) -> Option<&Node> {
    let mut best: Option<&Node> = None;
    for n in ui
        .nodes
        .iter()
        .filter(|n| (n.clickable || n.long_clickable) && n.contains(x, y))
    {
        if best.is_none_or(|b| n.area() <= b.area()) {
            best = Some(n);
        }
    }
    best
}

/// 두 테두리가 겹치는가(넓이가 있게).
pub fn overlaps(a: [i32; 4], b: [i32; 4]) -> bool {
    intersection(a, b) > 0
}

fn intersection(a: [i32; 4], b: [i32; 4]) -> i64 {
    let w = i64::from(a[2].min(b[2]) - a[0].max(b[0]));
    let h = i64::from(a[3].min(b[3]) - a[1].max(b[1]));
    if w > 0 && h > 0 { w * h } else { 0 }
}

fn area(b: [i32; 4]) -> i64 {
    i64::from(b[2] - b[0]) * i64::from(b[3] - b[1])
}

/// 이 모습의 요소를 새 화면에서 찾는다: 리소스 ID와 이름이 같고 테두리가 겹치는 것 가운데 가장 많이 겹치는 것.
pub fn find_same<'a>(ui: &'a Ui, target: &Target) -> Option<&'a Node> {
    ui.nodes
        .iter()
        .filter(|n| n.res == target.res && n.label() == target.label)
        .filter(|n| overlaps(n.bounds, target.bounds))
        .max_by_key(|n| {
            let both = intersection(n.bounds, target.bounds);
            // 겹침 / 합친 넓이(1000분율): 같은 이름이 여럿이면 가장 같은 자리의 것.
            both * 1000 / (n.area() + area(target.bounds) - both).max(1)
        })
}

/// 같은 화면(같은 `ui` 답) 안의 같은 요소인가.
pub fn same_node(a: &Node, b: &Node) -> bool {
    a.id == b.id && a.bounds == b.bounds && a.res == b.res
}

/// 글 넣는 칸을 눌러 초점을 줄 점: 가운데, 안 되면 칸 안의 몇 곳. 그 점을 누를 때 칸이 아닌 다른 누를 수 있는 요소가 눌리면
/// 쓰지 않는다. 쓸 점이 없으면 `None`(칸 위에 다른 단추가 덮여 있다).
pub fn focus_point(ui: &Ui, field: &Node) -> Option<(i32, i32)> {
    let [l, t, r, b] = field.bounds;
    let (w, h) = (r - l, b - t);
    let (cx, cy) = field.center();
    [
        (cx, cy),
        (l + w / 4, cy),
        (l + w * 3 / 4, cy),
        (cx, t + h / 4),
        (cx, t + h * 3 / 4),
    ]
    .into_iter()
    .find(|&(x, y)| resolve_point(ui, x, y).is_none_or(|n| same_node(n, field)))
}

/// 이름이 없는 요소 안에 든 요소들의 이름(카드나 행처럼 이름 없이 누를 수 있는 요소를 가린다). 글 칸의 글·비밀번호는 뺀다.
fn contained_text(ui: &Ui, outer: &Node) -> String {
    let inside = |n: &Node| {
        n.bounds[0] >= outer.bounds[0]
            && n.bounds[1] >= outer.bounds[1]
            && n.bounds[2] <= outer.bounds[2]
            && n.bounds[3] <= outer.bounds[3]
    };
    let parts: Vec<String> = ui
        .nodes
        .iter()
        .filter(|n| !same_node(n, outer) && inside(n))
        .map(Node::label)
        .filter(|l| !l.is_empty())
        .collect();
    one_line(&parts.join(" "), 600)
}

/// 판정의 세기(큰 쪽이 더 센 판정).
pub fn rank(gate: &Gate) -> u8 {
    match gate {
        Gate::Free => 0,
        Gate::Approval(_) => 1,
        Gate::Publish(_) => 2,
        Gate::HumanOnly(_) => 3,
        Gate::Critical(_) => 4,
        Gate::Forbidden(_) => 5,
    }
}

/// 동작. 좌표는 화면 픽셀이다. 승인 카드에 그대로 고정한다(비밀번호 칸의 글은 [`Act::Type`]에 넣지 않고 따로 쥔다).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Act {
    /// 좌표 누르기. 요소 번호로 부른 것도 그 요소의 가운데 좌표다.
    Tap {
        x: i32,
        y: i32,
        #[serde(default)]
        long: bool,
    },
    /// 초점이 있는 칸의 글을 바꾼다(`append`면 뒤에 붙인다). `tap`이 있으면 먼저 그 점을 눌러 칸에 초점을 준다.
    Type {
        text: String,
        #[serde(default)]
        submit: bool,
        #[serde(default)]
        append: bool,
        #[serde(default)]
        tap: Option<(i32, i32)>,
    },
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
    },
    Key {
        key: String,
    },
    Launch {
        package: String,
    },
}

impl Act {
    /// 사람이 읽는 한 줄(글 내용은 싣지 않는다: 글자 수만).
    pub fn summary(&self) -> String {
        match self {
            Self::Tap { x, y, long: false } => format!("누르기 ({x}, {y})"),
            Self::Tap { x, y, long: true } => format!("길게 누르기 ({x}, {y})"),
            Self::Type {
                text,
                submit,
                append,
                ..
            } => format!(
                "글 넣기 {}자{}{}",
                text.chars().count(),
                if *append { " (뒤에 붙임)" } else { "" },
                if *submit { " + Enter" } else { "" }
            ),
            Self::Swipe { x1, y1, x2, y2 } => format!("스와이프 ({x1}, {y1}) → ({x2}, {y2})"),
            Self::Key { key } => format!("키 {key}"),
            Self::Launch { package } => format!("앱 열기 {package}"),
        }
    }
}

fn has_any(text: &str, words: &[&str]) -> bool {
    let t = text.to_lowercase();
    words.iter().any(|w| t.contains(w))
}

/// 동작의 판정(결정 0073의 표). `ui`는 동작 직전에 새로 읽은 화면이고, `target`은 대상으로 확인한 요소다:
/// 누르기는 누를 요소(좌표로 불렀으면 [`resolve_point`]가 찾은 것, 없으면 `None`), 글 넣기는 넣을 칸(없으면 초점 칸을
/// 찾아 넘긴다), 키 Enter는 초점 칸.
///
/// | 동작 | 판정 |
/// |---|---|
/// | 앱 열기, 뒤로·홈·최근 앱·알림 창, 위아래 스와이프 | `Free` |
/// | 돈 말(결제·구매·주문·송금…)이 이름에 든 요소 누르기, 결제 화면의 확인류 단추 | `Critical` |
/// | 로그아웃·탈퇴 요소 누르기, 비밀번호 칸에 글 넣기 | `HumanOnly` |
/// | 쓰기 말(보내기·전송·등록·게시·삭제·공유·설치·수락…)이 든 요소 누르기, Enter(검색 칸 말고) | `Publish` |
/// | 권한 창·설치기·설정 앱의 누르기, 좌표가 요소에 맞지 않는 누르기, 이름을 알 수 없는 요소 누르기, 좌우 스와이프, 칸을 모르는 글 넣기 | `Approval` |
/// | 그 밖의 요소 누르기, Enter 없이 글 넣기 | `Free` |
pub fn gate(act: &Act, ui: &Ui, target: Option<&Node>) -> Gate {
    match act {
        Act::Launch { .. } => Gate::Free,
        Act::Key { key } => match key.as_str() {
            "back" | "home" | "recents" | "notifications" => Gate::Free,
            "enter" => enter_gate(target),
            _ => Gate::Forbidden(format!("모르는 키다: {key}")),
        },
        Act::Swipe { x1, y1, x2, y2 } => {
            if (y2 - y1).abs() >= (x2 - x1).abs() {
                Gate::Free
            } else {
                Gate::Approval("좌우 스와이프는 무엇이 바뀔지 모른다".into())
            }
        }
        Act::Type { submit, tap, .. } => {
            let Some(field) = target else {
                return Gate::Approval("글을 넣을 칸을 확인하지 못했다".into());
            };
            if !field.editable {
                return Gate::Forbidden("글을 넣는 칸이 아니다".into());
            }
            if field.is_password() {
                return Gate::HumanOnly("비밀번호 칸에 글 넣기".into());
            }
            if *submit {
                return enter_gate(Some(field));
            }
            // 칸을 먼저 눌러 초점을 주는 경우(요소 번호로 부른 것)의 그 누르기: 칸의 이름은 쓰기·돈 말이 아니라 힌트인
            // 경우가 많아 따지지 않고, 권한 창·설치기·설정 앱 안이면 누르기와 같이 묻는다.
            if tap.is_some() && SYSTEM_PACKAGES.contains(&ui.package.as_str()) {
                return Gate::Approval("권한 창·앱 설치기·설정 앱의 누르기".into());
            }
            Gate::Free
        }
        Act::Tap { .. } => {
            let Some(node) = target else {
                return Gate::Approval("누르는 좌표가 화면 요소에 맞지 않는다".into());
            };
            // 이름이 없는 요소(카드·행)는 안에 든 요소들의 이름으로 본다. 그래도 없으면 무엇을 누르는지 모른다.
            let own = node.label();
            let label = if own.is_empty() {
                contained_text(ui, node)
            } else {
                own
            };
            if label.is_empty() {
                return Gate::Approval("이름이 없는 요소라 무엇을 누르는지 모른다".into());
            }
            if has_any(&label, PAY_WORDS) {
                return Gate::Critical("결제·구매·송금처럼 돈이 오가는 요소".into());
            }
            if has_any(&label, HUMAN_WORDS) {
                return Gate::HumanOnly("로그아웃·탈퇴·계정 삭제 요소".into());
            }
            if has_any(&label, WRITE_WORDS) || has_any(&label, EXTRA_WRITE_WORDS) {
                return Gate::Publish("보내기·등록·삭제·설치처럼 바깥에 남을 수 있는 요소".into());
            }
            // 돈 말이 걸린 화면에서 되받는 단추(`결제하시겠습니까? [확인]`)는 이름만으로 돈이 오가는지 알 수 없다.
            if ui.mentions_payment() && node_is_confirm(node) {
                return Gate::Critical("결제 화면으로 보이는 곳의 확인 단추".into());
            }
            if SYSTEM_PACKAGES.contains(&ui.package.as_str()) {
                return Gate::Approval("권한 창·앱 설치기·설정 앱의 누르기".into());
            }
            Gate::Free
        }
    }
}

/// Enter(`submit`, `key enter`): 검색 칸은 검색일 뿐이다. 그 밖은 무엇이 실행될지 모르고 메신저에서는 보내기다.
fn enter_gate(field: Option<&Node>) -> Gate {
    match field {
        Some(f) if f.is_search() => Gate::Free,
        Some(_) => Gate::Publish("Enter로 무엇이 실행될지 모른다(메신저에서는 보내기다)".into()),
        None => Gate::Publish("Enter를 누를 칸을 확인하지 못했다".into()),
    }
}

fn node_is_confirm(node: &Node) -> bool {
    let label = one_line(&format!("{} {}", node.text, node.desc), 60).to_lowercase();
    let label = label.trim();
    node.clickable && CONFIRM_WORDS.contains(&label)
}

/// 승인된 동작을 하기 직전에 화면을 다시 읽어 견준다: 카드에 보인 것과 같은 앱이 앞에 있고, 확인했던 요소가 같은 자리에
/// 있어야 한다. 돌려주는 값은 새 화면에서 찾은 그 요소(없으면 확인할 요소가 없었다: 같은 앱이면 된다).
///
/// - 요소를 확인했던 동작: 리소스 ID와 이름이 같고 테두리가 겹치는 요소가 있어야 한다. 좌표 누르기(`point`)는 그 좌표가
///   지금도 같은 요소에 맞아야 한다.
/// - 확인했던 요소가 없던 동작(요소에 안 맞던 좌표, 스와이프, 키): 앞에 있는 앱이 같으면 된다.
pub fn verify_after<'a>(
    ui: &'a Ui,
    package: &str,
    target: Option<&Target>,
    point: Option<(i32, i32)>,
) -> Result<Option<&'a Node>, String> {
    if ui.package != package {
        return Err(format!(
            "앞에 있는 앱이 카드를 올릴 때({}) 와 다르다({})",
            clip(package, 80),
            clip(&ui.package, 80)
        ));
    }
    let Some(target) = target else {
        return Ok(None);
    };
    let found = match point {
        Some((x, y)) => resolve_point(ui, x, y).filter(|n| {
            n.res == target.res && n.label() == target.label && overlaps(n.bounds, target.bounds)
        }),
        None => find_same(ui, target),
    };
    found
        .map(Some)
        .ok_or_else(|| format!("“{}” 요소가 그 자리에 없다", clip(&target.label, 60)))
}

/// 엄격 모드(결정 0040): 그냥 하던 누르기·글 넣기도 묻는다. 앱 열기·키·스와이프는 그대로다.
pub fn strict_gate(act: &Act, gate: Gate) -> Gate {
    if gate != Gate::Free {
        return gate;
    }
    match act {
        Act::Tap { .. } | Act::Type { .. } => {
            Gate::Approval("권한 모드가 엄격이라 누르기·입력은 묻는다".into())
        }
        _ => Gate::Free,
    }
}

/// 판정을 사람과 권한 모드에 맞게 푼 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// 바로 한다. `skipped`는 권한 모드 해제라 묻지 않은 까닭(활동 기록에 남긴다).
    Run { skipped: Option<String> },
    /// 승인 카드. `critical`이면 돈 경고를 단다.
    Ask { why: String, critical: bool },
    /// 하지 않는다(사람이 없는데 사람만 하는 동작, 할 수 없는 동작).
    Refuse(String),
}

/// 판정([`gate`])을 부른 쪽과 권한 모드에 맞게 푼다(브라우저의 풀이와 같은 틀).
///
/// - `HumanOnly`는 사람이 대화 중이면 카드, 아니면 하지 않는다.
/// - `Critical`(돈)과 `Publish`(바깥에 남는 쓰기)는 권한 모드 해제에서도 카드다(결정 0059). 돈은 사람 없는 실행도 카드다
///   (소유자가 나중에 본다).
/// - `Approval`(가벼운 확인)은 해제에서 사람이 대화 중이면 묻지 않는다. 엄격이면 그냥 하던 누르기·글 넣기도 묻는다.
pub fn decide(act: &Act, gate: Gate, mode: Mode, human: bool) -> Decision {
    let mut must = false;
    let mut critical = false;
    let gate = match gate {
        Gate::HumanOnly(why) if human => {
            must = true;
            Gate::Approval(why)
        }
        Gate::HumanOnly(why) => {
            return Decision::Refuse(format!("{why}: 사람이 대화 중일 때만 한다"));
        }
        Gate::Critical(why) => {
            must = true;
            critical = true;
            Gate::Approval(why)
        }
        Gate::Publish(why) => {
            must = true;
            Gate::Approval(why)
        }
        other => other,
    };
    let gate = if mode == Mode::Strict {
        strict_gate(act, gate)
    } else {
        gate
    };
    match gate {
        Gate::Free => Decision::Run { skipped: None },
        Gate::Forbidden(why) => Decision::Refuse(why),
        Gate::Approval(why) if mode == Mode::Open && human && !must => {
            Decision::Run { skipped: Some(why) }
        }
        // 위에서 `Approval`로 풀었다.
        Gate::Approval(why) | Gate::Publish(why) | Gate::Critical(why) | Gate::HumanOnly(why) => {
            Decision::Ask { why, critical }
        }
    }
}

/// 한 줄 요소 종류(승인 카드와 화면 목록에 보인다).
pub fn kind_ko(node: &Node) -> &'static str {
    let class = node.class.to_lowercase();
    let tail = class.rsplit(['.', '$']).next().unwrap_or("");
    if node.editable || tail.contains("edittext") {
        "입력칸"
    } else if tail.contains("button") {
        "버튼"
    } else if tail.contains("checkbox") {
        "체크"
    } else if tail.contains("switch") || tail.contains("toggle") {
        "스위치"
    } else if tail.contains("radio") {
        "선택"
    } else if tail.contains("seekbar") || tail.contains("slider") {
        "슬라이더"
    } else if tail.contains("image") {
        "그림"
    } else if tail.contains("recycler")
        || tail.contains("listview")
        || tail.contains("scrollview")
        || tail.contains("viewpager")
    {
        "목록"
    } else if tail.contains("tab") {
        "탭"
    } else if tail.contains("text") {
        "글"
    } else if node.clickable {
        "누름"
    } else {
        "요소"
    }
}

/// 화면 목록의 한 줄: `n12 [버튼] "보내기" (설명) #send 930,2150–1060,2270 누름`. 좌표는 `scale`을 곱해 보인다.
pub fn list_line(n: usize, node: &Node, scale: f64) -> String {
    let mut line = format!("n{n} [{}]", kind_ko(node));
    if !node.text.is_empty() {
        line.push_str(&format!(" \"{}\"", clip(&node.text, 60)));
    }
    if !node.desc.is_empty() && node.desc != node.text {
        line.push_str(&format!(" ({})", clip(&node.desc, 60)));
    }
    if !node.res_tail().is_empty() {
        line.push_str(&format!(" #{}", clip(node.res_tail(), 40)));
    }
    let px = |v: i32| (f64::from(v) * scale).round() as i32;
    line.push_str(&format!(
        " {},{}–{},{}",
        px(node.bounds[0]),
        px(node.bounds[1]),
        px(node.bounds[2]),
        px(node.bounds[3])
    ));
    let mut flags: Vec<&str> = Vec::new();
    if node.clickable {
        flags.push("누름");
    }
    if node.long_clickable {
        flags.push("길게");
    }
    if node.is_password() {
        flags.push("비밀번호");
    }
    match node.checked {
        Some(true) => flags.push("체크됨"),
        Some(false) => flags.push("체크 안 됨"),
        None => {}
    }
    if node.scrollable {
        flags.push("스크롤");
    }
    if node.focused {
        flags.push("초점");
    }
    if !node.enabled {
        flags.push("비활성");
    }
    if !flags.is_empty() {
        line.push(' ');
        line.push_str(&flags.join(" "));
    }
    line
}

/// 글자 수(문자) 상한으로 자른다.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
