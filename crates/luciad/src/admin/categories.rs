//! 관리 화면의 카테고리와 탭(결정 0083).
//!
//! 화면을 사용자가 묻는 질문 단위의 카테고리 여덟 개로 묶고, 카테고리 안의 화면은 탭으로 둔다(깊이 두 단계).
//! 이 표가 메뉴(사이드바의 카테고리와 그 아래 화면)·홈 격자·옛 주소 넘기기·처리 뒤 돌아갈 화면의 기준이다.
//! 메뉴만을 위한 화면은 두지 않는다: 카테고리의 주소는 첫 탭의 주소다.
//!
//! - 탭의 자료는 `page`(그 자료를 주는 화면)의 처리기가 그대로 준다. 한 화면의 구역을 여러 탭이 나눠 보이는 것
//!   (어느 구역이 어느 탭에 나오나)은 화면 쪽(`web/admin/src/lib/nav.ts`의 `TAB_VIEW`)이 정한다.
//! - 화면이 통째로 옮겨 간 탭은 옛 주소를 그대로 쓴다(`/skills`, `/dreams`, `/browser` 등). 북마크와 Discord 카드의
//!   링크가 그대로 통한다. 나뉜 화면은 첫 탭이 옛 주소를 쓰고(`/work`, `/connections`), 나머지 탭만 새 주소를 받는다.
//! - 새 기능은 있는 카테고리의 탭으로 넣는다. 카테고리를 늘릴 때는 결정 문서를 남긴다.

use serde::Serialize;

use super::snapshot::Page;

/// 카테고리 안의 탭 하나.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Tab {
    /// 카테고리 안에서 유일한 이름.
    pub key: &'static str,
    pub label: &'static str,
    pub path: &'static str,
    /// 찾기 결과에 쓰는 아이콘(화면의 아이콘 목록 `web/admin/src/ui/icons.ts`의 이름).
    pub icon: &'static str,
    /// 이 탭의 자료를 주는 화면.
    pub page: Page,
    /// 카테고리의 개요: 화면 제목이 카테고리 이름 그대로다(다른 탭은 "카테고리 › 탭").
    pub overview: bool,
    /// 대상의 탭이면 그 대상(`lucia`: 에이전트 › Lucia). 메뉴에서는 카테고리의 화면 아래에 대상의 이름을 달고 따로 묶인다.
    pub object: Option<&'static str>,
}

/// 카테고리 하나. 첫 탭의 주소가 카테고리의 주소다.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Category {
    pub key: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub tabs: &'static [Tab],
}

impl Category {
    pub fn path(&self) -> &'static str {
        self.tabs[0].path
    }
}

const fn tab(
    key: &'static str,
    label: &'static str,
    path: &'static str,
    icon: &'static str,
    page: Page,
) -> Tab {
    Tab {
        key,
        label,
        path,
        icon,
        page,
        overview: false,
        object: None,
    }
}

const fn overview(path: &'static str, icon: &'static str, page: Page) -> Tab {
    Tab {
        key: "overview",
        label: "개요",
        path,
        icon,
        page,
        overview: true,
        object: None,
    }
}

const fn lucia(
    key: &'static str,
    label: &'static str,
    path: &'static str,
    icon: &'static str,
    page: Page,
) -> Tab {
    Tab {
        key,
        label,
        path,
        icon,
        page,
        overview: false,
        object: Some("lucia"),
    }
}

/// 카테고리 여덟 개(메뉴와 홈 격자의 차례).
pub const CATEGORIES: &[Category] = &[
    Category {
        key: "work",
        label: "할 일",
        icon: "tasks",
        tabs: &[
            tab("goals", "목표·작업", "/work", "tasks", Page::Work),
            tab(
                "followups",
                "후속·마감",
                "/work/followups",
                "clock",
                Page::Work,
            ),
            tab(
                "routines",
                "루틴·감시",
                "/automation",
                "repeat",
                Page::Automation,
            ),
            tab("settings", "설정", "/work/settings", "sliders", Page::Tasks),
        ],
    },
    Category {
        key: "activity",
        label: "활동",
        icon: "activity",
        tabs: &[
            tab("log", "기록", "/activity", "activity", Page::Activity),
            tab(
                "approvals",
                "승인",
                "/activity/approvals",
                "send",
                Page::Activity,
            ),
            tab("alerts", "알림", "/activity/alerts", "bell", Page::Activity),
            tab(
                "mail",
                "보낸 메일",
                "/activity/mail",
                "mail",
                Page::Activity,
            ),
            tab(
                "programs",
                "프로그램",
                "/activity/programs",
                "list",
                Page::Automation,
            ),
        ],
    },
    Category {
        key: "autonomy",
        label: "자율",
        icon: "spark",
        tabs: &[
            overview("/autonomy", "spark", Page::Autonomy),
            tab("thinking", "생각", "/thinking", "bulb", Page::Thinking),
            tab(
                "agenda",
                "숙고·의제",
                "/autonomy/agenda",
                "list",
                Page::Autonomy,
            ),
            tab(
                "zones",
                "맡은 구역",
                "/autonomy/zones",
                "flag",
                Page::Autonomy,
            ),
            tab("dreams", "꿈", "/dreams", "moon", Page::Dreams),
            tab(
                "ledger",
                "장부",
                "/autonomy/ledger",
                "archive",
                Page::Autonomy,
            ),
            tab(
                "settings",
                "설정",
                "/autonomy/settings",
                "sliders",
                Page::Autonomy,
            ),
        ],
    },
    Category {
        key: "memory",
        label: "기억",
        icon: "memory",
        tabs: &[
            tab("memory", "항목", "/memory", "memory", Page::Memory),
            tab("skills", "스킬", "/skills", "spark", Page::Skills),
            tab("lessons", "교훈", "/lessons", "bulb", Page::Dreams),
            tab("files", "파일", "/files", "archive", Page::Tasks),
        ],
    },
    Category {
        key: "agents",
        label: "에이전트",
        icon: "users",
        tabs: &[
            overview("/agents", "users", Page::Agents),
            tab("rooms", "대화방", "/rooms", "send", Page::Rooms),
            lucia("character", "캐릭터", "/character", "chat", Page::Character),
            lucia(
                "model",
                "모델·말하기",
                "/character/model",
                "sliders",
                Page::Character,
            ),
            lucia(
                "expressions",
                "이모지·스티커",
                "/expressions",
                "smile",
                Page::Expressions,
            ),
        ],
    },
    Category {
        key: "connections",
        label: "연결",
        icon: "link",
        tabs: &[
            tab(
                "channels",
                "대화 채널",
                "/connections",
                "chat",
                Page::Connections,
            ),
            tab(
                "google",
                "Google·알림",
                "/connections/google",
                "mail",
                Page::Notify,
            ),
            tab("services", "서비스", "/addons", "archive", Page::Addons),
            tab("browser", "브라우저", "/browser", "globe", Page::Browser),
            tab("logins", "로그인", "/logins", "lock", Page::Logins),
        ],
    },
    Category {
        key: "safety",
        label: "안전",
        icon: "shield",
        tabs: &[
            tab("mode", "권한 모드", "/safety", "shield", Page::Safety),
            tab("frame", "틀", "/safety/frame", "sliders", Page::Autonomy),
            tab("limits", "한도", "/safety/limits", "clock", Page::Safety),
            tab(
                "egress",
                "출구 검사",
                "/safety/egress",
                "globe",
                Page::Safety,
            ),
            tab(
                "access",
                "외부 접속",
                "/safety/access",
                "lock",
                Page::Safety,
            ),
        ],
    },
    Category {
        key: "system",
        label: "시스템",
        icon: "server",
        tabs: &[
            overview("/system", "server", Page::System),
            tab("session", "세션", "/system/session", "memory", Page::System),
            tab("usage", "사용량", "/system/usage", "activity", Page::System),
            tab(
                "routines",
                "정기 루틴",
                "/system/routines",
                "play",
                Page::System,
            ),
            tab("archive", "보관", "/system/archive", "archive", Page::Tasks),
            tab("labs", "실험 기능", "/system/labs", "spark", Page::Safety),
            tab("start", "초기 설정", "/start", "flag", Page::Start),
        ],
    },
];

/// 연결 › Google·알림(Google 동의·클라이언트 처리 뒤 돌아오는 곳).
pub const GOOGLE: &str = "/connections/google";

/// 옛 주소 → 새 주소(GET만 넘긴다. 쓰기 주소는 그대로다).
pub const MOVED: &[(&str, &str)] = &[
    ("/settings", "/safety"),
    ("/settings/notify", "/connections/google"),
    ("/settings/work", "/work/settings"),
];

/// 주소가 가리키는 카테고리와 탭. `detail`은 탭 아래의 항목 세부(`/memory/<항목>`, `/agents/<id>` 등)다.
#[derive(Debug, Clone, Copy)]
pub struct At {
    pub category: &'static Category,
    pub tab: &'static Tab,
    pub detail: bool,
}

/// 요청 경로(질의 빼고)에서 카테고리와 탭을 찾는다. 탭 주소와 같으면 그 탭, 아니면 그 화면의 탭 가운데 주소가
/// 앞머리로 맞는 가장 긴 것(항목 세부). 홈과 모르는 주소는 `None`.
pub fn resolve(path: &str, page: Page) -> Option<At> {
    let tabs = || {
        CATEGORIES
            .iter()
            .flat_map(|c| c.tabs.iter().map(move |t| (c, t)))
    };
    if let Some((category, tab)) = tabs().find(|(_, t)| t.path == path) {
        return Some(At {
            category,
            tab,
            detail: false,
        });
    }
    tabs()
        .filter(|(_, t)| {
            t.page == page && t.path != "/" && path.starts_with(&format!("{}/", t.path))
        })
        .max_by_key(|(_, t)| t.path.len())
        .or_else(|| tabs().find(|(_, t)| t.page == page && !t.overview && t.object.is_none()))
        .or_else(|| tabs().find(|(_, t)| t.page == page))
        .map(|(category, tab)| At {
            category,
            tab,
            detail: true,
        })
}

/// 처리 뒤 돌아갈 수 있는 탭 주소(정해진 목록에 있는 것만).
pub fn tab_path(path: &str) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .flat_map(|c| c.tabs.iter())
        .find(|t| t.path == path)
        .map(|t| t.path)
}

/// 화면 표(`consts.categories`)에 싣는 값.
pub fn table() -> serde_json::Value {
    serde_json::json!(
        CATEGORIES
            .iter()
            .map(|c| serde_json::json!({
                "key": c.key,
                "label": c.label,
                "icon": c.icon,
                "path": c.path(),
                "tabs": c.tabs,
            }))
            .collect::<Vec<_>>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn paths_and_keys_are_unique() {
        let mut paths = BTreeSet::new();
        let mut cats = BTreeSet::new();
        for c in CATEGORIES {
            assert!(cats.insert(c.key), "카테고리 이름이 겹친다: {}", c.key);
            let mut keys = BTreeSet::new();
            for t in c.tabs {
                assert!(paths.insert(t.path), "탭 주소가 겹친다: {}", t.path);
                assert!(
                    keys.insert(t.key),
                    "{}의 탭 이름이 겹친다: {}",
                    c.key,
                    t.key
                );
            }
        }
        assert_eq!(CATEGORIES.len(), 8, "카테고리는 여덟 개(결정 0083)");
    }

    #[test]
    fn every_page_has_a_home() {
        // 홈 말고 모든 화면은 어느 탭엔가 자료를 준다(메뉴에서 닿지 않는 화면이 없다).
        for page in Page::ALL {
            if page == Page::Overview {
                continue;
            }
            assert!(
                CATEGORIES
                    .iter()
                    .flat_map(|c| c.tabs.iter())
                    .any(|t| t.page == page),
                "{page:?}를 보이는 탭이 없다"
            );
            assert!(
                tab_path(page.path()).is_some(),
                "{page:?}의 주소({})가 탭 주소가 아니다",
                page.path()
            );
        }
    }

    #[test]
    fn moved_targets_are_tabs() {
        for (from, to) in MOVED {
            assert!(
                tab_path(to).is_some(),
                "{from} → {to}: 새 주소가 탭이 아니다"
            );
            assert!(tab_path(from).is_none(), "{from}: 옛 주소가 아직 탭이다");
        }
    }

    #[test]
    fn resolves_tabs_and_details() {
        let at = resolve("/autonomy/ledger", Page::Autonomy).unwrap();
        assert_eq!(
            (at.category.key, at.tab.key, at.detail),
            ("autonomy", "ledger", false)
        );
        let at = resolve("/memory/preferences", Page::Memory).unwrap();
        assert_eq!(
            (at.category.key, at.tab.key, at.detail),
            ("memory", "memory", true)
        );
        let at = resolve("/agents/a_x1", Page::Agents).unwrap();
        assert_eq!(
            (at.category.key, at.tab.key, at.detail),
            ("agents", "overview", true)
        );
        let at = resolve("/character/rev/3", Page::Character).unwrap();
        assert_eq!((at.category.key, at.tab.key), ("agents", "character"));
        let at = resolve("/browser/handover", Page::Browser).unwrap();
        assert_eq!(
            (at.category.key, at.tab.key, at.detail),
            ("connections", "browser", true)
        );
        assert!(resolve("/", Page::Overview).is_none());
    }
}
