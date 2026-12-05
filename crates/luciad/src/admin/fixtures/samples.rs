//! 시험 데이터의 상태들(스냅숏). 개편 전에는 서버가 HTML을 그리던 예전 화면의 시험이 같이 썼다(결정 0061).
//!
//! - `healthy`·`fresh`·`troubled`: 모두 정상인 상태, 막 설치한 상태, 문제가 겹친 상태(현실적인 값).
//!   초기 설정(결정 0064)은 `healthy`가 끝난 상태, `fresh`가 막 시작한 상태(안내를 끄지 않음), `troubled`가 끝나지
//!   않았는데 안내를 끈 상태다.
//! - `full`·`alt`·`open_security`: 모든 목록이 채워진 상태와 분기를 바꾼 짝. 문자열 필드마다 표지(`qz-…`, [`q`])가
//!   심겨 있어 화면에서 어느 칸이 어디에 나오는지 가려 볼 수 있다.
//!
//! 값과 순서를 바꾸면 `web/admin/fixtures`가 달라지므로 `ui_fixtures_are_current`가 실패한다.

use chrono::{DateTime, Duration, TimeZone, Utc};
use lucia_store::{
    Activity, Alert, Approval, ApprovalStatus, MemoryAuthor, MemorySection, Schedule, ScheduleKind,
    SessionRole, SessionRow, SourceState, SpendSummary,
};

use crate::addons::manifest::Effect;
use crate::addons::policy::{Grade, allowed_grade};
use crate::admin::addons::{
    AddonView, AddonsView, DeclView, SecretView, SettingView, ToolView, VersionView,
};
use crate::admin::snapshot::{
    self, AgentAttention, BackupView, CodeModeView, DiscordView, Flash, GoalView, GoogleView,
    LastRun, ProfileView, RoutineView, SetupView, Snapshot, SourceView, Tone,
};
use crate::check::Check;
use crate::discord_ctl::DiscordState;
use crate::repl::policy::Activation;

pub(super) const CSRF: &str = "csrf-fixture-0123456789";

fn kst(d: u32, h: u32, m: u32) -> DateTime<Utc> {
    chrono_tz::Asia::Seoul
        .with_ymd_and_hms(2026, 11, d, h, m, 0)
        .unwrap()
        .with_timezone(&Utc)
}

fn source(name: &str, error: Option<&str>) -> Option<SourceState> {
    Some(SourceState {
        source: name.into(),
        cursor: Some("c".into()),
        baseline_at: Some(kst(16, 17, 53)),
        checked_at: Some(kst(16, 19, 0)),
        last_error: error.map(str::to_owned),
    })
}

fn approval(id: &str, status: ApprovalStatus, summary: &str, result: Option<&str>) -> Approval {
    Approval {
        id: id.into(),
        kind: "mail_send".into(),
        payload: serde_json::json!({}),
        summary: summary.into(),
        status,
        requested_at: kst(16, 19, 7),
        expires_at: kst(17, 19, 7),
        decided_at: None,
        run_id: Some("chat-1".into()),
        conversation: Some("discord:1".into()),
        card_ref: Some("1".into()),
        result: result.map(str::to_owned),
        auto: false,
    }
}

fn act(id: i64, kind: &str, summary: &str, m: u32) -> Activity {
    Activity {
        id,
        at: kst(16, 19, m),
        kind: kind.into(),
        summary: summary.into(),
        run_id: None,
    }
}

/// 모두 연결되고 정상인 상태.
pub(in crate::admin) fn healthy() -> Snapshot {
    let now = kst(16, 19, 30);
    Snapshot {
        browser: Some(crate::admin::snapshot::BrowserView {
            sandbox: "lucia-browser".into(),
            running: false,
            idle_minutes: 10,
            sites: vec![
                crate::browser::logins::SiteStatus {
                    id: "quasarzone".into(),
                    name: "퀘이사존".into(),
                    origin: "https://quasarzone.com".into(),
                    saved: true,
                    username: Some("me".into()),
                    label: String::new(),
                    builtin: true,
                    login_host: "quasarzone.com".into(),
                    realm: Vec::new(),
                    realm_domain: None,
                    state: lucia_store::SessionState::Ok,
                    state_note: String::new(),
                    state_at: Some(now - chrono::Duration::hours(2)),
                    last_login_at: Some(now - chrono::Duration::hours(2)),
                    marked: true,
                    factors: Default::default(),
                    recipe: Some(crate::browser::logins::recipes::RecipeInfo {
                        state: lucia_store::RecipeState::Approved,
                        source: lucia_store::RecipeSource::Builtin,
                        lines: vec![
                            "① https://quasarzone.com/login 을(를) 연다".into(),
                            "② 아이디를 넣는다(이름 없는 입력칸)".into(),
                            "③ 비밀번호를 넣는다(이름 없는 비밀번호 칸)".into(),
                            "④ ‘로그인’을(를) 누른다".into(),
                            "⑤ 보이는 비밀번호 칸이 사라지면 로그인된 것으로 본다".into(),
                        ],
                        approved_at: now - chrono::Duration::days(3),
                        fail_count: 0,
                        last_ok_at: Some(now - chrono::Duration::hours(2)),
                        last_fail_at: None,
                        last_fail_note: String::new(),
                    }),
                    via: None,
                    approval_left: None,
                },
                crate::browser::logins::SiteStatus {
                    id: "www.example.com".into(),
                    name: "학교".into(),
                    origin: "https://www.example.com".into(),
                    saved: false,
                    username: Some("me2".into()),
                    label: "학교".into(),
                    builtin: false,
                    login_host: "www.example.com".into(),
                    realm: vec!["lms.example.org".into()],
                    realm_domain: Some("example.com".into()),
                    state: lucia_store::SessionState::NeedsHuman,
                    state_note: "추가 보안 확인".into(),
                    state_at: Some(now - chrono::Duration::minutes(30)),
                    last_login_at: None,
                    marked: false,
                    factors: crate::browser::logins::factors::FactorStatus {
                        factors: vec!["totp".into(), "mail".into()],
                        mail_sender: "@mail.example.com".into(),
                        totp: true,
                    },
                    recipe: Some(crate::browser::logins::recipes::RecipeInfo {
                        state: lucia_store::RecipeState::NeedsCheck,
                        source: lucia_store::RecipeSource::Lucia,
                        lines: vec![
                            "① https://www.example.com/login 을(를) 연다".into(),
                            "② ‘학교 선택’을(를) 누른다".into(),
                            "③ 비밀번호를 넣는다(로그인 폼)".into(),
                            "④ 쿠키 ‘SESSION’이(가) 있으면 로그인된 것이다".into(),
                        ],
                        approved_at: now - chrono::Duration::days(1),
                        fail_count: 2,
                        last_ok_at: None,
                        last_fail_at: Some(now - chrono::Duration::minutes(30)),
                        last_fail_note: "로그인 레시피의 2번째 단계가 맞지 않았다: ‘학교 선택’: 요소가 보이지 않는다".into(),
                    }),
                    via: None,
                    // 다른 기기의 승인을 기다리는 중(결정 0080 C4).
                    approval_left: Some(160),
                },
                // 다른 계정으로 로그인(결정 0080 C4): 그 회사 계정과 그 계정으로 들어가는 서비스.
                crate::browser::logins::SiteStatus {
                    id: "accounts.kakao.com".into(),
                    name: "카카오".into(),
                    origin: "https://accounts.kakao.com".into(),
                    saved: true,
                    username: Some("me@example.com".into()),
                    label: "카카오".into(),
                    builtin: false,
                    login_host: "accounts.kakao.com".into(),
                    realm: Vec::new(),
                    realm_domain: Some("kakao.com".into()),
                    state: lucia_store::SessionState::Ok,
                    state_note: String::new(),
                    state_at: Some(now - chrono::Duration::hours(5)),
                    last_login_at: Some(now - chrono::Duration::hours(5)),
                    marked: true,
                    factors: Default::default(),
                    recipe: None,
                    via: None,
                    approval_left: None,
                },
                crate::browser::logins::SiteStatus {
                    id: "shop.example.net".into(),
                    name: "쇼핑".into(),
                    origin: "https://shop.example.net".into(),
                    saved: true,
                    username: None,
                    label: "쇼핑".into(),
                    builtin: false,
                    login_host: "shop.example.net".into(),
                    realm: vec!["kauth.kakao.com".into()],
                    realm_domain: Some("example.net".into()),
                    state: lucia_store::SessionState::Ok,
                    state_note: String::new(),
                    state_at: Some(now - chrono::Duration::hours(1)),
                    last_login_at: Some(now - chrono::Duration::hours(1)),
                    marked: true,
                    factors: Default::default(),
                    recipe: Some(crate::browser::logins::recipes::RecipeInfo {
                        state: lucia_store::RecipeState::Approved,
                        source: lucia_store::RecipeSource::Lucia,
                        lines: vec![
                            "① https://shop.example.net/login 을(를) 연다".into(),
                            "② ‘카카오로 로그인’을(를) 누른다".into(),
                            "③ ‘동의하고 계속하기’을(를) 누른다(처음에만 나오는 화면: 5초 안에 보이지 않으면 건너뛴다)".into(),
                            "④ 쿠키 ‘SHOP_SESSION’이(가) 있으면 로그인된 것이다".into(),
                        ],
                        approved_at: now - chrono::Duration::days(2),
                        fail_count: 0,
                        last_ok_at: Some(now - chrono::Duration::hours(1)),
                        last_fail_at: None,
                        last_fail_note: String::new(),
                    }),
                    via: Some("accounts.kakao.com".into()),
                    approval_left: None,
                },
            ],
            blocked: vec!["ads.example.com".into(), "<b>x.example</b>".into()],
            recent_blocks: vec![crate::browser::proxy::Decision {
                at: now - chrono::Duration::minutes(3),
                host: "192.168.0.250.nip.io".into(),
                port: 443,
                blocked: Some("192.168.0.250.nip.io → 192.168.0.250: 사설 주소".into()),
            }],
        }),
        now,
        tz: chrono_tz::Asia::Seoul,
        discord: DiscordView {
            state: DiscordState::Connected {
                bot: "루시아 Lucia".into(),
            },
            token_set: true,
            owner: Some("123456789012345678".into()),
            notify: Some("discord:987654321098765432".into()),
            guild_calls: true,
            prefix: Some("!루시아".into()),
            content_refused: false,
            servers: Some(Ok(vec![
                lucia_channel::discord::server::Server {
                    id: 111,
                    name: "스터디".into(),
                    admin: true,
                    owner: false,
                },
                lucia_channel::discord::server::Server {
                    id: 222,
                    name: "친구들".into(),
                    admin: false,
                    owner: false,
                },
            ])),
        },
        google: GoogleView {
            has_client: true,
            connected: true,
            account: Some("me@example.com".into()),
            scopes: Some(format!(
                "{} {} {} {}",
                crate::google_auth::SCOPE_CALENDAR_READ,
                crate::google_auth::SCOPE_GMAIL_READ,
                crate::google_auth::SCOPE_GMAIL_SEND,
                crate::google_auth::SCOPE_CALENDAR_WRITE
            )),
            consent_minutes_left: None,
            sources: vec![
                SourceView {
                    label: "캘린더",
                    state: source("google-calendar", None),
                },
                SourceView {
                    label: "메일",
                    state: source("gmail", None),
                },
            ],
        },
        checks: [
            "sbx 데몬 kvm 권한",
            "Claude 로그인(sbx 시크릿)",
            "상주 샌드박스",
            "MCP 포트 허용",
            "저장소",
        ]
        .into_iter()
        .map(|name| Check {
            name,
            ok: true,
            detail: "정상".into(),
        })
        .collect(),
        checks_at: Some(kst(16, 19, 25)),
        today: SpendSummary {
            runs: 14,
            model_runs: 9,
            input_tokens: 412_330,
            output_tokens: 6_210,
            cache_tokens: 380_000,
            cost_usd: 0.192,
        },
        week: SpendSummary {
            runs: 30,
            model_runs: 18,
            input_tokens: 812_000,
            output_tokens: 12_400,
            cache_tokens: 760_000,
            cost_usd: 0.41,
        },
        schedules: vec![
            Schedule {
                id: "morning-briefing".into(),
                kind: ScheduleKind::Cron,
                spec: "30 7 * * *".into(),
                timezone: "Asia/Seoul".into(),
                action: "morning_briefing".into(),
                payload: serde_json::json!({}),
                max_delay_secs: 3600,
                next_due_at: Some(kst(17, 7, 30)),
                last_fired_at: None,
                enabled: true,
            },
            Schedule {
                id: "hourly-precheck".into(),
                kind: ScheduleKind::Cron,
                spec: "0 * * * *".into(),
                timezone: "Asia/Seoul".into(),
                action: "precheck".into(),
                payload: serde_json::json!({}),
                max_delay_secs: 1800,
                next_due_at: Some(kst(16, 20, 0)),
                last_fired_at: Some(kst(16, 19, 0)),
                enabled: true,
            },
        ],
        session: Some(SessionRow {
            id: "0a241c2a-610c-4b1b-af85-195abbac8af5".into(),
            role: SessionRole::Resident,
            sandbox: Some("lucia".into()),
            status: "active".into(),
            created_at: kst(16, 17, 23),
            last_used_at: Some(kst(16, 19, 12)),
            last_context_tokens: 27_585,
            started: true,
            cost_total_usd: 0.192,
            last_compacted_at: None,
            runs_since_compact: 11,
        }),
        memories: vec![
            lucia_store::MemoryEntry {
                slug: "preferences".into(),
                section: lucia_store::MemorySection::Me,
                title: "선호".into(),
                summary: "존댓말, 간결하게. 새 메일은 me@example.com로".into(),
                body: "- 말투: 존댓말\n- 메일 규칙은 [[mail-rules]] 참고".into(),
                revision: 7,
                created_at: kst(16, 9, 0),
                updated_at: kst(16, 19, 10),
                archived_at: None,
            },
            lucia_store::MemoryEntry {
                slug: "devices".into(),
                section: lucia_store::MemorySection::Topic,
                title: "기기 <b>".into(),
                summary: "태블릿과 휴대폰".into(),
                body: "# 휴대\n- 갤럭시 Z 폴드 7\n일반 문단".into(),
                revision: 9,
                created_at: kst(16, 9, 0),
                updated_at: kst(16, 18, 0),
                archived_at: None,
            },
        ],
        archived_memories: vec![lucia_store::MemoryEntry {
            slug: "old-trip".into(),
            section: lucia_store::MemorySection::Topic,
            title: "지난 여행 준비".into(),
            summary: "10월 부산 여행의 숙소와 기차표".into(),
            body: "- 숙소: 해운대\n- 기차: KTX 오전".into(),
            revision: 12,
            created_at: kst(16, 9, 0),
            updated_at: kst(16, 9, 30),
            archived_at: Some(kst(16, 18, 30)),
        }],
        last_remember: None,
        compact_at_tokens: Some(100_000),
        rotate_tokens: 150_000,
        backup: BackupView {
            enabled: true,
            cron: "0 4 * * *".into(),
            keep_days: 14,
            last: Some("11-16 19:20 · 8개 파일, 808 KB".into()),
        },
        alerts: vec![],
        approvals: vec![approval(
            "a1",
            ApprovalStatus::Sent,
            "메일 → me@example.com · 메일 전송 테스트",
            Some("보냄(Gmail 1a1e3d394f8f0db1)"),
        )],
        activity: vec![
            act(
                5,
                "calendar_read",
                "일정 조회 11-16 00:00 ~ 11-17 00:00 → 0건",
                12,
            ),
            act(
                4,
                "mail_read",
                "메일 읽기: AliExpress · Order confirmed",
                10,
            ),
            act(
                3,
                "mail_search",
                "메일 검색 \"aliexpress newer_than:60d\" → 8건",
                10,
            ),
            act(2, "mail_sent", "보냄(Gmail 1a1e3d394f8f0db1)", 7),
            act(
                1,
                "memory_write",
                "핵심 기억 개정 3: 사용자가 별칭 규칙을 알려 줌",
                5,
            ),
        ],
        approval_ttl_hours: 24,
        last_precheck: Some(LastRun {
            at: kst(16, 19, 0),
            ok: true,
            text: "새 변화 0건".into(),
        }),
        last_briefing: Some(LastRun {
            at: kst(16, 19, 12),
            ok: true,
            text: "브리핑을 보냄".into(),
        }),
        last_backup: Some(LastRun {
            at: kst(16, 19, 20),
            ok: true,
            text: "8개 파일, 808 KB".into(),
        }),
        last_compact: None,
        goals: Vec::new(),
        followups_open: vec![lucia_store::Followup {
            id: "followup-abc".into(),
            created_at: now - chrono::Duration::hours(3),
            due_at: now + chrono::Duration::hours(14),
            task: "치과 예약 <확정> 메일 확인".into(),
            detail: String::new(),
            conversation: None,
            run_id: None,
            origin: "chat".into(),
            status: lucia_store::FollowupStatus::Open,
            closed_at: None,
            result: None,
        }],
        followups_closed: vec![lucia_store::Followup {
            id: "followup-old".into(),
            created_at: now - chrono::Duration::days(1),
            due_at: now - chrono::Duration::hours(2),
            task: "택배 도착 확인".into(),
            detail: String::new(),
            conversation: None,
            run_id: None,
            origin: "chat".into(),
            status: lucia_store::FollowupStatus::Done,
            closed_at: Some(now - chrono::Duration::hours(2)),
            result: Some("도착했다고 알림".into()),
        }],
        tasks_open: vec![],
        tasks_closed: vec![],
        daily_cap: Some(2.5),
        weekly_cap: None,
        quiet_hours: Some("23:00-07:00".into()),
        quiet_calendar: false,
        quiet_except: String::new(),
        quiet_busy: 0,
        notice_rules: Vec::new(),
        nudges: Vec::new(),
        routine_wakes: None,
        task_channel: None,
        keep_days: None,
        watches: vec![],
        watch_now_daily: 20,
        security_mode: crate::security::Mode::Standard,
        code_mode: Default::default(),
        routines: vec![],
        scripts_sandbox: None,
        site_grants: vec![],
        egress_block: false,
        signals: Default::default(),
        clients: vec![],
        bridges: vec![],
        androids: vec![],
        gateway_binds: vec![],
        access: Default::default(),
        app: Default::default(),
        profile: ProfileView {
            name: crate::profile::DEFAULT_NAME.into(),
            name_set: false,
            avatar: None,
        },
        addons: addons_healthy(now),
        agents_attention: Vec::new(),
        task_rooms: Vec::new(),
        hub: crate::admin::hub::HubCounts {
            autonomy_paused: false,
            autonomy_spent: 0.42,
            autonomy_cap: Some(2.0),
            asks_pending: 0,
            dream_waiting: 0,
            suggestions_open: 0,
            lessons_active: 4,
            skills: 5,
            agents: 2,
            rooms_open: 1,
        },
        setup: SetupView::default(),
        expressions: None,
        images: Default::default(),
        kept_files: vec![],
        dev_cost_cap: None,
        dev_allow_hosts: String::new(),
        dev_local_roots: String::new(),
    }
}

pub(super) fn fresh() -> Snapshot {
    let mut s = healthy();
    // 막 설치했다: 자율·꿈·기억·에이전트의 개수가 모두 비어 있다(결정 0083의 요약).
    s.hub = crate::admin::hub::HubCounts::default();
    // Code mode는 꺼져 있지만 프로그램 실행기 점검이 실패했다(켜기 전에 알려 준다).
    s.code_mode.runtime_error = Some(
        "QuickJS 실행기를 시작하지 못했다(luciad repl-worker: 커널이 Landlock를 지원하지 않는다)"
            .into(),
    );
    s.browser = None;
    // 설치한 애드온이 아직 없다(설치 안내만 보인다).
    s.addons = addons_view(false, Vec::new());
    // 접속 API는 켰지만 앱 토큰도 푸시도 아직 없다(초기 설정의 앱 단계가 폼을 모두 보인다).
    s.gateway_binds = vec!["192.168.0.10:8790".parse().unwrap()];
    s.followups_open = Vec::new();
    s.followups_closed = Vec::new();
    s.daily_cap = None;
    s.quiet_hours = None;
    s.discord = DiscordView {
        state: DiscordState::NotConfigured,
        token_set: false,
        owner: None,
        notify: None,
        guild_calls: false,
        prefix: None,
        content_refused: false,
        servers: None,
    };
    s.google = GoogleView {
        has_client: false,
        connected: false,
        account: None,
        scopes: None,
        consent_minutes_left: None,
        sources: vec![
            SourceView {
                label: "캘린더",
                state: None,
            },
            SourceView {
                label: "메일",
                state: None,
            },
        ],
    };
    s.session = None;
    s.memories.clear();
    s.archived_memories.clear();
    s.approvals.clear();
    s.activity.clear();
    s.last_precheck = None;
    s.last_briefing = None;
    s.last_backup = None;
    s.today = SpendSummary::default();
    s.week = SpendSummary::default();
    s
}

/// 여러 문제가 겹친 상태: Discord 멈춤, 발송 범위 없음, 동의 진행 중, 점검 실패, 승인 대기, 못 보낸 알림.
pub(super) fn troubled() -> Snapshot {
    let mut s = healthy();
    // 자율 멈춤, 답을 기다리는 묻기, 꿈의 확인과 제안(결정 0083의 확인할 것).
    s.hub.autonomy_paused = true;
    s.hub.asks_pending = 1;
    s.hub.dream_waiting = 2;
    s.hub.suggestions_open = 1;
    s.discord.state = DiscordState::Stopped {
        reason: "토큰이 거부됐다(401)".into(),
    };
    // 소유자가 없어 대화할 곳이 없고, 초기 설정 안내는 껐다(결정 0064).
    s.discord.owner = None;
    s.discord.notify = None;
    s.setup.dismissed = true;
    // Code mode: 켜 달라고 했고 확인도 했지만 프로그램 실행기 점검이 실패해 쓸 수 없다(기록은 비어 있다).
    let why =
        "QuickJS 실행기를 시작하지 못했다(luciad repl-worker: 커널이 Landlock를 지원하지 않는다)";
    s.code_mode = CodeModeView {
        activation: Activation {
            on: false,
            requested: true,
            reason: Some(format!("프로그램 실행기를 쓸 수 없다: {why}")),
            blocked: false,
            confirmed: true,
        },
        choice: Some(true),
        config: None,
        runtime_error: Some(why.into()),
        background: 0,
        session_is_code: false,
        programs: Vec::new(),
    };
    // 애드온: 설정 파일이 껐고, 실패한 것과 검토를 기다리는 것이 있다.
    s.addons = addons_troubled(s.now);
    // 에이전트(결정 0077 단계 2): 자기 샌드박스가 없어진 에이전트 하나가 확인 필요다.
    s.agents_attention = vec![AgentAttention {
        id: "searcher".into(),
        name: "검색꾼".into(),
        reason: "샌드박스: lucia-agent-searcher이(가) 없다".into(),
    }];
    s.google.scopes = Some(crate::google_auth::SCOPE_GMAIL_READ.into());
    s.google.consent_minutes_left = Some(7);
    s.google.sources[1].state = source("gmail", Some("Gmail history: HTTP 500"));
    s.checks[1].ok = false;
    s.checks[1].detail = "로그인이 만료됐다".into();
    s.approvals.insert(
        0,
        approval(
            "p1",
            ApprovalStatus::Pending,
            "메일 → prof@example.edu · 과제 제출 확인",
            None,
        ),
    );
    s.alerts.push(Alert {
        id: 1,
        at: kst(16, 19, 0),
        text: "Discord 연결이 끊겨 브리핑을 보내지 못했습니다".into(),
        delivered: false,
    });
    s.last_backup = Some(LastRun {
        at: kst(16, 4, 0),
        ok: false,
        text: "sbx cp 실패: sandbox not found".into(),
    });
    s
}

/// 화면 테스트용 주 모델(결정 0055): 설정 파일 값은 sonnet, `picked`면 Opus를 골랐다.
pub(super) fn sample_models(picked: bool) -> crate::models::MainModel {
    let models = crate::models::MainModel::new("sonnet".into(), "sonnet".into());
    if picked {
        let store = lucia_store::Store::open_in_memory().expect("store");
        models
            .set(&store, crate::models::parse("opus"), "시험", Utc::now())
            .expect("set");
    }
    models
}

pub(super) fn q(name: &str) -> String {
    format!("qz-{name}")
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

// ---------- 시험용 데이터 ----------

/// 모든 목록이 채워지고, 문자열 필드마다 표지가 심긴 상태.
pub(super) fn full() -> Snapshot {
    let mut s = healthy();
    let now = s.now;
    s.hub.asks_pending = 1;
    s.hub.dream_waiting = 2;
    s.hub.suggestions_open = 1;
    s.hub.skills = 5;
    let h = |n: i64| now - Duration::hours(n);
    s.code_mode = code_mode_on(now);
    s.discord.state = DiscordState::Connected {
        bot: q("discord-bot"),
    };
    s.discord.owner = Some(q("discord-owner"));
    s.discord.notify = Some(q("discord-notify"));
    s.discord.prefix = Some(q("discord-prefix"));
    s.profile = ProfileView {
        name: q("profile-name"),
        name_set: true,
        avatar: Some(crate::profile::Avatar {
            id: "a_0123456789abcdef01234567".into(),
            mime: "image/png".into(),
            width: 800,
            height: 800,
            size: 123_456,
            set_at: kst(16, 18, 0),
            by: "owner".into(),
        }),
    };
    s.setup.config_path = Some(q("config-path"));
    s.google.account = Some(q("google-account"));
    s.checks = [
        ("check-a", true, "check-a-detail"),
        ("check-b", false, "check-b-detail"),
    ]
    .into_iter()
    .map(|(name, ok, detail)| crate::check::Check {
        name: leak(q(name)),
        ok,
        detail: q(detail),
    })
    .collect();
    s.last_remember = Some(LastRun {
        at: h(1),
        ok: true,
        text: q("last-remember"),
    });
    s.last_precheck = Some(LastRun {
        at: h(1),
        ok: true,
        text: q("last-precheck"),
    });
    s.last_briefing = Some(LastRun {
        at: h(1),
        ok: false,
        text: q("last-briefing"),
    });
    s.last_backup = Some(LastRun {
        at: h(1),
        ok: true,
        text: q("last-backup"),
    });
    s.last_compact = Some(LastRun {
        at: h(1),
        ok: true,
        text: q("last-compact"),
    });
    s.backup.last = Some(q("backup-last"));
    s.alerts = vec![
        lucia_store::Alert {
            id: 1,
            at: h(1),
            text: q("alert-delivered"),
            delivered: true,
        },
        lucia_store::Alert {
            id: 2,
            at: h(2),
            text: q("alert-undelivered"),
            delivered: false,
        },
    ];
    s.approvals = vec![
        approval(
            "p1",
            ApprovalStatus::Pending,
            &q("approval-pending"),
            Some(&q("approval-pending-result")),
        ),
        approval(
            "a2",
            ApprovalStatus::Sent,
            &q("approval-sent"),
            Some(&q("approval-sent-result")),
        ),
        approval("a3", ApprovalStatus::Denied, &q("approval-denied"), None),
        approval("a4", ApprovalStatus::Expired, &q("approval-expired"), None),
        approval(
            "a5",
            ApprovalStatus::Failed,
            &q("approval-failed"),
            Some(&q("approval-failed-result")),
        ),
    ];
    let kinds = [
        "mail_search",
        "mail_read",
        "calendar_read",
        "mail_sent",
        "memory_write",
        "web_search",
        "file_create",
        "approval_requested",
    ];
    s.activity = kinds
        .iter()
        .enumerate()
        .map(|(i, k)| act(i as i64 + 1, k, &q(&format!("activity-{k}")), 10 + i as u32))
        .collect();
    s.memories = vec![
        lucia_store::MemoryEntry {
            slug: q("mem-me"),
            section: MemorySection::Me,
            title: q("mem-me-title"),
            summary: q("mem-me-summary"),
            body: q("mem-me-body"),
            revision: 3,
            created_at: h(5),
            updated_at: h(1),
            archived_at: None,
        },
        lucia_store::MemoryEntry {
            slug: q("mem-topic"),
            section: MemorySection::Topic,
            title: q("mem-topic-title"),
            summary: q("mem-topic-summary"),
            body: q("mem-topic-body"),
            revision: 2,
            created_at: h(5),
            updated_at: h(2),
            archived_at: None,
        },
        lucia_store::MemoryEntry {
            slug: q("mem-area"),
            section: MemorySection::Area,
            title: q("mem-area-title"),
            summary: q("mem-area-summary"),
            body: q("mem-area-body"),
            revision: 1,
            created_at: h(5),
            updated_at: h(3),
            archived_at: None,
        },
    ];

    s.goals = vec![
        GoalView {
            goal: lucia_store::Goal {
                id: q("goal-a"),
                title: q("goal-a-title"),
                purpose: q("goal-a-purpose"),
                success: q("goal-a-success"),
                deadline: Some(now + Duration::days(3)),
                status: lucia_store::GoalStatus::Active,
                interests: q("goal-a-interests"),
                review_every_hours: 24,
                next_review_at: Some(now + Duration::hours(5)),
                conversation: None,
                created_at: h(30),
                updated_at: h(2),
                closed_at: None,
                kind: lucia_store::GoalKind::Goal,
                overrides: "{}".into(),
            },
            log: vec![lucia_store::GoalLog {
                at: h(2),
                kind: "review".into(),
                text: q("goal-a-log"),
            }],
            children: vec![
                lucia_store::GoalChild {
                    goal: q("goal-a"),
                    kind: "followup".into(),
                    child: q("goal-a-child"),
                    by_review: true,
                },
                lucia_store::GoalChild {
                    goal: q("goal-a"),
                    kind: "routine".into(),
                    child: q("goal-a-child2"),
                    by_review: false,
                },
            ],
        },
        GoalView {
            goal: lucia_store::Goal {
                id: q("goal-b"),
                title: q("goal-b-title"),
                purpose: String::new(),
                success: q("goal-b-success"),
                deadline: None,
                status: lucia_store::GoalStatus::Waiting,
                interests: String::new(),
                review_every_hours: 24,
                next_review_at: None,
                conversation: None,
                created_at: h(30),
                updated_at: h(2),
                closed_at: None,
                kind: lucia_store::GoalKind::Goal,
                overrides: "{}".into(),
            },
            log: Vec::new(),
            children: Vec::new(),
        },
        // 맡은 구역(결정 0078 A4): 끝 조건이 없고 덮어쓰기가 있다.
        GoalView {
            goal: lucia_store::Goal {
                id: q("goal-z"),
                title: q("goal-z-title"),
                purpose: q("goal-z-purpose"),
                success: String::new(),
                deadline: None,
                status: lucia_store::GoalStatus::Active,
                interests: String::new(),
                review_every_hours: 24,
                // 홈 "곧 올 일"(여섯 줄)의 있던 줄을 밀어내지 않게 뒤에 둔다.
                next_review_at: Some(now + Duration::days(3)),
                conversation: None,
                created_at: h(30),
                updated_at: h(2),
                closed_at: None,
                kind: lucia_store::GoalKind::Zone,
                overrides: r#"{"goal_create":"quiet"}"#.into(),
            },
            log: vec![lucia_store::GoalLog {
                at: h(4),
                kind: "review".into(),
                text: q("goal-z-log"),
            }],
            children: Vec::new(),
        },
        GoalView {
            goal: lucia_store::Goal {
                id: q("goal-c"),
                title: q("goal-c-title"),
                purpose: String::new(),
                success: q("goal-c-success"),
                deadline: None,
                status: lucia_store::GoalStatus::Done,
                interests: String::new(),
                review_every_hours: 24,
                next_review_at: None,
                conversation: None,
                created_at: h(30),
                updated_at: h(2),
                closed_at: Some(h(1)),
                kind: lucia_store::GoalKind::Goal,
                overrides: "{}".into(),
            },
            log: Vec::new(),
            children: Vec::new(),
        },
    ];
    let followup = |id: &str, origin: &str, task: &str| lucia_store::Followup {
        id: q(id),
        created_at: h(3),
        due_at: now + Duration::hours(6),
        task: q(task),
        detail: q(&format!("{task}-detail")),
        conversation: None,
        run_id: None,
        origin: origin.into(),
        status: lucia_store::FollowupStatus::Open,
        closed_at: None,
        result: None,
    };
    s.followups_open = vec![
        followup("fu-chat", "chat", "fu-chat-task"),
        followup("fu-briefing", "briefing", "fu-briefing-task"),
        followup("fu-user", crate::autonomy::ORIGIN_USER, "fu-user-task"),
    ];
    s.followups_closed = vec![
        lucia_store::Followup {
            status: lucia_store::FollowupStatus::Done,
            closed_at: Some(h(2)),
            result: Some(q("fu-done-result")),
            ..followup("fu-done", "chat", "fu-done-task")
        },
        lucia_store::Followup {
            status: lucia_store::FollowupStatus::Failed,
            closed_at: Some(h(2)),
            result: Some(q("fu-failed-result")),
            ..followup("fu-failed", "chat", "fu-failed-task")
        },
        lucia_store::Followup {
            status: lucia_store::FollowupStatus::Cancelled,
            closed_at: Some(h(2)),
            result: None,
            ..followup("fu-cancelled", "chat", "fu-cancelled-task")
        },
    ];
    let task =
        |id: &str, status: lucia_core::TaskStatus, thread: bool, closed: bool| lucia_store::Task {
            id: q(id),
            created_at: h(4),
            updated_at: h(1),
            title: q(&format!("{id}-title")),
            brief: q(&format!("{id}-brief")),
            status,
            initiator: lucia_core::Initiator::Human,
            source: "discord".into(),
            conversation: None,
            thread,
            session_id: None,
            run_id: None,
            result: Some(q(&format!("{id}-result"))),
            closed_at: closed.then(|| h(1)),
            kind: "general".into(),
            repo: None,
            sandbox: None,
            base: None,
            cause: String::new(),
            tainted: false,
            agent: "lucia".into(),
        };
    s.tasks_open = vec![
        // 다른 에이전트(coder)가 맡은 작업(결정 0077 단계 3): 할 일 화면이 맡은 이와 대화방 길을 보인다.
        lucia_store::Task {
            agent: "coder".into(),
            ..task("task-run", lucia_core::TaskStatus::Running, true, false)
        },
        task(
            "task-wait",
            lucia_core::TaskStatus::WaitingApproval,
            false,
            false,
        ),
    ];
    s.tasks_closed = vec![
        lucia_store::Task {
            agent: "coder".into(),
            ..task("task-done", lucia_core::TaskStatus::Done, false, true)
        },
        task("task-failed", lucia_core::TaskStatus::Failed, false, true),
    ];
    s.task_rooms = vec![
        crate::admin::snapshot::TaskRoom {
            task: q("task-run"),
            room: crate::admin::rooms::samples::RUN_ROOM.into(),
            agent_name: q("agent-coder-name"),
        },
        crate::admin::snapshot::TaskRoom {
            task: q("task-done"),
            room: crate::admin::rooms::samples::DONE_ROOM.into(),
            agent_name: q("agent-coder-name"),
        },
    ];
    s.weekly_cap = Some(10.0);
    s.quiet_calendar = true;
    s.quiet_except = q("quiet-except");
    s.quiet_busy = 2;
    s.notice_rules = vec![lucia_store::NoticeRule {
        key: q("rule-key"),
        rule: crate::attention::rule::MUTE.into(),
        label: q("rule-label"),
        created_at: h(9),
    }];
    s.nudges = vec![
        lucia_store::Nudge {
            id: q("nudge-a"),
            title: q("nudge-a-title"),
            due_at: now + Duration::days(2),
            note: q("nudge-a-note"),
            goal: None,
            stage: 0,
            status: "open".into(),
            created_at: h(9),
        },
        lucia_store::Nudge {
            id: q("nudge-b"),
            title: q("nudge-b-title"),
            due_at: now + Duration::hours(20),
            note: String::new(),
            goal: None,
            stage: 2,
            status: "open".into(),
            created_at: h(9),
        },
    ];
    s.routine_wakes = Some("12".into());
    s.task_channel = Some("1234567890123456789".into());
    s.keep_days = Some(90);
    s.dev_cost_cap = Some(3.5);
    s.dev_allow_hosts = q("dev-hosts");
    s.dev_local_roots = q("dev-roots");
    s.clients = vec![
        (
            lucia_store::Client {
                id: q("client-a"),
                name: q("client-a-name"),
                role: "app".into(),
                created_at: h(40),
                last_seen_at: Some(h(1)),
                revoked_at: None,
                scopes: vec![crate::gateway::scopes::SECURITY_MODE.into()],
                push_token: Some(q("push-token")),
                push_platform: Some("android".into()),
                push_at: Some(h(2)),
                acked_seq: 3,
                platform: None,
                owner_sender: None,
            },
            true,
        ),
        (
            lucia_store::Client {
                id: q("client-b"),
                name: q("client-b-name"),
                role: "device".into(),
                created_at: h(40),
                last_seen_at: None,
                revoked_at: None,
                scopes: vec![],
                push_token: None,
                push_platform: None,
                push_at: None,
                acked_seq: 0,
                platform: None,
                owner_sender: None,
            },
            false,
        ),
        (
            lucia_store::Client {
                id: q("client-c"),
                name: q("client-c-name"),
                role: "app".into(),
                created_at: h(40),
                last_seen_at: Some(h(20)),
                revoked_at: Some(h(10)),
                scopes: vec![],
                push_token: None,
                push_platform: None,
                push_at: None,
                acked_seq: 0,
                platform: None,
                owner_sender: None,
            },
            false,
        ),
    ];
    // 메신저 브리지(결정 0072): 보낸 사람을 이름으로만 알리는 브리지, 받지 않은 보낸 사람 둘. 안드로이드 기기(결정 0073).
    let blank = |id: &str, name: &str, role: &str, scopes: &[&str]| lucia_store::Client {
        id: q(id),
        name: q(name),
        role: role.into(),
        created_at: h(30),
        last_seen_at: Some(h(1)),
        revoked_at: None,
        scopes: scopes.iter().map(|x| (*x).to_owned()).collect(),
        push_token: None,
        push_platform: None,
        push_at: None,
        acked_seq: 0,
        platform: None,
        owner_sender: None,
    };
    s.clients.push((
        lucia_store::Client {
            platform: Some(q("bridge-platform")),
            owner_sender: Some(q("bridge-owner")),
            ..blank(
                "client-d",
                "client-d-name",
                "bridge",
                &[crate::gateway::scopes::GROUP_CALLS],
            )
        },
        true,
    ));
    s.clients.push((
        blank(
            "client-e",
            "client-e-name",
            "device",
            &[crate::gateway::scopes::ANDROID_CONTROL],
        ),
        true,
    ));
    s.bridges = vec![snapshot::BridgeView {
        client_id: q("client-d"),
        hello: Some(crate::gateway::BridgeHello {
            max_message_chars: 1000,
            markdown: false,
            files: true,
            typing: false,
            notes: false,
            link_previews: true,
            stable_identity: false,
            agent: Some(q("bridge-agent")),
        }),
        ignored: vec![
            crate::gateway::IgnoredSender {
                sender_id: q("ignored-a"),
                sender_name: Some(q("ignored-a-name")),
                room_id: q("ignored-a-room"),
                room_name: Some(q("ignored-a-room-name")),
                reason: "not_owner",
                at: h(2),
            },
            crate::gateway::IgnoredSender {
                sender_id: q("bridge-owner"),
                sender_name: None,
                room_id: q("ignored-b-room"),
                room_name: None,
                reason: "group_off",
                at: h(3),
            },
        ],
    }];
    s.androids = vec![snapshot::AndroidView {
        client_id: q("client-e"),
        hello: crate::gateway::AndroidHello {
            model: Some(q("android-model")),
            agent: Some(q("android-agent")),
            sdk: Some(34),
            screen: Some(crate::gateway::AndroidScreen {
                width: 1080,
                height: 2400,
                density: Some(2.625),
            }),
            abilities: ["info", "screen", "ui", "tap", "type", "key", "launch"]
                .map(String::from)
                .to_vec(),
        },
        seen_at: Some(h(1)),
    }];
    s.gateway_binds = vec!["192.168.0.10:8790".parse().unwrap()];
    let routine = |id: &str,
                   status: lucia_store::RoutineStatus,
                   trigger: lucia_store::Trigger,
                   script: bool| RoutineView {
        routine: lucia_store::Routine {
            id: q(id),
            name: q(&format!("{id}-name")),
            trigger,
            task: q(&format!("{id}-task")),
            script: script.then(|| q(&format!("{id}-script"))),
            tools: if script {
                vec![q(&format!("{id}-tool"))]
            } else {
                Vec::new()
            },
            input: serde_json::json!({}),
            status,
            conversation: None,
            until: None,
            next_at: None,
            created_at: h(50),
            updated_at: h(1),
            last_run_at: Some(h(1)),
            last_ok: Some(true),
            last_text: Some(q(&format!("{id}-last"))),
            runs: 7,
            wakes: 2,
            failures: if status == lucia_store::RoutineStatus::Review {
                3
            } else {
                0
            },
        },
        next: Some(now + Duration::hours(2)),
        runs: vec![
            lucia_store::RoutineRun {
                at: h(1),
                ok: true,
                woke: true,
                text: q(&format!("{id}-run-ok")),
            },
            lucia_store::RoutineRun {
                at: h(2),
                ok: false,
                woke: false,
                text: q(&format!("{id}-run-fail")),
            },
        ],
    };
    s.routines = vec![
        routine(
            "rt-active",
            lucia_store::RoutineStatus::Active,
            lucia_store::Trigger::Cron("0 9 * * *".into()),
            true,
        ),
        routine(
            "rt-paused",
            lucia_store::RoutineStatus::Paused,
            lucia_store::Trigger::Every {
                minutes: 90,
                window: Some("09:00-18:00".into()),
            },
            false,
        ),
        routine(
            "rt-review",
            lucia_store::RoutineStatus::Review,
            lucia_store::Trigger::Change("gmail".into()),
            true,
        ),
        routine(
            "rt-done",
            lucia_store::RoutineStatus::Done,
            lucia_store::Trigger::Cron("0 9 * * *".into()),
            false,
        ),
    ];
    s.scripts_sandbox = Some(q("script-sandbox"));
    let grant = |id: &str, origin: &str, login: bool, actions: bool, expires: bool| {
        lucia_store::SiteGrant {
            id: q(id),
            host: format!("{}.example.test", q(id)),
            login,
            actions,
            purpose: q(&format!("{id}-purpose")),
            origin: origin.into(),
            created_at: h(70),
            expires_at: expires.then(|| now + Duration::days(2)),
            revoked_at: None,
            uses: 4,
            last_used_at: Some(h(3)),
        }
    };
    s.site_grants = vec![
        grant("grant-chat", "chat", true, true, false),
        grant("grant-egress", "egress", false, false, true),
        grant("grant-admin", "admin", false, false, false),
        grant("grant-once", "once", false, false, true),
        grant("grant-watch", "watch", false, false, false),
        lucia_store::SiteGrant {
            revoked_at: Some(h(1)),
            ..grant("grant-revoked", "chat", false, false, false)
        },
    ];
    s.egress_block = true;
    s.signals = crate::admin::snapshot::SignalsView {
        enabled: true,
        mail_digest: false,
        weekly: true,
        evening: false,
        consistency: true,
        poll_minutes: 7,
        interests: q("signals-interests"),
        classify_daily: 40,
        wake_daily: 9,
        classify_used: 11,
        wake_used: 3,
        recent: ["now", "digest", "drop", "briefing"]
            .into_iter()
            .enumerate()
            .map(|(i, v)| lucia_store::Signal {
                id: i as i64 + 1,
                source: "gmail".into(),
                key: q(&format!("sig-key-{v}")),
                summary: q(&format!("sig-{v}-summary")),
                payload: serde_json::json!({}),
                interest: (i == 0).then(|| q("sig-interest")),
                verdict: Some(v.into()),
                reason: Some(q(&format!("sig-{v}-reason"))),
                received_at: h(i as i64 + 1),
                decided_at: None,
                woke_at: None,
            })
            .chain(std::iter::once(lucia_store::Signal {
                id: 9,
                source: "gmail".into(),
                key: q("sig-key-pending"),
                summary: q("sig-pending-summary"),
                payload: serde_json::json!({}),
                interest: None,
                verdict: None,
                reason: None,
                received_at: h(6),
                decided_at: None,
                woke_at: None,
            }))
            .collect(),
    };
    let watch =
        |id: &str, status: lucia_store::WatchStatus, mode: &str, fetcher: &str, paused: &str| {
            lucia_store::Watch {
                id: q(id),
                url: format!("https://{}.example.test/board", q(id)),
                what: q(&format!("{id}-what")),
                start_text: q(&format!("{id}-start")),
                end_text: q(&format!("{id}-end")),
                interval_minutes: 30,
                status,
                changes_in_row: 0,
                run_id: None,
                created_at: h(20),
                updated_at: h(1),
                mode: mode.into(),
                item_pattern: q(&format!("{id}-pattern")),
                include_words: q(&format!("{id}-include")),
                exclude_words: q(&format!("{id}-exclude")),
                notify: lucia_store::watch_notify::CLASSIFY.into(),
                fetcher: fetcher.into(),
                failures: 2,
                paused_reason: paused.into(),
                sent_day: String::new(),
                sent_count: 0,
            }
        };
    let watch_state = |id: &str, err: bool| SourceState {
        source: q(id),
        cursor: Some("c".into()),
        baseline_at: Some(h(5)),
        checked_at: Some(h(1)),
        last_error: err.then(|| q(&format!("{id}-error"))),
    };
    s.watches = vec![
        (
            watch(
                "w-items",
                lucia_store::WatchStatus::Active,
                lucia_store::watch_mode::ITEMS,
                lucia_store::watch_fetcher::BROWSER,
                "",
            ),
            Some(watch_state("w-items", true)),
        ),
        (
            watch(
                "w-region",
                lucia_store::WatchStatus::Paused,
                lucia_store::watch_mode::REGION,
                lucia_store::watch_fetcher::PLAIN,
                lucia_store::watch_paused::NOISE,
            ),
            Some(watch_state("w-region", false)),
        ),
        (
            watch(
                "w-login",
                lucia_store::WatchStatus::Paused,
                lucia_store::watch_mode::ITEMS,
                lucia_store::watch_fetcher::SESSION,
                lucia_store::watch_paused::LOGIN,
            ),
            None,
        ),
        (
            watch(
                "w-pending",
                lucia_store::WatchStatus::Pending,
                lucia_store::watch_mode::REGION,
                lucia_store::watch_fetcher::PLAIN,
                "",
            ),
            None,
        ),
    ];
    s.watch_now_daily = 17;
    if let Some(b) = s.browser.as_mut() {
        b.sandbox = q("browser-sandbox");
        b.running = true;
        b.sites[0].name = q("site-a-name");
        b.sites[0].origin = format!("https://{}.example.test", q("site-a"));
        b.sites[0].username = Some(q("site-a-user"));
        b.sites[1].name = q("site-b-name");
        b.sites[1].origin = format!("https://{}.example.test", q("site-b"));
        b.sites[1].username = Some(q("site-b-user"));
        b.sites[1].label = q("site-b-label");
        b.sites[1].state_note = q("site-b-state-note");
        b.sites[1].realm = vec![format!("{}.example.test", q("site-b-realm"))];
        b.blocked = vec![q("blocked-a"), q("blocked-b")];
        b.recent_blocks[0].host = q("recent-block-host");
        b.recent_blocks[0].blocked = Some(q("recent-block-why"));
    }
    s.discord.servers = Some(Ok(vec![
        lucia_channel::discord::server::Server {
            id: 111,
            name: q("server-a"),
            admin: true,
            owner: false,
        },
        lucia_channel::discord::server::Server {
            id: 222,
            name: q("server-b"),
            admin: false,
            owner: false,
        },
    ]));
    s.access = crate::admin::snapshot::AccessView {
        admin_url: Some(q("admin-url")),
        gateway_url: Some(q("gateway-url")),
        totp_enabled: true,
        totp_pending: None,
        session_external: false,
        external_blocked: true,
    };
    s.app = crate::admin::snapshot::AppView {
        // 앱으로 받으면 늘 앱 모두(`*`)다(결정 0067). 앱 하나의 ID가 저장돼 있어도 데몬이 `*`로 읽는다.
        notify_client: Some(crate::gateway::ALL_APPS.into()),
        push_preview: true,
        fcm_ready: true,
        fcm_project: Some(q("fcm-project")),
    };
    // 파일 보관함(결정 0052).
    s.kept_files = vec![lucia_store::KeptFile {
        file: lucia_store::FileRecord {
            id: "f_0a1b2c3d4e5f".into(),
            direction: "out".into(),
            conversation: None,
            name: q("kept-name"),
            mime: "image/png".into(),
            kind: "image".into(),
            size: 4096,
            sha256: "x".into(),
            rel_path: "out/x".into(),
            created_at: h(40),
            run_id: None,
        },
        title: q("kept-title"),
        note: q("kept-note"),
        kept_at: h(3),
    }];
    // 이미지 생성(결정 0046): 키가 있고, 만든 것 하나와 실패한 것 하나.
    let generated = |id: &str, status: &str, error: Option<&str>| lucia_store::GeneratedImage {
        id: id.into(),
        run_id: None,
        model: q(&format!("{id}-model")),
        quality: q(&format!("{id}-quality")),
        size: q(&format!("{id}-size")),
        background: "transparent".into(),
        prompt: q(&format!("{id}-prompt")),
        status: status.into(),
        file_id: None,
        error: error.map(q),
        input_tokens: 10,
        output_tokens: 1000,
        cost_usd: 0.03,
        created_at: h(2),
        finished_at: Some(h(2)),
        inputs: 2,
    };
    s.images = crate::admin::snapshot::ImagesView {
        key_set: true,
        daily_cap: 1.5,
        today_usd: 0.03,
        recent: vec![
            generated("img-a", "done", None),
            generated("img-b", "failed", Some("img-b-error")),
        ],
    };
    // 이모지·스티커(결정 0045): 이모지 하나, 스티커 하나, 분류 하나.
    let expression = |id: &str, kind: &str, name: &str, origin: &str| lucia_store::Expression {
        id: id.into(),
        kind: kind.into(),
        name: q(name),
        label: if kind == "emoji" {
            q(&format!("{name}-label"))
        } else {
            String::new()
        },
        description: q(&format!("{name}-description")),
        tags: vec![q(&format!("{name}-tag"))],
        category: "qzcat".into(),
        origin: origin.into(),
        created_at: h(30),
        updated_at: h(30),
        file: lucia_store::ExpressionFile {
            id: format!("x_{id}"),
            mime: "image/png".into(),
            width: 128,
            height: 128,
            size: 2048,
            animated: kind == "sticker",
            created_at: h(30),
            unlisted_at: None,
        },
    };
    s.expressions = Some(std::sync::Arc::new(crate::expressions::Catalog {
        version: "qzversion".into(),
        categories: vec![lucia_store::ExpressionCategory {
            id: "qzcat".into(),
            label: q("expr-category-label"),
            sort: 3,
            icon: Some("e_0a1b2c3d4e5f".into()),
        }],
        emoji: vec![expression("e_0a1b2c3d4e5f", "emoji", "expr-emoji", "admin")],
        stickers: vec![expression(
            "s_0a1b2c3d4e5f",
            "sticker",
            "expr-sticker",
            "agent",
        )],
    }));
    s.addons = addons_full(now);
    s.agents_attention = vec![AgentAttention {
        id: "searcher".into(),
        name: q("agent-attention-name"),
        reason: q("agent-attention-reason"),
    }];
    s
}

/// 분기를 바꾼 짝: 멈춘 Discord, 동의 중인 Google, 읽기만 있는 범위, 서버 목록 실패, 세션 없음.
pub(super) fn alt() -> Snapshot {
    let mut s = full();
    s.discord.state = DiscordState::Stopped {
        reason: q("discord-stopped"),
    };
    s.discord.content_refused = true;
    s.discord.guild_calls = false;
    s.discord.prefix = None;
    s.discord.servers = Some(Err(q("servers-error")));
    s.google.consent_minutes_left = Some(6);
    s.google.scopes = Some(crate::google_auth::SCOPE_GMAIL_READ.into());
    s.google.sources[0].state = source("google-calendar", Some(&q("source-error")));
    s.google.sources[1].state = None;
    s.session = None;
    s.compact_at_tokens = None;
    s.backup.enabled = false;
    s.egress_block = false;
    s.quiet_calendar = false;
    s.security_mode = crate::security::Mode::Strict;
    // Code mode: 관리 화면은 켜 두었지만 설정 파일이 꺼 두어 쓸 수 없다(예전 기록은 그대로 보인다).
    s.code_mode.activation = Activation {
        on: false,
        requested: true,
        reason: Some("설정 파일([code_mode] enabled)이(가) 껐다(끄기가 이긴다)".into()),
        blocked: true,
        confirmed: true,
    };
    s.code_mode.config = Some(false);
    s.code_mode.background = 0;
    s.code_mode.session_is_code = false;
    s.scripts_sandbox = None;
    s.gateway_binds = Vec::new();
    // 브리지는 주인이 비어 있고 보낸 사람을 안정된 ID로 알린다. 안드로이드 기기는 조작이 꺼져 있고 연결돼 있지 않다.
    if let Some((bridge, online)) = s.clients.iter_mut().find(|(c, _)| c.role == "bridge") {
        bridge.owner_sender = None;
        bridge.scopes.clear();
        *online = false;
    }
    if let Some(view) = s.bridges.first_mut() {
        if let Some(hello) = view.hello.as_mut() {
            hello.stable_identity = true;
            hello.markdown = true;
            hello.link_previews = false;
            hello.max_message_chars = 4000;
        }
        view.ignored = vec![crate::gateway::IgnoredSender {
            sender_id: q("ignored-c"),
            sender_name: None,
            room_id: q("ignored-c-room"),
            room_name: Some(q("ignored-c-room-name")),
            reason: "owner_unbound",
            at: kst(16, 17, 30),
        }];
    }
    if let Some((android, online)) = s
        .clients
        .iter_mut()
        .find(|(c, _)| c.role == "device" && c.name == q("client-e-name"))
    {
        android.scopes.clear();
        *online = false;
    }
    if let Some(view) = s.androids.first_mut() {
        view.seen_at = None;
    }
    s.browser = None;
    s.signals.enabled = false;
    s.checks_at = None;
    // 2단계 인증 설정 중, 푸시 없음(결정 0043).
    s.access.totp_enabled = false;
    s.access.totp_pending = Some((q("totp-secret"), q("totp-uri")));
    s.app.fcm_ready = false;
    s.app.notify_client = None;
    s.images.key_set = false;
    // 그림은 Lucia가 정했다.
    if let Some(avatar) = s.profile.avatar.as_mut() {
        avatar.by = "lucia".into();
        avatar.mime = "image/jpeg".into();
    }
    s.addons = addons_alt(s.now);
    s
}

pub(super) fn open_security() -> Snapshot {
    let mut s = full();
    s.security_mode = crate::security::Mode::Open;
    s
}

// ---------- 애드온(제안 addons.md) ----------

/// 호스트에서 설치하라고 알리는 명령(`admin/addons.rs`의 `view`가 싣는 글과 같다).
const ADDON_INSTALL_HINT: &str = "luciad addon install <디렉터리|zip> --config <설정 파일>";
const ADDON_HARDENED: &str = "Landlock full, seccomp 걸림, 새 권한 없음 걸림, 자원 한도 걸림";
const ADDON_NOT_HARDENED: &str =
    "Landlock partial, seccomp 걸림, 새 권한 없음 걸림, 자원 한도 걸림, x32 커널(실행 안 함)";

fn addons_view(disabled_by_config: bool, items: Vec<AddonView>) -> AddonsView {
    AddonsView {
        disabled_by_config,
        install_hint: ADDON_INSTALL_HINT.into(),
        items,
    }
}

/// 글: 표지가 없는 상태(`healthy`·`troubled`)에서는 실제 같은 글, 표지가 있는 상태에서는 `qz-…`.
fn text(marked: bool, plain: &str, key: &str) -> String {
    if marked { q(key) } else { plain.to_owned() }
}

fn grade_options(effect: Effect) -> Vec<(String, String)> {
    [Grade::Read, Grade::Write, Grade::Money, Grade::Off]
        .into_iter()
        .filter(|g| allowed_grade(effect, *g))
        .map(|g| (g.as_str().to_owned(), g.label().to_owned()))
        .collect()
}

/// 인자 스키마(보기 좋게 편 JSON).
fn schema(props: &[(&str, &str)], required: &[&str]) -> String {
    let properties: serde_json::Map<String, serde_json::Value> = props
        .iter()
        .map(|(k, d)| {
            (
                (*k).to_owned(),
                serde_json::json!({ "type": "string", "description": d }),
            )
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "type": "object",
        "properties": properties,
        "required": required,
    }))
    .expect("json")
}

fn decl(name: &str, description: String, effect: Effect, params: String) -> DeclView {
    DeclView {
        name: name.into(),
        description,
        effect: effect.as_str().into(),
        effect_label: effect.label().into(),
        private: true,
        params,
    }
}

fn tool(name: &str, description: String, effect: Effect, grade: Grade) -> ToolView {
    ToolView {
        name: name.into(),
        description,
        effect: effect.as_str().into(),
        effect_label: effect.label().into(),
        private: true,
        grade: grade.as_str().into(),
        grade_label: grade.label().into(),
        unattended: false,
        autonomous: false,
        can_autonomous: false,
        autonomy_paused: false,
        autonomy_held: false,
        changed: false,
        grades: grade_options(effect),
        served: true,
    }
}

fn version(id: &str, number: &str, name: String, about: String, at: DateTime<Utc>) -> VersionView {
    VersionView {
        version: number.into(),
        name,
        about,
        installed_at: at,
        reviewed_at: None,
        hash: "9f2c41d07ab3e815".into(),
        dir: format!("/home/lucia/.local/share/lucia/addons/{id}/{number}"),
        hosts: Vec::new(),
        python: None,
        tools: Vec::new(),
        settings: Vec::new(),
        secrets: Vec::new(),
        changes: Vec::new(),
    }
}

fn addon(id: &str, state: &str, state_label: &str) -> AddonView {
    AddonView {
        id: id.into(),
        enabled: false,
        active: None,
        review: None,
        previous: None,
        running_version: None,
        money_daily_max: crate::addons::MONEY_DAILY_MAX,
        state: state.into(),
        state_label: state_label.into(),
        state_detail: None,
        pid: None,
        started_at: None,
        auth: None,
        auth_detail: String::new(),
        auth_at: None,
        last_ok: None,
        last_exit: None,
        hardening: None,
        hardening_ok: false,
        log: Vec::new(),
        tools: Vec::new(),
        settings: Vec::new(),
        secrets: Vec::new(),
    }
}

fn setting(name: &str, kind: &str, label: String, about: String) -> SettingView {
    SettingView {
        name: name.into(),
        label,
        about,
        kind: kind.into(),
        value: String::new(),
        default: String::new(),
        required: false,
        options: Vec::new(),
        min: None,
        max: None,
    }
}

fn secret(name: &str, label: String, about: String, required: bool, present: bool) -> SecretView {
    SecretView {
        name: name.into(),
        label,
        about,
        required,
        present,
    }
}

fn options(list: &[(&str, &str)], marked: bool) -> Vec<(String, String)> {
    list.iter()
        .map(|(value, label)| {
            (
                (*value).to_owned(),
                text(marked, label, &format!("addon-opt-{value}")),
            )
        })
        .collect()
}

/// 토스증권 애드온(실행 중): 모든 효과의 도구(확인 전·선언이 바뀐 것 포함), 모든 종류의 설정, 있는·없는 비밀.
/// `marked`면 글마다 표지가 있고, 인증이 실패 중이며 선택 비밀이 비어 있다.
fn addon_toss(now: DateTime<Utc>, marked: bool) -> AddonView {
    let h = |n: i64| now - Duration::hours(n);
    let t = |plain: &str, key: &str| text(marked, plain, key);
    let tools = vec![
        decl(
            "toss.accounts",
            t(
                "연결된 계좌 목록과 계좌 번호를 읽는다.",
                "addon-toss-accounts",
            ),
            Effect::Read,
            schema(&[], &[]),
        ),
        decl(
            "toss.holdings",
            t(
                "보유 종목과 평가 금액·손익을 읽는다.",
                "addon-toss-holdings",
            ),
            Effect::Read,
            schema(&[("account", "계좌 번호. 비우면 기본 계좌")], &[]),
        ),
        decl(
            "toss.quote",
            t("종목의 현재가와 호가를 읽는다.", "addon-toss-quote"),
            Effect::Read,
            schema(
                &[
                    ("symbol", "종목 코드(예: 005930, NVDA)"),
                    ("depth", "호가 단계 수(1~10)"),
                ],
                &["symbol"],
            ),
        ),
        decl(
            "toss.orders",
            t(
                "미체결·체결 주문을 읽는다. 주문 결과를 모를 때 확인에 쓴다.",
                "addon-toss-orders",
            ),
            Effect::Read,
            schema(
                &[("status", "open 또는 filled"), ("symbol", "종목 코드")],
                &[],
            ),
        ),
        decl(
            "toss.order_place",
            t(
                "주문을 준비한다. 승인 카드에서 확인한 뒤에만 보낸다.",
                "addon-toss-place",
            ),
            Effect::Money,
            schema(
                &[
                    ("symbol", "종목 코드"),
                    ("side", "buy 또는 sell"),
                    ("quantity", "수량"),
                    ("price", "지정가. 비우면 시장가"),
                ],
                &["symbol", "side", "quantity"],
            ),
        ),
        decl(
            "toss.order_cancel",
            t(
                "주문을 취소한다. 취소도 포지션을 바꾸므로 돈으로 둔다.",
                "addon-toss-cancel",
            ),
            Effect::Money,
            schema(&[("order_id", "주문 번호")], &["order_id"]),
        ),
        decl(
            "toss.memo",
            t(
                "종목 옆에 남기는 메모를 쓴다(바깥에 남는다).",
                "addon-toss-memo",
            ),
            Effect::Write,
            schema(
                &[("symbol", "종목 코드"), ("text", "메모")],
                &["symbol", "text"],
            ),
        ),
        decl(
            "toss.watchlist",
            t(
                "관심 종목 목록에 종목을 더하거나 뺀다(바깥에 남는다).",
                "addon-toss-watchlist",
            ),
            Effect::Write,
            schema(
                &[("symbol", "종목 코드"), ("action", "add 또는 remove")],
                &["symbol", "action"],
            ),
        ),
        decl(
            "toss.order_modify",
            t("접수한 주문의 가격이나 수량을 바꾼다.", "addon-toss-modify"),
            Effect::Money,
            schema(
                &[
                    ("order_id", "주문 번호"),
                    ("price", "새 가격"),
                    ("quantity", "새 수량"),
                ],
                &["order_id"],
            ),
        ),
    ];
    let mut tool_views = vec![
        tool(
            "toss.accounts",
            tools[0].description.clone(),
            Effect::Read,
            Grade::Read,
        ),
        ToolView {
            unattended: true,
            ..tool(
                "toss.holdings",
                tools[1].description.clone(),
                Effect::Read,
                Grade::Read,
            )
        },
        ToolView {
            unattended: true,
            ..tool(
                "toss.quote",
                tools[2].description.clone(),
                Effect::Read,
                Grade::Read,
            )
        },
        // 아직 확인하지 않은 도구(확인 전)다.
        tool(
            "toss.orders",
            tools[3].description.clone(),
            Effect::Read,
            Grade::Pending,
        ),
        // 한도 안에서 카드 없이 실행하도록 둔 돈 도구다.
        ToolView {
            autonomous: true,
            can_autonomous: true,
            ..tool(
                "toss.order_place",
                tools[4].description.clone(),
                Effect::Money,
                Grade::Money,
            )
        },
        // 확정한 뒤 선언이 바뀌어 다시 확인해야 하는 도구다.
        ToolView {
            changed: true,
            can_autonomous: true,
            ..tool(
                "toss.order_cancel",
                tools[5].description.clone(),
                Effect::Money,
                Grade::Pending,
            )
        },
        // 쓰기 선언을 읽기로 내려 둔 도구다(비공개가 아니다). 애드온이 한도를 선언하지 않아 자율로 둘 수 없다.
        ToolView {
            private: false,
            ..tool(
                "toss.memo",
                tools[6].description.clone(),
                Effect::Write,
                Grade::Read,
            )
        },
        // 자율로 둔 쓰기 도구이고 사람 없는 실행에서도 부른다. 자율 멈춤(`full`의 표본)이면 카드로 돈다.
        ToolView {
            autonomous: true,
            can_autonomous: true,
            unattended: true,
            autonomy_held: marked,
            ..tool(
                "toss.watchlist",
                tools[7].description.clone(),
                Effect::Write,
                Grade::Write,
            )
        },
        // 자율로 두었지만 엄격 모드라 지금은 카드로 도는 돈 도구다(`full`의 표본. 엄격 모드인 `alt`는 자율인 도구가 모두 이렇다).
        ToolView {
            autonomous: true,
            can_autonomous: true,
            autonomy_paused: marked,
            ..tool(
                "toss.order_modify",
                tools[8].description.clone(),
                Effect::Money,
                Grade::Money,
            )
        },
    ];
    // 시작 인사에 없던 도구는 내주지 않는다.
    tool_views[3].served = false;
    let mut settings = vec![
        SettingView {
            value: "1".into(),
            required: true,
            ..setting(
                "account",
                "text",
                t("기본 계좌 번호", "addon-set-account"),
                t(
                    "주문과 조회에 쓸 계좌. 비우면 첫 계좌를 씁니다.",
                    "addon-set-account-about",
                ),
            )
        },
        SettingView {
            value: "1000000".into(),
            default: "1000000".into(),
            required: true,
            min: Some(0.0),
            max: Some(100_000_000.0),
            ..setting(
                "per_order_limit",
                "number",
                t("한 건 상한(원)", "addon-set-per-order"),
                t(
                    "한 번의 주문 금액이 이보다 크면 준비를 거절합니다.",
                    "addon-set-per-order-about",
                ),
            )
        },
        SettingView {
            value: "0.5".into(),
            default: "0.5".into(),
            ..setting(
                "slippage",
                "decimal",
                t("허용 가격 차이(%)", "addon-set-slippage"),
                t(
                    "시장가 주문을 준비할 때 현재가와 이만큼 벌어지면 거절합니다.",
                    "addon-set-slippage-about",
                ),
            )
        },
        SettingView {
            value: "both".into(),
            default: "both".into(),
            options: options(
                &[("kr", "국내(KRX)"), ("us", "미국"), ("both", "국내·미국")],
                marked,
            ),
            ..setting(
                "market",
                "select",
                t("시장", "addon-set-market"),
                t("주문과 시세에 쓸 시장.", "addon-set-market-about"),
            )
        },
        SettingView {
            value: "on".into(),
            default: "on".into(),
            ..setting(
                "confirm_high",
                "toggle",
                t("고액 주문은 한 번 더 묻기", "addon-set-confirm"),
                t(
                    "끄면 토스의 고액 주문 확인을 건너뜁니다.",
                    "addon-set-confirm-about",
                ),
            )
        },
        SettingView {
            value: if marked {
                q("addon-set-note-value")
            } else {
                "[토스] ".into()
            },
            ..setting(
                "note",
                "textarea",
                t("주문 메모 말머리", "addon-set-note"),
                t(
                    "주문 카드에 붙는 메모의 앞부분입니다.",
                    "addon-set-note-about",
                ),
            )
        },
    ];
    if !marked {
        settings.truncate(5);
    }
    let mut secrets = vec![
        secret(
            "app_key",
            t("앱 키", "addon-secret-key"),
            t(
                "토스증권 개발자 센터에서 받은 앱 키.",
                "addon-secret-key-about",
            ),
            true,
            true,
        ),
        secret(
            "app_secret",
            t("시크릿", "addon-secret-secret"),
            t("앱 키와 짝인 시크릿.", "addon-secret-secret-about"),
            true,
            true,
        ),
    ];
    if marked {
        secrets.push(secret(
            "webhook_key",
            q("addon-secret-hook"),
            q("addon-secret-hook-about"),
            false,
            false,
        ));
    }
    AddonView {
        enabled: true,
        active: Some(VersionView {
            reviewed_at: Some(h(70)),
            hosts: vec![
                "openapi.tossinvest.com".into(),
                "openapi-ws.tossinvest.com".into(),
            ],
            python: Some("3.12".into()),
            settings: settings.iter().map(|s| s.label.clone()).collect(),
            secrets: secrets.iter().map(|s| s.label.clone()).collect(),
            tools,
            ..version(
                "toss",
                "1.4.0",
                t("토스증권", "addon-toss-name"),
                t(
                    "토스증권 Open API로 시세·보유·주문을 다룹니다.",
                    "addon-toss-about",
                ),
                h(72),
            )
        }),
        previous: Some("1.3.2".into()),
        running_version: Some("1.4.0".into()),
        pid: Some(41_872),
        started_at: Some(h(26)),
        auth: Some(if marked { "failing" } else { "ok" }.into()),
        auth_detail: if marked {
            q("addon-toss-auth-detail")
        } else {
            String::new()
        },
        auth_at: Some(h(1)),
        last_ok: Some(h(2)),
        last_exit: Some(t("signal 15(데몬이 멈춤)", "addon-toss-last-exit")),
        hardening: Some(ADDON_HARDENED.into()),
        hardening_ok: true,
        log: if marked {
            vec![
                q("addon-toss-log-1"),
                q("addon-toss-log-2"),
                format!(
                    "{} {}",
                    q("addon-toss-log-3"),
                    "0123456789abcdef".repeat(12)
                ),
                q("addon-toss-log-4"),
            ]
        } else {
            vec![
                "토큰을 받았다(만료 3600초)".into(),
                "시세 20개를 읽었다".into(),
                "HTTP 429: 1초 뒤 다시 한다".into(),
                "토큰을 새로 받았다".into(),
            ]
        },
        money_daily_max: if marked { 5 } else { 10 },
        tools: tool_views,
        settings,
        secrets,
        ..addon("toss", "running", "도는 중")
    }
}

/// 논문 애드온: 쓰는 판 위에 업데이트(`changes` 있음)가 검토를 기다린다. `first`면 첫 설치(쓰는 판 없음).
fn addon_papers(now: DateTime<Utc>, marked: bool, first: bool) -> AddonView {
    let h = |n: i64| now - Duration::hours(n);
    let t = |plain: &str, key: &str| text(marked, plain, key);
    let decls = vec![
        decl(
            "papers.search",
            t("논문을 제목·저자로 찾는다.", "addon-papers-search"),
            Effect::Read,
            schema(&[("query", "찾을 말"), ("year", "발행 연도")], &["query"]),
        ),
        decl(
            "papers.fetch",
            t(
                "논문 한 편의 초록과 서지 정보를 읽는다.",
                "addon-papers-fetch",
            ),
            Effect::Read,
            schema(&[("id", "논문 ID")], &["id"]),
        ),
        decl(
            "papers.cite",
            t(
                "서지 정보를 인용 목록에 더한다(바깥에 남는다).",
                "addon-papers-cite",
            ),
            Effect::Write,
            schema(&[("id", "논문 ID"), ("list", "목록 이름")], &["id"]),
        ),
    ];
    let new_version = VersionView {
        hosts: vec!["api.example.org".into(), "export.example.org".into()],
        python: Some("3.12".into()),
        settings: vec![t("인용 목록 이름", "addon-papers-set")],
        secrets: vec![t("API 키", "addon-papers-secret")],
        changes: if first {
            Vec::new()
        } else {
            vec![
                "바깥 호스트 추가: export.example.org".into(),
                "도구 추가: papers.cite [쓰기(바깥에 남는다)]".into(),
                "도구 효과 바뀜: papers.fetch 읽기 → 쓰기(바깥에 남는다)".into(),
                "도구 설명·인자 바뀜(다시 확인): papers.search".into(),
                format!("비밀 칸 추가: {}", t("API 키", "addon-papers-secret")),
                q("addon-papers-change-long"),
            ]
        },
        tools: decls,
        ..version(
            "papers",
            if first { "1.0.0" } else { "2.1.0" },
            t("논문 찾기", "addon-papers-name"),
            t("논문 검색과 인용 목록을 다룹니다.", "addon-papers-about"),
            h(3),
        )
    };
    if first {
        return AddonView {
            review: Some(new_version),
            ..addon("papers", "stopped", "멈춤")
        };
    }
    let old = VersionView {
        reviewed_at: Some(h(190)),
        hosts: vec!["api.example.org".into()],
        python: Some("3.12".into()),
        tools: vec![
            decl(
                "papers.search",
                t("논문을 찾는다.", "addon-papers-old-search"),
                Effect::Read,
                schema(&[("query", "찾을 말")], &["query"]),
            ),
            decl(
                "papers.fetch",
                t("논문 한 편을 읽는다.", "addon-papers-old-fetch"),
                Effect::Read,
                schema(&[("id", "논문 ID")], &["id"]),
            ),
        ],
        ..version(
            "papers",
            "2.0.1",
            t("논문 찾기", "addon-papers-name"),
            t("논문 검색을 다룹니다.", "addon-papers-old-about"),
            h(200),
        )
    };
    AddonView {
        enabled: true,
        active: Some(old),
        review: Some(new_version),
        running_version: Some("2.0.1".into()),
        pid: Some(5_310),
        started_at: Some(h(12)),
        auth: Some("ok".into()),
        auth_at: Some(h(1)),
        last_ok: Some(h(1)),
        hardening: Some(ADDON_HARDENED.into()),
        hardening_ok: true,
        log: vec![t("검색 결과 12건", "addon-papers-log")],
        tools: vec![
            ToolView {
                private: false,
                unattended: true,
                ..tool(
                    "papers.search",
                    t("논문을 찾는다.", "addon-papers-old-search"),
                    Effect::Read,
                    Grade::Read,
                )
            },
            ToolView {
                private: false,
                ..tool(
                    "papers.fetch",
                    t("논문 한 편을 읽는다.", "addon-papers-old-fetch"),
                    Effect::Read,
                    Grade::Read,
                )
            },
        ],
        secrets: vec![secret(
            "api_key",
            t("API 키", "addon-papers-secret"),
            t("출판사 API에서 받은 키.", "addon-papers-secret-about"),
            true,
            true,
        )],
        ..addon("papers", "running", "도는 중")
    }
}

/// 날씨 애드온: 계속 죽어 다시 띄우기를 기다리거나(`failed`가 아니면), 실패로 멈췄다. 필수 비밀이 비어 있다.
fn addon_weather(now: DateTime<Utc>, marked: bool, failed: bool) -> AddonView {
    let h = |n: i64| now - Duration::hours(n);
    let t = |plain: &str, key: &str| text(marked, plain, key);
    let manifest = VersionView {
        reviewed_at: Some(h(50)),
        hosts: vec!["api.weather.example".into()],
        python: None,
        tools: vec![decl(
            "weather.now",
            t("지금 날씨를 읽는다.", "addon-weather-now"),
            Effect::Read,
            schema(&[("city", "도시 이름")], &["city"]),
        )],
        settings: vec![t("도시", "addon-weather-set")],
        secrets: vec![t("API 키", "addon-weather-secret")],
        ..version(
            "weather",
            "0.3.0",
            t("날씨", "addon-weather-name"),
            t("현재 날씨와 예보를 읽습니다.", "addon-weather-about"),
            h(52),
        )
    };
    AddonView {
        enabled: true,
        active: Some(manifest),
        state_detail: Some(if failed {
            t(
                "10분 안에 5번 죽어 멈췄다: API 키가 없다",
                "addon-weather-why",
            )
        } else {
            "10:31:05 UTC에 다시 띄운다".into()
        }),
        last_exit: Some(t("종료 코드 1", "addon-weather-exit")),
        hardening: Some(
            if failed {
                ADDON_NOT_HARDENED
            } else {
                ADDON_HARDENED
            }
            .into(),
        ),
        hardening_ok: !failed,
        log: vec![
            t("Traceback (most recent call last):", "addon-weather-log-1"),
            t("KeyError: 'api_key'", "addon-weather-log-2"),
        ],
        tools: vec![ToolView {
            private: false,
            served: false,
            ..tool(
                "weather.now",
                t("지금 날씨를 읽는다.", "addon-weather-now"),
                Effect::Read,
                Grade::Read,
            )
        }],
        settings: vec![SettingView {
            value: "서울".into(),
            required: true,
            ..setting(
                "city",
                "text",
                t("도시", "addon-weather-set"),
                t("날씨를 볼 도시.", "addon-weather-set-about"),
            )
        }],
        secrets: vec![secret(
            "api_key",
            t("API 키", "addon-weather-secret"),
            t("날씨 서비스에서 받은 키.", "addon-weather-secret-about"),
            true,
            false,
        )],
        ..if failed {
            addon("weather", "failed", "멈춤(실패)")
        } else {
            addon("weather", "backoff", "다시 띄우기를 기다리는 중")
        }
    }
}

fn addons_healthy(now: DateTime<Utc>) -> AddonsView {
    addons_view(false, vec![addon_toss(now, false)])
}

fn addons_troubled(now: DateTime<Utc>) -> AddonsView {
    addons_view(
        true,
        vec![
            addon_weather(now, false, true),
            addon_papers(now, false, true),
        ],
    )
}

fn addons_full(now: DateTime<Utc>) -> AddonsView {
    addons_view(
        false,
        vec![
            addon_toss(now, true),
            addon_papers(now, true, false),
            addon_weather(now, true, false),
        ],
    )
}

/// 분기를 바꾼 짝: 꺼진 토스(앞 판 있음), 첫 설치 검토, 실패로 멈춘 날씨.
fn addons_alt(now: DateTime<Utc>) -> AddonsView {
    let mut toss = addon_toss(now, true);
    toss.enabled = false;
    toss.state = "stopped".into();
    toss.state_label = "멈춤".into();
    toss.running_version = None;
    toss.pid = None;
    toss.started_at = None;
    toss.auth = None;
    toss.auth_detail = String::new();
    toss.auth_at = None;
    toss.hardening = None;
    toss.hardening_ok = false;
    for t in &mut toss.tools {
        t.served = false;
        // 엄격 모드(`alt`의 보안 모드)라 자율인 도구는 모두 카드로 돈다.
        t.autonomy_paused = t.autonomous;
        // 자율 멈춤도 걸려 있다(`alt`의 자율 화면과 같다): 자율인 도구는 두 까닭이 겹친다.
        t.autonomy_held = t.autonomous;
    }
    toss.secrets[0].present = false;
    addons_view(
        false,
        vec![
            toss,
            addon_papers(now, true, true),
            addon_weather(now, true, true),
        ],
    )
}

// ---------- Code mode(결정 0070) ----------

/// 켜져 있고(확인도 마쳤다) 상주 세션이 Code mode 세션이며 뒤에서 도는 프로그램이 하나 있는 상태.
fn code_mode_on(now: DateTime<Utc>) -> CodeModeView {
    CodeModeView {
        activation: Activation {
            on: true,
            requested: true,
            reason: None,
            blocked: false,
            confirmed: true,
        },
        choice: Some(true),
        config: None,
        runtime_error: None,
        background: 1,
        session_is_code: true,
        programs: code_programs(now),
    }
}

const HARDENED: &str = r#"{"landlock":"full","no_new_privs":true,"rlimits":true}"#;

/// 호출 기록 하나(`repl::CallRecord`의 JSON 꼴).
fn call(
    seq: u64,
    tool: &str,
    arg: &str,
    decision: serde_json::Value,
    ok: bool,
    result: &str,
    ms: u64,
) -> serde_json::Value {
    let mut c = serde_json::json!({
        "seq": seq, "tool": tool, "arg": arg, "ok": ok, "result": result, "ms": ms,
    });
    if let (Some(map), Some(d)) = (c.as_object_mut(), decision.as_object()) {
        map.extend(d.clone());
    }
    c
}

fn allowed() -> serde_json::Value {
    serde_json::json!({ "decision": "allowed" })
}

fn refused(kind: &str, why: &str) -> serde_json::Value {
    serde_json::json!({ "decision": kind, "why": why })
}

/// 최근 프로그램(새것부터): 뒤에서 도는 것, 끝난 것(호출이 많고 값이 긴 것, 호출이 없는 것), 예외, 시간 초과, 멈춤.
fn code_programs(now: DateTime<Utc>) -> Vec<lucia_store::ReplProgram> {
    let m = |n: i64| now - Duration::minutes(n);
    let program =
        |id: &str, started: DateTime<Utc>, status: &str, code: &str| lucia_store::ReplProgram {
            id: id.into(),
            run_id: "chat-1".into(),
            started_at: started,
            finished_at: None,
            status: status.into(),
            background: false,
            code: code.into(),
            calls: "[]".into(),
            value: None,
            value_chars: None,
            error: None,
            duration_ms: None,
            hardening: Some(HARDENED.into()),
        };

    // 1. 뒤에서 도는 프로그램(호출 기록은 끝난 뒤에 남는다).
    let mut watching = program(
        "prog-7e1c4a90",
        m(12),
        "running",
        r#"// 새 공지가 올라올 때까지 5분마다 확인하고, 올라오면 제목만 돌려준다.
const seen = new Set();
for (let round = 0; round < 24; round++) {
  const board = await tools.browser_read({ url: 'https://lms.example.edu/course/1042/notices' });
  const fresh = board.items.filter((item) => !seen.has(item.id));
  if (fresh.length > 0) {
    fresh.forEach((item) => seen.add(item.id));
    return fresh.map((item) => item.title);
  }
  await sleep(5 * 60 * 1000);
}
null"#,
    );
    watching.background = true;

    // 2. 끝났다: 여러 도구를 묶었고, 하나는 거부됐고 하나는 실패했다. 값이 길어 잘렸다.
    let mut digest = program(
        "prog-3b92f6d1",
        m(47),
        "done",
        r#"// 지난 7일 안에 온 과제 관련 메일을 모아 일정과 겹치는 마감만 추린다.
const threads = await tools.mail_search({ query: '과제 OR 제출 OR 마감', newer_than: '7d', max: 20 });
const events = await tools.calendar_read({ days: 14 });
const due = [];
for (const thread of threads.items) {
  const mail = await tools.mail_read({ id: thread.id });
  const match = /(\d{1,2})월\s*(\d{1,2})일/.exec(mail.body);
  if (!match) continue;
  const clash = events.items.find((e) => e.start.startsWith(`2026-${match[1].padStart(2, '0')}-${match[2].padStart(2, '0')}`));
  due.push({ subject: mail.subject, from: mail.from, due: `${match[1]}/${match[2]}`, clash: clash ? clash.title : null });
}
const note = await $`wc -c ${'/workspace/notes/due.md'}`;
await write('/workspace/notes/due.md', due.map((d) => `- ${d.due} ${d.subject} (${d.from})`).join('\n'));
due.sort((a, b) => a.due.localeCompare(b.due));
due"#,
    );
    digest.finished_at = Some(m(47) + Duration::milliseconds(8_420));
    digest.duration_ms = Some(8_420);
    digest.calls = serde_json::json!([
        call(
            1,
            "mail_search",
            "과제 OR 제출 OR 마감 newer_than=7d",
            allowed(),
            true,
            "1832자",
            640
        ),
        call(
            2,
            "calendar_read",
            "days=14",
            allowed(),
            true,
            "2410자",
            380
        ),
        call(
            3,
            "mail_read",
            "id=18f3a2c9d0e1",
            allowed(),
            true,
            "5120자",
            410
        ),
        call(
            4,
            "mail_read",
            "id=18f3a2c9d0e2",
            allowed(),
            true,
            "3377자",
            395
        ),
        call(
            5,
            "mail_read",
            "id=18f3a2c9d0e3",
            allowed(),
            false,
            "메일을 찾지 못했다(이미 지워졌을 수 있다)",
            120
        ),
        call(
            6,
            "Bash",
            "wc -c /workspace/notes/due.md",
            allowed(),
            false,
            "wc: /workspace/notes/due.md: No such file or directory",
            210
        ),
        call(
            7,
            "Write",
            "/workspace/notes/due.md",
            refused(
                "denied",
                "실행 범위 밖이다: /workspace/notes에는 쓸 수 없다"
            ),
            false,
            "실행 범위 밖이다",
            4
        ),
    ])
    .to_string();
    let long_value = "[{\"subject\":\"[데이터구조] 3주차 과제 제출 안내\",\"from\":\"prof@example.edu\",\"due\":\"11/21\",\"clash\":\"동아리 모임\"},".repeat(12);
    digest.value_chars = Some(long_value.chars().count() as i64 * 3);
    digest.value = Some(long_value);

    // 3. 예외로 끝났다.
    let mut broken = program(
        "prog-a04d58e2",
        m(130),
        "error",
        r#"const result = await tools.web_search({ query: '2026학년도 2학기 수강신청 일정' });
const first = result.items[0];
first.snippet.slice(0, 200)"#,
    );
    broken.finished_at = Some(m(130) + Duration::milliseconds(1_150));
    broken.duration_ms = Some(1_150);
    broken.calls = serde_json::json!([call(
        1,
        "web_search",
        "2026학년도 2학기 수강신청 일정",
        allowed(),
        true,
        "0자",
        1_020
    )])
    .to_string();
    broken.error = Some("TypeError: Cannot read properties of undefined (reading 'snippet')\n    at <eval> (program.js:3)".into());

    // 4. 시간 초과로 멈췄다: 훅이 시간 안에 끝나지 않은 호출이 있다.
    let mut slow = program(
        "prog-5c6e0b37",
        m(260),
        "timeout",
        r#"const out = [];
for (const host of ['a.example.edu', 'b.example.edu', 'c.example.edu']) {
  out.push(await $`curl -s -m 20 ${'https://' + host + '/status'}`);
}
out"#,
    );
    slow.finished_at = Some(m(260) + Duration::seconds(65));
    slow.duration_ms = Some(65_000);
    slow.calls = serde_json::json!([
        call(
            1,
            "Bash",
            "curl -s -m 20 https://a.example.edu/status",
            allowed(),
            true,
            "412자",
            18_300
        ),
        call(
            2,
            "Bash",
            "curl -s -m 20 https://b.example.edu/status",
            refused("hook_incomplete", "훅이 30초 안에 끝나지 않았다"),
            false,
            "훅이 30초 안에 끝나지 않았다",
            30_000
        ),
    ])
    .to_string();
    slow.error = Some("TimeoutError: 프로그램이 60초 안에 끝나지 않았다".into());
    slow.hardening = Some(r#"{"landlock":"partial","no_new_privs":true,"rlimits":true}"#.into());

    // 5. 호출 없이 끝났다.
    let mut tiny = program(
        "prog-91d7c3a5",
        m(300),
        "done",
        "[1, 2, 3].map((n) => n * 2).join(', ')",
    );
    tiny.finished_at = Some(m(300) + Duration::milliseconds(35));
    tiny.duration_ms = Some(35);
    tiny.value = Some("2, 4, 6".into());
    tiny.value_chars = Some(7);

    // 6. 데몬이 다시 떠서 멈췄다(시간만 남았고 걸린 시간은 기록이 없다). 훅이 막은 호출이 있다.
    let mut cut = program(
        "prog-e2f8a617",
        m(1_500),
        "aborted",
        "await tools.mail_send({ to: 'prof@example.edu', subject: '문의', body: '…' })",
    );
    cut.finished_at = Some(m(1_500) + Duration::seconds(40));
    cut.error = Some("데몬이 다시 떠 멈췄다".into());
    cut.calls = serde_json::json!([call(
        1,
        "mail_send",
        "prof@example.edu",
        refused("hook_failed", "훅이 잘못된 출력을 냈다"),
        false,
        "훅이 잘못된 출력을 냈다",
        90
    )])
    .to_string();
    cut.hardening = None;

    vec![watching, digest, broken, slow, tiny, cut]
}

// ---------- 화면에 곁들이는 값 ----------

pub(super) fn flash_sample() -> Flash {
    Flash {
        tone: Tone::Ok,
        text: q("flash-text"),
    }
}

pub(super) fn memory_revision(
    id: i64,
    author: MemoryAuthor,
    run: Option<&str>,
    action: lucia_store::MemoryAction,
    s: &Snapshot,
) -> lucia_store::MemoryRevision {
    lucia_store::MemoryRevision {
        id,
        slug: q("mem-me"),
        at: s.now,
        author,
        run_id: run.map(str::to_owned),
        reason: q(&format!("memrev-{id}-reason")),
        action,
        section: MemorySection::Me,
        title: q(&format!("memrev-{id}-title")),
        summary: q(&format!("memrev-{id}-summary")),
        body: q(&format!("memrev-{id}-body")),
    }
}

pub(super) fn skill_samples() -> Vec<lucia_store::Skill> {
    use lucia_store::SkillStatus as S;
    let skill = |slug: &str, status: S, pinned: bool, script: bool| lucia_store::Skill {
        slug: q(slug),
        title: q(&format!("{slug}-title")),
        description: q(&format!("{slug}-desc")),
        status,
        pinned,
        revision: 2,
        source: if pinned { "chat" } else { "retro" }.into(),
        task_id: pinned.then(|| q(&format!("{slug}-task"))),
        footprint: serde_json::json!({ "tools": ["mail_search"], "hosts": ["a.example.test"] }),
        uses: 5,
        successes: 3,
        failures: if status == S::Trial { 2 } else { 0 },
        last_used_at: None,
        created_at: kst(10, 9, 0),
        updated_at: kst(15, 9, 0),
        script_tools: script.then(|| vec![q(&format!("{slug}-tool"))]),
    };
    vec![
        skill("sk-pending", S::Pending, false, true),
        skill("sk-trial", S::Trial, false, false),
        skill("sk-active", S::Active, true, false),
        skill("sk-stale", S::Stale, false, false),
        skill("sk-archived", S::Archived, false, false),
    ]
}

// ---------- 생각 화면(결정 0071) ----------

/// 생각 화면의 모습: 기본(다시 계산 없음), 다시 계산을 넣은 것(상한에도 닿았다), 막 켠 빈 상황판(꺼짐).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ThinkingShape {
    Plain,
    Replay,
    Empty,
}

/// 다시 계산 표본에 넣는 값(말하기 임계값만 낮춰 보류 둘이 말하기로 바뀐다). 질의 순서는 화면의 폼과 같다.
pub(super) const THINKING_REPLAY_QUERY: &str =
    "w_urgency=1&w_gap=1&w_effect=1&w_relevance=1&theta_say=3.4&theta_urgent=4.2&theta_hold=2.5";

/// 생각 화면의 표본. 모두 지어낸 내용이다. 표지를 심는 상태(`full`·`alt`·`open`)이면 글 앞에 표지를 붙인다
/// (배치 검사의 `stress`가 표지 붙은 글을 길게 늘인다).
pub(super) fn thinking(s: &Snapshot, shape: ThinkingShape) -> crate::admin::thinking::ThinkingData {
    use crate::admin::thinking::{ThinkingData, replay};
    use crate::situation::UserState;
    use crate::thinking::{self as th, Candidate, Evaluation, Mode, Params};
    use lucia_store::{SituationItem, Thought};
    use serde_json::json;
    use std::collections::BTreeMap;

    let now = s.now;
    let marked = s.profile.name.starts_with("qz-");
    let t = |key: &str, text: &str| -> String {
        if marked {
            format!("{} {text}", q(key))
        } else {
            text.to_owned()
        }
    };
    let ago = |m: i64| now - Duration::minutes(m);
    // 기본 표본은 그림자 모드(운영 기본은 live다). live 모습은 다시 계산 표본이 보인다.
    let mut params = Params {
        daily_cost: Some(0.5),
        mode: Mode::Shadow,
        replace_signals: false,
        ..Params::default()
    };
    if shape == ThinkingShape::Empty {
        params.mode = Mode::Off;
        params.daily_cost = None;
        return ThinkingData {
            tz: s.tz,
            now,
            params,
            today: th::Day::default(),
            state: UserState::Unknown,
            open: Vec::new(),
            closed: Vec::new(),
            thoughts: Vec::new(),
            replay: None,
            prepared: None,
            signals: Default::default(),
        };
    }

    #[allow(clippy::too_many_arguments)]
    let item = |id: &str,
                kind: &str,
                summary: String,
                source: &str,
                tainted: bool,
                status: &str,
                updated: i64,
                expires: Option<DateTime<Utc>>,
                starts: Option<DateTime<Utc>>,
                review: Option<DateTime<Utc>>,
                score: Option<f64>| SituationItem {
        id: id.to_owned(),
        kind: kind.to_owned(),
        summary,
        source_kind: source.to_owned(),
        source_ref: None,
        tainted,
        links: Vec::new(),
        status: status.to_owned(),
        run_id: None,
        created_at: ago(updated + 30),
        updated_at: ago(updated),
        expires_at: expires,
        starts_at: starts,
        ends_at: starts.map(|t| t + Duration::hours(1)),
        review_at: review,
        score,
    };
    let midnight = kst(17, 0, 0);
    let mut open = vec![
        item(
            "sit-0a1b2c3d",
            "user_state",
            t("sit-state", "자리에 있음(앱이 앞에 있음)"),
            "state",
            false,
            "open",
            12,
            None,
            None,
            None,
            None,
        ),
        item(
            "sit-1a2b3c4d",
            "schedule",
            t("sit-sched-1", "21:00–22:00 스터디 모임(온라인)"),
            "calendar",
            false,
            "open",
            95,
            Some(midnight),
            Some(kst(16, 21, 0)),
            None,
            None,
        ),
        item(
            "sit-1b2c3d4e",
            "schedule",
            t("sit-sched-2", "13:00–14:30 세미나 발표"),
            "calendar",
            false,
            "open",
            400,
            Some(midnight),
            Some(kst(16, 13, 0)),
            None,
            None,
        ),
        item(
            "sit-2a3b4c5d",
            "waiting",
            t("sit-wait-1", "주문한 책 택배 도착 기다림(운송장 등록됨)"),
            "conversation",
            false,
            "open",
            180,
            Some(now + Duration::days(5)),
            None,
            None,
            None,
        ),
        item(
            "sit-2b3c4d5e",
            "waiting",
            t(
                "sit-wait-2",
                "학사팀(example.ac.kr) 수강 정정 문의 답장 기다림",
            ),
            "signal",
            true,
            "open",
            260,
            Some(now + Duration::days(6)),
            None,
            None,
            None,
        ),
        item(
            "sit-3a4b5c6d",
            "open_topic",
            t("sit-topic-1", "다음 주 여행 숙소 두 곳 비교 중"),
            "conversation",
            false,
            "open",
            70,
            Some(now + Duration::days(2)),
            None,
            None,
            None,
        ),
        item(
            "sit-3c4d5e6f",
            "open_topic",
            t("sit-topic-3", "주말에 볼 영화를 고르자고 했다"),
            "pickup",
            false,
            "open",
            40,
            Some(now + Duration::days(3)),
            None,
            None,
            None,
        ),
        item(
            "sit-3d4e5f6a",
            "open_topic",
            t("sit-topic-4", "숙소 두 곳의 취소 규정을 미리 견줘 둠"),
            "prep",
            true,
            "open",
            300,
            Some(now + Duration::days(2)),
            None,
            None,
            None,
        ),
        item(
            "sit-3b4c5d6e",
            "open_topic",
            t("sit-topic-2", "웹 소식: 쓰는 라이브러리의 새 버전 발표"),
            "signal",
            true,
            "open",
            390,
            Some(now + Duration::days(3)),
            None,
            None,
            None,
        ),
        item(
            "sit-4a5b6c7d",
            "concern",
            t(
                "sit-concern-1",
                "과제 마감이 금요일인데 아직 시작했다는 말이 없다",
            ),
            "think",
            false,
            "open",
            110,
            Some(now + Duration::days(2)),
            None,
            Some(now + Duration::hours(1)),
            Some(3.45),
        ),
        item(
            "sit-4b5c6d7e",
            "concern",
            t("sit-concern-2", "운동을 사흘째 건너뛰었다"),
            "run",
            true,
            "open",
            270,
            Some(now + Duration::days(1)),
            None,
            Some(now + Duration::hours(2)),
            Some(2.25),
        ),
    ];
    // 마음에 걸리는 것은 마감·다른 항목에 이어진다.
    open[9].links = vec!["nudge:12".into(), "item:sit-1b2c3d4e".into()];
    let mut closed = vec![
        item(
            "sit-5a6b7c8d",
            "schedule",
            t("sit-closed-1", "12:00 점심 약속"),
            "calendar",
            false,
            "expired",
            420,
            Some(kst(16, 13, 0)),
            Some(kst(16, 12, 0)),
            None,
            None,
        ),
        item(
            "sit-5b6c7d8e",
            "waiting",
            t("sit-closed-2", "반품 접수 확인 메일"),
            "signal",
            true,
            "resolved",
            500,
            None,
            None,
            None,
            None,
        ),
        item(
            "sit-5c7d8e9f",
            "concern",
            t("sit-closed-3", "발표 자료를 아직 안 고쳤다"),
            "think",
            false,
            "resolved",
            450,
            Some(now + Duration::days(1)),
            None,
            Some(ago(300)),
            Some(3.6),
        ),
    ];
    closed[2].links = vec!["item:sit-1b2c3d4e".into()];

    // 생각 하나: 후보·평가는 데몬의 결정 함수로 낸다(저장된 점수와 결정이 어긋나지 않게).
    let eval = |scores: [u8; 4], rank: u32, action: &str, why: [(&str, &str); 4], key: &str| {
        let mut n = 0;
        let why = why.map(|(say, hold)| {
            n += 1;
            let mark = |side: &str, text: &str| {
                if text.is_empty() {
                    String::new()
                } else {
                    t(&format!("{key}-{side}-{n}"), text)
                }
            };
            (mark("say", say), mark("hold", hold))
        });
        Evaluation {
            scores,
            why,
            rank,
            action: action.to_owned(),
        }
    };
    #[allow(clippy::too_many_arguments)]
    let thought = |id: i64,
                   at: i64,
                   reasons: &[&str],
                   diff: String,
                   state: UserState,
                   cands: Vec<(Candidate, Option<Evaluation>, bool)>,
                   bonus: f64,
                   items: &[&str],
                   label: Option<&str>| {
        let list: Vec<Candidate> = cands.iter().map(|c| c.0.clone()).collect();
        let evals: BTreeMap<usize, Evaluation> = cands
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.1.clone().map(|e| (i + 1, e)))
            .collect();
        let said: Vec<bool> = cands.iter().map(|c| c.2).collect();
        let judged: Vec<Option<th::Judged<'_>>> = cands
            .iter()
            .map(|c| {
                c.1.as_ref().map(|eval| th::Judged {
                    eval,
                    said_before: c.2,
                })
            })
            .collect();
        let d = if cands.is_empty() {
            None
        } else {
            Some(th::decide(&params, &judged, bonus, state))
        };
        Thought {
            id,
            at: ago(at),
            mode: "shadow".into(),
            reasons: json!(reasons),
            diff,
            user_state: state.as_str().into(),
            candidates: th::candidates_json(
                &params,
                &list,
                &evals,
                &said,
                bonus,
                d.as_ref().and_then(|d| d.top),
            ),
            decision: d.as_ref().map_or("silent", |d| d.decision).into(),
            decision_reason: d
                .as_ref()
                .map_or_else(|| "떠오른 생각이 없다".to_owned(), |d| d.reason.clone()),
            level: d.as_ref().and_then(|d| d.level).map(str::to_owned),
            deliver: d.as_ref().and_then(|d| d.deliver).map(str::to_owned),
            score: d.as_ref().and_then(|d| d.score),
            bonus,
            stimulus: json!(
                d.as_ref()
                    .and_then(|d| d.top)
                    .map(|i| list[i].stimulus.clone())
                    .unwrap_or_default()
            ),
            items: json!(items),
            calls: if cands.is_empty() { 1 } else { 2 },
            cost_usd: if cands.is_empty() { 0.0011 } else { 0.0034 },
            label: label.map(str::to_owned),
            labeled_at: label.map(|_| ago(at - 10)),
            // 그림자에서 남긴 생각은 실제 전달이 없다.
            delivery: None,
            delivered_at: None,
            delivery_note: None,
            speech: None,
            turn: None,
            lift: 0.0,
        }
    };
    let cand = |key: &str, text: &str, stim: &[&str]| Candidate {
        text: t(key, text),
        stimulus: stim.iter().map(|x| (*x).to_owned()).collect(),
    };
    // 새것부터(저장소의 `recent_thoughts`와 같은 순서).
    let thoughts = vec![
        thought(
            5,
            10,
            &["diff: 상황판에서 1개가 바뀌었다"],
            t(
                "think-5-diff",
                "새로 · 오늘의 흐름 · 21:00–22:00 스터디 모임(온라인)",
            ),
            UserState::Available,
            vec![
                (
                    cand(
                        "think-5-a",
                        "스터디 모임이 1시간 반 남았다. 준비할 자료가 있는지 물어볼까",
                        &["sit-1a2b3c4d"],
                    ),
                    Some(eval(
                        [4, 3, 4, 4],
                        1,
                        "say",
                        [
                            ("모임이 곧 시작한다", "아직 시간이 있다"),
                            ("자료 준비 여부를 모른다", "이미 준비했을 수 있다"),
                            ("빠뜨린 것을 챙길 수 있다", ""),
                            ("오늘 일정이다", ""),
                        ],
                        "think-5-a",
                    )),
                    false,
                ),
                (
                    cand(
                        "think-5-b",
                        "택배가 오늘 오는지 확인해 볼까",
                        &["sit-2a3b4c5d"],
                    ),
                    Some(eval(
                        [2, 2, 2, 3],
                        2,
                        "hold",
                        [
                            ("", "급하지 않다"),
                            ("", "운송장으로 볼 수 있다"),
                            ("", "효과가 작다"),
                            ("기다리는 일이다", ""),
                        ],
                        "think-5-b",
                    )),
                    false,
                ),
            ],
            0.3,
            &["sit-1a2b3c4d"],
            None,
        ),
        thought(
            4,
            110,
            &["time: 시간 조건 1개", "diff: 상황판에서 2개가 바뀌었다"],
            t(
                "think-4-diff",
                "바뀜 · 마음에 걸리는 것 · 과제 마감이 금요일인데 아직 시작했다는 말이 없다\n새로 · 기다리는 일 · 주문한 책 택배 도착 기다림(운송장 등록됨)",
            ),
            UserState::Busy,
            vec![(
                cand(
                    "think-4-a",
                    "과제 마감이 금요일이다. 오늘 시작했는지 물어볼까",
                    &["sit-4a5b6c7d"],
                ),
                Some(eval(
                    [3, 3, 3, 4],
                    1,
                    "say",
                    [
                        ("마감이 사흘 남았다", "아직 급하지 않다"),
                        ("시작했는지 모른다", "말하지 않았을 뿐일 수 있다"),
                        ("늦지 않게 챙길 수 있다", "잔소리로 들릴 수 있다"),
                        ("지금 하는 공부다", ""),
                    ],
                    "think-4-a",
                )),
                false,
            )],
            0.2,
            &["sit-4a5b6c7d", "sit-2a3b4c5d"],
            Some("should_say"),
        ),
        thought(
            3,
            240,
            &["state: 사용자 상태: 바쁨(일정 중) → 자리에 있음"],
            String::new(),
            UserState::Available,
            vec![(
                cand(
                    "think-3-a",
                    "운동을 사흘째 건너뛰었다고 말해 볼까",
                    &["sit-4b5c6d7e"],
                ),
                Some(eval(
                    [2, 2, 2, 3],
                    1,
                    "say",
                    [
                        ("", "급하지 않다"),
                        ("", "본인도 안다"),
                        ("다시 시작할 계기", "부담이 될 수 있다"),
                        ("건강 이야기다", ""),
                    ],
                    "think-3-a",
                )),
                false,
            )],
            0.0,
            &["sit-4b5c6d7e"],
            Some("ok"),
        ),
        thought(
            2,
            380,
            &["diff: 상황판에서 1개가 바뀌었다"],
            t(
                "think-2-diff",
                "새로 · 열린 주제 · 웹 소식: 쓰는 라이브러리의 새 버전 발표",
            ),
            UserState::Available,
            vec![
                (
                    cand(
                        "think-2-a",
                        "쓰는 라이브러리 새 버전이 나왔다. 바뀐 점을 알려 줄까",
                        &["sit-3b4c5d6e"],
                    ),
                    Some(eval(
                        [2, 3, 3, 4],
                        1,
                        "say",
                        [
                            ("", "오늘 안 봐도 된다"),
                            ("아직 모를 수 있다", ""),
                            ("업그레이드를 계획할 수 있다", ""),
                            ("쓰는 도구다", ""),
                        ],
                        "think-2-a",
                    )),
                    false,
                ),
                (
                    cand(
                        "think-2-b",
                        "세미나 발표가 어땠는지 물어볼까",
                        &["sit-1b2c3d4e"],
                    ),
                    Some(eval(
                        [1, 2, 2, 3],
                        2,
                        "hold",
                        [
                            ("", "이미 끝났다"),
                            ("", ""),
                            ("", ""),
                            ("오늘 일정이었다", ""),
                        ],
                        "think-2-b",
                    )),
                    true,
                ),
                // 평가가 빠진 후보(모델이 답하지 않았다): 결정에 쓰지 않는다.
                (
                    cand(
                        "think-2-c",
                        "숙소 두 곳의 취소 규정을 견줘 줄까",
                        &["sit-3a4b5c6d"],
                    ),
                    None,
                    false,
                ),
            ],
            0.45,
            &["sit-3b4c5d6e"],
            None,
        ),
        thought(
            1,
            520,
            &["diff: 상황판에서 1개가 바뀌었다"],
            t("think-1-diff", "끝남 · 기다리는 일 · 반품 접수 확인 메일"),
            UserState::Unknown,
            Vec::new(),
            0.5,
            &["sit-5b6c7d8e"],
            None,
        ),
    ];

    // 가장 새 생각은 live에서 실제로 보냈다(전달 상태가 있는 모습).
    let mut thoughts = thoughts;
    thoughts[0].mode = "live".into();
    thoughts[0].delivery = Some("sent".into());
    thoughts[0].delivered_at = Some(ago(8));
    thoughts[0].delivery_note = Some(t("think-5-note", "스터디 자료를 챙겼는지 물었다"));
    // 숙고의 문지기 줄(결정 0079 B4): 빈손으로 문턱이 0.25 올라 있었고 [깨웠어야 했다]가 달렸다.
    let gate_row = Thought {
        id: 6,
        at: ago(60),
        mode: th::GATE_MODE.into(),
        decision: "silent".into(),
        decision_reason: "점수 3.45 < 깨움 3.75".into(),
        level: None,
        deliver: None,
        delivery: None,
        delivered_at: None,
        delivery_note: None,
        label: Some("should_say".into()),
        labeled_at: Some(ago(50)),
        lift: 0.25,
        ..thoughts[1].clone()
    };
    thoughts.insert(1, gate_row);
    let replayed = (shape == ThinkingShape::Replay).then(|| {
        let wanted: BTreeMap<String, String> = THINKING_REPLAY_QUERY
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let mut oldest_first = thoughts.clone();
        oldest_first.reverse();
        replay(&params, &params.with_overrides(&wanted), &oldest_first)
    });
    let today = if shape == ThinkingShape::Replay {
        th::Day {
            ticks: 61,
            calls: 150,
            cost_usd: 0.31,
            alerted: true,
        }
    } else {
        th::Day {
            ticks: 42,
            calls: 9,
            cost_usd: 0.0142,
            alerted: false,
        }
    };
    // 다시 계산 표본은 live를 켠 모습이기도 하다(이벤트는 입력, 준비 끔).
    if shape == ThinkingShape::Replay {
        params.mode = Mode::Live;
        params.replace_signals = true;
        params.idle_prep = false;
    }
    ThinkingData {
        tz: s.tz,
        now,
        params,
        today,
        state: UserState::Available,
        open,
        closed,
        thoughts,
        replay: replayed,
        // 기본은 상태 받기를 켜고 받은 모습, 다시 계산 표본은 Discord가 거절한 모습(기기 신호 모름).
        signals: if shape == ThinkingShape::Replay {
            crate::admin::thinking::Signals {
                discord_presence: true,
                presence_refused: true,
                gateway: true,
                ..Default::default()
            }
        } else {
            crate::admin::thinking::Signals {
                discord_presence: true,
                presence_refused: false,
                owner_presence: Some(lucia_channel::discord::OwnerPresence {
                    status: "online".into(),
                    game: Some(t("think-presence-game", "퍼즐 게임")),
                    at: ago(3),
                }),
                gateway: true,
                pc: Some(true),
                zone: Some(crate::situation::Zone::Home),
            }
        },
        prepared: Some(th::Prepared {
            date: "2026-11-16".into(),
            text: t(
                "think-prepared",
                "스터디 모임 자료(3장 요약)가 공유 폴더에 올라와 있다.\n여행 숙소 두 곳 모두 이틀 전까지 무료 취소다.",
            ),
        }),
    }
}
