//! 도구 선언과 실행별 허락(결정 0013).
//!
//! 도구마다 갈래([`Group`]), 등급([`Grade`], 명세 §권한 등급), 사람이 지금 대화 중이어야 하는지를 선언한다.
//! 실행 종류는 [`Policy`](열린 갈래, 최대 등급, 사람 있음)로 정하고, 허용 여부는 선언과 정책에서 계산한다.
//! claude 허용 목록([`crate::runner::allowed_tools`])과 MCP 서버의 확인이 같은 계산을 쓴다.
//!
//! 새 기능은 도구를 이 표에 더하고 갈래를 고른다. 나중의 외부 기기 명령도 등급과 사람 필요 여부를 선언해
//! 같은 계산으로 허용한다(기기 명령마다 새 허락 칸을 만들지 않는다).
//!
//! 도구 찾기(결정 0022): 도구마다 대분류([`Category`])를 두고, 자주 쓰는 도구만 모델의 도구 목록에 바로 보인다
//! ([`ToolSpec::featured`]와 사용 기록으로 고른 것). 나머지는 `tool_search`로 찾고(파라미터까지 받는다)
//! `tool_call`로 부른다. 새 도구는 표에 더하고 대분류를 고르면 찾기에 바로 나온다.

pub use lucia_core::Grade;

pub use crate::bounds::{Item, Nature};

/// 도구 갈래. 실행 종류가 갈래 단위로 연다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Group {
    /// 결과 보고.
    Report = 1 << 0,
    /// 기억 항목.
    Memory = 1 << 1,
    /// Google 메일·일정 읽기, 메일 발송 요청.
    Google = 1 << 2,
    /// 사용자에게 보낼 파일 만들기.
    Files = 1 << 3,
    /// 후속 조치.
    Followups = 1 << 4,
    /// 전용 브라우저(외부 사이트로 나간다).
    Browser = 1 << 5,
    /// 작업 맡기기·목록·전달·취소(결정 0014). 맡기기·전달·취소는 사람이 대화 중일 때만.
    Tasks = 1 << 6,
    /// 작업 세션 안에서 진행 알리기(결정 0014).
    TaskRun = 1 << 7,
    /// 스킬 읽기(결정 0018).
    Skills = 1 << 8,
    /// 스킬 만들기·고치기, 고정·끄기(사람만).
    SkillWrite = 1 << 9,
    /// 페이지 감시 제안(결정 0019). 사람이 시작한 일에서만.
    Watches = 1 << 10,
    /// 개발 작업의 push 요청(결정 0020, 승인 카드).
    DevPush = 1 << 11,
    /// Discord 서버 조회(결정 0024): 서버·채널·기록·역할·멤버. 다른 사람의 글을 읽는다.
    Discord = 1 << 12,
    /// Discord 글 올리기·서버 관리 요청(결정 0024, 승인 카드).
    DiscordWrite = 1 << 13,
    /// 코드 실행과 스킬 스크립트 실행(결정 0025). 코드가 부르는 도구는 그 실행의 범위로 다시 본다.
    Code = 1 << 14,
    /// 반복 루틴 만들기·고치기·지우기(결정 0025). 사람 없는 실행은 서버가 좁힌다(결정 0028·0032).
    Routines = 1 << 15,
    /// 목표(결정 0032): 목록·만들기(사람만)·진행 기록과 고치기(사람 없는 실행은 맡은 목표만).
    Goals = 1 << 16,
    /// 이미지 생성(결정 0046): 바깥 API에 돈을 쓴다. 사람이 시작한 대화와 맡긴 작업만 연다.
    Images = 1 << 17,
    /// 전용 앱의 기능 부르기(결정 0053): 위치, 휴대폰 알림 등 앱이 내준 것. 사용자가 그 앱에 범위를 주어야 한다.
    App = 1 << 19,
    /// 스크립트 샌드박스에 패키지 설치(결정 0047). 설치한 것은 뒤의 모든 스크립트와 함께 돌므로, 사람이 시작한
    /// 대화와 맡긴 작업만 연다(사람 없는 실행이 뒤의 실행을 넓히지 않게, 결정 0028).
    Packages = 1 << 18,
    /// 되돌릴 수 없는 바깥 동작의 승인 요청(결정 0059). 사람이 대화 중인 실행만 연다(카드를 볼 사람이 있어야 한다).
    Approvals = 1 << 20,
    /// Code mode(결정 0070): 여러 도구 호출을 엮는 JavaScript 프로그램을 돌리는 실행 도구. 사람이 대화 중이고
    /// Code mode 세션인 실행에만 더한다(실행 종류의 범위에는 없다, [`Policy::with`]).
    Repl = 1 << 21,
    /// 격리된 안드로이드 기기(결정 0073): 화면 보기와 누르기·글 넣기·스와이프·키·앱 열기. 읽기에도 남의 대화가 보이므로 사람이
    /// 시작한 대화와 맡긴 작업만 연다. 누르기·글 넣기는 도구 안에서 동작마다 판정해 승인 카드를 거친다(`crate::android::gate`).
    Android = 1 << 22,
    /// 애드온(제안 addons.md): 사람이 시작한 대화와 맡긴 일. 도구마다 사용자가 확정한 등급을 도구 안에서 다시 본다
    /// (`crate::addons::policy`). 쓰기·돈은 승인 카드를 거친다.
    Addons = 1 << 23,
    /// 애드온 도구 셋(`addon_tools`·`addon_call`·`addon_result`)을 여는 갈래. 이것만 있는 실행(브리핑·루틴 스크립트)은
    /// 사용자가 "사람 없이도"를 켠 읽기 도구만 부른다.
    AddonReads = 1 << 24,
    /// 숙고(결정 0078 A2-라): 다음에 깰 때 정하기(`ponder_next`), 먼저 말 걸기(`speak`). 숙고 실행(`RunProfile::Ponder`)에만
    /// 연다. 다른 실행의 도구 목록과 찾기 색인에는 보이지 않는다(프롬프트 캐시가 그대로이게).
    Ponder = 1 << 25,
    /// 꿈의 기억 통합(결정 0079 B2-나): `memory_consolidate`. 통합 실행(`RunProfile::Dream`)에만 연다. 숙고처럼 다른
    /// 실행의 도구 목록·찾기 색인·자주 쓴 도구에 보이지 않는다(프롬프트 캐시가 그대로이게).
    Dream = 1 << 26,
    /// 다른 에이전트에게 맡기기·묻기(결정 0077 단계 3): `agent_*`. 지우지 않은 다른 에이전트가 있을 때만 Lucia의 실행에
    /// 더한다([`crate::agent::AgentRequest::grants`]). 다른 에이전트의 실행에는 없다(깊이 1). 숙고처럼 이 갈래가 없는
    /// 실행의 도구 목록·찾기 색인·자주 쓴 도구에 보이지 않는다(에이전트가 없으면 모델이 받는 것이 그대로이게).
    Agents = 1 << 27,
}

impl Group {
    const fn bit(self) -> u32 {
        self as u32
    }
}

/// 도구 대분류(결정 0022). 모델이 도구를 찾을 때 보는 색인이다. 허락 단위인 [`Group`]과 따로 둔다
/// (허락은 더 잘게 나뉘어도 찾을 때는 한 묶음이 낫다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Memory,
    Google,
    Browser,
    Tasks,
    Followups,
    Skills,
    Files,
    Watches,
    Discord,
    Automation,
    Goals,
    Android,
    Addons,
    /// 다른 에이전트(결정 0077 단계 3). [`Self::ALL`]에 넣지 않는다: 찾기 색인은 실행과 상관없이 같아야 하는데, 이
    /// 대분류의 도구는 다른 에이전트가 있을 때만 바로 보인다(`Group::Agents`).
    Agents,
}

impl Category {
    pub const ALL: [Category; 13] = [
        Self::Memory,
        Self::Google,
        Self::Browser,
        Self::Tasks,
        Self::Followups,
        Self::Skills,
        Self::Files,
        Self::Watches,
        Self::Discord,
        Self::Automation,
        Self::Goals,
        Self::Android,
        Self::Addons,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Memory => "memory",
            Self::Google => "google",
            Self::Browser => "browser",
            Self::Tasks => "tasks",
            Self::Followups => "followups",
            Self::Skills => "skills",
            Self::Files => "files",
            Self::Watches => "watches",
            Self::Discord => "discord",
            Self::Automation => "automation",
            Self::Goals => "goals",
            Self::Android => "android",
            Self::Addons => "addons",
            Self::Agents => "agents",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Memory => "기억",
            Self::Google => "메일·일정",
            Self::Browser => "브라우저",
            Self::Tasks => "작업",
            Self::Followups => "후속 조치",
            Self::Skills => "스킬",
            Self::Files => "파일",
            Self::Watches => "페이지 감시",
            Self::Discord => "Discord 서버",
            Self::Automation => "자동화",
            Self::Goals => "목표",
            Self::Android => "안드로이드",
            Self::Addons => "애드온",
            Self::Agents => "에이전트",
        }
    }

    /// 한 줄 설명(색인에 들어간다).
    pub fn about(self) -> &'static str {
        match self {
            Self::Memory => {
                "사용자에 대한 오래 갈 사실·선호·진행 중인 일 항목을 찾고 읽고 고치고 지운다, 사용자 앱의 책상 메모(스티커 메모) 보기·붙이기·고치기·떼기(note_*), 뒤에서 챙기기로 한 일의 목록인 의제 보기·넣기·고치기·닫기(agenda_*)"
            }
            Self::Google => {
                "Gmail 메일 검색·읽기, 메일 발송 요청(승인 카드), 보내는 주소 확인, Google 캘린더 일정"
            }
            Self::Browser => {
                "로그인 프로필이 있는 전용 브라우저: 페이지 열기·누르기·입력·스크롤·뒤로·화면 찍기, 사이트 로그인 요청, 사람 없이 도는 일이 쓸 사이트 위임 제안"
            }
            Self::Tasks => {
                "오래 걸리는 일을 작업 세션으로 맡기기·목록·전달·취소, 작업 안 진행 알림, 레포 개발 작업과 push 요청"
            }
            Self::Followups => {
                "나중에 할 약속(후속 조치) 등록·목록·취소, 사용자가 지킬 마감 챙기기(다가오면 다시 알림)"
            }
            Self::Skills => "성공한 절차(스킬) 읽기·저장·고정·끄기",
            Self::Files => {
                "전용 앱의 기능 부르기(app_tools로 보고 app_call로: 휴대폰 위치 등 앱이 내준 것), 웹 주소의 파일 받기(file_download: 압축 파일·PDF·그림 등), 파일을 직접 열어 보기(만든 것·받은 것, 그림·글·문서), 파일을 보관함에 넣어 지워지지 않게 하기(file_keep), 사용자에게 보낼 텍스트 파일 만들기, 그림(이미지) 생성·편집, 전용 앱의 이모지·스티커 등록(사용자가 준 그림으로)·목록·지우기"
            }
            Self::Watches => {
                "공개 페이지의 한 구간을 모델 없이 주기적으로 확인하자고 제안(승인 카드)"
            }
            Self::Discord => {
                "봇이 들어간 Discord 서버의 채널·대화 기록·역할·멤버 조회, 다른 채널에 글 올리기와 서버 관리(내보내기·차단·타임아웃·역할·채널·메시지, 승인 카드)"
            }
            Self::Goals => {
                "마감이 있거나 오래 가는 일을 목표로 맡기기, 진행 기록, 하위 후속 조치·루틴·감시 잇기, 완료·포기"
            }
            Self::Android => {
                "격리된 안드로이드 기기: 화면 보기·누르기·입력·스와이프·앱 열기. 기기 안의 앱은 남의 서비스라 보내기·결제·설치 같은 동작은 승인 카드를 거친다"
            }
            Self::Addons => {
                "사용자가 붙인 바깥 기능(애드온: 증권 계좌·시세 같은 바깥 서비스). addon_tools로 지금 쓸 수 있는 기능과 인자를 보고 addon_call로 부른다. 바깥에 남는 동작은 승인 카드를 거치거나, 사용자가 자율로 둔 것은 정해 둔 한도 안에서 바로 한다"
            }
            Self::Agents => {
                "다른 에이전트에게 일 맡기기·묻기, 대화방에 말 더하기, 결과 보기, 그만두게 하기"
            }
            Self::Automation => {
                "Python 코드로 도구를 불러 많은 자료를 기계적으로 거르고 계산하기·파일(그림 등)을 읽어 고치고 새 파일로 남기기(code_run), 코드가 쓸 Python 패키지 설치·목록(lib_install, lib_list), 반복 루틴(정해진 때·간격·새 메일 같은 변화마다 스크립트를 먼저 돌리고 필요할 때만 알리거나 Lucia를 깨움) 만들기·목록·고치기·지우기"
            }
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim();
        Self::ALL
            .into_iter()
            .chain([Self::Agents])
            .find(|c| c.id().eq_ignore_ascii_case(t) || c.label() == t)
    }
}

/// 도구 찾기·부르기 도구의 이름(표에 없다: 모든 실행이 쓴다. 찾은 도구와 부른 도구는 실행 범위로 다시 본다).
pub const SEARCH_TOOL: &str = "tool_search";
pub const CALL_TOOL: &str = "tool_call";

/// 도구 하나의 선언.
#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    pub name: &'static str,
    pub group: Group,
    pub grade: Grade,
    /// 사람이 지금 대화 중인 실행에서만(되돌리기 어려운 지우기, 비밀번호 입력 링크 보내기 등).
    pub human_only: bool,
    /// 대분류. `None`이면 늘 바로 보인다(결과 보고).
    pub category: Option<Category>,
    /// 자주 쓰일 것으로 보고 늘 바로 보인다(찾지 않고 부른다).
    pub featured: bool,
    /// 동작의 성질(결정 0078): 되돌릴 수 있는가, 누구에게 닿는가. 따로 선언하지 않으면 등급에서 나온다
    /// (읽기 → 읽기, 로컬 쓰기 → 내 것·되돌릴 수 있음, 외부 쓰기 → 남에게 닿음). 틀의 항목이 있으면 그 항목의 성질이다.
    pub nature: Nature,
    /// 틀의 항목(결정 0078): 사람 없는 실행이 이 도구로 하는 일을 틀의 어느 줄이 정하는가. 도구 안에서 더 잘게
    /// 고르기도 한다(기억의 갈래, 위임한 사이트인지). `None`이면 틀이 다루지 않는다(읽기, 사람만 하는 동작,
    /// 실행 종류가 정하는 것).
    pub item: Option<Item>,
}

/// 등급에서 나오는 성질.
const fn nature_of(grade: Grade) -> Nature {
    match grade {
        Grade::Read => Nature::Read,
        Grade::LocalWrite => Nature::OwnReversible,
        _ => Nature::Outward,
    }
}

const fn tool(
    name: &'static str,
    group: Group,
    grade: Grade,
    human_only: bool,
    category: Category,
) -> ToolSpec {
    ToolSpec {
        name,
        group,
        grade,
        human_only,
        category: Some(category),
        featured: false,
        nature: nature_of(grade),
        item: None,
    }
}

/// 틀의 항목을 붙인다. 성질은 그 항목의 것이다.
const fn on(item: Item, spec: ToolSpec) -> ToolSpec {
    ToolSpec {
        nature: item.spec().nature,
        item: Some(item),
        ..spec
    }
}

/// 되돌리기 어려운 동작(지우기).
const fn hard(spec: ToolSpec) -> ToolSpec {
    ToolSpec {
        nature: Nature::OwnHard,
        ..spec
    }
}

/// 늘 바로 보이는 도구.
const fn featured(spec: ToolSpec) -> ToolSpec {
    ToolSpec {
        featured: true,
        ..spec
    }
}

use Grade::{ExternalWrite, LocalWrite, Read};
use Group::*;

const MEM: Category = Category::Memory;
const GGL: Category = Category::Google;
const BRW: Category = Category::Browser;
const TSK: Category = Category::Tasks;
const FUP: Category = Category::Followups;
const SKL: Category = Category::Skills;
const FIL: Category = Category::Files;
const WCH: Category = Category::Watches;
const DSC: Category = Category::Discord;
const AUT: Category = Category::Automation;
const GOL: Category = Category::Goals;
const AND: Category = Category::Android;
const ADD: Category = Category::Addons;
const AGT: Category = Category::Agents;

/// 데몬 MCP 도구 전체. 외부 쓰기(`ExternalWrite`)는 도구 안에서 Discord 승인을 받는다.
pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "report_result",
        group: Report,
        grade: Read,
        human_only: false,
        category: None,
        featured: true,
        nature: Nature::Read,
        item: None,
    },
    tool("memory_search", Memory, Read, false, MEM),
    featured(tool("memory_read", Memory, Read, false, MEM)),
    featured(on(
        Item::MemoryTopic,
        tool("memory_write", Memory, LocalWrite, false, MEM),
    )),
    hard(tool("memory_delete", Memory, LocalWrite, true, MEM)),
    on(
        Item::MemoryArchive,
        tool("memory_archive", Memory, LocalWrite, false, MEM),
    ),
    // 책상 메모(결정 0066): 사용자의 앱에 붙는 스티커 메모. 앱이 꺼져 있어도 된다. 읽기는 사람 없는 실행(브리핑)도
    // 한다. 쓰기는 `memory_write`와 같은 등급(로컬 쓰기, 사람 없어도 됨)이고, 글은 사용자가 앱에서 바로 본다.
    tool("note_list", Memory, Read, false, MEM),
    // 상황판(결정 0071): 기억 갈래와 같은 실행에 연다(보고만·약속 되묻기·회고·개발에는 없다).
    on(
        Item::Upkeep,
        tool("situation_add", Memory, LocalWrite, false, MEM),
    ),
    on(
        Item::Upkeep,
        tool("situation_update", Memory, LocalWrite, false, MEM),
    ),
    on(
        Item::Upkeep,
        tool("situation_resolve", Memory, LocalWrite, false, MEM),
    ),
    // 의제(결정 0078 A2-나): 상황판과 같은 갈래(기억)에 둔다. 넣기·고치기·닫기는 틀의 항목 `Item::Agenda`,
    // 지우기는 관리 화면에서 사용자만 한다.
    tool("agenda_list", Memory, Read, false, MEM),
    on(
        Item::Agenda,
        tool("agenda_add", Memory, LocalWrite, false, MEM),
    ),
    on(
        Item::Agenda,
        tool("agenda_update", Memory, LocalWrite, false, MEM),
    ),
    on(
        Item::Notes,
        tool("note_add", Memory, LocalWrite, false, MEM),
    ),
    on(
        Item::Notes,
        tool("note_update", Memory, LocalWrite, false, MEM),
    ),
    // 떼기는 기억 지우기처럼 사람이 대화 중일 때만(사람 없는 실행이 사용자의 메모를 떼지 않게).
    hard(tool("note_remove", Memory, LocalWrite, true, MEM)),
    featured(tool("mail_search", Google, Read, false, GGL)),
    tool("mail_read", Google, Read, false, GGL),
    tool("mail_aliases", Google, Read, false, GGL),
    featured(tool("calendar_events", Google, Read, false, GGL)),
    on(
        Item::MailSend,
        tool("mail_send", Google, ExternalWrite, false, GGL),
    ),
    // 캘린더 쓰기(결정 0033): 참석자 없는 내 일정은 로컬 쓰기, 참석자가 있으면 도구 안에서 카드(외부 쓰기까지
    // 열린 실행만). 지우기는 늘 카드라 외부 쓰기로 선언한다.
    on(
        Item::CalendarOwn,
        tool("calendar_create", Google, LocalWrite, false, GGL),
    ),
    on(
        Item::CalendarOwn,
        tool("calendar_update", Google, LocalWrite, false, GGL),
    ),
    on(
        Item::CalendarDelete,
        tool("calendar_delete", Google, ExternalWrite, false, GGL),
    ),
    on(
        Item::Files,
        tool("file_create", Files, LocalWrite, false, FIL),
    ),
    // 만든 것과 받은 것을 직접 열어 본다(결정 0048). 늘 바로 보인다: 확인은 기본 동작이어야 한다.
    featured(tool("file_view", Files, Read, false, FIL)),
    // 자기 프로필 이미지 보기·정하기(결정 0060). 정하기는 도구 안에서 사람이 대화 중인지 본다. 늘 바로 보인다.
    featured(tool("profile_image", Files, LocalWrite, false, FIL)),
    // 작업 공간과 파일 id 잇기(결정 0059): 쉘에서 만든 파일을 사용자에게 보내고, 받은 파일을 쉘에서 다룬다.
    featured(tool("file_import", Files, LocalWrite, true, FIL)),
    featured(tool("file_export", Files, LocalWrite, true, FIL)),
    // 승인 요청(결정 0059): 바깥에 되돌릴 수 없는 영향을 주는 일을 하기 전에 사용자에게 묻는다. 늘 바로 보인다.
    featured(tool("approval_request", Approvals, Read, true, FIL)),
    // 웹에서 파일 받기(결정 0057): 바깥으로 나가므로 브라우저 갈래다(사람 없는 실행은 위임한 사이트만).
    // 늘 바로 보인다: 찾기 뒤에 두면 "파일은 못 받는다"고 답하게 된다(결정 0046의 경험).
    featured(on(
        Item::BrowseGranted,
        tool("file_download", Browser, Read, false, FIL),
    )),
    // 보관함(결정 0052): 지워지지 않게 남긴다.
    on(
        Item::Files,
        tool("file_keep", Files, LocalWrite, false, FIL),
    ),
    // 전용 앱의 기능(결정 0053): 앱이 내준 것을 보고 부른다. 무엇을 바꾸는 기능은 도구 안에서 사람이 있는지 본다.
    tool("app_tools", App, Read, false, FIL),
    tool("app_call", App, Read, false, FIL),
    // 앱이 늦게 답하는 부탁의 결과(결정 0066: 사용자에게 묻는 동작은 MCP 요청 한도보다 길다).
    tool("app_result", App, Read, false, FIL),
    // 앱 이모지·스티커(결정 0045): 이름·설명이 뒤의 요청에 다시 실리므로 등록·지우기는 사람이 대화 중일 때만.
    tool("expression_add", Files, LocalWrite, true, FIL),
    tool("expression_list", Files, Read, false, FIL),
    hard(tool("expression_remove", Files, LocalWrite, true, FIL)),
    // 이미지 생성(결정 0046): 프롬프트가 OpenAI로 나가고 돈이 든다. 갈래로 따로 열고, 하루 예산은 도구가 본다.
    // 늘 바로 보인다: 찾기 뒤에 두었더니 실제 모델이 "그림은 못 만든다"며 SVG 파일로 대신했다(2026-11-19).
    featured(tool("image_generate", Images, LocalWrite, false, FIL)),
    featured(tool("image_result", Images, Read, false, FIL)),
    featured(on(
        Item::Upkeep,
        tool("followup_create", Followups, LocalWrite, false, FUP),
    )),
    tool("followup_list", Followups, Read, false, FUP),
    // 줄이는 동작(결정 0028 I2): 사람 없는 실행은 자기가 발사한 것과 같은 실행이 만든 것만(서버가 본다).
    on(
        Item::Upkeep,
        tool("followup_cancel", Followups, LocalWrite, false, FUP),
    ),
    // 단계적 독촉(결정 0034): 사용자가 지킬 마감을 챙긴다.
    on(
        Item::Upkeep,
        tool("nudge_create", Followups, LocalWrite, false, FUP),
    ),
    on(
        Item::Upkeep,
        tool("nudge_done", Followups, LocalWrite, false, FUP),
    ),
    // 브라우저: 읽기도 외부 사이트로 나가므로 갈래로 따로 연다. 누르기·입력은 도구 안에서 등급을 다시 매겨
    // POST 제출 등은 승인을 받는다(결정 0008).
    featured(on(
        Item::BrowseGranted,
        tool("browser_open", Browser, Read, false, BRW),
    )),
    on(
        Item::BrowseGranted,
        tool("browser_snapshot", Browser, Read, false, BRW),
    ),
    featured(on(
        Item::BrowseGranted,
        tool("browser_screenshot", Browser, Read, false, BRW),
    )),
    on(
        Item::BrowseAct,
        tool("browser_click", Browser, ExternalWrite, false, BRW),
    ),
    on(
        Item::BrowseAct,
        tool("browser_type", Browser, ExternalWrite, false, BRW),
    ),
    on(
        Item::BrowseGranted,
        tool("browser_scroll", Browser, Read, false, BRW),
    ),
    on(
        Item::BrowseGranted,
        tool("browser_back", Browser, Read, false, BRW),
    ),
    // 좌표·초점 동작(결정 0023): 등급은 도구 안에서 그 점(초점)의 요소로 다시 매긴다.
    featured(on(
        Item::BrowseAct,
        tool("browser_click_at", Browser, ExternalWrite, false, BRW),
    )),
    on(
        Item::BrowseAct,
        tool("browser_type_text", Browser, ExternalWrite, false, BRW),
    ),
    on(
        Item::BrowseAct,
        tool("browser_key", Browser, ExternalWrite, false, BRW),
    ),
    // 페이지에서 스크립트 돌리기와 파일 올리기(결정 0059): 사람이 대화 중일 때만. 승인은 도구 안에서 받는다.
    featured(tool("browser_eval", Browser, ExternalWrite, true, BRW)),
    tool("browser_upload", Browser, ExternalWrite, true, BRW),
    // 로그인 요청은 로컬 쓰기로 둔다: 사람 없는 실행은 사람이 로그인을 위임한 사이트만 서버가 받는다(결정 0028).
    on(
        Item::BrowseAct,
        tool("browser_login", Browser, LocalWrite, false, BRW),
    ),
    // 로그인 레시피 녹화(결정 0080 C2): browser_login과 같은 등급, 사람이 대화 중일 때만.
    on(
        Item::BrowseAct,
        tool("login_recipe", Browser, LocalWrite, true, BRW),
    ),
    // 사이트 위임 제안(결정 0028): 만들기·넓히기는 사람이 대화 중일 때 카드로만(I1).
    tool("site_grant_propose", Browser, LocalWrite, true, BRW),
    // 사람 없는 실행도 조용한 작업을 만든다(결정 0078 A2-다): 틀(`Item::TaskStart`)과 한도가 정한다.
    featured(on(
        Item::TaskStart,
        tool("task_start", Tasks, LocalWrite, false, TSK),
    )),
    tool("task_list", Tasks, Read, false, TSK),
    tool("task_message", Tasks, LocalWrite, true, TSK),
    hard(tool("task_cancel", Tasks, LocalWrite, true, TSK)),
    featured(tool("task_update", TaskRun, LocalWrite, false, TSK)),
    // 한 번에 묻기(결정 0078 A3 2절): 작업의 실행이 틀 밖의 것을 카드 한 장으로 청한다(개발 작업은 도구가 거절한다).
    featured(tool("bounds_request", TaskRun, LocalWrite, false, TSK)),
    featured(tool("skill_read", Skills, Read, false, SKL)),
    on(
        Item::SkillSave,
        tool("skill_save", SkillWrite, LocalWrite, false, SKL),
    ),
    tool("skill_pin", SkillWrite, LocalWrite, true, SKL),
    tool("skill_disable", SkillWrite, LocalWrite, true, SKL),
    on(
        Item::Watches,
        tool("watch_propose", Watches, LocalWrite, false, WCH),
    ),
    tool("dev_start", Tasks, LocalWrite, true, TSK),
    tool("dev_push", DevPush, ExternalWrite, false, TSK),
    // Discord 서버(결정 0024): 조회는 읽기, 글 올리기·관리는 승인 카드. 관리는 사람이 대화 중일 때만.
    tool("discord_servers", Discord, Read, false, DSC),
    tool("discord_channels", Discord, Read, false, DSC),
    tool("discord_messages", Discord, Read, false, DSC),
    tool("discord_roles", Discord, Read, false, DSC),
    tool("discord_members", Discord, Read, false, DSC),
    on(
        Item::Post,
        tool("discord_post", DiscordWrite, ExternalWrite, false, DSC),
    ),
    tool("discord_manage", DiscordWrite, ExternalWrite, true, DSC),
    // 자동화(결정 0025): 코드가 부르는 도구는 그 실행의 범위에서 사람 없음·자기 호출 갈래를 뺀 것으로 다시 본다.
    featured(on(Item::CodeRun, tool("code_run", Code, Read, false, AUT))),
    // 패키지 설치(결정 0047): 스크립트 샌드박스(VM) 안에만. 대화와 맡긴 작업에서만, 스크립트 다리로는 못 부른다.
    featured(tool("lib_install", Packages, LocalWrite, false, AUT)),
    tool("lib_list", Code, Read, false, AUT),
    on(Item::CodeRun, tool("skill_run", Code, Read, false, SKL)),
    // 사람 없는 실행은 목표 점검만 자기 목표의 하위 루틴을 만든다(결정 0032, 서버가 본다).
    on(
        Item::Routines,
        tool("routine_create", Routines, LocalWrite, false, AUT),
    ),
    tool("routine_list", Routines, Read, false, AUT),
    // 사람 없는 실행은 자기를 깨운 루틴을 멈추거나 간격을 늘리기만 한다(결정 0028 I2, 서버가 본다).
    on(
        Item::Routines,
        tool("routine_update", Routines, LocalWrite, false, AUT),
    ),
    // 사람 없는 실행은 목표 점검이 자기 목표의 하위 루틴만 지운다(결정 0032, 서버가 본다).
    on(
        Item::Routines,
        tool("routine_delete", Routines, LocalWrite, false, AUT),
    ),
    // 목표(결정 0032).
    tool("goal_list", Goals, Read, false, GOL),
    // 사람 없는 실행은 틀이 정한다(결정 0078 A2, 서버가 본다).
    on(
        Item::GoalCreate,
        tool("goal_create", Goals, LocalWrite, false, GOL),
    ),
    on(
        Item::GoalProgress,
        tool("goal_update", Goals, LocalWrite, false, GOL),
    ),
    // Code mode(결정 0070): 실행 도구와 이어 기다리기. 프로그램 안의 호출은 부른 실행의 범위로 하나씩 다시 본다.
    featured(tool("repl", Repl, Read, true, AUT)),
    featured(tool("repl_wait", Repl, Read, true, AUT)),
    // 안드로이드 기기(결정 0073): 보기는 읽기, 누르기·글 넣기·스와이프·키·앱 열기는 도구 안에서 동작마다 판정해 승인 카드를
    // 거친다(`crate::android::gate`). 사람이 대화 중일 때만 되는 동작(로그아웃, 비밀번호 칸)은 도구 안에서 본다.
    tool("android_devices", Android, Read, false, AND),
    tool("android_apps", Android, Read, false, AND),
    tool("android_look", Android, Read, false, AND),
    on(
        Item::Device,
        tool("android_tap", Android, ExternalWrite, false, AND),
    ),
    on(
        Item::Device,
        tool("android_type", Android, ExternalWrite, false, AND),
    ),
    on(
        Item::Device,
        tool("android_swipe", Android, ExternalWrite, false, AND),
    ),
    on(
        Item::Device,
        tool("android_key", Android, ExternalWrite, false, AND),
    ),
    on(
        Item::Device,
        tool("android_launch", Android, ExternalWrite, false, AND),
    ),
    // 애드온(제안 addons.md): 고정 도구 셋. 애드온 도구마다의 등급(읽기·쓰기·돈)은 도구 안에서 사용자가 확정한 것으로
    // 다시 본다. 갈래 `AddonReads`로 열고, `Addons`가 함께 열린 실행만 사람 없이도 켜지 않은 도구와 카드를 쓴다.
    tool("addon_tools", AddonReads, Read, false, ADD),
    on(
        Item::Addons,
        tool("addon_call", AddonReads, Read, false, ADD),
    ),
    tool("addon_result", AddonReads, Read, false, ADD),
    // 숙고의 자기 상태(다음에 깰 때와 메모)다. 틀의 항목이 아니다(결정 0078 A2-라).
    tool("ponder_next", Ponder, Read, false, FUP),
    // 먼저 건넬 말을 적는다(보내기는 작업 큐가 예절대로). 틀의 "말 걸기" 항목으로 장부에 남는다(하루 횟수는 성향이 정한다).
    on(Item::Speak, tool("speak", Ponder, LocalWrite, false, FUP)),
    // 꿈의 기억 통합(결정 0079 B2-나): 연산마다 도구 안에서 기억(주제·영역)·보관 항목으로 틀을 본다(합치기는 둘 다).
    // 한 도구가 두 항목에 걸치므로 표의 항목은 비워 둔다.
    tool("memory_consolidate", Dream, LocalWrite, false, MEM),
    // 꿈의 자기 평가(결정 0079 B3-가): 교훈 연산. 교훈은 데몬 안의 기록이고 밖으로 나가는 것이 없다. 평가 실행
    // (`RunProfile::DreamEval`)에만 이름으로 연다.
    tool("lessons_submit", Dream, LocalWrite, false, MEM),
    // 다른 에이전트(결정 0077 단계 3). 사람이 없어도 쓴다(사용자 결정 7: 언제든). 사람 없는 실행에서는 틀의 "작업
    // 시작"(맡기기·묻기·말 더하기)과 "관리"(그만두게 하기)가 정한다. 방·횟수·깨우기 한도는 도구 안에서 본다.
    tool("agent_list", Agents, Read, false, AGT),
    on(
        Item::TaskStart,
        tool("agent_assign", Agents, LocalWrite, false, AGT),
    ),
    on(
        Item::TaskStart,
        tool("agent_ask", Agents, LocalWrite, false, AGT),
    ),
    on(
        Item::TaskStart,
        tool("agent_message", Agents, LocalWrite, false, AGT),
    ),
    tool("agent_result", Agents, Read, false, AGT),
    on(
        Item::Upkeep,
        tool("agent_cancel", Agents, LocalWrite, false, AGT),
    ),
];

/// 다른 에이전트의 실행([`Policy::for_other_agent`])에서는 갈래가 열려 있어도 닫는 도구. 틀 밖을 사용자에게 청하는
/// 카드는 Lucia만 올린다(다른 에이전트가 권한을 넓히지 못하게, 결정 0077).
pub const OTHER_AGENT_CLOSED: &[&str] = &["bounds_request"];

/// 꿈의 통합 실행이 쓰는 도구 전부(결정 0079 B2-나). 이 실행은 찾기·부르기도 없이 이것만 본다: 기억 갈래의 다른 쓰기
/// (`memory_write` 등)로 검증을 건너뛰지 못하게.
pub const DREAM_TOOLS: &[&str] = &[
    "report_result",
    "memory_search",
    "memory_read",
    "memory_consolidate",
];

/// 사용 기록으로 바로 보이게 올리는 도구 수와 문턱(결정 0022, [제안]): 최근 30일에 5번 넘게 쓴 것 가운데 많이 쓴 5개.
pub const FREQUENT_DAYS: i64 = 30;
pub const FREQUENT_MIN_USES: i64 = 5;
pub const FREQUENT_MAX: usize = 5;

/// 사용 기록(이름, 횟수, 많은 순)에서 바로 보일 도구를 고른다. 표에 있고 대분류가 있는 것만.
pub fn frequent(usage: &[(String, i64)]) -> Vec<&'static str> {
    usage
        .iter()
        .filter(|(_, n)| *n >= FREQUENT_MIN_USES)
        .filter_map(|(name, _)| spec(name))
        // 꿈의 통합 도구는 통합 실행만 쓴다(그 사용 기록으로 다른 실행의 목록이 바뀌지 않게).
        .filter(|s| {
            s.category.is_some()
                && !s.featured
                && s.group != Group::Dream
                && s.group != Group::Agents
        })
        .map(|s| s.name)
        .take(FREQUENT_MAX)
        .collect()
}

/// 바로 보이는 도구인가(늘 보이는 것 + 사용 기록으로 올린 것). 표에 없는 도구는 여기서 판단하지 않는다.
pub fn is_direct(name: &str, frequent: &[&str]) -> bool {
    spec(name).is_some_and(|s| s.category.is_none() || s.featured || frequent.contains(&s.name))
}

/// `tool_search` 설명에 붙는 대분류 색인. 실행과 상관없이 같다(프롬프트 캐시가 깨지지 않게).
pub fn category_index() -> String {
    let mut out = String::from("대분류(id, 이름: 설명 [도구]):\n");
    for c in Category::ALL {
        // Code mode의 실행 도구는 그 세션의 목록에 바로 있으므로 색인에 넣지 않는다(꺼진 세션에서 보이지 않게).
        // 숙고의 도구도 숙고 실행의 목록에만 있다(다른 실행의 색인이 바뀌지 않게). 꿈의 통합 도구도 같다.
        let names: Vec<&str> = TOOLS
            .iter()
            .filter(|t| {
                t.category == Some(c)
                    && t.group != Group::Repl
                    && t.group != Group::Ponder
                    && t.group != Group::Dream
            })
            .map(|t| t.name)
            .collect();
        out.push_str(&format!(
            "- {}, {}: {} [{}]\n",
            c.id(),
            c.label(),
            c.about(),
            names.join(", ")
        ));
    }
    out
}

pub fn spec(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.name == name)
}

/// 실행 하나가 쓸 수 있는 범위.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Policy {
    groups: u32,
    /// 이 등급까지 연다. `None`이면 아무것도 열지 않는다.
    max_grade: Option<Grade>,
    /// 사람이 지금 대화 중이다.
    pub human: bool,
    /// 스크립트가 다리로 부르는 호출(결정 0025): JSON을 줄 수 있는 도구는 글 대신 JSON을 준다.
    pub script: bool,
    /// 열린 갈래 안에서도 이 이름만 연다(꿈의 통합 실행, 결정 0079 B2-나). 있으면 찾기·부르기도 없다.
    only: Option<&'static [&'static str]>,
    /// 사람 없는 실행에 밖으로 나가는 도구([`OUTWARD_CARD_TOOLS`])를 카드로만 연다(결정 0078 A3-나 1절). 갈래·등급과
    /// 상관없이 이 이름들만 열고, 도구가 부를 때마다 카드를 올린다.
    outward: bool,
    /// 이 갈래들은 최대 등급과 상관없이 읽기 도구만 연다(다른 에이전트의 상한, 계획서 4.11: 최대 등급을 "읽기"로 둔
    /// 에이전트도 보고·진행(로컬 쓰기)은 늘 쓴다). 지금의 실행 종류는 모두 비어 있다.
    read_only: u32,
    /// 다른 에이전트의 실행이다: [`OTHER_AGENT_CLOSED`]를 닫는다(결정 0077 단계 3).
    other_agent: bool,
}

/// 사람 없는 실행이 카드로만 쓰는 밖으로 나가는 도구(결정 0078 A3-나 1절): 메일 보내기, 일정 지우기, Discord 글 올리기.
/// 참석자 있는 일정은 캘린더 도구 안에서 카드로 간다([`Policy::outward_cards`]). 안드로이드 기기 동작은 넣지 않는다:
/// 기기는 대화와 맡긴 작업에서만 쓰고(결정 0073), 화면 보기 없이 누르기만 열 수는 없다.
pub const OUTWARD_CARD_TOOLS: &[&str] = &["mail_send", "calendar_delete", "discord_post"];

impl Policy {
    /// 아무것도 열지 않는다(토큰만 있는 실행).
    pub const NONE: Policy = Policy {
        groups: 0,
        max_grade: None,
        human: false,
        script: false,
        only: None,
        outward: false,
        read_only: 0,
        other_agent: false,
    };

    pub const fn new(groups: &[Group], max_grade: Grade, human: bool) -> Self {
        let mut bits = 0;
        let mut i = 0;
        while i < groups.len() {
            bits |= groups[i].bit();
            i += 1;
        }
        Policy {
            groups: bits,
            max_grade: Some(max_grade),
            human,
            script: false,
            only: None,
            outward: false,
            read_only: 0,
            other_agent: false,
        }
    }

    /// 도구 목록만 같게 보이고 아무것도 부르지 못하는 범위(세션 정리, 결정 0004): 갈래는 목록을 고르는 데만 쓰이고
    /// (Code mode의 실행 도구, 다른 에이전트 도구), 등급이 없어 어떤 도구도 열리지 않는다. MCP 서버는 이 범위의
    /// 호출을 모두 거절한다([`Self::list_only`]). 보고 갈래를 늘 넣어 [`Self::NONE`](PoC 토큰)과 같아지지 않게 한다.
    pub const fn listing(groups: &[Group]) -> Policy {
        let mut bits = Group::Report.bit();
        let mut i = 0;
        while i < groups.len() {
            bits |= groups[i].bit();
            i += 1;
        }
        Policy {
            groups: bits,
            ..Policy::NONE
        }
    }

    /// 목록만 보이는 범위인가([`Self::listing`]).
    pub fn list_only(&self) -> bool {
        self.max_grade.is_none() && self.groups != 0
    }

    /// 다른 에이전트의 실행 범위로 표시한다: [`OTHER_AGENT_CLOSED`]를 닫는다.
    pub const fn for_other_agent(self) -> Policy {
        Policy {
            other_agent: true,
            ..self
        }
    }

    /// 사람 없는 실행에 밖으로 나가는 도구를 카드로만 연다(결정 0078 A3-나 1절).
    pub const fn with_outward_cards(self) -> Policy {
        Policy {
            outward: true,
            ..self
        }
    }

    /// 밖으로 나가는 일을 카드로 청할 수 있는 사람 없는 실행인가.
    pub fn outward_cards(&self) -> bool {
        self.outward && !self.human
    }

    /// 이 이름만 열도록 좁힌다(꿈의 통합 실행, 결정 0079 B2-나).
    pub const fn only(self, names: &'static [&'static str]) -> Policy {
        Policy {
            only: Some(names),
            ..self
        }
    }

    /// 이름으로 좁힌 실행인가: 도구 목록에 찾기·부르기를 두지 않고 열린 도구만 바로 둔다.
    pub fn narrowed(&self) -> bool {
        self.only.is_some()
    }

    /// 스크립트에 넘길 범위(결정 0025): 이 실행의 범위에서 사람 없음으로 하고, 보고·스스로를 부르는 것·새 자동
    /// 실행을 거는 갈래(코드, 루틴, 작업, 후속 조치, 감시, 스킬 쓰기, push)와 돈을 쓰는 이미지 생성을 뺀다.
    /// 넓어지는 것은 없다.
    pub fn for_script(self) -> Policy {
        let drop = Report.bit()
            | SkillWrite.bit()
            | Code.bit()
            | Routines.bit()
            | Tasks.bit()
            | TaskRun.bit()
            | Followups.bit()
            | Watches.bit()
            | DevPush.bit()
            | Images.bit()
            | Packages.bit()
            | Approvals.bit()
            | App.bit()
            | Android.bit();
        Policy {
            groups: self.groups & !drop,
            max_grade: self.max_grade,
            human: false,
            script: true,
            only: self.only,
            // 스크립트는 밖으로 나가는 카드를 올리지 않는다.
            outward: false,
            read_only: self.read_only,
            other_agent: self.other_agent,
        }
    }

    /// 이 갈래는 읽기 도구만 연다(다른 에이전트의 상한, 계획서 4.11). 갈래를 열지는 않는다.
    pub const fn with_read_only(self, group: Group) -> Policy {
        Policy {
            read_only: self.read_only | group.bit(),
            ..self
        }
    }

    /// 두 범위가 함께 허락하는 것(다른 에이전트의 실행: 부른 쪽의 범위 ∩ 에이전트 상한, 계획서 4.11).
    /// 갈래·사람 있음·스크립트·밖으로 나가는 카드는 둘 다 있어야 하고, 등급은 낮은 쪽(어느 하나가 없으면 없음),
    /// 읽기만 여는 갈래는 합친다. 넓어지는 것은 없다.
    ///
    /// 이름으로 좁힌 목록([`Self::only`])은 한쪽만 있으면 그것을 쓴다. 둘 다 있으면 `self`의 것을 쓴다: 목록이
    /// `'static`이라 교집합을 새로 만들 수 없다. 지금 좁힌 목록을 가진 쪽은 실행 종류(꿈)뿐이고 에이전트 상한은
    /// 목록을 쓰지 않으므로 이 경우가 생기지 않는다.
    // 다른 에이전트의 실행(`AgentRunner::run_agent`)이 쓴다. 엔진이 부르는 것은 단계 3이다.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn intersect(&self, other: &Policy) -> Policy {
        let max_grade = match (self.max_grade, other.max_grade) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
        Policy {
            groups: self.groups & other.groups,
            max_grade,
            human: self.human && other.human,
            script: self.script && other.script,
            only: self.only.or(other.only),
            outward: self.outward && other.outward,
            read_only: self.read_only | other.read_only,
            other_agent: self.other_agent || other.other_agent,
        }
    }

    /// 갈래 하나를 더한다(Code mode 세션의 실행 도구, 결정 0070).
    pub const fn with(self, group: Group) -> Policy {
        Policy {
            groups: self.groups | group.bit(),
            ..self
        }
    }

    /// Code mode 프로그램이 부르는 범위(결정 0070): 부른 실행의 범위 그대로다(사람 있음도). 직접 호출과 같은 규칙을
    /// 지키려는 것이다(명세 3절 불변식 1). 결과 보고(최종 값이 모델에게 간다)와 실행 도구 자신만 뺀다. 자주 거르는
    /// 읽기 도구는 글 대신 JSON을 준다(스크립트 다리와 같다).
    pub fn for_repl(self) -> Policy {
        Policy {
            groups: self.groups & !(Report.bit() | Repl.bit()),
            script: true,
            ..self
        }
    }

    /// 선언된 도구를 쓸 수 있는가.
    pub fn allows_spec(&self, spec: &ToolSpec) -> bool {
        (self.regular(spec) || self.outward(spec))
            && self.only.is_none_or(|names| names.contains(&spec.name))
            && !(self.other_agent && OTHER_AGENT_CLOSED.contains(&spec.name))
    }

    /// 갈래와 등급으로 열리는가(밖으로 나가는 카드 길과 상관없이).
    fn regular(&self, spec: &ToolSpec) -> bool {
        self.groups & spec.group.bit() != 0
            && self.allows_grade(spec.grade, spec.human_only)
            && (self.read_only & spec.group.bit() == 0 || spec.grade <= Grade::Read)
    }

    /// 사람 없는 실행에 밖으로 나가는 카드 길(결정 0078 A3-나 1절)로 열리는가.
    fn outward(&self, spec: &ToolSpec) -> bool {
        self.outward_cards()
            && !spec.human_only
            && spec.grade != Grade::Forbidden
            && OUTWARD_CARD_TOOLS.contains(&spec.name)
    }

    /// 이 도구가 밖으로 나가는 카드 길로만 열렸는가: 갈래·등급으로는 없고 카드 길로만 받은 실행이다. 이때만 도구가
    /// 문지기(자율 멈춤·거절 기억·카드 예산, [`crate::outward::admit`])를 지난다. 갈래·등급으로 원래 가진 실행(사용자가
    /// 맡긴 후속 조치·작업)은 예전 승인 카드 길 그대로다.
    pub fn outward_only(&self, tool: &str) -> bool {
        spec(tool).is_some_and(|s| !self.regular(s) && self.outward(s) && self.allows_spec(s))
    }

    /// 등급과 사람 필요 여부만으로(나중의 기기 명령처럼 표에 없는 동작).
    pub fn allows_grade(&self, grade: Grade, human_only: bool) -> bool {
        grade != Grade::Forbidden
            && self.max_grade.is_some_and(|max| grade <= max)
            && (!human_only || self.human)
    }

    /// 이름으로. 표에 없는 도구는 열지 않는다.
    pub fn allows(&self, name: &str) -> bool {
        spec(name).is_some_and(|s| self.allows_spec(s))
    }

    pub fn has_group(&self, group: Group) -> bool {
        self.groups & group.bit() != 0
    }

    /// 열린 도구 이름(표 순서).
    pub fn tool_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        TOOLS.iter().filter(|t| self.allows_spec(t)).map(|t| t.name)
    }
}

// ---- 묻기 카드에 고정하는 실행 범위(결정 0078 A3) ----

impl Policy {
    /// 카드에 고정할 범위. 이름으로 좁힌 실행(꿈의 통합)은 카드로 묻지 않는다(`None`).
    pub fn to_json(self) -> Option<serde_json::Value> {
        if self.narrowed() {
            return None;
        }
        let mut v = serde_json::json!({
            "groups": self.groups,
            "max_grade": self.max_grade.map(Grade::as_str),
            "human": self.human,
            "script": self.script,
            "outward": self.outward,
        });
        // 읽기만 여는 갈래는 있을 때만 싣는다(예전 카드의 모양 그대로).
        if self.read_only != 0 {
            v["read_only"] = self.read_only.into();
        }
        if self.other_agent {
            v["other_agent"] = true.into();
        }
        Some(v)
    }

    /// 카드에 고정한 범위를 되살린다.
    pub fn from_json(v: &serde_json::Value) -> Option<Policy> {
        let groups = u32::try_from(v["groups"].as_u64()?).ok()?;
        let max_grade = match v["max_grade"].as_str() {
            Some(s) => Some(Grade::parse(s)?),
            None => None,
        };
        Some(Policy {
            groups,
            max_grade,
            human: v["human"].as_bool()?,
            script: v["script"].as_bool().unwrap_or(false),
            only: None,
            outward: v["outward"].as_bool().unwrap_or(false),
            read_only: v["read_only"]
                .as_u64()
                .and_then(|b| u32::try_from(b).ok())
                .unwrap_or(0),
            other_agent: v["other_agent"].as_bool().unwrap_or(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_category_and_few_are_direct() {
        for t in TOOLS {
            assert!(
                t.category.is_some() || t.name == "report_result",
                "{} 대분류 없음",
                t.name
            );
        }
        let direct = TOOLS.iter().filter(|t| is_direct(t.name, &[])).count();
        assert!(
            direct * 3 <= TOOLS.len(),
            "바로 보이는 도구는 3분의 1 이하: {direct}"
        );
        let index = category_index();
        for c in Category::ALL {
            assert!(index.contains(c.about()), "{}", c.id());
            assert_eq!(Category::parse(c.id()), Some(c));
            assert_eq!(Category::parse(c.label()), Some(c));
        }
        assert!(index.contains("mail_send"));
    }

    #[test]
    fn usage_promotes_only_catalogued_tools_over_the_threshold() {
        let usage = vec![
            ("browser_snapshot".to_owned(), 7),
            ("report_result".to_owned(), 50),
            ("browser_open".to_owned(), 12),
            ("tool_search".to_owned(), 9),
            ("mail_read".to_owned(), 5),
            ("followup_list".to_owned(), 4),
        ];
        let f = frequent(&usage);
        assert_eq!(f, vec!["browser_snapshot", "mail_read"]);
        assert!(is_direct("browser_snapshot", &f));
        assert!(!is_direct("followup_list", &f));
        assert!(is_direct("report_result", &[]));
        assert!(!is_direct("tool_search", &f), "표 밖은 따로 다룬다");
    }

    #[test]
    fn every_tool_is_declared_once() {
        for (i, t) in TOOLS.iter().enumerate() {
            assert!(
                TOOLS[i + 1..].iter().all(|o| o.name != t.name),
                "{} 두 번",
                t.name
            );
        }
    }

    /// 성질과 틀의 항목(결정 0078): 사람 없이 부를 수 있는 쓰기 도구는 틀의 항목이 있거나, 여기 적은 까닭으로 틀 밖이다.
    #[test]
    fn unattended_writes_are_covered_by_the_bounds() {
        // 틀이 다루지 않는 쓰기(사람 없이도 부를 수 있다): 까닭을 함께 적는다.
        let outside = [
            // 정하기는 도구 안에서 사람이 대화 중인지 본다(결정 0060).
            "profile_image",
            // 작업 세션의 진행 알림이다(상태를 바꾸지 않는다).
            "task_update",
            // 늘 승인 카드다(개발 작업, 결정 0020).
            "dev_push",
            // 사람이 시작한 대화와 맡긴 작업에만 열린다(실행 종류가 정한다, 결정 0046·0047).
            "image_generate",
            "lib_install",
            // 꿈의 통합 실행에만 열리고, 연산마다 도구 안에서 기억(주제·영역)·보관 항목으로 틀을 본다(결정 0079 B2-나).
            "memory_consolidate",
            // 꿈의 자기 평가 실행에만 열리고, 데몬 안의 교훈만 바꾼다(결정 0079 B3-가).
            "lessons_submit",
            // 카드를 청할 뿐 스스로는 아무것도 바꾸지 않는다(결정 0078 A3 2절). 허용은 사용자가 카드에서 한다.
            "bounds_request",
        ];
        for t in TOOLS {
            match t.item {
                Some(item) => {
                    assert_eq!(t.nature, item.spec().nature, "{}: 성질은 항목의 것", t.name);
                }
                None => {
                    if t.grade != Read && !t.human_only {
                        assert!(outside.contains(&t.name), "{}: 틀의 항목이 없다", t.name);
                    }
                    if t.grade == Read {
                        assert_eq!(t.nature, Nature::Read, "{}", t.name);
                    }
                }
            }
            assert!(
                !(t.nature == Nature::Read && t.grade != Read),
                "{}: 쓰기 등급인데 읽기 성질",
                t.name
            );
        }
        for name in outside {
            assert!(spec(name).is_some_and(|s| s.item.is_none()), "{name}");
        }
        let of = |name: &str| spec(name).map(|s| (s.item, s.nature)).unwrap();
        assert_eq!(
            of("memory_write"),
            (Some(Item::MemoryTopic), Nature::OwnReversible)
        );
        assert_eq!(of("memory_delete"), (None, Nature::OwnHard));
        assert_eq!(
            of("calendar_delete"),
            (Some(Item::CalendarDelete), Nature::OwnHard)
        );
        assert_eq!(of("mail_send"), (Some(Item::MailSend), Nature::Outward));
        assert_eq!(
            of("browser_open"),
            (Some(Item::BrowseGranted), Nature::Read)
        );
        assert_eq!(
            of("browser_login"),
            (Some(Item::BrowseAct), Nature::Outward)
        );
        assert_eq!(of("addon_call"), (Some(Item::Addons), Nature::Outward));
        assert_eq!(of("mail_read"), (None, Nature::Read));
        assert_eq!(
            of("agenda_add"),
            (Some(Item::Agenda), Nature::OwnReversible)
        );
        assert_eq!(
            of("agenda_update"),
            (Some(Item::Agenda), Nature::OwnReversible)
        );
        assert_eq!(of("agenda_list"), (None, Nature::Read));
    }

    #[test]
    fn policy_combines_group_grade_and_human() {
        let background = Policy::new(&[Report, Memory, Google], LocalWrite, false);
        assert!(background.allows("memory_write"));
        assert!(
            !background.allows("memory_delete"),
            "사람이 없으면 지우지 않는다"
        );
        assert!(!background.allows("mail_send"), "외부 쓰기는 등급 밖");
        assert!(!background.allows("browser_open"), "갈래가 닫혀 있다");
        assert!(!background.allows("nope"), "표에 없는 도구");

        let chat = Policy::new(&[Report, Memory, Google, Browser], ExternalWrite, true);
        assert!(chat.allows("memory_delete") && chat.allows("browser_login"));
        assert!(
            !chat.allows_grade(Grade::Forbidden, false),
            "금지는 늘 닫힌다"
        );
        assert!(!Policy::NONE.allows("report_result"));
        assert!(!Policy::NONE.allows_grade(Read, false));
    }

    /// 다른 에이전트의 범위(계획서 4.11): 부른 쪽의 범위 ∩ 에이전트 상한. 어느 쪽보다도 넓어지지 않는다.
    #[test]
    fn intersect_never_widens() {
        let task = Policy::new(
            &[Report, TaskRun, Memory, Google, Browser],
            ExternalWrite,
            true,
        )
        .with_outward_cards();
        let cap = Policy::new(&[Report, TaskRun, Memory, Skills], LocalWrite, false);
        let both = task.intersect(&cap);
        assert_eq!(both, cap.intersect(&task), "순서와 상관없다");
        assert!(both.has_group(Memory) && both.has_group(TaskRun));
        assert!(!both.has_group(Google), "한쪽에만 있는 갈래는 닫힌다");
        assert!(!both.has_group(Skills));
        assert!(both.allows("memory_write") && both.allows("task_update"));
        assert!(!both.allows("mail_send") && !both.allows("memory_delete"));
        assert!(!both.human, "사람 있음은 둘 다 있어야");
        assert!(!both.outward_cards(), "카드 길도 둘 다 있어야");

        // 등급은 낮은 쪽, 어느 하나가 없으면 없음.
        let read = Policy::new(&[Report, Memory], Read, true);
        assert!(!task.intersect(&read).allows("memory_write"));
        assert!(task.intersect(&read).allows("memory_search"));
        assert!(!task.intersect(&Policy::NONE).allows("report_result"));
        assert_eq!(task.intersect(&Policy::NONE).tool_names().count(), 0);

        // 스크립트 표시도 둘 다 있어야.
        assert!(!task.for_script().intersect(&cap).script);
        assert!(task.for_script().intersect(&cap.for_script()).script);

        // 이름 목록은 한쪽만 있으면 그것.
        let dream = Policy::new(&[Report, Memory, Dream], LocalWrite, false).only(DREAM_TOOLS);
        let narrowed = cap.intersect(&dream);
        assert!(narrowed.narrowed());
        assert!(!narrowed.allows("memory_write"), "목록 밖");
        assert!(dream.intersect(&cap).narrowed());
    }

    /// 읽기만 여는 갈래: 등급이 로컬 쓰기여도 그 갈래의 쓰기 도구는 닫히고, 다른 갈래는 그대로다.
    #[test]
    fn read_only_groups_open_only_reads() {
        let cap = Policy::new(&[Report, TaskRun, Memory], LocalWrite, false).with_read_only(Memory);
        assert!(cap.allows("memory_search") && !cap.allows("memory_write"));
        assert!(cap.allows("task_update"), "다른 갈래의 로컬 쓰기는 그대로");
        assert!(
            !cap.with_read_only(Google).has_group(Google),
            "갈래를 열지는 않는다"
        );
        // 합치면 읽기만 여는 갈래가 남는다(넓어지지 않는다).
        let task = Policy::new(&[Report, TaskRun, Memory], ExternalWrite, false);
        assert!(!task.intersect(&cap).allows("memory_write"));
        assert!(task.intersect(&cap).allows("task_update"));
        // 카드에 고정한 범위도 되살아난다. 비어 있으면 예전 모양 그대로.
        let json = cap.to_json().unwrap();
        assert_eq!(Policy::from_json(&json), Some(cap));
        assert!(task.to_json().unwrap().get("read_only").is_none());
    }
}
