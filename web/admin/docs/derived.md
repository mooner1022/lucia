# 서버가 계산해 주는 값(`ui`, `consts`)

예전 화면 코드(`crates/luciad/src/admin/view/*.rs`, 지금은 시험에서만 컴파일된다)는 이름·결·설명·한도를 **데몬의 Rust 코드를 불러** 얻었다.

> 예전 화면 코드(`crates/luciad/src/admin/view/*.rs`)는 화면을 다 옮긴 뒤 지웠다(결정 0061). 아래 "바꾼 호출" 칸의 파일과 줄 번호는 그때의 것이고(커밋 `7eafdc8`에서 볼 수 있다), 값이 어디서 왔는지 알려 주는 기록이다.
브라우저는 Rust를 부를 수 없고, 그 표를 TypeScript로 다시 만들지도 않는다. 그래서 데몬(`crates/luciad/src/admin/derive.rs`, `extra.rs`)이 그 값을 JSON에 실어 보낸다.
이 문서는 **무엇이 JSON 어디에 실리는지**와 **그것이 바꾼 예전 호출**을 화면 파일마다 적는다. 화면을 짜는 쪽은 이 문서만 보고 값을 찾는다.

## 0. 읽는 법

### 값이 오는 곳

| 이름 | 어디 | 뜻 |
|---|---|---|
| `snapshot.<목록>[i].ui` | `data.snapshot` 안 목록의 i번째 항목 | 그 항목 하나에서 나오는 값 |
| `snapshot.<객체>.ui` | `discord`, `google`, `backup`처럼 객체 하나 | 그 객체에서 나오는 값 |
| `snapshot.ui` | `data.snapshot.ui` | 스냅숏 여러 칸을 합쳐야 나오는 값 |
| `name` | `data.name` | 화면 전체의 값: 관리 화면과 앱에 보이는 이름(14장) |
| `consts` | `data.consts` | 데이터와 상관없는 표·한도·이름표 |
| `extra…` | `data.extra` | 화면마다 다른 덧붙임(기억 항목, 스킬, 캐릭터). 그 안의 항목에도 `ui`가 있다 |

- 짝 배열 두 개는 **첫 요소**에 `ui`가 붙는다: `snapshot.watches[i][0].ui`(`[감시, 원천 상태 | null]`), `snapshot.clients[i][0].ui`(`[클라이언트, 연결됨]`).
- `goals[i]`는 `{ goal, log, children }`이고 `ui`는 `goals[i].ui`다(`goals[i].goal.ui`가 아니다).
- 목표의 `children`, 루틴의 `runs`, 목표의 `log`처럼 안쪽 목록의 항목에는 바깥 코드를 부른 값이 없어 `ui`가 없다.
- `snapshot.expressions`는 `null`일 수 있다(이모지를 다루지 않는 데몬). `ui`는 `expressions.emoji[i]`, `expressions.stickers[i]`에 붙는다.

### 이름 규칙

- `*_label`, `label`, `summary`, `text`로 끝나는 글은 **화면에 그대로 적는 글**이다.
- `tone`은 `"ok" | "muted" | "info" | "warn" | "bad"`(`Badge`·`Dot`의 `tone`과 같은 말)다.
- `consts`의 표 행 `key`와 항목 `ui`의 `*_key`·`security_mode`는 **같은 값**이라 `consts` 표에서 찾을 때 쓴다. 이 값은 폼이 보내는 값(`as_str()`)과도 같다.
- `null`은 "없음/모름"이다. 문서에 `string | null`이라 적은 칸은 `null`일 때 그 부분을 그리지 않는다(없으면 원문을 쓰라고 적은 칸은 그렇게 한다).
- `ui` 안의 불리언(`can_*`, `is_*`, `uses_*`, `open`, `pending`, `active`, `usable`, `deleted`, `editable`)은 열거형 비교를 대신한다. **열거형 원본을 비교하지 않고 이 불리언을 쓴다.**
- 숫자·돈·시각 표기(`num`, `usd`, `bytes`, `when`, `exact`)는 `src/lib/format.ts`에 있다. 여기서 다시 주지 않는다.
- 글을 `n`자로 자르는 `chars().take(n)`(`view/work.rs:134,198`, `view/activity.rs:120`)은 유니코드 글자 단위이고 화면이 한다. 같은 결과를 내려면 `[...글].slice(0, n).join('')`을 쓴다(`String.prototype.slice`는 UTF-16 단위라 이모지가 깨진다).
- 문자열의 UTF-8 바이트 수가 필요한 곳(`view/system.rs:78`, `view/lucia.rs:329,377`)은 서버가 숫자로 준다(`snapshot.ui.memory_bytes`, 캐릭터는 6장). 브라우저에서 `.length`로 세지 않는다.
- 그림 주소 뒤의 캐시 방지 값(`view/browser.rs:247`의 `chrono::Utc::now().timestamp_millis()`)은 요청할 때마다 새로 정하는 값이라 화면이 `Date.now()`로 정한다.

### 열거형의 원본 모양(비교하지 않기를 권하지만 알아 둘 것)

저장소의 열거형은 **대문자로 시작하는 변형 이름**으로 직렬화된다(`"Active"`). 예외가 있어 적는다.

| 칸 | 값 |
|---|---|
| `approvals[i].status` | `"Pending" "Approved" "Sent" "Denied" "Expired" "Failed"` (글·결은 `ui.status`, `ui.tone`) |
| `goals[i].goal.status` | `"Active" "Waiting" "Done" "Abandoned"` |
| `routines[i].routine.status` | `"Review" "Active" "Paused" "Done"` |
| `watches[i][0].status` | `"Pending" "Active" "Paused" "Removed"` |
| `followups_*[i].status` | `"Open" "Done" "Cancelled" "Failed"` |
| `tasks_*[i].status` | **snake_case**: `"created" "running" "waiting_approval" "waiting_input" "reported" "done" "failed" "cancelled" "expired"` |
| `memories[i].section`, 기억 항목 | `"Me" "Topic" "Area"` (`ui.section_key`는 `"me" "topic" "area"`) |
| 기억 개정 `action` | `"Write" "Delete"` |
| `snapshot.security_mode` | `"Strict" "Standard" "Open"` (`snapshot.ui.security_mode`는 `"strict" "standard" "open"`) |
| `routines[i].routine.trigger` | `{ "Cron": "식" }`, `{ "Every": { "minutes": n, "window": "HH:MM-HH:MM" \| null } }`, `{ "Change": "원천" }` (글은 `ui.trigger_label`) |
| `discord.state` | `"NotConfigured"`, `{ "Connecting": { "bot" } }`, `{ "Connected": { "bot" } }`, `{ "Stopped": { "reason" } }` (`discord.ui.state`가 풀어 준다) |

---

## 1. 공통 틀 (`view/ui.rs`와 모든 화면이 쓰는 것)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.activity[i].ui.icon` | `string`. 활동 종류의 아이콘 이름(`Icon name`이 받는 이름: `search mail calendar send x-circle shield memory chat clock link upload smile spark activity`). 모르는 종류는 `activity` | `view/ui.rs:107` `activity_icon(&a.kind)` (쓰는 곳 `view/home.rs:182`, `view/activity.rs:51`) |
| `snapshot.activity[i].ui.detail` | `string`. 요약이 종류 이름(`ui.label`)으로 시작하면 그 앞부분과 `:`·공백을 뺀 글. 제목 아래 작은 글로 쓴다 | `view/ui.rs:633` `activity_detail(&a.kind, &a.summary)` (`view/home.rs:183`, `view/activity.rs:52`) |
| `consts.pages[]` | `{ key, path, label, nav_label, tab_label }[]`, `Page::ALL` 순서. `key`는 응답의 `page`와 같다(`"overview" "work" … "safety" "notify" "tasks" "system" "start"`). `label`은 화면 제목, `nav_label`은 메뉴 이름(설정 셋은 모두 `"설정"`), `tab_label`은 보조 탭 이름 | `view/ui.rs:454` `p.tab_label()`, `view/ui.rs:529` `p.path()`, `view/ui.rs:531` `p.nav_label()`, 화면 제목 `p.label()`; `view/home.rs:42,50,59,72` 등 `Page::X.path()` |
| `consts.categories[]` | `{ key, label, icon, path, tabs: { key, label, path, icon, page, overview, object }[] }[]`(결정 0083). 메뉴·찾기의 표. `page`는 탭의 자료를 내는 화면 키, `overview`는 카테고리의 개요(제목이 카테고리 이름 그대로이고 홈 격자의 화면 목록에는 넣지 않는다), `object`는 탭의 주인(`"lucia"`면 "Lucia › …"로 적는다) | `admin/categories.rs` `CATEGORIES`, `table()` |
| `nav` | `{ category, tab, detail } \| null`. 지금 주소의 카테고리·탭 키. `detail`이면 탭 아래 항목 세부(그 화면만 그린다). 홈·로그인 없이 여는 화면은 `null` | `categories::resolve`, `hub::nav_json` |
| `categories[]` | `{ key, label, icon, path, status, tone, attention }[]`. 카테고리 요약(첫 화면 제목 옆의 상태 한 줄, 홈 격자·주 메뉴의 개수) | `hub::summaries` |
| `notices[i].category`, `.tab` | `string \| null`. 그 줄의 자리(카테고리·탭 키). 링크 주소(`page`)로 찾는다. 메뉴(카테고리·화면 옆)의 개수가 쓴다 | `hub::place`, `hub::notice_json` |
| `snapshot.hub` | `HubCounts`: 스냅숏에 없던 개수(자율 멈춤·예산, 기다리는 묻기, 꿈의 기다리는 연산·제안·교훈, 스킬, 에이전트, 열린 대화방). 요약·확인할 것을 데몬이 계산하는 데 쓴다 | `hub::counts` |

이미 있던 것: `data.notices`, `data.overall`, `data.pending`(`view/ui.rs:564-570`의 `notices(s)`, `overall(&found)`, 승인 대기 수), `data.title`·`data.path`(`page.label()`, `page.path()`).
`Tone` 값은 `Tone::class()`와 같은 글이라(`"ok"` …) 그대로 `tone`에 쓴다.

**주지 않은 것**

| 템플릿 | 호출 | 까닭 |
|---|---|---|
| `view/ui.rs:98` | `tone_icon(tone)` | 결 → 아이콘 이름 표시뿐이다(`ok`→`check-circle`, `bad`→`x-circle`, `warn`→`alert`, `info`·`muted`→`info`). 화면이 한다 |
| `view/ui.rs:488` | `nav_icon(page)` | 메뉴 아이콘은 `src/lib/nav.ts`가 갖고 있다 |
| `view/ui.rs:506` | `NAV`(메뉴 묶음) | 결정 0083에서 메뉴는 `consts.categories`가 됐다 |
| `view/ui.rs:529` | `p.is_nav_current(page)`(`admin/snapshot.rs`) | 결정 0083에서 지금 칸은 `nav.category`로 정한다 |

---

## 2. 홈 (`view/home.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.discord.ui.status`, `.tone`, `.bot` | 연결 상태 글·결, 봇 이름(`string \| null`) (이전부터) | `view/home.rs:17` `discord_status(&s.discord.state)`, `view/home.rs:46` `discord_bot(&s.discord.state)` |
| `snapshot.google.ui.status`, `.tone` | Google 연결 상태 글·결. 오류 > 읽기만 > 연결됨 > 동의 전 > 연결 안 됨 순으로 정한 값 | `view/home.rs:18` `google_status(&s.google)` (`view/connections.rs:13`) |
| `snapshot.schedules[i].ui.label` | 루틴 이름(이전부터) | `view/home.rs:75` `routine_label(&r.id)` |
| `snapshot.goals[i].ui.open` | `boolean`. 진행 중이거나 사람 차례인 목표 | `view/home.rs:139,151` `v.goal.status.open()` |
| `snapshot.activity[i].ui.label`, `.tone`, `.icon`, `.detail` | 제목, 결, 아이콘, 작은 글(`label`·`tone`은 이전부터) | `view/home.rs:181-183` `activity_label`, `activity_tone(..).class()`, `activity_icon`, `activity_detail` |
| `snapshot.approvals[i].ui.pending` | `boolean`. 승인 대기인가 | `view/home.rs:27` `a.status == ApprovalStatus::Pending` |
| `consts.security.modes[]` | `{ key, label, icon, summary, items: string[], keeps: string[] }[]`, 순서 엄격·기본·해제. `key`는 `"strict" "standard" "open"`(폼 `mode`의 값). `icon`은 아이콘 이름(`lock`·`shield`·`unlock`. 이모지가 아니다: 결정 0062). `items`는 그 모드가 달라지는 것(엄격 `STRICT_ITEMS`, 해제 `OPEN_ITEMS`, 기본은 `[]`), `keeps`는 해제에서도 그대로 두는 것(해제 `OPEN_KEEPS`, 나머지 `[]`) | `view/home.rs:234` `Mode::ALL`, `:236` `m.icon()`·`m.label()`, `:237` `m.summary()`, `:241` `m.as_str()`, `:252` `STRICT_ITEMS`, `:254` `OPEN_ITEMS`, `:256` `OPEN_KEEPS` |
| `snapshot.ui.security_mode` | `"strict" \| "standard" \| "open"`. 지금 모드. `consts.security.modes`의 `key`와 맞춘다 | `view/home.rs:228` `now.label()`, `:235,238` `m == now` |

권한 모드 패널의 `full`(설정 화면)에서 세 목록의 제목은 템플릿에 적힌 글이다: "엄격 [제안]" = `modes[strict].items`, "해제(사람이 대화 중인 실행만)" = `modes[open].items`, "해제에서도 그대로 두는 것" = `modes[open].keeps`.

**주지 않은 것**: 없음. `upcoming_panel`의 행 만들기(`view/home.rs:114-170`)와 건수 세기는 스냅숏 값만 읽는다(목표는 위 `ui.open`을 쓴다).

---

## 3. 할 일 (`view/work.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.goals[i].ui.open` | `boolean` | `view/work.rs:9,29,47` `g.status.open()` |
| `snapshot.goals[i].ui.status_label` | `string`. "진행 중", "사람 차례", "완료", "포기" | `view/work.rs:48` `g.status.label()` |
| `snapshot.nudges[i].ui.stage_label` | `string`. `stage`가 0이면 "아직 알리지 않음", 1 "소식 보냄", 2 "알림 보냄", 그 밖 "확인 카드 보냄" | `view/work.rs:108` `match n.stage { 0 => …, 1 => …, 2 => …, _ => … }` |
| `snapshot.tasks_open[i].ui.status_label` | `string`. 작업 상태 이름("대기", "하는 중", …) | `view/work.rs:132` `t.status.label()` |
| `snapshot.tasks_closed[i].ui.status_label` | 같음 | `view/work.rs:147` `t.status.label()` |
| `snapshot.tasks_open[i].ui.agent_name`·`room_href` | `string\|null`. 다른 에이전트가 맡은 작업이면 그 이름과 맡김 방 주소(`/rooms/<id>`), 아니면 null. `tasks_closed`에도 같다(22.4) | `admin/derive.rs` `Snapshot.task_rooms`(`admin/rooms.rs` `task_rooms`) |
| `snapshot.tasks_closed[i].ui.tone` | `Tone`. 완료면 `ok`, 아니면 `warn`. (`tasks_open`에도 같은 칸이 있으나 쓰지 않는다) | `view/work.rs:143` `t.status == lucia_core::TaskStatus::Done` |
| `snapshot.followups_open[i].ui.uses_browser` | `boolean`. 이 후속 조치가 그 시각에 브라우저(누르기·입력)를 쓸 수 있나. `false`이면 "브라우저 허용" 단추를 보인다 | `view/work.rs:172,176` `crate::autonomy::followup_uses_browser(&f.origin)` |
| `snapshot.followups_open[i].ui.origin_label` | `string`. "브라우저 허용함"(사용자가 허용), "대화에서 등록(브라우저 사용)", "브리핑에서 등록(위임 사이트 읽기만)" | `view/work.rs:171-173` `f.origin == crate::autonomy::ORIGIN_USER` + `followup_uses_browser` |
| `snapshot.followups_closed[i].ui.status_label` | `string`. "예정", "함", "취소", "실패" | `view/work.rs:196` `f.status.label()` |
| `snapshot.followups_closed[i].ui.tone` | `Tone`. 실패 `bad`, 함 `ok`, 그 밖 `muted` | `view/work.rs:189-190` `lucia_store::FollowupStatus::Failed/Done => Tone::…` |

`followups_open[i].ui`와 `followups_closed[i].ui`는 같은 칸들(`status_label`, `tone`, `uses_browser`, `origin_label`)을 모두 가진다.

**주지 않은 것**: 없음. (`r.chars().take(80)`, `g.interests.replace('\n', ", ")`는 글 다듬기라 화면이 한다.)

---

## 4. 자동화 (`view/automation.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.routines[i].ui.status_label` | `string`. "승인 대기", "켜짐", "멈춤", "끝남" | `view/automation.rs:32` `r.status.label()` |
| `snapshot.routines[i].ui.tone` | `Tone`. 켜짐 `ok`, 승인 대기 `warn`, 그 밖 `muted` | `view/automation.rs:32` `match r.status { R::Active => Tone::Ok, R::Review => Tone::Warn, _ => Tone::Muted }` |
| `snapshot.routines[i].ui.trigger_label` | `string`. "cron …", "n시간마다(창)", "새 변화마다(…, 사전 체크 때)" | `view/automation.rs:35` `crate::routines::trigger_label(&r.trigger)` |
| `snapshot.routines[i].ui.can_run`, `.can_pause` | `boolean`. 켜짐일 때만 참. "지금 실행"(`/routines/{id}/run`), "멈추기"(`/routines/{id}/pause`) 단추 | `view/automation.rs:43` `R::Active => { run, pause }` |
| `snapshot.routines[i].ui.resume_label` | `string \| null`. 멈춤이면 "다시 켜기", 승인 대기면 "켜기(승인)", 그 밖(켜짐·끝남)은 `null`이고 단추가 없다. 단추는 둘 다 `/routines/{id}/resume` | `view/automation.rs:44-46` `R::Paused => "다시 켜기"`, `R::Review => "켜기(승인)"`, `R::Done => {}` |
| `snapshot.watches[i][0].ui.status_label` | `string`. 멈춘 까닭을 포함한 글("감시 중", "멈춤"(다른 까닭), "멈춤(계속 바뀜)", "멈춤(로그인 필요)", "승인 대기", "지움") | `view/automation.rs:111` `w.status_label()` |
| `snapshot.watches[i][0].ui.tone` | `Tone`. 감시 중 `ok`, 승인 대기 `info`, 그 밖 `warn` | `view/automation.rs:111` `match w.status { W::Active => Tone::Ok, W::Pending => Tone::Info, _ => Tone::Warn }` |
| `snapshot.watches[i][0].ui.is_items` | `boolean`. 게시판(새 글) 감시인가(아니면 구간 감시) | `view/automation.rs:116,178` `w.is_items()` |
| `snapshot.watches[i][0].ui.via_label` | `string`. "로그인 없이 HTTP", "로그인 세션으로 HTTP", "브라우저로 읽기" | `view/automation.rs:118` `crate::watch::Via::parse(&w.fetcher).label()` |
| `snapshot.watches[i][0].ui.notify_label` | `string`. "바로 알림", "작은 모델이 골라 알림", 그 밖 "묶음 소식만" | `view/automation.rs:88` 안의 `notify_label(&w.notify)` (`:117`) |
| `snapshot.watches[i][0].ui.interval_min` | `number`. 이 감시의 간격 하한(분). 게시판 3, 구간 10 | `view/automation.rs:175-176` `crate::watch::interval_min(w.is_items())` |
| `snapshot.watches[i][0].ui.uses_browser` | `boolean`. 브라우저로 읽는 감시인가 | `view/automation.rs:96` `w.fetcher == lucia_store::watch_fetcher::BROWSER` |
| `snapshot.watches[i][0].ui.can_pause`, `.can_resume` | `boolean`. 감시 중이면 "멈추기", 멈춤이면 "다시 켜기" 단추(`/watches/{id}/pause`, `/watches/{id}/resume`) | `view/automation.rs:134-135` `W::Active =>`, `W::Paused =>` |
| `snapshot.watches[i][0].ui.editable` | `boolean`. 승인 대기가 아니면 "고치기"를 보인다 | `view/automation.rs:142` `w.status != W::Pending` |
| `snapshot.ui.browser_watches` | `number`. 켜져 있고 브라우저로 읽는 감시 수("브라우저 상시 켜짐" 안내, 0이면 안 보임) | `view/automation.rs:93-97` `w.status == W::Active && w.fetcher == watch_fetcher::BROWSER` |
| `consts.watch.now_daily_range` | `[number, number]`. 하루 알림 수 입력의 `min`, `max` | `view/automation.rs:153` `crate::watch::NOW_DAILY_RANGE.start()/.end()` |
| `consts.watch.host_gap_minutes` | `number`. 같은 사이트를 가져오는 간격 | `view/automation.rs:161` `crate::watch::HOST_GAP_MINUTES` |
| `consts.watch.interval_max` | `number`. 간격 상한(분) | `view/automation.rs:175-176` `crate::watch::INTERVAL_MAX` |
| `consts.watch.interval_min` | `{ items: number, region: number }`. 방식별 간격 하한(게시판 3, 구간 10). 항목의 `ui.interval_min`이 이미 그 항목의 값을 골라 준다 | `view/automation.rs:175-176` `crate::watch::interval_min(…)` |
| `consts.watch.notify[]` | `{ key, label }[]`. 알림 방식 고르기의 선택지(`key`가 폼 값, `w.notify`와 비교) | `view/automation.rs:187-188` `lucia_store::watch_notify::ALL` + `notify_label(n)` |
| `consts.watch.fetchers[]` | `{ key, label }[]`. 읽는 방식 고르기의 선택지(`key`가 폼 값, `w.fetcher`와 비교) | `view/automation.rs:194-195` `lucia_store::watch_fetcher::ALL` + `Via::parse(f).label()` |
| `consts.watch.browser_fetcher` | `string`. 브라우저로 읽는 방식의 `key` | `view/automation.rs:96` `lucia_store::watch_fetcher::BROWSER` |

**주지 않은 것**: 없음. `routines[i].runs[j]`에는 바깥 호출이 없다.

---

## 5. 활동 (`view/activity.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.activity[i].ui.groups` | `string[]`. 이 활동이 속한 거르개 `key`들(`"all"`은 늘 들어 있다). 거르개를 고르면 `groups`에 그 `key`가 든 것만 보인다(이전부터) | `view/activity.rs:20` `filter.matches(&a.kind)` |
| `consts.activity_filters[]` | `{ key, label }[]`. 거르개 칩, 순서대로(이전부터) | `view/activity.rs:42-43` `ActivityFilter::ALL`, `f.key()`, `f.label()` |
| `snapshot.activity[i].ui.label`, `.tone`, `.icon`, `.detail` | 제목, 결, 아이콘, 작은 글(`label`·`tone`은 이전부터) | `view/activity.rs:50-52` `activity_label`, `activity_tone(..).class()`, `activity_icon`, `activity_detail` |
| `snapshot.approvals[i].ui.status`, `.tone` | 승인 상태 글·결(이전부터) | `view/activity.rs:76` `approval_status(a.status)` |
| `snapshot.approvals[i].ui.pending` | `boolean`. 승인 대기인가 | `view/activity.rs:15` `a.status == ApprovalStatus::Pending` |
| `snapshot.signals.recent[i].ui.verdict_label` | `string`. "지금 알림", "소식", "버림", "브리핑에서 다룸", 아직 안 나눴으면 "분류 대기" | `view/activity.rs:122-127` `match x.verdict.as_deref() { Some("now") => …, … _ => "분류 대기" }` |

고른 거르개는 `extra.filter`(`"all" "mail" …`, 이전부터)다.

**주지 않은 것**: 없음.

---

## 6. Lucia (`view/lucia.rs`: 기억, 스킬, 캐릭터)

### 기억 목록(`/memory`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.memories[i].ui.section_key` | `"me" \| "topic" \| "area"`. `consts.memory.sections[].key`와 맞춘다 | `view/lucia.rs:60` `lucia_store::MemorySection::ALL`(항목이 어느 갈래인지 `e.section == section`, `:61`) |
| `snapshot.memories[i].ui.section_label` | `string`. "나", "주제", "영역" | `view/lucia.rs:63` `section.label()` |
| `consts.memory.sections[]` | `{ key, label }[]`. 갈래 순서(나, 주제, 영역) | `view/lucia.rs:60,63` `MemorySection::ALL`, `section.label()` |

### 기억 항목(`/memory/{slug}`, `extra.view == "entry"`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `extra.entry.ui.section_key`, `.section_label` | 위와 같음 | `view/lucia.rs:172` `e.section.label()` |
| `extra.history[i].ui.author_label` | `string`. "Lucia"(`agent`), "사용자", "데몬" | `view/lucia.rs:165-168` `author(r.author)` |
| `extra.history[i].ui.origin` | `string`. 바꾼 실행의 출처. `run_id` 없음 "관리 페이지·데몬", `chat-…` "대화 중", `remember-…` "관리 페이지 “기억해 줘”", `briefing-…` "아침 브리핑(사람 없음)", `followup-…` "후속 조치(사람 없음)", `routine-…` "반복 루틴(사람 없음)", `task-…` "맡긴 작업(사람 없음)", `wrapup-…` "하루 정리(사람 없음)", `retro-…` "회고(사람 없음)", 그 밖 "기타 실행" | `view/lucia.rs:141,194` `run_origin(r.run_id.as_deref())` |
| `extra.history[i].ui.deleted` | `boolean`. 지움 개정이면 참. 참이면 " · 지움"을 붙이고 "요약:" 줄을 숨기고 되돌리기 단추도 없다. 거짓이면 요약을 보이고, **맨 위(i=0)가 아닌 개정**만 되돌리기 단추를 보인다(`i > 0`은 화면이 센다) | `view/lucia.rs:196,198,201` `r.action == lucia_store::MemoryAction::Delete / Write` |

### 스킬 목록(`/skills`, `extra.view == "list"`)과 스킬 하나(`extra.view == "detail"`)

스킬 항목(`extra.skills[i]`, 상세는 `extra.skill`)에 모두 같은 `ui`가 붙는다.

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `extra.skills[i].ui.status_label` | `string`. "승인 대기", "시험 중", "활성", "오래됨", "보관" | `view/lucia.rs:237,280` `s.status.label()` |
| `extra.skills[i].ui.tone` | `Tone`. 활성 `ok`, 시험 중·승인 대기 `warn`, 그 밖 `muted` | `view/lucia.rs:219-223,237` `tone(s.status)` |
| `extra.skills[i].ui.usable` | `boolean`. 쓸 수 있는 스킬(시험 중·활성). "n개 사용 중"은 이 값을 센다 | `view/lucia.rs:228` `s.status.usable()` |
| `extra.skills[i].ui.footprint` | `string`. 쓰는 것 한 줄("읽기만(검색·메일·일정·기억)", "도구: …", "사이트: …") | `view/lucia.rs:240,282` `crate::skills::footprint_line(&s.footprint)` |
| `extra.skills[i].ui.source_label` | `string`. `source`가 `"chat"`이면 "사용자 요청", 아니면 "회고" | `view/lucia.rs:287` `if s.source == "chat" { … } else { … }` |
| `extra.skills[i].ui.can_approve` | `boolean`. 승인 대기이면 "승인"(`/skills/{slug}/approve`) | `view/lucia.rs:260` `s.status == S::Pending` |
| `extra.skills[i].ui.can_restore` | `boolean`. 오래됨·보관이면 "되살리기"(`…/restore`), 아니면 "끄기"(`…/archive`). 고정 단추("고정"/"고정 풀기")는 `skill.pinned`로 가른다(`…/pin`, `…/unpin`) | `view/lucia.rs:262` `matches!(s.status, S::Stale \| S::Archived)` |
| `extra.revisions[i].ui.author_label` | `string`. `author`가 `"user"`면 "사용자", 아니면 "Lucia" | `view/lucia.rs:293` `if r.author == "user" { … } else { … }` |

### 캐릭터(`/character`, `extra.view == "edit"`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `extra.fingerprint` | `string \| null`. 파일 내용의 지문. 저장 폼의 숨은 입력 `base`의 값(그새 파일이 바뀌었는지 데몬이 본다). 파일을 못 읽었으면 `null` | `view/lucia.rs:345` `fingerprint(content)` |
| `extra.max_bytes` | `number`. 캐릭터 파일 크기 상한(바이트) | `view/lucia.rs:329` `crate::character::MAX_BYTES` |
| `extra.content_bytes` | `number \| null`. 지금 내용의 UTF-8 바이트 수(`"{content_bytes} / {max_bytes}바이트"`). 글자 수와 다르므로 브라우저에서 `.length`로 세지 않는다 | `view/lucia.rs:329` `content.len()` |
| `extra.history[i].ui.bytes` | `number`. 그 개정 내용의 UTF-8 바이트 수 | `view/lucia.rs:377` `r.content.len()` |

이전부터 있던 것: `extra.pace`(고른 간격 `key`), `extra.paces[]`(`{ key, label }`, 간격 고르기의 선택지), `extra.model.picked`(고른 모델 `key | null`), `extra.model.label`(지금 값 글, 힌트), `extra.model.config_default`, `extra.model.choices[]`(`{ key, label, about }`), `extra.model.change_note`.
바꾼 호출: `view/lucia.rs:431-432` `Pace::ALL`, `p.key()`, `p.label()`; `view/lucia.rs:388,391,398` `models.picked()`, `models.label()`, `models.config_default()`; `view/lucia.rs:396,399,408` `CHANGE_NOTE`, `CHOICES`.

**주지 않은 것**

| 템플릿 | 호출 | 까닭 |
|---|---|---|
| `view/lucia.rs:76-130` | `memory_text(&e.body)` | 바깥 코드를 부르지 않는 글 → 마크업 변환이다(아래 문법). 표시 로직이라 화면이 한다 |
| `view/lucia.rs:293` | `r.at.with_timezone(&tz).format("%Y-%m-%d %H:%M")` | 시각 표기다. `exact(at, snapshot.tz).slice(0, 16)`과 같은 글이다(시간대는 `snapshot.tz`) |

`memory_text`의 문법(화면이 똑같이 옮긴다): 글을 줄로 나눠 앞뒤 공백을 자른다. 빈 줄은 건너뛴다. `- `로 시작하면 목록 항목(이어지는 목록 항목은 한 `ul`로 묶는다), `#`으로 시작하면 소제목(`#`들을 떼고 앞뒤 공백을 자른다, `h3`), 나머지는 문단(`p`). 줄 안에서 `[[이름]]`은 `이름`이 **비어 있지 않고 영문 소문자·숫자·`-`로만** 이루어졌을 때 `/memory/이름` 링크(글은 `이름`)가 되고, 아니면 글 그대로 둔다(`[[`는 남는다). `]]`가 없으면 그 뒤는 글 그대로다.

---

## 7. 이모지·스티커 (`view/expressions.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `consts.expressions.kinds[]` | `{ key, label, max_count, max_bytes }[]`, 이모지(`"emoji"`)·스티커(`"sticker"`) 순. `label`은 "이모지", "스티커"(구역 제목, 그림의 `alt`의 앞말), `max_count`는 개수 상한("n개 · m개까지"), `max_bytes`는 파일 크기 상한(바이트; 안내문 "256 KiB", "512 KiB") | `view/expressions.rs:96,114` `kind.label()`; `:93-94` `MAX_EMOJI`, `MAX_STICKERS`; `:53-54` 크기 상한 |
| `consts.expressions.max_categories` | `number`. 분류 개수 상한 | `view/expressions.rs:175` `MAX_CATEGORIES` |
| `consts.expressions.keep_days` | `number`. 목록에서 지운 그림을 남기는 날수("30일 동안 남습니다") | `view/expressions.rs:148` 안내문의 "30일"(`crate::expressions::KEEP_DAYS`) |
| `snapshot.expressions.emoji[i].ui.size_text`, `snapshot.expressions.stickers[i].ui.size_text` | `string`. 파일 크기("512 B", "12 KB", "1.5 MB") | `view/expressions.rs:143` `crate::files::human_size(e.file.size)` |
| `snapshot.expressions.emoji[i].ui.origin_label`, `…stickers[i].ui.origin_label` | `string`. `origin`이 `"agent"`면 "Lucia가 등록", 아니면 "관리 페이지에서 등록" | `view/expressions.rs:144` `e.origin == "agent"` |

분류 안의 항목 수, 탭 아이콘 이름 찾기, 분류 이름 찾기(`view/expressions.rs:121-125,182-183`)는 목록 안에서 찾는 일이라 화면이 한다. 아이콘 고르기에서 항목의 종류(`e.kind == "emoji"`, `:208`)는 `kinds[].key`와 `label`로 적는다(이모지는 `:이름:`, 스티커는 "스티커 이름").

**주지 않은 것**

| 템플릿 | 호출 | 까닭 |
|---|---|---|
| `view/expressions.rs:53-54` | 한 변의 범위("32~256px", "160~640px")와 권장 크기 | 템플릿에 글로만 적혀 있고 바깥 코드를 부르지 않는다(`Kind::side()`는 모듈 밖에 열려 있지 않다). 안내문 그대로 옮긴다 |

---

## 8. 연결 (`view/connections.rs`)

### Discord

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.discord.ui.status`, `.tone`, `.bot` | 연결 상태 글·결, 봇 이름(`string \| null`)(이전부터) | `view/connections.rs:51` `discord_status(&d.state)`, `:108` `discord_bot(&d.state)` |
| `snapshot.discord.ui.state` | `"not_configured" \| "connecting" \| "connected" \| "stopped"`. `"stopped"`이면 패널도 `tone="bad"`, 토큰 폼을 처음 단계로 보인다 | `view/connections.rs:97,113` `matches!(d.state, DiscordState::Stopped { .. })` |
| `snapshot.discord.ui.stopped_reason` | `string \| null`. 멈췄을 때만 그 까닭(멈춤 안내와 토큰 폼) | `view/connections.rs:104` `if let DiscordState::Stopped { reason } = &d.state` |

### Google

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.google.ui.status`, `.tone` | 패널 배지의 글·결. "확인 오류"(`bad`), "읽기만"(`warn`), "연결됨"(`ok`), "동의 전"(`warn`), "연결 안 됨"(`muted`). 결이 `bad`이면 패널도 `tone="bad"` | `view/connections.rs:13-29,454` `google_status(g)` |
| `snapshot.google.ui.scopes[]` | `{ label, granted }[]`. 받은 권한 배지들(메일 읽기, 캘린더 읽기, 메일 발송, 캘린더 쓰기 순). 범위를 모르면 `[]`(그러면 "알 수 없음" 배지)(이전부터) | `view/connections.rs:491` `g.scope_list()` |
| `snapshot.google.ui.has_gmail_send` | `boolean`. 메일 발송 권한이 있나(없으면 안내) | `view/connections.rs:505` `g.has_scope(SCOPE_GMAIL_SEND)` |
| `snapshot.google.ui.has_calendar_write` | `boolean`. 캘린더 쓰기 권한이 있나(메일 발송 권한이 있을 때만 이 안내를 본다) | `view/connections.rs:507` `g.has_scope(SCOPE_CALENDAR_WRITE)` |

### 앱·기기 연결(접속 API 클라이언트)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.clients[i][0].ui.role_label` | `string`. "앱", "기기", "메신저 브리지"(결정 0072), 안드로이드로 쓰는 기기는 "안드로이드 기기"(결정 0073), 모르면 "?" | `view/connections.rs:222` `Role::parse(&c.role).map(\|r\| r.label()).unwrap_or("?")`. 브리지·안드로이드는 `admin/derive.rs` `client_ui` |
| `snapshot.clients[i][0].ui.is_app` | `boolean`. 역할이 앱인가(푸시·범위·알림 받는 곳은 앱에만) | `view/connections.rs:216,281` `c.role == Role::App.as_str()` |
| `snapshot.clients[i][0].ui.has_security_mode` | `boolean`. "권한 모드 바꾸기" 범위가 있나(범위 폼의 체크 상자 `scope_security_mode`) | `view/connections.rs:217` `c.scopes.iter().any(\|x\| x == scopes::SECURITY_MODE)` |
| `snapshot.clients[i][0].ui.has_app_tools` | `boolean`. "앱 기능 부르기" 범위가 있나(`scope_app_tools`) | `view/connections.rs:218` `… == scopes::APP_TOOLS` |
| `snapshot.clients[i][0].ui.has_browser_handover` | `boolean`. "브라우저 화면 넘겨받기" 범위가 있나(범위 폼과 발급 폼의 체크 상자 `scope_browser_handover`, 결정 0063) | 새 값(예전 화면 코드에 없다). `admin/derive.rs` `decorate_connections`: `… == scopes::BROWSER_HANDOVER` |
| `snapshot.clients[i][0].ui.has_owner_files` | `boolean`. "Discord DM의 파일 받기" 범위가 있나(범위 폼과 발급 폼의 체크 상자 `scope_owner_files`, 결정 0066·0067: 다른 앱 대화의 파일은 범위 없이 받는다) | 새 값(예전 화면 코드에 없다). `admin/derive.rs` `decorate_connections`: `… == scopes::OWNER_FILES` |
| `snapshot.clients[i][0].ui.is_notify_target` | `boolean`. "알림 받는 곳" 배지를 붙일 앱인가: 취소하지 않은 앱이고, 알림을 앱으로 받을 때(결정 0066·0067: 앱 하나만 고르는 것은 없어 취소하지 않은 앱 모두에 붙는다). 화면은 `snapshot.app.notify_client`를 `c.id`와 견주지 않고 이 값을 쓴다 | 새 값. `admin/derive.rs` `decorate_connections`(예전 화면의 `notify_client == c.id`를 대신한다) |
| `snapshot.clients[i][0].ui.scope_labels` | `string[]`. `scopes`와 같은 순서의 이름("권한 모드 바꾸기(/권한)", "Lucia가 앱 기능 부르기", "브라우저 화면 넘겨받기", "Discord DM의 파일 받기"; 모르는 범위는 이름 그대로). `scopes`가 비면 `[]`이고 그때는 "기본(대화·카드·기록·파일·푸시)"를 적는다 | `view/connections.rs:187-192,236` `scope_label(sc)` |
| `snapshot.clients[i][0].ui.has_push_token` | `boolean`. 푸시 등록 토큰이 있나(토큰 자체는 JSON에 없다). "시험 푸시" 단추는 `snapshot.app.fcm_ready`이고 이 값이 참일 때만 | `view/connections.rs:249` `c.push_token.is_some()` |
| `snapshot.clients[i][0].ui.is_bridge`, `.is_device`, `.is_android` | `boolean`. 역할이 메신저 브리지(결정 0072)인가, 기기인가, 안드로이드 기기(결정 0073)인가. 안드로이드 기기는 기기이면서 범위 `android_control`이 있거나 안드로이드로 알린 적이 있는 것(범위를 뺀 뒤에도 알린 정보와 켜는 상자는 남는다). 범위 폼의 상자는 역할마다 다르다: 앱은 `is_app`, 브리지는 `is_bridge`, 기기는 `is_device` | 새 값. `admin/derive.rs` `client_ui` |
| `snapshot.clients[i][0].ui.has_group_calls`, `.has_android_control` | `boolean`. 범위 "단체방에서 부르기"(브리지, 폼 상자 `scope_group_calls`), "안드로이드 조작"(기기, 폼 상자 `scope_android_control`)이 있나 | 새 값. `… == scopes::GROUP_CALLS`, `… == scopes::ANDROID_CONTROL` |
| `snapshot.clients[i][0].ui.platform` | `string \| null`. 브리지의 플랫폼 이름(대화 ID의 앞머리). 브리지가 아니면 `null` | 새 값 |
| `snapshot.clients[i][0].ui.owner_id` | `string \| null`. 브리지의 주인 ID. 비어 있거나 브리지가 아니면 `null` | 새 값 |
| `snapshot.clients[i][0].ui.owner_missing_text` | `string \| null`. 브리지인데 주인 ID가 비었을 때만 "주인 ID가 비어 있어 아무 말도 받지 않습니다" | 새 값 |
| `snapshot.clients[i][0].ui.hello_text` | `string \| null`. 브리지만. 마지막으로 알린 능력 한 줄(브리지 이름·판, 한 번에 보낼 글자 수, 마크다운인지, 보낸 사람 ID가 메신저가 준 값인지 보이는 이름뿐인지, 지원하는 것, 링크를 눌리지 않게 바꾸는지). 연결한 적이 없으면 "아직 연결한 적이 없어 알려 준 정보가 없습니다." | 새 값 |
| `snapshot.clients[i][0].ui.identity_warning` | `string \| null`. 브리지가 보낸 사람을 이름으로만 알릴 때(`identity: "name"`)의 경고. 안정된 ID로 알리거나 아직 알린 적이 없으면 `null`(그때는 경고하지 않는다) | 새 값 |
| `snapshot.clients[i][0].ui.ignored[]` | `{ sender_id, sender_label, room_label, reason_label, at, is_owner }[]`. 브리지만(아니면 `[]`). 최근에 받지 않은 보낸 사람 새것부터 열 명까지(데몬 메모리의 기록이라 데몬을 다시 켜면 비어 있다). `sender_label`은 이름(없으면 "(이름 없음)"), `room_label`은 방 이름(없으면 방 ID), `reason_label`은 `owner_unbound` "주인 ID 없음", `not_owner` "주인이 아님", `group_off` "단체방 꺼짐", `not_called` "부르지 않음", `duplicate` "이미 받음", `empty` "빈 말". `at`은 RFC3339라 `Time`으로 적는다. `is_owner`가 참이면(지금 주인과 같은 사람) "주인으로 정하기"를 보이지 않는다. 이름·ID·방은 메신저에서 온 바깥 글이라 글로만 넣는다 | 새 값 |
| `snapshot.clients[i][0].ui.android_text` | `string \| null`. 안드로이드 기기만. 알린 모델·안드로이드 SDK·화면 크기·에이전트 한 줄. 알린 적이 없으면 "아직 연결한 적이 없어 알려 준 정보가 없습니다." | 새 값 |
| `snapshot.clients[i][0].ui.android_abilities_text` | `string \| null`. 기기가 할 수 있다고 알린 명령("할 수 있는 명령 n개: info, screen …"). 알린 것이 없으면 `null` | 새 값 |
| `snapshot.clients[i][0].ui.android_seen_at` | `string \| null`. 그 정보를 받은 때(RFC3339, `Time`으로 적는다) | 새 값 |
| `snapshot.clients[i][0].ui.android_control_text` | `string \| null`. 안드로이드 기기만. 조작 범위가 켜졌으면 Lucia가 화면을 읽고 누를 수 있다는 말(바깥에 남는 동작은 승인 카드), 꺼졌으면 "조작은 꺼져 있습니다. 이 기기는 이벤트만 보냅니다." | 새 값 |
| `consts.gateway.roles[]` | `{ key, label }[]`. `"app"` "앱", `"device"` "기기", `"bridge"` "메신저 브리지" | `view/connections.rs:222` `Role::label` |
| `consts.gateway.issue_roles[]` | `{ key, label, help }[]`. 앱 폼 말고 "메신저 브리지·기기 토큰 발급" 폼에서 고르는 종류: `bridge`, `android`, `device`. `key`가 `/clients/new`의 `role` 값이다(없으면 앱) | 새 값. `admin/derive.rs` `gateway_table` |
| `consts.gateway.bridge_scopes[]`, `.device_scopes[]` | `{ key, label }[]`. 브리지(`group_calls`)와 기기(`android_control`)가 줄 수 있는 범위의 이름표. `scopes`는 앱의 것이다 | 새 값. `scopes::for_role` |
| `consts.gateway.scope_group_calls`, `.scope_android_control` | `string`. 두 범위의 `key` | 새 값 |
| `consts.gateway.app_role` | `string`. 앱 역할의 `key`(`"app"`) | `view/connections.rs:216,281` `Role::App.as_str()` |
| `consts.gateway.scopes[]` | `{ key, label }[]`. 범위 이름표(`"security_mode"`, `"app_tools"`, `"browser_handover"`, `"owner_files"`) | `view/connections.rs:188` `crate::gateway::scopes::ALL` |
| `consts.gateway.scope_security_mode`, `.scope_app_tools`, `.scope_browser_handover`, `.scope_owner_files` | `string`. 네 범위의 `key` | `view/connections.rs:217-218` `scopes::SECURITY_MODE`, `scopes::APP_TOOLS`. `scope_browser_handover`는 새 값(`admin/derive.rs` `gateway_table`, 결정 0063), `scope_owner_files`도 새 값(결정 0066) |
| `consts.gateway.all_apps` | `string`. 알림 받을 곳 고르기(`/app/notify`의 `client`)의 "앱 모두" 값(`"*"`). 선택지는 Discord DM(빈 값)과 이것 둘뿐이고(앱 하나를 고르는 선택지는 결정 0067에서 없앴다), 이것은 앱이 하나라도 있을 때만 보인다. `snapshot.app.notify_client`는 앱으로 받으면 늘 이 값이고 Discord DM이면 `null`이다(저장된 값이 예전의 앱 ID여도 데몬이 이 값으로 읽는다) | 새 값(`admin/derive.rs` `gateway_table`, `crate::gateway::ALL_APPS`, 결정 0066) |

- 브리지가 알린 능력, 받지 않은 보낸 사람, 안드로이드 기기가 알린 것은 데몬이 스냅숏에 담아 두지만 JSON에는 싣지 않는다(`snapshot.rs`의 `bridges`, `androids`는 `serde(skip)`). 화면은 위 `ui`의 글만 읽는다.
- 폼(`/clients/new`는 앱 폼과 "메신저 브리지·기기 토큰 발급" 폼이 같은 주소를 쓴다): `role`(비면 앱, `bridge`·`android`·`device`), 브리지만 `platform`, `owner`, `group_calls`. 종류에 맞지 않는 칸은 데몬이 무시한다. 범위 폼 `/clients/{id}/scopes`는 그 클라이언트의 역할이 줄 수 있는 상자만 받는다(앱 `scope_security_mode`·`scope_app_tools`·`scope_browser_handover`·`scope_owner_files`, 브리지 `scope_group_calls`, 기기 `scope_android_control`). `/clients/{id}/owner`(`owner`, 비우면 지운다)는 브리지의 주인 ID를 정하고, 받지 않은 보낸 사람의 "주인으로 정하기"도 같은 주소로 그 ID를 보낸다.

### 이미지 생성

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.images.recent[i].ui.label`, `.tone` | `status`가 `"done"`이면 "만듦"(`ok`), `"running"`이면 "만드는 중"(`info`), 그 밖 "실패"(`bad`) | `view/connections.rs:366-370` `match g.status.as_str() { "done" => …, "running" => …, _ => … }` |
| `consts.images.default_daily_usd` | `number`. 하루 예산을 비웠을 때의 기본값(달러). 안내문 "비우면 기본값(…)"에 `usd()`로 적는다 | `view/connections.rs:356` `crate::imagegen::DEFAULT_DAILY_USD` |

**주지 않은 것**: 없음. (`view/connections.rs:207`의 `u.trim_end_matches('/').replacen("https://", "wss://", 1)`는 글 바꾸기뿐이라 화면이 한다.)

---

## 9. 브라우저 (`view/browser.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.site_grants[i].ui.active` | `boolean`. 지금 쓸 수 있는 위임인가(거두지 않았고, 기한이 남았고, 기한 없는 것은 오래 놀지 않았다). 위임 목록과 "n곳"은 이 값이 참인 것만 보인다 | `view/browser.rs:25,96` `g.active(s.now)` |
| `snapshot.site_grants[i].ui.scope_text` | `string`. 위임 범위를 말로 | `view/browser.rs:108` `crate::delegation::scope_text(g.login, g.actions)` |
| `snapshot.site_grants[i].ui.origin_label` | `string`. `origin`이 `chat` "대화에서 위임", `egress` "카드에서 계속 허용", `admin` "관리 페이지에서 위임", `once` "이번만", `watch` "로그인 감시 승인", 그 밖 "위임" | `view/browser.rs:111-117` `match g.origin.as_str() { … }` |
| `consts.browser.handover_max_secs` | `number`. 화면 넘겨받기의 최대 시간(초, 900). 안내문의 "최대 15분" | `view/browser.rs:268` 안내문의 "15분"(`crate::browser::tools::HANDOVER_MAX`) |
| `consts.browser.handover_keys[]` | `{ key, label }[]`. 넘겨받기의 키 단추(Enter, Tab, ⌫, Esc, ↑, ↓, ←, →, Home, End). `key`가 폼 `key`의 값. 결정 0080 C4에서 ←·→·Home·End를 더했다 | `view/browser.rs:258` `[("enter", "Enter"), …]` → `browser::handover::KEYS` |

`extra.view == "handover"`의 값(`available`, `left_secs`, `tabs[]`, `tab`, `auto`, `refresh`)은 바깥 호출 없이 처리기가 주는 것이다. 남은 시간 "n분 m초"는 `left_secs`로 화면이 나눈다.

결정 0080 C4에서 더한 값(모두 새 값, `admin/extra.rs` `handover`·`HandoverMore`, 처리기 `admin/mod.rs` `handover_more`). 넘겨받는 중이 아니면 `drag`·`fill`은 `null`, `record.on`은 거짓, `extend.can`은 거짓이다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.mode` | `string`. 고른 누르기 방식(`click`, `right_click`, `hold`, `drag`). 주소의 `mode`에서 온다(모르는 값은 `click`). 화면 그림을 누를 때 폼 `kind`로 이 값을, 돌아올 화면을 위해 폼 `mode`로도 이 값을 보낸다 |
| `extra.modes[]` | `{ key, label, selected }[]`. 누르기 방식 고르기(누르기, 오른쪽 누르기, 길게 누르기, 끌기). 고르면 `/browser/handover?tab=…&mode=<key>`로 옮긴다 |
| `extra.mode_hint` | `string`. 고른 방식의 안내 한 줄 |
| `extra.hold_ms` | `{ default, min, max }`. 길게 누르기의 길이(밀리초, 1000·300·3000). 폼 `ms`를 보내지 않으면 `default` |
| `extra.drag` | `{ x, y, hint } \| null`. 끌기의 시작점을 누른 뒤 끝점을 기다리는 중(지금 탭). `hint`는 "끝점을 누르세요…"(60초가 지나면 데몬이 잊고 `null`). [그만두기]는 폼 `kind=drag_cancel` |
| `extra.fill` | `{ account, account_name, buttons: { kind, label }[], note } \| null`. 지금 탭에서 넣을 수 있는 저장된 값의 단추([아이디 넣기], [비밀번호 넣기], [인증 코드 넣기]). 누르면 폼 `kind=fill`, `fill=<kind>`. 그 호스트가 계정의 로그인 영역 밖이거나 저장된 값이 없으면 `null` |
| `extra.extend` | `{ left, max, can, label, note }`. [연장] 단추(`POST /browser/handover/extend`, `csrf`). `can`이 거짓이면 단추를 보이지 않거나 끈다 |
| `extra.record` | `{ on, account, account_name, steps, notes: string[], choices: { id, name }[], label, help }`. "이번 순서를 레시피 초안으로 남기기"(기본 꺼짐). 켜기·끄기는 `POST /browser/handover/record`(`csrf`, `account`, `on`=`1`이면 켜기·비우면 끄기, `tab`). `notes`는 "적은 단계 n개", "적지 못한 단계가 있습니다…", "직접 넣은 글은 적지 않았습니다." |

폼 `/browser/handover/act`의 `kind`: `click`, `right_click`, `hold`(`at.x`, `at.y`, 선택 `ms`), `drag`(`at.x`, `at.y`: 첫 번째는 시작점, 같은 탭의 다음 것은 끝점), `drag_cancel`, `text`, `key`, `scroll`, `fill`(`fill`). 그 밖에 `tab`, `mode`. 한도는 접속 API와 같은 함수(`browser::handover::parse`)가 읽는다.

화면(`pages/Handover.svelte`, `ui/Screen.svelte`)이 위 값을 쓰는 법. 글은 모두 데몬이 준 것을 그대로 쓰고 화면이 계산하지 않는다.

- 누르기 방식: `modes[]`를 `Tabs`("누르기 방식")로 그린다. 고른 것(`selected`)이 `aria-current`다. 링크는 `/browser/handover?tab=<tab>&mode=<key>`(`auto`가 켜져 있으면 `&auto=1`)로 화면이 짓는다. 안내는 `mode_hint`. 끝내기 옆의 "자동 새로고침 끄기"·"3초마다 새로고침"·"화면 새로고침" 링크는 예전 주소(`?tab=…`, `&auto=1`) 그대로라 방식을 이어 가지 않는다(기능 보존 기준 목록의 링크 때문).
- 그림 누르기: `Screen`의 숨은 값은 `tab`, `kind`(= `extra.mode`), 누르기가 아니면 `mode`(= `extra.mode`)다. 글 넣기·키·스크롤·넣기·[그만두기]도 누르기가 아니면 같은 `mode`를 싣는다. 누르기일 때는 `mode`를 보내지 않는다. `hold_ms`는 쓰지 않는다(`ms`를 보내지 않으면 데몬이 `default`로 읽는다).
- 끌기 대기: `drag`가 있으면 `hint`를 안내 상자로, [그만두기](폼 `kind=drag_cancel`)를 그 안에 둔다. `Screen`의 `mark`에 `{ x, y }`를 주면 그림 위 그 자리(원래 그림 좌표 → 그림 크기에 대한 %)에 표지(`.pin`, `aria-hidden`)를 겹친다.
- 저장된 값 넣기: `fill`이 있으면 "저장된 값 넣기" 묶음에 `note`를 도움말로, `buttons[]`를 단추로 그린다(폼 `kind=fill`, `fill=<buttons[i].kind>`).
- 연장: `extend.can`이면 `label` 단추(`POST /browser/handover/extend`, 제자리에 남는다)를 끝내기 옆에 둔다. `note`는 늘 보인다.
- 레시피 초안: `record.label`을 구역 제목으로, `help`를 설명으로 둔다. 꺼져 있고 `choices`가 있으면 계정 고르기와 [켜기](`on=1`), 켜져 있으면 `account_name` 배지와 `notes[]`와 [끄기](`on`을 보내지 않고 `account`만). `choices`가 비면 켜기 폼은 없다.

**주지 않은 것**: 없음. (`view/browser.rs:261-262`의 스크롤 값 `-600`, `600`은 템플릿에 적힌 숫자다. 처리기는 ±3000으로 자른다. 그대로 옮긴다.)

---

## 10. 설정 (`view/settings.rs`: 안전과 한도, 알림, 작업과 보관)

권한 모드 패널은 홈과 같은 부품이다(`view/settings.rs:23` `security_panel(…, true)` → 2장의 `consts.security.modes[]`, `snapshot.ui.security_mode`). 결정 0083부터 이 세 화면은 안전·연결·할 일·기억·시스템의 탭으로 나뉘어 보인다(1장의 `consts.categories`). 예전 보조 탭의 표(`consts.settings_tabs`)는 결정 0083에서 뺐다.

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `consts.routines.daily_wakes_max` | `number`. 루틴이 하루에 Lucia를 깨우는 횟수의 기본값. 입력의 placeholder "비우면 N" | `view/settings.rs:161` `crate::routines::DAILY_WAKES_MAX` |
| `consts.routines.daily_wakes_range` | `[number, number]`. 같은 입력의 `min`, `max`(1, 200) | `view/settings.rs:161` `min="1" max="200"`(`crate::routines::DAILY_WAKES_RANGE`) |
| `consts.signals.poll_minutes_range` | `[number, number]`. "확인 간격(분)"의 `min`, `max`(1, 60) | `view/settings.rs:205` `min="1" max="60"`(`crate::events::POLL_MINUTES_RANGE`) |
| `consts.signals.daily_range` | `[number, number]`. "하루 분류 상한", "하루 깨우기 상한"의 `min`, `max`(0, 500) | `view/settings.rs:209,212` `min="0" max="500"`(`crate::signals::DAILY_RANGE`) |
| `consts.wrapup.keep_days_range` | `[number, number]`. "대화 원본 보관 기간(일)"의 `min`, `max`(7, 3650; 3650은 처리기에 적힌 값) | `view/settings.rs:314` `min="7" max="3650"`(`crate::engine::wrapup::KEEP_DAYS_MIN`) |
| `snapshot.notice_rules[i].ui.rule_label` | `string`. "유용해요", "브리핑에만", "필요 없어요", 모르면 "?" | `view/settings.rs:237` `crate::attention::rule::label(&r.rule)` |
| `snapshot.ui.kept_files_total_text` | `string`. 보관 파일 크기 합계("12 KB") | `view/settings.rs:269,275` `crate::files::human_size(total)` |
| `snapshot.kept_files[i].ui.size_text` | `string`. 파일 크기 | `view/settings.rs:291` `crate::files::human_size(k.file.size)` |
| `snapshot.kept_files[i].ui.kind_label` | `string`. "이미지", "PDF", "텍스트", "Office 문서", "열 수 없는 종류" | `view/settings.rs:291` `crate::files::Kind::parse(&k.file.kind).label()` |
| `snapshot.kept_files[i].ui.direction_label` | `string`. "받은 것", "웹에서 받은 것", "만든 것" | `view/settings.rs:292` `crate::files::direction_label(&k.file.direction)` |
| `consts.dev.default_cost_cap_usd` | `number`. 개발 위임 비용 상한을 비웠을 때의 기본값(달러). 라벨의 "비우면 N"에 `3`처럼 소수점 없이 적는다(`3.5`면 `3.5`) | `view/settings.rs:354` `crate::dev::DEFAULT_COST_CAP_USD` |

`signals.recent[i].ui.verdict_label`은 활동 화면용이다(5장).

**주지 않은 것**: 없음. (위에 적은 것 말고 입력의 `maxlength`, `min`/`max`는 템플릿에 적힌 글자 그대로라 예전 값을 옮긴다. `view/settings.rs:142`의 `money(v)`는 숫자를 글로 바꾸는 것뿐이다.)

---

## 11. 시스템 (`view/system.rs`)

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `snapshot.backup.ui.cron_text` | `string \| null`. 백업 주기를 말로("매일 04:00", "매시 정각"). 흔한 꼴이 아니면 `null`이고 그때는 `backup.cron` 원문을 적는다 | `view/system.rs:100` `cron_text(&s.backup.cron).unwrap_or_else(…)` |
| `snapshot.schedules[i].ui.label` | 루틴 이름(이전부터) | `view/system.rs:148` `routine_label(&r.id)` |
| `snapshot.schedules[i].ui.cron_text` | `string \| null`. 주기를 말로. `null`이면 `spec` 원문(이전부터) | `view/system.rs:149` `cron_text(&r.spec).unwrap_or_else(…)` |
| `snapshot.session.ui.short_id` | `string`. 상주 세션 ID의 앞 8글자(`session`이 `null`이면 없다). 화면은 뒤에 "…"를 붙여 적는다 | `view/system.rs:68` `sess.id.chars().take(8).collect::<String>()` |
| `snapshot.ui.memory_bytes` | `number`. 기억 항목 전체의 크기(제목·요약·세부 정보의 UTF-8 바이트 합). `bytes()`로 적는다 | `view/system.rs:78` `s.memories.iter().map(\|e\| e.title.len() + e.summary.len() + e.body.len()).sum()` |

**주지 않은 것**: 없음. (맥락 게이지 계산은 스냅숏 값만 읽는다.)

---

## 12. 로그인 없이 여는 화면 (`view/standalone.rs`)

이 화면들은 `consts`가 없는 `Standalone` 응답(`{ kind: "standalone", screen: { type, … } }`)이다. 바깥 코드를 부른 값은 하나다.

| JSON 경로 | 타입·뜻 | 바꾼 호출 |
|---|---|---|
| `screen.attempts` (`screen.type == "site_login_form"`) | `number`. 로그인에 실패해도 같은 링크로 다시 넣을 수 있는 횟수 | `view/standalone.rs:122` `crate::browser::logins::INPUT_ATTEMPTS` |

`screen.attempts`는 `derive.rs`가 아니라 `Standalone`의 정의(`admin/spa.rs`)가 직접 싣는다. 그 밖에 `view/standalone.rs:155`의 `link.contains("/browser/handover")`는 글 검사뿐이라 화면이 한다.

---

## 13. 집계

화면 파일마다 위 표의 "값" 수(첫 칸의 JSON 경로 하나가 값 하나)다. 같은 값이 여러 화면에 쓰이면 각 화면에서 한 번씩 센다. 몇 개는 예전부터 있었다(표에 "이전부터"로 적었다).
항목 = 항목·객체의 `ui`(`extra` 안 포함), 전체 = `snapshot.ui`, 상수 = `consts`, 안 줌 = 화면에 남긴 호출, 단독 = `Standalone` 응답의 칸(`screen.*`).
"상수"에는 템플릿에 숫자가 글자로 적혀 있던 서버 한도(루틴 깨우기, 신호, 보관 기간, 이모지 크기, 화면 넘겨받기 시간)가 섞여 있다. 서버의 검사 범위와 어긋나지 않게 값을 서버에서 받는다.

| 파일 | 항목 | 전체 | 상수 | 안 줌 | 단독 |
|---|---|---|---|---|---|
| `ui.rs (공통 틀)` | 2 | 0 | 2 | 4 | 0 |
| `home.rs` | 12 | 1 | 1 | 0 | 0 |
| `work.rs` | 10 | 0 | 0 | 0 | 0 |
| `automation.rs` | 16 | 1 | 7 | 0 | 0 |
| `activity.rs` | 9 | 0 | 1 | 0 | 0 |
| `lucia.rs` | 19 | 0 | 1 | 2 | 0 |
| `expressions.rs` | 4 | 0 | 3 | 1 | 0 |
| `connections.rs` | 17 | 0 | 6 | 0 | 0 |
| `browser.rs` | 3 | 0 | 2 | 0 | 0 |
| `settings.rs` | 4 | 1 | 6 | 0 | 0 |
| `system.rs` | 4 | 1 | 0 | 0 | 0 |
| `standalone.rs` | 0 | 0 | 0 | 0 | 1 |
| **합계** | 100 | 4 | 29 | 7 | 1 |

---

## 14. 초기 설정과 프로필 이름 (새 화면, 결정 0064)

예전 화면 코드에 없던 화면이라 "바꾼 호출" 칸이 없다(그래서 위 13장의 집계에도 넣지 않았다). 값은 `admin/setup.rs`(단계, 환경)와 `admin/derive.rs`·`admin/spa.rs`(이름, 상수)가 싣는다. 화면은 `src/pages/Start.svelte`다.

### 화면 전체의 이름 `name`

| JSON 경로 | 타입·뜻 |
|---|---|
| `name` (모든 `kind: "page"` 응답과 모든 `kind: "standalone"` 응답의 맨 위 칸) | `string`. 관리 화면과 앱에 보이는 이름. 정하지 않았으면 기본 이름(`consts.profile.default_name`, `"Lucia"`). 쓰는 곳: 틀의 머리글(`Shell`의 "<이름> 관리"), 본문 맺음("<이름> · 관리 페이지"), 로그인 없는 화면의 카드 머리(`Solo`), 탭 제목("<화면 이름> · <이름>", `Page`·`Solo`). |

- 화면 코드는 이름을 계산하지 않는다. 부품은 `data.name`이나 `siteName()`(`src/lib/app.svelte.ts`: 지금 화면의 `name`, 답을 받기 전에는 기본 이름)으로 읽는다.
- 로그인한 화면의 `name`은 `spa::page`가 `snapshot.profile.name`에서 싣고, 로그인 없는 화면의 `name`은 `spa::layer`가 처리기가 끝난 뒤에 싣는다(처리기 28곳이 저마다 이름을 읽지 않아도 된다. 새 로그인 없는 화면을 더해도 저절로 실린다).
- **이름이 닿는 곳은 여기까지다**(앱 API의 `profile.name`은 `docs/app-api.md`). Lucia의 말투·부르는 이름(캐릭터), 모델에 가는 글, 도구 설명, Discord·푸시로 가는 알림 글의 "Lucia"는 그대로다.

### 프로필 `snapshot.profile`

| JSON 경로 | 타입·뜻 |
|---|---|
| `snapshot.profile.name` | `string`. 보이는 이름(위 `name`과 같다) |
| `snapshot.profile.name_set` | `boolean`. 이름을 직접 정했나. 거짓이면 입력 칸을 비워 두고 `placeholder`로 기본 이름을 보인다 |
| `snapshot.profile.avatar` | `null`(정한 그림 없음) 또는 `{ id, mime, width, height, size, set_at, by, ui }`. `by`는 `"lucia"`(Lucia의 도구) · `"owner"`(관리 페이지) · `"user"`(명령) |
| `snapshot.profile.avatar.ui.by_label` | `string`. "Lucia가 정함", "내가 정함" |
| `snapshot.profile.avatar.ui.facts` | `string`. "800×800 · PNG · 120.6 KB" |
| `consts.profile.default_name` | `string`. 기본 이름 |
| `consts.profile.name_max_chars` | `number`. 이름의 글자 수 상한(입력의 `maxlength`) |
| `consts.profile.avatar_rules` | `string`. 그림 규칙 한 줄("움직이지 않는 PNG·JPEG, 정사각형, 한 변 128~2048px, 3.0 MB까지") |

- 그림은 `/profile/avatar/file/{id}`로 본다(`<Picture src>`). 로그인한 세션만 받고, 화면 전환으로 가로채지 않는 주소다(`isRaw`). `id`가 내용 해시라 바뀌지 않는다.
- 이름은 `/profile/name`(`csrf`, `name`), 그림은 `/profile/avatar`(multipart `csrf`, `file`)와 `/profile/avatar/remove`로 바꾼다.

### 초기 설정 `snapshot.setup`

| JSON 경로 | 타입·뜻 |
|---|---|
| `snapshot.setup.complete` | `boolean`. **필수를 마쳤나**. 필수는 대화할 곳 하나뿐이다: Discord 봇 토큰과 소유자가 모두 있거나, 알림 받을 곳이 앱이다. 로그인 뒤 첫 화면을 고를 때도 같은 규칙을 쓴다(`admin::setup::channel_ready`) |
| `snapshot.setup.dismissed` | `boolean`. 홈의 안내를 껐나(설정 `setup.dismissed`). 홈의 안내 상자는 `!complete && !dismissed`일 때만 보인다 |
| `snapshot.setup.config_path` | `string \| null`. 데몬이 읽어 온 설정 파일의 경로(모르면 `null`). 읽기만 한다 |
| `snapshot.setup.steps[]` | `{ key, title, icon, state, state_label, tone, summary }[]`, 순서대로 `profile`(이름과 모습) · `discord` · `google` · `app`(앱과 푸시) · `images` · `env`(환경). 구역의 `id`는 `key`다 |
| `steps[i].state` | `"done" \| "todo" \| "optional"`. `done`: 끝남. `todo`: 대화할 곳이 아직 없을 때 그 길이 될 수 있는 단계(`discord`, `app`). `optional`: 그 밖. 환경은 점검이 모두 정상이면 `done` |
| `steps[i].state_label`, `.tone` | 배지의 글("완료", "필요", "선택")과 결(`ok`, `warn`, `muted`) |
| `steps[i].summary` | `string`. 데몬이 계산한 한 줄 요약("봇 … 연결됨 · 소유자 설정됨", "앱 토큰 1개 · 알림 받는 곳 앱 모두 · 푸시 꺼짐"(알림을 앱으로 받으면 늘 "앱 모두", 아니면 "Discord DM", 결정 0067), "점검 5개 모두 정상입니다." …). 화면은 그대로 적는다 |
| `steps[i].icon` | `string`. 구역의 아이콘 이름 |
| `snapshot.setup.env[]` | `{ key, label, tone, detail, command }[]`. 환경 단계의 줄(설정 파일, 상주·브라우저·스크립트 샌드박스, 접속 API, 실행 환경 점검). `detail`은 상태, `command`는 사용자가 터미널에서 돌릴 명령(`null`이면 없음). 데몬은 샌드박스를 만들지도 설정 파일을 고치지도 않는다 |

- 단계의 폼이 필요로 하는 사실(Discord 토큰·소유자 있음, Google 클라이언트·동의, 앱 목록, FCM, 이미지 키)은 연결 화면과 같은 스냅숏 칸(`snapshot.discord`, `.google`, `.clients`, `.app`, `.images`, `.gateway_binds`)을 그대로 읽는다. 비밀 값은 실리지 않는다(있는지만 알린다).
- 이 화면의 폼은 연결 화면의 처리기를 같은 주소·같은 칸 이름으로 부른다. 처리기는 늘 연결 화면으로 돌려보내므로 `ActionForm`·`PostButton`·`Confirm`의 `stay`로 이 화면에 남는다(`pages.md` 5장).
- 안내 끄기·켜기: `/start/dismiss`(홈으로), `/start/reopen`(이 화면으로).

## 15. Code mode (결정 0070)

설정 › 안전의 `code-mode` 구역과 자동화의 `programs` 구역이 읽는다. 계산은 `admin/derive.rs`의 `decorate_code_mode`다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `consts.code_mode.confirm_question`, `.points[]` | 처음 켤 때 확인 창의 질문과 알릴 점 여섯 줄: 기본 꺼짐, 재개 규칙, 켜면 일반 세션을 닫음, 사전 검토 없음과 같은 검사, 백그라운드는 해제 모드만, 격리된 실행기 |
| `snapshot.code_mode.activation` | `{ on, requested, reason, blocked, confirmed }`(`repl::policy::Activation`) |
| `snapshot.code_mode.ui.state` | `"on" \| "off" \| "unavailable" \| "blocked"`, `status_label`·`tone`이 따른다 |
| `snapshot.code_mode.ui.reason`, `.runtime_text`, `.blocked_text` | 쓸 수 없는 까닭, 실행기 점검 실패, 설정 파일이 막았다는 안내(없으면 `null`) |
| `snapshot.code_mode.ui.can_enable`, `.can_disable`, `.needs_confirm` | 켜기·끄기 단추를 보일지, 켤 때 확인 창(`confirm=1`)이 필요한지 |
| `snapshot.code_mode.ui.choice_text`, `.config_text`, `.session_text`, `.background_text` | 그대로 적는 한 줄 |
| `snapshot.code_mode.programs[]` | 최근 10개(새것부터). `code`는 8,000자, `value`는 4,000자까지 잘라 싣고, 원본 호출 JSON은 싣지 않는다 |
| `programs[i].ui` | `status_label`, `tone`, `running`, `duration_text`, `tally_text`, `calls[]`(`{ seq, tool, tool_label, arg, decision, decision_label, tone, ok, result_text, ms }`, 앞 100개), `calls_omitted`, `value_cut`, `hardening`(`{ label, tone } \| null`) |

- 시각은 `started_at`을 화면이 `Time`으로 적는다.
- 켜기·끄기는 `POST /code-mode`(`enabled=on|off`, 처음 켤 때 `confirm=1`)다.

## 16. 생각 (새 화면, 결정 0071)

예전 화면 코드에 없던 화면이라 "바꾼 호출" 칸이 없다(13장의 집계에도 넣지 않았다). 값은 `admin/thinking.rs`의 `extra`가 싣는다(스냅숏에는 넣지 않는다). 화면은 `src/pages/Thinking.svelte`, 타입은 `ExtraThinkingThinking`이다.

### 화면 전체

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.mode`, `.mode_label` | `"shadow" \| "live" \| "off"`와 그 이름. 그림자면 "실제로 보내지 않고 기록만 한다", live면 `live_note`를 경고로, 꺼짐이면 켜는 곳을 알린다 |
| `extra.modes[]` | `{ value, label }[]`, 그림자·live·꺼짐 순. 값 설정의 모드 고르기 선택지 |
| `extra.live_note` | `string`. live를 고르기 전에 읽을 안내(그림자 기간의 라벨로 값을 정한 뒤 켠다). 모드 고르기의 도움말과 live일 때의 경고 |
| `extra.params` | 지금 값: `mode`, `interval_minutes`, `w_urgency`·`w_gap`·`w_effect`·`w_relevance`, `theta_say`·`theta_urgent`·`theta_hold`·`theta_wake`(숙고의 문지기가 깨우는 문턱, 결정 0078 A2-라. 범위는 `limits.theta`. 값 설정 폼의 "숙고의 문지기" 칸과 다시 계산 폼의 "깨움 임계값(숙고의 문지기)" 칸이 쓰고, 값 설정에서 비우면 지금 값을 그대로 둔다), `daily_calls`, `daily_cost_usd`(`number \| null`, 비면 끔), `replace_signals`·`pickup`·`idle_prep`(`boolean`), `daily_says`·`daily_dos`. 값 설정 폼의 값이고 다시 계산 폼의 기본값이다 |
| `extra.limits` | `{ interval_minutes, weight, theta, daily_calls, daily_cost_usd, daily_says, daily_dos }`, 저마다 `[min, max]`. 저장 검사(`save_settings`)와 같은 상수라 입력의 `min`·`max`에 그대로 쓴다 |
| `extra.criteria[]` | `{ key, label }[]`. 기준 넷(`urgency` 긴급성, `gap` 정보 격차, `effect` 예상 효과, `relevance` 관련성). 가중치 입력의 이름은 `w_<key>`로 고정이고 라벨만 여기서 찾는다 |
| `extra.labels[]` | `{ value, label }[]`. 라벨 단추 셋(`should_say` 말했어야 했다, `should_not` 안 했어야 했다, `ok` 괜찮다) |
| `extra.today` | `{ ticks, calls, cost_usd, capped }`. 오늘의 틱 수(모델을 부르지 않은 틱도 센다), 모델 호출 수, 비용, 상한에 닿았나 |
| `extra.user_state` | `{ state, label }`. 지금 사용자 상태("자리에 있음", "바쁨(일정 중)", "이동 중", "자는 시간", "모름". 이름은 `UserState::label()`) |
| `extra.signals` | 사용자 상태의 신호원(결정 0071 C). 아래 표 |
| `extra.prepared` | `{ date, text } \| null`. 유휴 시간 준비의 결과(다음 아침 브리핑이 보낸 뒤 지운다). `text`는 줄마다 문단이다 |
| `extra.now` | `string`. 데몬 시간대의 지금("YYYY-MM-DD HH:MM") |

시각 칸(`updated`, `expires`, `starts`, `review`, `at`, `delivered_at`)은 데몬 시간대로 적은 글("MM-DD HH:MM")이라 `Time`을 쓰지 않고 그대로 적는다.

### 사용자 상태의 신호원 `extra.signals`

`admin/thinking.rs`의 `extra()`는 순수 함수다. 저장소 밖의 값(Discord, 접속 API)은 처리기 `page`가 `ThinkingData.signals`에 채우고, 시험 데이터는 표본이 채운다.

| 칸 | 타입·뜻 |
|---|---|
| `discord_presence` | `boolean`. 소유자의 Discord 상태 받기를 켰나(설정 `user_state.discord_presence`가 `"on"`). 값 설정 폼의 체크 칸 `discord_presence`의 값 |
| `presence_refused`, `presence_refused_text` | Discord가 상태 intent를 거절했나와 그 안내(개발자 포털에서 Presence Intent를 켜야 한다, 거절되지 않았으면 `null`) |
| `presence` | `{ status, status_label, game, at } \| null`. 마지막으로 받은 소유자의 상태. `status_label`은 "온라인", "자리 비움", "방해 금지", "오프라인". `game`은 `string \| null` |
| `presence_note` | `string`. 봇과 같은 서버에 있어야 상태가 온다는 안내 |
| `gateway` | `boolean`. 접속 API에 닿는가. 거짓이면 아래 두 칸을 적지 않는다 |
| `pc_label`, `zone_label` | 앱이 알린 지금 신호: "PC 사용 중"·"PC 쓰지 않음"·"모름", 구역 이름("집", "학교", "일터", "이동 중", "밖", 모르면 `null`) |

### 상황판 항목 `extra.kinds[i].items[j]`, `extra.closed[j]`

`kinds[]`는 `{ kind, label, items }[]`, 사용자 상태·오늘의 흐름·기다리는 일·열린 주제·마음에 걸리는 것 순이다. `open_count`는 열린 항목 수, `closed`는 최근 닫힌 20개다.

| 칸 | 타입·뜻 |
|---|---|
| `id` | `"sit-…"`. 화면은 이 값을 줄의 `id`로 써 생각 로그의 "관련 항목"이 건너뛸 수 있게 한다 |
| `summary`, `kind_label`, `status_label` | 그대로 적는 글. `status_label`은 "열림", "끝남", "만료" |
| `source_label` | 출처 이름: "대화", "사람 없는 실행", "캘린더", "메일·신호", "생각 틱", "데몬(사용자 상태)", "대화에서 주움", "준비·하기", 모르면 "기타" |
| `tainted` | `boolean`. 외부 글에서 온 항목("외부 글" 배지) |
| `links` | `string[]`. `goal:ID`, `nudge:ID`, `item:ID` 꼴의 잇기 |
| `starts`, `expires`, `review`, `updated` | 시작(일정), 만료, 다시 볼 때(`concern`), 고친 때. 앞의 셋은 `null`이면 적지 않는다 |
| `score` | `number \| null`. 보류로 남긴 `concern`의 점수 |
| `thoughts` | `number[]`. 이 항목을 계기로 한 생각의 ID(보이는 생각 로그 안에서만). `#thought-{id}`로 잇는다 |
| `closable` | `boolean`. 열려 있고 사용자 상태가 아니면 참. [닫기](`POST /situation/{id}/resolve`) |
| `discardable` | `boolean`. 열려 있고 출처가 대화에서 주운 떡밥(`pickup`)이면 참. [버리기](`POST /situation/{id}/discard`): 닫고 같은 글을 90일 동안 다시 줍지 않는다 |

### 생각 `extra.thoughts[i]`(새것부터 50개)

| 칸 | 타입·뜻 |
|---|---|
| `id`, `at` | 줄의 `id`는 `thought-{id}`(라벨을 달면 데몬이 `/thinking#thought-{id}`로 돌려보낸다) |
| `reason_texts` | `string[]`. 발동 이유에서 종류 이름(`diff:`·`time:`·`state:`)을 뗀 글. 원문은 `reasons` |
| `diff` | `string`. 상황판 변화 요약, 줄마다 하나(비어 있을 수 있다) |
| `user_state_label` | 그 틱의 사용자 상태 이름 |
| `decision`, `decision_label`, `decision_tone` | `say`·`do`·`hold`·`silent`·`wake`와 "말하기"·"하기"·"보류"·"침묵"·"깨움"(숙고의 문지기가 숙고를 깨웠다), 결(`ok`·`warn`·`muted`). 모르는 값은 "모름" |
| `kind_label` | `string`. 줄의 갈래: "생각 틱", "숙고의 문지기"(`mode` `gate`), "숙고가 건 말"(`mode` `ponder`: 숙고 턴이 `speak`로 적은 말. 후보·점수가 없어 `candidates`는 빈 배열, `score`는 `null`이고 다시 계산에 들지 않는다). 화면은 줄의 "갈래" 칸에 적고, `modes`에 없는 `mode`(`gate`·`ponder`)의 "모드" 칸에는 이 이름을 쓴다 |
| `speech` | `string \| null`. 숙고가 건 말의 글(그대로 보낸 글). 다른 줄은 `null`(타입은 `unknown`이라 화면이 글일 때만 쓴다). 외부 글에 닿은 실행이 쓴 글이라 글로만 넣는다. 화면은 줄의 본문에 "건 말: …"로 적는다 |
| `decision_reason` | 결정 까닭("점수 3.45 < 말하기 3.50, ≥ 보류 2.50" …) |
| `level_label`, `deliver_label` | `string \| null`. 말하기·하기의 전달 수준("급함", "보통", "낮음")과 때("지금 보냄", "자리에 올 때 보냄", "다음 브리핑에 넣음"). 그림자에서는 "보냈을" 수준·때다 |
| `delivery`, `delivery_label` | 실제 전달(`live`) 상태와 이름: `pending` 보낼 차례를 기다림, `sending` 보내는 중, `briefing` 다음 브리핑에 넣음, `sent` 보냄, `quiet` 확인해 보니 말하지 않음, `briefed` 브리핑에 넣었음, `dropped` 버림, `failed` 실패, `running` 하는 중, `done` 해 둠, `null`이면 "그림자(보내지 않음)" |
| `delivered_at`, `delivery_note` | `string \| null`. 보낸 때와 덧붙인 말 |
| `score`, `bonus` | 1위 후보의 점수(`number \| null`)와 그 안의 경과 가산 |
| `items` | `string[]`. 관련 상황판 항목 ID. 화면에 그린 항목만 링크한다 |
| `calls`, `cost_usd` | 이 틱의 모델 호출 수와 비용 |
| `mode` | 그 틱의 모드(`modes[]`에서 이름을 찾는다) |
| `label`, `label_text` | 단 라벨과 그 이름(`null`이면 없음). 문지기 줄(`mode` `gate`)의 이름은 아래 `labels`를 따른다. 라벨 단추는 `POST /thinking/{id}/label`(`label`, 빈 값이면 떼기) |
| `labels[]` | `{ value, label }[]`. 이 줄의 라벨 단추(결정 0079 B4). 키는 늘 `should_say`·`should_not`·`ok`이고, 문지기 줄은 "깨웠어야 했다"·"깨울 일이 아니었다"·"괜찮다", 다른 줄은 `extra.labels`와 같은 글이다. 화면은 줄마다 이것을 쓴다 |
| `candidates[]` | `{ text, stimulus[], said_before, score, rank, action, action_label, evaluated, scores[] }`. `evaluated`가 거짓이면 평가가 빠진 후보라 `score`·`rank`·`action*`이 `null`이다. `scores[]`는 기준마다 `{ key, label, score, say, hold }`(말할 이유·말하지 않을 이유) |

### 다시 계산 `extra.replay`

`GET /thinking`의 질의에 `w_*`·`theta_*`(`theta_wake` 포함)가 하나라도 있으면 실린다(없으면 `null`). 저장된 점수로 지난 30일의 결정을 다시 낸다(모델을 부르지 않는다).

| 칸 | 타입·뜻 |
|---|---|
| `params` | 넣어 본 값(모양은 `extra.params`). 다시 계산 폼은 이 값을 다시 보인다 |
| `total`, `changed`, `labeled` | 다시 낸 결정 수, 달라진 수, 라벨이 달린 수 |
| `disagree_before`, `disagree_after` | 라벨과 어긋나는 결정 수(지금 값 → 넣은 값) |
| `rows[]` | 달라진 결정(새것부터 50개): `{ id, at, text, before, before_label, after, after_label, score_before, score_after, label_text }` |

### 쓰기

- 값 저장: `POST /thinking/settings`(`csrf`, `mode`, `interval_minutes`, `w_*`, `theta_*`(`theta_wake`는 비우면 그대로 둔다), `daily_calls`, `daily_cost_usd`(비우면 끔), `daily_says`, `daily_dos`, 체크 칸 `discord_presence`·`replace_signals`·`pickup`·`idle_prep`(켜면 값이 오고, 끄면 칸이 오지 않는다)). Discord 상태 받기를 바꾸면 데몬이 Discord에 다시 붙고, 그러지 못하면 경고 안내에 까닭을 덧붙인다.
- 라벨: `POST /thinking/{id}/label`. 닫기: `POST /situation/{id}/resolve`. 버리기: `POST /situation/{id}/discard`.

## 17. 애드온 (새 화면, 제안 addons.md)

예전 화면 코드에 없던 화면이라 "바꾼 호출" 칸이 없다(13장의 집계에도 넣지 않았다). 값은 `admin/addons.rs`의 `view`가 스냅숏의 `snapshot.addons`에 싣는다(`ui`로 묶지 않고 항목에 이름·결을 바로 둔다). 화면은 `src/pages/Addons.svelte`, 시험은 `tests/addons.test.ts`다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `snapshot.addons.disabled_by_config` | 설정 파일이 애드온을 껐다(`[addons] enabled = false`). 켜면 안내를 보이고 켜기·설치 확인 단추를 감춘다 |
| `snapshot.addons.install_hint` | 호스트에서 설치하는 명령 안내(관리 화면에는 설치 업로드가 없다) |
| `snapshot.addons.items[]` | 애드온 하나(아래). 구역 id는 `addon-<id>` |
| `items[i].id`, `.enabled`, `.state`, `.state_label`, `.state_detail` | 아이디, 켜짐, `stopped`·`starting`·`running`·`backoff`·`failed`와 그 이름, 멈춘 까닭이나 다시 띄울 때(`null`이면 없음) |
| `items[i].active`, `.review`, `.previous` | 쓰는 판, 검토를 기다리는 판(첫 설치나 업데이트), 이전 판의 번호. 셋 다 `null`일 수 있다. 이름·설명은 `active`, 없으면 `review`의 것이다 |
| `active`·`review` 안 | `version`, `name`, `about`, `installed_at`, `hash`(앞 16자), `dir`, `hosts[]`, `python`, `tools[]`(선언: `name`, `description`, `effect`·`effect_label`, `private`, `params`는 편 JSON 글), `settings[]`·`secrets[]`(라벨), `changes[]`(`review`만: 쓰는 판과 달라진 점, 첫 설치면 빈 목록) |
| `items[i].running_version`, `.pid`, `.started_at`, `.last_ok`, `.last_exit` | 도는 판(쓰는 판과 다르면 다시 띄우는 중), 프로세스, 시작·마지막 성공 시각, 마지막 종료 글. 모두 `null`일 수 있다 |
| `items[i].auth`, `.auth_detail`, `.auth_at` | 애드온이 알린 인증 상태(`ok`·`failing`·`null`), 그 까닭, 때 |
| `items[i].hardening`, `.hardening_ok` | 격리 보고 한 줄(`null`이면 보고 없음)과 모두 걸렸는가 |
| `items[i].log[]` | 표준 오류 로그(가린 것, 최근 100줄, 최근 것이 끝) |
| `items[i].tools[]` | 쓰는 판의 도구: `name`, `description`, `effect`·`effect_label`, `private`, `grade`(`pending`·`read`·`write`·`money`·`off`)·`grade_label`, `unattended`, `autonomous`(카드 없이 애드온의 한도 안에서 실행하도록 둠), `can_autonomous`(자율로 둘 수 있다: 한도를 선언한 쓰기·돈 도구), `autonomy_paused`(엄격 모드라 자율을 켜 두어도 카드로 돈다), `autonomy_held`(자율 멈춤이라 자율을 켜 두어도 카드로 돈다. 18장), `changed`(확정한 뒤 선언이 바뀜), `served`(지금 내준다), `grades[]`(`[값, 이름]`, 둘 수 있는 등급) |
| `items[i].settings[]` | `name`, `label`, `about`, `kind`(`text`·`textarea`·`number`·`decimal`·`toggle`·`select`), `value`(글, 토글은 `on` 또는 빈 글), `default`, `required`, `options[]`(`[값, 이름]`), `min`, `max`(`number \| null`) |
| `items[i].secrets[]` | `name`, `label`, `about`, `required`, `present`. 값은 싣지 않는다 |

- 시각은 화면이 `Time`으로 적는다.
- 쓰기는 `POST /addons/{id}/{동사}` 하나다. 동사: `confirm`(`version`, `accept=1`이면 선언대로 등급 확정), `reject`(`version`), `enable`, `disable`, `restart`, `rollback`, `remove`(`confirm`=아이디, `wipe=on`이면 데이터와 비밀도), `settings`(칸마다 `s_<name>`, 토글은 켜면 `on`·끄면 칸이 오지 않는다), `secret`(`name`과 `value`, 지우기는 `name`과 `clear=1`), `tool`(`tool`, `grade`, `unattended=on`).

## 18. 자율 (새 화면, 결정 0078)

예전 화면 코드에 없던 화면이라 "바꾼 호출" 칸이 없다(13장의 집계에도 넣지 않았다). 값은 `admin/bounds.rs`의 `extra`가 싣는다(스냅숏에는 넣지 않는다). 화면은 `src/pages/Autonomy.svelte`, 타입은 `ExtraAutonomyAutonomy`, 시험은 `tests/autonomy.test.ts`다. 쓰기 주소는 아래 "쓰기"에 있다(A2-가).

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.preset` | `string`. 지금 묶음의 이름("지금대로", "균형") |
| `extra.strict`, `.broken` | `boolean`. 권한 모드가 엄격이라 모두 묻기 이하로 내려갔나, 틀 설정이 깨져 모두 묻기로 다루나. 켜지면 알림을 보인다. 깨졌으면 항목마다 고치는 폼을 두지 않는다(데몬도 거절한다): 묶음을 다시 고르게 한다 |
| `extra.paused` | `boolean`. 자율 멈춤이 걸려 있나(`autonomy.paused`). 멈춰 있으면 알림과 [다시 켜기], 아니면 [자율 멈춤]을 보인다 |
| `extra.presets[]` | 묶음(`지금대로`, `균형`): `id`(폼으로 보내는 값 `current`·`balanced`), `label`, `selected`(지금 묶음. 틀이 깨졌으면 모두 `false`) |
| `extra.budget` | 하루 자율 예산: `cap`(상한 글. "3.00달러"·"상한 없음"), `cap_value`(폼을 채울 숫자 글. 상한 없음은 "0"), `default`(비웠을 때 쓰는 기본값 글, 폼 도움말에 쓴다), `spent`(오늘 스스로 시작한 실행이 쓴 비용 글), `left`(`false`면 오늘 예산을 다 썼다: 알림을 보인다) |
| `extra.levels[]` | `[이름, 뜻]` 짝. 막음·묻기·하고 알림·조용히 순 |
| `extra.bounds[]` | 틀의 항목(표 순서): `id`, `area`(영역), `action`(동작), `nature`(성질의 이름), `now`(사람 없는 실행이 지금 적용되는 수준에서 실제로 하는 방식. `bounds::how`가 수준마다 정한다: "묻지 않고 함", "묻지 않고 하고 알림 카드", "카드", "하지 않음(카드로 물을 길이 아직 없다)", 루틴의 "만들어 두고 검토 카드" 등. 틀이 막음만 정하는 항목과 다른 설정이 정하는 항목은 고정 글), `label`("영역 동작". 수준 고르기 폼의 이름표), `level`(지금 적용되는 수준의 이름. 다른 설정이 정하는 항목은 그 설명), `tone`, `elsewhere`(다른 설정이 정한다: 배지 없이 글로 적는다), `lowered`(엄격 모드로 내려갔다), `balanced`·`widest`(균형 기본값과 고를 수 있는 가장 넓은 수준의 이름, 없으면 "–"), `choices[]`(고를 수 있는 수준 `{ id, label, selected }`: 가장 넓은 수준 이하이고 `selected`는 저장된 수준. 다른 설정이 정하는 항목은 빈 배열이라 폼이 없다), `always`(틀의 수준과 상관없이 하는 정해진 일의 설명. 없으면 빈 글이고 있으면 "틀과 상관없이 하는 일: …"로 적는다) |
| `extra.fixed[]` | `string[]`. 틀로도 열 수 없는 것(코드에 고정) |
| `extra.tools[]` | `[무엇, 도구 이름들]` 짝. 항목마다 그 줄이 다루는 도구 |
| `extra.outside[]` | `[도구, 성질, 누가 정하나]`. 틀이 다루지 않는 쓰기 도구 |
| `extra.ledger[]` | 자율 장부(최근 100건, 최근 것부터): `id`, `at`, `tool`, `what`(항목의 "영역 동작"), `summary`, `cause`(계기, 빈 글이면 "–"), `level`(그때의 수준 이름. 다른 설정이 정한 것은 "다른 설정", 틀과 상관없이 하는 정해진 일은 "정해진 일"), `undone`, `undone_note`(언제 어디서 되돌렸나), `undoable`(되돌릴 자료가 있고 아직 되돌리지 않았다) |
| `extra.count_days`, `extra.counts[]` | 건수를 센 기간(일)과 항목별 `{ id, what, done, undone }` |
| `extra.agenda` | 의제(Lucia가 뒤에서 챙기기로 한 일과 나중에 이어서 할 일). 아래 "의제" 표 |
| `extra.self_tasks` | 스스로 만든 작업(Lucia가 조용히 돌리는 작업: 도는 것, 최근 끝난 것, 한도). 아래 "스스로 만든 작업" 표 |
| `extra.ponder` | 숙고(결정 0078 A2-라: Lucia가 스스로 깨어 생각하는 턴과 먼저 건 말). 아래 "숙고" 표. 화면은 `Autonomy.svelte`의 "숙고" 구역(`id="ponder"`)이 쓴다 |

시각 칸(`at`)은 데몬 시간대로 적은 글("MM-DD HH:MM")이라 `Time`을 쓰지 않고 그대로 적는다.

쓰기(모두 `/autonomy`로 돌아오고 안내 글이 위에 뜬다):

| 주소 | 보내는 것 |
|---|---|
| `POST /autonomy/bounds` | `item`(`bounds[i].id`, 숨은 값), `level`(`choices[j].id`). 항목 하나의 수준 |
| `POST /autonomy/preset` | `preset`(`presets[i].id`). 고르면 따로 고친 수준은 그 묶음의 값으로 돌아간다 |
| `POST /autonomy/pause` | `on`(`1` 멈춤, `0` 다시 켜기) |
| `POST /autonomy/budget` | `daily_usd`(비우면 기본값, `0`이면 상한 없음, 0 초과 1000 이하) |
| `POST /autonomy/ledger/{id}/undo` | 없음. `ledger[i].undoable`인 줄의 `id`. "하고 알림" 카드의 [되돌리기]와 같은 길 |
| `POST /autonomy/agenda` | `title`(필수), `next_step`, `why`. 사용자가 의제를 넣는다(넣은 이: 사용자). 열린 의제가 `agenda.limit`개면 데몬이 거절한다 |
| `POST /autonomy/agenda/{id}/done` | 없음. `agenda.open[i].id`. 끝으로 닫는다(`closed`로 내려간다) |
| `POST /autonomy/agenda/{id}/drop` | 없음. `agenda.open[i].id`. 접는다(그만두기로 하고 닫는다) |
| `POST /autonomy/agenda/{id}/move` | `dir`(`up`·`down`). `agenda.open[i].id`. 한 칸 옮긴다. `can_up`·`can_down`인 줄에만 단추를 둔다 |
| `POST /autonomy/agenda/{id}/delete` | 없음. `agenda.closed[i].id`. 닫힌 의제를 지운다(열린 것은 먼저 닫아야 한다) |
| `POST /autonomy/tasks/{id}/stop` | 없음. `self_tasks.open[i].id`(`can_stop`인 줄). 스스로 만든 작업을 멈춘다(취소로 닫는다). 사용자가 맡긴 작업의 번호면 데몬이 거절한다(그것은 "맡은 작업"에서 취소한다) |
| `POST /autonomy/ponder/settings` | `mode`·`session`·`talk`(`ponder.settings.choices`의 값), `daily_turns`, `turn_usd`, `batch_minutes`, `gap_minutes`(`ponder.settings.ranges`의 `[min, max]` 안), `afternoon`("HH:MM", 17:00 전), `model`(영문·숫자와 `- _ . : [ ]`, 80자까지, 비우면 주 모델). 모두 함께 보낸다(폼은 `settings`의 지금 값으로 채운다). 범위 밖이면 저장하지 않고 까닭을 안내 글로 보인다. 재시작 없이 다음 확인부터 쓴다. 모드를 바꾸면 소유자에게 알린다 |
| `POST /autonomy/ponder/{turn}/label` | `label`(`ponder.labels[i].value`, 빈 값이면 떼기). `{turn}`은 `ponder.turns[i].id`(`can_label`인 줄. 도는 턴은 데몬이 거절한다) |
| `POST /autonomy/ponder/wake` | 없음. 지금 한 번 깨운다(직접 깨움 하나. 숙고 타이머가 1분 안에 집는다). 꺼져 있으면 데몬이 거절하고, 이미 기다리는 직접 깨움이 있으면 알리기만 한다 |

### 묻기 `extra.asks`

화면은 `Autonomy.svelte`의 "묻기" 구역(`id="asks"`, "자율 멈춤·하루 자율 예산" 아래·"의제" 위)이다. 사람 없는 실행이 틀의 "묻기" 항목으로 올린 확인 카드(와 미뤄 둔 것)를 여기서도 답한다. 위에서 아래로: 머리말(`today_label`), 오늘 카드를 다 썼을 때의 알림(`left`가 `false`), "기다리는 묻기"(줄마다 [이번만]·[앞으로]·[안 됨]), "거절한 것"(줄마다 [지우기]), "카드 예산" 폼이다. 값은 `admin/asks.rs`의 `extra`가 싣고(`admin/bounds.rs`가 `extra.asks`로 넣는다), 이름·상태·단추 글은 모두 데몬이 만든다. 비어(`null`) 올 수 있는 글 칸은 그 줄만 적지 않는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.asks.today`, `.per_day`, `.per_run` | `number`. 오늘 올린 카드 수, 하루 상한, 실행 하나의 상한. 화면은 글(`today_label`)만 적는다 |
| `extra.asks.today_label` | `string`. "오늘 3장 / 하루 10장". 구역 머리말 |
| `extra.asks.left` | `boolean`. 오늘 더 올릴 수 있다. `false`이면 "오늘 올릴 수 있는 카드를 다 썼습니다" 알림을 세운다 |
| `extra.asks.deferred_count` | `number`. 미뤄 둔(카드가 아직 없는) 묻기 수. 알림에 "지금 미뤄 둔 묻기가 N건 있습니다"로 적는다(0이면 그 문장 없음) |
| `extra.asks.pending[]` | 기다리는 묻기(오래된 것부터, 미룬 것 포함). 아래 칸 |
| `extra.asks.refusals[]` | 거절한 것(최근 것부터, 지운 것·기간 지난 것 포함, 50줄까지). 아래 칸 |
| `extra.asks.refusal_days` | `number`. 거절을 기억하는 날 수. "거절한 일은 N일 동안 같은 일을 카드 없이 거절합니다…" 안내에 쓴다 |
| `extra.asks.form` | 예산 폼: `per_run`·`per_day`(지금 값 글, 칸을 채운다), `per_run_min`·`per_run_max`·`per_day_min`·`per_day_max`(입력 범위), `per_run_help`·`per_day_help`(칸 도움말) |

`pending[i]`의 칸:

| 칸 | 타입·뜻 |
|---|---|
| `id` | 승인 요청 id. 쓰기 주소의 `{id}` |
| `state`, `state_label`, `state_tone` | `posted`(카드로 물음)·`deferred`(예산을 넘어 미룸)·`waiting`(카드를 올릴 차례)와 그 글, 배지의 결(`info`·`muted`). 상태 글을 배지로 적는다 |
| `kind_label` | 카드 종류 이름("묻기 카드", "사이트 열기", "보류한 쓰기" …). 중립 배지 |
| `summary` | 한 줄 요약(바깥 글이 섞일 수 있어 글로만 넣는다) |
| `what`, `cause` | 항목 이름과 청한 실행의 계기. "항목: …"·"계기: …" 줄. 비면 그 줄을 적지 않는다 |
| `at`, `expires` | 청한 때와 답이 없으면 닫히는 때("MM-DD HH:MM"). 작은 글 한 줄 "청한 때 … · …까지 답이 없으면 닫힘" |
| `tainted`, `tainted_note` | 외부 글을 읽은 실행이 청했다. [외부 글] 배지와 `tainted_note` 한 줄 |
| `once_label`, `deny_label` | 단추 글("이번만", "안 됨") |
| `always`, `always_label`, `always_note` | `always`가 `true`인 줄에만 셋째 단추(`always_label`)와 넓어지는 범위 글(`always_note`, 단추 아래 작은 글)을 둔다 |

`refusals[i]`의 칸: `id`(`number`, 쓰기 주소의 `{id}`), `what`·`summary`·`tool`(청한 도구 이름)·`at`(거절한 때), `state_label`("MM-DD HH:MM까지 다시 묻지 않음" / "… 지움(다시 물어도 됨)" / "기간 지남(다시 물어도 됨)")을 줄 머리의 배지로(`active`이면 `info`, 아니면 `muted`), `can_clear`가 `true`인 줄에만 [지우기]. `until`은 `state_label`에 이미 들어 있어 따로 적지 않는다.

쓰기(모두 `/autonomy`로 돌아오고 안내 글이 위에 뜬다):

| 쓰기 | 칸 |
|---|---|
| `POST /autonomy/asks/{id}/once` | 없음. `pending[i].id`. [이번만]: 그 일만 한다(미룬 것도 된다) |
| `POST /autonomy/asks/{id}/always` | 없음. `always`인 줄만. [앞으로 이런 건 알아서] / [이 사이트 계속 허용] |
| `POST /autonomy/asks/{id}/deny` | 없음. [안 됨]: 하지 않고 거절 기억에 적는다 |
| `POST /autonomy/asks/refusals/{id}/clear` | 없음. `refusals[i].id`(`can_clear`인 줄). 다시 물어도 되게 한다(줄은 남는다) |
| `POST /autonomy/asks/budget` | `per_run`(1~20), `per_day`(1~50). 비운 칸은 기본값(5, 10). 범위 밖이면 데몬이 안내 글로 거절한다. 칸은 필수가 아니다 |

### 의제 `extra.agenda`

화면은 `Autonomy.svelte`의 "의제" 구역(`id="agenda"`, "틀" 위)이다. 열린 의제는 `Items`의 줄이고 단추(위로·아래로·끝·접기)는 줄 아래(`extra`)에, 닫힌 의제는 접힌 상자("닫힌 의제")에 둔다. 값은 `admin/bounds.rs`의 `agenda_extra`가 싣는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.agenda.count`, `.limit` | `number`. 열린 의제 수와 한도(`lucia_store::MAX_OPEN_AGENDA`). 머리말 "`count` / `limit`". `count >= limit`이면 "의제가 가득 찼습니다(`limit`개)…" 경고를 세운다(한도 글자를 화면에 적지 않는다). 넣는 폼은 가득 차도 그대로 둔다(데몬이 거절하고 안내를 준다) |
| `extra.agenda.open[]` | 열린 의제(위에서 아래 순서 그대로). 아래 칸 |
| `extra.agenda.closed[]` | 최근 닫힌 의제(닫은 때 최근 순, 20개까지): `id`, `title`, `status_label`("끝"·"접음"), `closed`("MM-DD HH:MM") |

`open[i]`의 칸:

| 칸 | 타입·뜻 |
|---|---|
| `id` | `"ag-…"`. 쓰기 주소의 `{id}` |
| `title`, `next_step`, `why`, `note` | 그대로 적는 글(바깥 글이 섞일 수 있어 글로만 넣는다). `next_step`·`why`·`note`는 없으면 빈 글이고, 빈 칸은 줄을 적지 않는다. `note`는 줄마다 한 문단으로 접어 둔 "메모" 상자에 둔다 |
| `status`, `status_label`, `status_tone` | `planned`·`doing`·`waiting`과 그 이름("하려 함", "하는 중", "기다림"), 배지의 결(`ok`·`info`·`muted`). 닫힌 것은 "끝"·"접음"이라 `closed[]`에만 나온다 |
| `review` | 다시 볼 때("MM-DD HH:MM"), 없으면 빈 글 |
| `wake` | `string[]`. 깨울 조건을 사람이 읽는 글로("택배의 '도착' 메일이 오면", "11-28 19:30 마감 48시간 전"). 숙고가 그 조건으로 이미 깨웠으면 글마다 뒤에 " (깨움)"이 붙는다(Lucia가 다시 걸면 없어진다, 결정 0078 A2-라 라-2). 없으면 빈 배열 |
| `links` | `string[]`. 이어진 것을 사람이 읽는 글로("목표 goal-ab12", "후속 조치 followup-cd34" …). 없으면 빈 배열 |
| `origin_label` | 넣은 이: "Lucia"·"사용자" |
| `tainted` | `boolean`. 외부 글을 읽은 실행이 쓴 의제("외부 글" 배지, 생각 화면의 상황판과 같은 말) |
| `updated` | 고친 때("MM-DD HH:MM") |
| `can_up`, `can_down` | `boolean`. 맨 위가 아니면 올릴 수 있고, 맨 아래가 아니면 내릴 수 있다. 옮길 수 없는 쪽의 단추는 두지 않는다 |

시각 칸(`review`, `updated`, `closed`)은 데몬 시간대로 적은 글이라 `Time`을 쓰지 않고 그대로 적는다. 닫힌 의제는 꿈의 청소가 기한(꿈 화면의 "닫힌 승인·후속 조치·마감 챙기기·의제")이 지나면 지운다.

### 스스로 만든 작업 `extra.self_tasks`

화면은 `Autonomy.svelte`의 "스스로 만든 작업" 구역(`id="self-tasks"`, "의제" 아래 "틀" 위)이다. 도는 작업은 `Items`의 줄이고 [멈추기]는 줄 오른쪽 끝(`end`)에, 최근에 끝난 작업은 소제목 "최근에 끝난 것" 아래의 줄이다. 둘 다 없으면 빈 안내 하나만 보인다. 값은 `admin/bounds.rs`의 `self_tasks_extra`가 싣는다. 데몬은 글 칸을 비면 빈 글로 보내지만(`cause`는 `String`, `result`·`minutes`는 `unwrap_or_default`), `robust.test.ts`가 `cause`·`result`·`minutes`·`tainted` 같은 이름을 `null`로 바꿔 보므로 화면은 글 칸을 모두 `null`이어도 견디게 그린다: 비면(빈 글이든 `null`이든) 그 줄이나 조각을 적지 않는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.self_tasks.open[]` | 끝나지 않은 작업(만든 순서대로). 아래 칸 |
| `extra.self_tasks.recent[]` | 최근 끝난 작업(만든 때 최근 순, 20개까지). 아래 칸 |
| `extra.self_tasks.limits` | 한도의 글: `open`(동시에 열어 둘 수 있는 수, "3개"), `daily`(하루에 만들 수 있는 수, "8개"), `minutes`(작업 하나의 시간 한도, "15분"), `usd`(작업 하나의 비용 한도, "0.50달러"). 머리글과 머리말에 그대로 적는다(숫자를 화면에 적지 않는다) |
| `extra.self_tasks.today` | `number`. 오늘(데몬 시간대 자정부터) 스스로 만든 작업 수. 머리말 "오늘 `today`개 / 하루 `limits.daily`" |

`open[i]`의 칸:

| 칸 | 타입·뜻 |
|---|---|
| `id` | `"task-…"`. 쓰기 주소의 `{id}`(위 "쓰기") |
| `title`, `cause` | 그대로 적는 글(바깥 글이 섞일 수 있어 글로만 넣는다). `cause`(계기)가 비면 "계기: " 줄을 적지 않는다 |
| `status_label`, `status_tone` | 상태의 이름("하는 중" …)과 배지의 결(`ok`·`info`·`muted`·`bad`) |
| `started` | 작업을 만든 때("MM-DD HH:MM"). `source_label`과 함께 작은 글 한 줄("사람 없는 실행에서 · 11-16 19:24") |
| `source_label` | 만든 실행의 갈래("대화에서", "후속 조치에서", "사람 없는 실행에서"). `started`와 함께 작은 글 한 줄 |
| `can_stop` | `boolean`. 아직 끝나지 않아 [멈추기]를 둔다 |

`recent[i]`의 칸:

| 칸 | 타입·뜻 |
|---|---|
| `id`, `title`, `cause` | 위와 같다 |
| `status_label`, `status_tone` | "끝"·"실패"·"취소"와 배지의 결(`ok`·`bad`·`muted`) |
| `result` | 작업이 남긴 결과(길 수 있다. 없으면 빈 글). 줄마다 한 문단이고 첫 줄 앞에만 "결과: "를 붙인다. 비면 줄을 적지 않는다 |
| `finished` | 끝난 때("MM-DD HH:MM") |
| `cost` | 쓴 비용("0.12달러") |
| `minutes` | 걸린 시간("8분"). 시작하지 않고 닫혔으면 빈 글이라 적지 않는다 |
| `tainted` | `boolean`. 외부 글에 닿은 작업("외부 글" 배지, 의제와 같은 말) |

작은 글 한 줄은 `finished · cost · minutes`이고 빈 조각은 건너뛴다. 시각 칸(`started`, `finished`)은 데몬 시간대로 적은 글이라 `Time`을 쓰지 않는다.

### 숙고 `extra.ponder`

값은 `admin/ponder.rs`의 `extra`가 싣는다(`admin/bounds.rs`가 `extra.ponder`로 넣는다). 화면은 `Autonomy.svelte`의 "숙고" 구역(`id="ponder"`, "스스로 만든 작업" 아래·"틀" 위)이다. 위에서 아래로: 켜짐·꺼짐 배지와 머리글, 꺼져 있으면 안내(`settings.mode_label`), 오늘의 타일(턴·먼저 건 말·비용·다음에 깰 때), 지금 설정의 이름표(`*_label`), 간격 늘리기 안내(`backoff_label`이 있을 때), 메모, [지금 한 번 깨우기](켜져 있을 때만. 꺼져 있으면 까닭을 글로), 기다리는 깨움, 최근 턴(줄마다 평가 단추), 설정 폼이다. 쓰기 주소는 위 "쓰기" 표의 `/autonomy/ponder/…` 셋이다. 턴 결과는 `outcome_label`을 중립 배지로 적는다(데몬이 결(tone)을 주지 않아 색으로 가르지 않는다). 걸린 초(`secs`)만 화면이 표기한다("48초", 60초 이상은 "2분 5초"). 설정 폼의 라벨·도움말은 화면이 적는다(데몬의 검사 글과 같은 이름). 오후의 마디의 17시 한도와 모델 이름의 규칙(영문·숫자와 `- _ . : [ ]`, 80자)은 JSON에 없어 도움말 글로만 적고 입력 속성(`pattern`·`maxlength`)으로 걸지 않는다(어기면 데몬이 안내 글로 거절한다). 바깥 글이 섞일 수 있는 칸(`note`, `waiting[i].text`, `turns[i].woke[j].text`, `turns[i].summary`, `turns[i].said[j].text`, `next.why`)은 글로만 넣는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.ponder.on` | `boolean`. 숙고가 켜져 있나(`ponder.mode`가 `on`). 기본은 꺼짐 |
| `extra.ponder.settings` | 지금 값과 그 이름: `mode`(`on`·`off`)·`mode_label`, `session`(`daily`·`fresh`)·`session_label`, `talk`(`quiet`·`normal`·`often`)·`talk_label`, `daily_turns`, `turn_usd`(`number`), `batch_minutes`, `gap_minutes`, `afternoon`("HH:MM"), `model`(비면 빈 글)·`model_label`(비면 "주 모델(대화와 같음)"). `choices`는 `{ mode, session, talk }`, 저마다 `[값, 이름]` 짝의 배열(고르기의 선택지). `ranges`는 `{ daily_turns, turn_usd, batch_minutes, gap_minutes }`, 저마다 `[min, max]`(저장 검사와 같은 상수) |
| `extra.ponder.today` | `{ turns, turn_limit, says, say_limit, cost }`. 오늘 돈 턴 수와 하루 상한, 오늘 먼저 건 말 수와 성향의 하루 횟수(3·8·15), 오늘 숙고가 쓴 비용 글("0.12달러") |
| `extra.ponder.next` | `{ at, why } \| null`. Lucia가 정해 둔 다음 깰 때("MM-DD HH:MM")와 까닭(빈 글일 수 있다). 없으면 `null` |
| `extra.ponder.note` | `string`. 지난 턴이 다음 턴의 자신에게 남긴 메모(빈 글이면 적지 않는다). 줄마다 한 문단 |
| `extra.ponder.streak`, `.backoff_label` | `number`와 `string`. 이어진 빈손 턴 수와 간격 늘리기의 설명("빈손 턴이 3번 이어져 급하지 않은 계기를 60분 모으고, 문지기 문턱을 3.50로 올렸다"). 늘리지 않을 때는 빈 글이라 적지 않는다 |
| `extra.ponder.waiting[]` | 아직 집지 않은 깨움(오래된 것부터): `kind_label`("문지기", "정해 둔 때", "작업이 끝남", "카드에 답", "의제"(모으는 `agenda`와 바로 깨우는 `agenda_now` 둘 다), "대화가 조용해짐", "하루의 마디", "직접 깨움" …, 모르면 "깨움"), `text`, `at`("MM-DD HH:MM"), `urgent`(`boolean`, "급함" 배지) |
| `extra.ponder.turns[]` | 최근 턴(새것부터 30개). 아래 칸 |
| `extra.ponder.labels[]` | `{ value, label }[]`. 턴 라벨 단추(`good` 좋은 판단, `bad` 아쉬운 판단) |

`turns[i]`의 칸:

| 칸 | 타입·뜻 |
|---|---|
| `id` | `number`. 쓰기 주소의 `{turn}` |
| `at` | 시작한 때("MM-DD HH:MM") |
| `secs` | `number \| null`. 걸린 초. 도는 중이면 `null`(적지 않는다) |
| `woke[]` | 그 턴이 집은 깨움: `{ kind_label, text }` |
| `outcome`, `outcome_label` | `running`·`acted`·`spoke`·`idle`·`failed`·`stopped`와 그 이름("도는 중", "했음", "말을 걸었음", "빈손", "실패", "멈춤", 모르는 값은 "모름") |
| `summary` | 그 턴이 정한 것과 까닭(생각 기록. 사용자에게 가지 않았다). 빈 글일 수 있다 |
| `said[]` | 그 턴이 `speak`로 적은 말: `{ text, delivery_label }`(전달 상태의 이름은 생각 화면의 `delivery_label`과 같다) |
| `next` | `string`. 그 턴이 정한 다음 때("MM-DD HH:MM · 까닭"). 없으면 빈 글 |
| `cost` | 그 턴의 비용 글("0.03달러") |
| `label`, `label_text` | 단 라벨(`good`·`bad`, 없으면 `null`)과 그 이름(없으면 빈 글) |
| `can_label` | `boolean`. 도는 중이 아니면 참. 거짓이면 라벨 단추를 두지 않는다 |

`robust.test.ts`가 Rust의 `Option` 칸 이름(`next`, `label`, `at`, `secs`, `note` …)을 `null`로 바꿔 보므로, 화면은 이 칸이 모두 `null`이어도 견디게 그린다.

### 맡은 구역 `extra.zones`·자동 좁히기 `extra.narrow` (결정 0078 A4)

화면은 `Autonomy.svelte`의 "맡은 구역" 구역(`id="zones"`)이다. 값은 `admin/zones.rs`가 싣고(`admin/bounds.rs`가 `extra.zones`·`extra.narrow`로 넣는다), 이름·선택지·확인 문구는 모두 데몬이 만든다. 시각 글은 데몬 시간대 "MM-DD HH:MM" 글이다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.zones.about` | `string`. 구역 머리 설명 |
| `extra.zones.inactive` | `string \| null`. 지금 덮어쓰기를 쓰지 않는 까닭(엄격 모드·자율 멈춤·틀 깨짐). 있으면 알림으로 보인다 |
| `extra.zones.count`, `.open_goals`, `.limit`, `.can_create` | 열린 구역 수, 열린 목표+구역 수, 상한(함께 센다), 더 만들 수 있나 |
| `extra.zones.create` | 만들기 폼의 점검 주기: `review_default`, `review_min`, `review_max`(`number`, 시간) |
| `extra.zones.items[]` | 열린 구역(최근 것부터). 아래 칸 |
| `extra.narrow` | 자동 좁히기: `on`, `undos`, `days`, `label`("7일 안에 2번 되돌리면 한 단계 좁힌다"/"끔"), `undos_min`·`undos_max`·`days_min`·`days_max`(입력 범위), `about` |
| `extra.bounds[i].narrowed` | `string \| null`. 그 항목을 전역에서 자동으로 좁힌 표시("자동으로 좁힘: 12-01 14:00, 되돌림 2번(조용히 → 하고 알림)"). 사용자가 다시 올리면 `null` |
| `extra.ledger[i].zone` | `string \| null`. 맡은 구역 안에서 한 쓰기면 그 구역 이름 |
| `snapshot.goals[i].ui.kind_label`, `.ui.zone` | "목표"/"맡은 구역"과 구역인가. 구역이면 "맡은 목표"에 종류 이름표를 보이고 끝 조건 줄과 [완료]를 두지 않는다(데몬도 `/goals/{id}/done`을 거절한다) |

`items[i]`의 칸: `id`(쓰기 주소의 `{id}`), `title`, `purpose`, `interests`(`string[]`), `review_every`("24시간마다"), `next_review`(빈 글이면 없음), `status_label`, `log[]`(`{at, text}`, 최근 5줄), `week`("지난 7일 묻지 않고 한 쓰기 5건, 되돌림 1건")와 그 숫자 `done`·`undone`, `overrides[]`(뜻이 있는 덮어쓰기 `{item, label, level, global}`: 이 구역에서의 수준과 전역 수준의 이름), `narrowed[]`(이 구역에서 자동으로 좁힌 표시 글), `override_form[]`(전역보다 넓힐 수 있는 항목만 `{item, label, global, choices[]: {id, label, selected}}`. 첫 선택지는 `id: ""` "틀대로(…)"), `close_question`, `review_question`(확인 문구).

쓰기(모두 `/autonomy`로 돌아오고 안내 글이 위에 뜬다):

| 주소 | 보내는 것 |
|---|---|
| `POST /autonomy/zones` | `title`(필수), `purpose`, `interests`(줄마다 하나), `review_every_hours`(비우면 기본값). 사용자가 만든다(카드 없음) |
| `POST /autonomy/zones/{id}/overrides` | 항목마다 필드 하나: 이름 = `override_form[j].item`, 값 = `choices[k].id`(빈 값이면 틀대로). 그 구역의 줄을 함께 보낸다(빠진 항목은 틀대로). 전역보다 넓지 않은 값은 데몬이 버린다 |
| `POST /autonomy/zones/{id}/close` | 없음. 그만 맡긴다(포기로 닫고 하위 항목을 끝낸다. 사이트 위임은 남는다) |
| `POST /autonomy/zones/{id}/review` | 없음. 1분 안에 점검한다 |
| `POST /autonomy/narrow` | `on`(`1`·`0`), `undos`, `days`(비우면 기본값, 범위 밖이면 저장하지 않는다) |

## 19. 꿈과 기억의 보관함 (새 화면·새 칸, 결정 0079)

예전 화면 코드에 없던 것이라 "바꾼 호출" 칸이 없다.

### 19.1 꿈 화면

값은 `admin/dreams.rs`의 `extra`가 싣는다(스냅숏에는 넣지 않는다). 화면은 `src/pages/Dreams.svelte`, 타입은 `ExtraDreamsDreams`, 시험은 `tests/dreams.test.ts`다. 쓰기 주소는 `/dreams/settings`(설정 폼)와 `/dreams/run`(지금 꾸기)이다. 기억 통합(결정 0079 B2-나)의 쓰기 주소는 `/dreams/ops/{op}/undo`(연산 하나 되돌리기), `/dreams/ops/{op}/apply`(보류 적용), `/dreams/ops/{op}/dismiss`(보류 버리기·물어보기 닫기), `/dreams/{night}/undo`(밤 통째 되돌리기)이고, 모두 `csrf`만 보내며 꿈 화면으로 돌아와 결과를 안내 한 줄로 보인다. 화면의 폼은 다음과 같다. 연산 줄의 [되돌리기](`undoable`일 때만. `undo_action`은 모든 연산에 채워져 있으니 주소가 아니라 이 칸으로 가린다), "확인이 필요한 것" 줄의 [적용](`apply_action`이 있을 때만)과 [버리기|닫기](`dismiss_label`), 밤마다 [이 밤을 통째로 되돌리기](`can_undo`일 때만, `Confirm`으로 `undo_note`를 보이고 묻는다). 같은 연산이 `waiting`과 `nights[].ops`에 둘 다 있을 수 있어 두 줄에 같은 `id` 속성을 달지 않는다. 시험 데이터의 `stress` 묶음은 밤과 연산의 `id`가 겹치므로 `each`의 열쇠로 쓰지 않는다.

설정 폼의 모델 단계 칸(결정 0079 B2)은 `reflect`·`consolidate`(체크 칸), `night_usd`·`max_ops`·`model`(글 칸)이다. 체크 칸은 꺼지면 오지 않으므로, 새 폼은 숨은 칸 `model_stages=1`을 함께 보낸다. 그 숨은 칸이 있을 때만 오지 않은 체크 칸을 끈 것으로 보고, 없으면(이 칸들을 모르는 폼) 되새김·통합 스위치를 지금 값 그대로 둔다. 글 칸도 오지 않으면 지금 값을 지킨다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.enabled`, `.cleanup`, `.broken` | `boolean`. 밤마다 꾸나, 청소를 하나, 저장된 설정을 읽지 못했나(그때는 청소를 하지 않는다) |
| `extra.reflect`, `.consolidate` | `boolean`. 모델 단계(B2)의 스위치: 되새김(하루 정리를 옮긴 것)을 하나, 기억 통합을 하나. 꿈과 되새김이 둘 다 켜져 있으면 20:30의 하루 정리는 꿈에 맡긴다 |
| `extra.night_usd`, `.max_ops` | `number`. 한 밤의 모델 단계가 쓸 돈(달러)과 통합 한 밤의 연산 상한 |
| `extra.model`, `.model_label` | 통합에 쓸 모델(빈 글이면 주 모델)과 그 보일 이름("주 모델(대화와 같음)" 또는 모델 이름) |
| `extra.tomorrow`, `.tomorrow_note` | `boolean`·`string`. 내일 준비 단계(결정 0079 B4) 스위치와 설명 글(화면은 설정의 "내일 준비" 묶음에 스위치 "내일 준비(로그인 점검·유휴 시간 준비)"와 도움말로 그린다). 폼은 숨은 칸 `tomorrow_stage=1`과 체크 칸 `tomorrow`(켜면 `on`)를 보낸다. 숨은 칸이 있을 때만 오지 않은 `tomorrow`를 끈 것으로 읽고 없으면 지금 값을 지킨다(`evaluate_stage`와 같은 꼴) |
| `extra.compact`, `.compact_note` | `boolean`·`string`. 꿈 끝의 압축(결정 0079 B4) 스위치와 설명 글(화면은 설정의 "꿈 끝의 압축" 묶음에 스위치 "꿈 끝의 압축"과 도움말로 그린다). 폼은 숨은 칸 `compact_stage=1`과 체크 칸 `compact`를 보낸다(같은 꼴) |
| `extra.evaluate` | `boolean`. 자기 평가(B3) 스위치. 폼은 숨은 칸 `evaluate_stage=1`과 체크 칸 `evaluate`(켜면 `on`)를 보낸다. `model_stages`와 따로라서, 숨은 칸 `evaluate_stage`가 있을 때만 오지 않은 `evaluate`를 끈 것으로 읽고 없으면 지금 값을 지킨다. `model`(통합에 쓸 모델)은 평가와 함께 쓴다 |
| `extra.schedule` | `string`. 도는 때("매일 04:30") |
| `extra.kept[]` | 기한을 두는 기록(화면 순서): `id`, `name`(폼의 칸 이름 `days_<id>`), `label`, `note`(없으면 빈 글), `days`(지금 값, 0이면 지우지 않음), `default` |
| `extra.keep_revisions` | `number`. 항목마다 나이와 상관없이 남기는 최근 판 수 |
| `extra.limits.days`, `.keep_revisions`, `.night_usd`, `.max_ops` | `[최소, 최대]`. 기한은 0도 받는다 |
| `extra.limits.model` | `number`. 모델 이름의 글자 수 상한 |
| `extra.first_backup` | `string \| null`. 첫 청소 전에 뜬 저장소 사본의 경로 |
| `extra.last_dream` | `{ at, ok, text } \| null`. 마지막 실행 결과(`LastRun` 부품에 그대로 준다) |
| `extra.nights[]` | 꿈 일기(최근 30밤, 최근 것부터): `night`(날짜), `started`("MM-DD HH:MM"), `took`("3초", "1분 35초", "끝나지 않음". 일기의 `duration_ms`(미뤘다 이은 패스까지 더한 실제로 돈 시간)가 있으면 그것, 없으면 시작에서 끝까지), `ok`(끝났고 실패한 단계가 없다)·`tone`(실패면 `bad`, 모델 단계를 미뤘으면 `warn`, 아니면 `ok`), `stages[]`, `removed[]`(`label`, `count`. 정리한 것이 있는 표만), `removed_total`, `review_count`, `note`, `cost`("$0.42". 그 밤의 실행들이 쓴 돈)·`cost_usd`(`number`), `pending`(`boolean`. 사용자가 깨어 있어 모델 단계를 미뤄 두었나)·`pending_label`(미뤘을 때의 글, 아니면 빈 글) |
| `…nights[i].stages[]` | 도는 순서대로(준비·청소·돌아볼 것·되새김·통합·평가·내일 준비·마무리. 결정 0079 B1의 밤에는 청소·돌아볼 것만 있다): `key`(`prepare`·`cleanup`·`review`·`reflect`·`consolidate`·`evaluate`·`tomorrow`·`finish`), `label`, `ok`(실패가 아니다), `state`(`done`·`skipped`·`deferred`·`failed`), `state_label`("함"·"건너뜀"·"미룸"·"실패"), `tone`, `text` |
| `extra.review_night`, `extra.review[]` | 가장 최근에 끝난 밤과 그 밤의 돌아볼 것: `kind`(종류의 이름), `id`, `text`, `href`(가서 볼 화면) |
| `…nights[i].ops[]` | 그 밤에 통합이 낸 연산(낸 순서대로, 결정 0079 B2-나). 꼴은 아래 "연산 하나"에 더해 `undoable`(`boolean`. 적용한 것 가운데 그 뒤에 아무도 고치지 않아 지금 되돌릴 수 있나)·`undo_action`(`/dreams/ops/{id}/undo`) |
| `…nights[i].ops_summary` | `string`. 상태별 개수("적용함 2 · 되돌림 1 · 확인 기다림 1 · …", 연산이 없으면 빈 글) |
| `…nights[i].can_undo`, `.undo_action` | 밤 통째 되돌리기를 보일 것인가(기준점과 실행 목록이 있고, 그 밤의 실행이 쓴 판이 아직 지금 판인 항목이 있다)와 그 주소(`/dreams/{night}/undo`) |
| 연산 하나 | `id`, `night`, `at`("MM-DD HH:MM"), `kind`(`merge`·`rewrite`·`split`·`archive`·`retitle`·`ask`), `kind_label`("합치기"·"고쳐 쓰기"·"나누기"·"보관"·"제목·요약 고치기"·"물어보기"), `status`(`applied`·`held`·`ask`·`discarded`·`undone`·`dismissed`), `status_label`("적용함"·"확인 기다림"·"물어볼 것"·"버림"·"되돌림"·"사용자가 버림", 닫은 물어보기는 "닫음"), `tone`(적용 `ok`, 보류 `warn`, 물어보기 `info`, 나머지 `muted`), `line`(한 줄 요약. `[[이름]]`이 든 글 그대로), `reason`(보류·버림의 까닭, 없으면 빈 글), `items[]`(`name`, `href`: 닿은 기억 항목과 그 화면 `/memory/{slug}`), `decided`(사람이 적용·버림·닫음·되돌린 때, 없으면 `null`) |
| `extra.waiting[]` | 확인이 필요한 것(모든 밤의 보류·물어보기, 최근 밤부터, 밤 안에서는 낸 순서대로). 꼴은 "연산 하나"에 더해 `question`(물어보기의 질문, 보류면 `null`), `apply_action`(보류의 [적용] 주소, 물어보기면 `null`), `dismiss_action`, `dismiss_label`(보류 "버리기", 물어보기 "닫기") |
| `extra.waiting_note`, `extra.undo_note` | `string`. 확인이 필요한 것과 밤 통째 되돌리기의 설명 글 |

### 19.1b 교훈(결정 0079 B3)

화면은 `Dreams.svelte`의 "교훈" 구역(`section#dream-lessons`)이다. 이름표·상태 글·범위 글·실림 글·근거 한 줄·잠긴 까닭·단추 글(`pin_label`)·구역 글은 모두 데몬이 싣고, 화면은 계산하지 않는다(화면이 쓰는 글은 단추 "고치기"·"내리기"·"되살리기"·"교훈 더하기", 칸 이름표 "글"·"낱말"·"실행 종류", 그리고 데몬이 준 값을 이은 줄의 접두어 "근거 N개 · 가장 최근:"·"부정 신호 N번"·"만든 때:"·"근거가 더해진 때:"·"내린 때:"·"까닭:"·"정정:"·"내린 교훈 N개"뿐이다). 쓰기 주소는 모두 POST에 `csrf`가 필요하고 꿈 화면으로 돌아와 안내 한 줄을 보인다: `/dreams/lessons/add`, `/dreams/lessons/{id}/edit`(칸은 더하기와 같다), `/dreams/lessons/{id}/pin`·`unpin`·`retire`·`restore`(칸 없음). 더하기·고치기 폼의 칸은 `text`(글), `words`(쉼표·줄바꿈으로 나눈 낱말), 체크 칸 `run_chat`·`run_briefing`·`run_ponder`·`run_task`·`run_followup`·`run_routine`·`run_think`(켜면 `on`. 하나도 안 켜면 모든 실행, 낱말이 비면 늘)다. 칸 이름은 `lesson_runs[].name`을 그대로 쓴다.

화면의 폼은 다음과 같다. 쓰는 교훈 줄마다 [고정|고정 풀기](`pin_action`·`pin_label`. 고정이면 풀기 주소가 오므로 폼은 하나다)·[내리기](`retire_action`)·접어 둔 [고치기](`edit_action`. 글·낱말은 `text`·`words_value`로, 실행 종류 칸은 `runs`에 든 것만 켜서 채워 둔다). 구역 아래에 접어 둔 [교훈 더하기](`lesson_add_action`, 빈 칸), 접어 둔 "내린 교훈"(줄마다 [되살리기] `restore_action`), "밤마다 바뀐 교훈과 정정"이 있다(규칙을 풀어 쓴 접힌 목록은 결정 0082로 뺐다). 밤마다 바뀐 교훈의 되돌리기는 따로 폼을 두지 않는다. "밤마다의 연산"의 [이 밤을 통째로 되돌리기](`nights[].can_undo`)가 기억과 교훈을 함께 되돌린다. 시험 데이터의 `stress` 묶음은 교훈의 `id`와 `*_action` 주소의 번호가 어긋난다(`id`는 겹치지 않는다). `each`의 열쇠는 `id`로 쓰고, 주소로 쓰지 않는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.lessons[]` | 쓰는 교훈(만든 순서). `id`, `text`(200자까지), `status`(`hypothesis`·`applied`·`firm`)·`status_label`("가설"·"적용"·"굳음")·`tone`(굳음 `ok`, 적용 `info`, 가설 `warn`), `origin`(`dream`·`user`)·`origin_label`("꿈"·"사용자"), `pinned`·`pinned_label`("고정" 또는 빈 글), `scope_label`("대화·브리핑 · 낱말: 택배, 배송", 비면 "모든 실행"), `runs`(범위의 실행 종류 값)·`words_value`(낱말을 쉼표로 이은 글), `evidence_count`·`evidence_latest`("YYYY-MM-DD · 글", 없으면 빈 글), `shown_count`·`shown_label`("23번 실림 · 마지막 11-16 17:30" 또는 "아직 실리지 않음"), `negative_count`(부정 신호 수), `created`·`supported`("MM-DD HH:MM". 만든 때와 근거가 마지막으로 더해진 때), `locked_note`(꿈이 건드리지 못하는 까닭, 없으면 빈 글), `edit_action`·`pin_action`·`pin_label`("고정"·"고정 풀기")·`retire_action` |
| `extra.lessons_retired[]` | 최근 30일에 내린 교훈(최근 것부터): `id`, `text`, `status_label`("내림"), `origin_label`, `scope_label`, `retired_on`("MM-DD HH:MM"), `retire_reason`, `restore_action` |
| `extra.lessons_count`, `.lessons_note` | `string`. 구역의 개수 글("쓰는 교훈 4개(상한 40개)")과 설명 글 |
| `extra.lesson_add_action` | `/dreams/lessons/add` |
| `extra.lesson_runs[]` | 범위의 실행 종류 7개: `value`, `label`, `name`(체크 칸 이름 `run_<value>`) |
| `extra.lesson_limits` | `{ text, words, word, active }`: 글 자수, 낱말 수, 낱말 하나의 자수, 쓰는 교훈 상한. 폼의 `maxlength`와 도움말에 쓴다 |
| `…nights[i].corrections[]` | 되새김이 그 밤 대화에서 읽은 정정(한 줄씩, 가린 글. 없으면 빈 목록) |
| `…nights[i].lessons_line` | `string`. 그 밤의 교훈 변화 한 줄("새 교훈 2(적용 1·가설 1) · 고침 1 · 내림 1", 없으면 빈 글). 평가 단계의 글에도 들어 있어 일기 표에는 다시 적지 않고 "밤마다 바뀐 교훈과 정정"의 제목에 보인다 |
| `…nights[i].lesson_changes[]` | 그 밤에 바뀐 교훈(낸 순서): `id`, `action`, `action_label`("새 교훈"·"고침"·"내림"·"근거 더함"·"부정 신호"·"굳힘"·"적용으로 올림"·"되돌림"), `text`(바뀐 뒤의 글), `status_label`(바뀐 뒤 상태), `tone`. 같은 교훈이 여러 밤·여러 줄에 있을 수 있어 `each`에 열쇠를 달지 않는다 |
| `…nights[i].can_undo` | 이제 그 밤의 평가가 바꾼 교훈이 있어도 참이다. 같은 `POST /dreams/{night}/undo`가 기억과 교훈을 함께 되돌린다 |

### 19.1c 제안(결정 0079 B3-나)

꿈이 스스로 고칠 수 없는 것(틀·위임·목표·스킬 합치기·구조 문제)을 묻는 제안이다. 값은 `admin/dreams.rs`의 `extra`가 싣고(타입 `ExtraDreamsDreams`), 이름표·상태 글·기한 글·단추 주소와 글은 모두 데몬이 준다. 화면(`Dreams.svelte`)이 쓰는 글은 구역·접기 제목("정해진 제안", "제안의 종류와 [진행]이 하는 일", "정해진 제안 N개"), 빈 목록 글("정해진 제안이 없습니다."), 건수 접미어("N건"), 줄 아래 글의 접두어("만든 때:"·"정한 때:"·"정한 이:"·"결과:"와 ` · ` 잇기, " N 밤")뿐이다. 쓰기 주소는 `POST /dreams/suggestions/{id}/apply`(진행)와 `/skip`(넘기기, 구조 제안은 [확인])이고, 칸은 `csrf` 하나, 끝나면 꿈 화면으로 돌아와 안내 한 줄을 보인다.

화면의 모습은 이렇다. 열린 제안은 "확인이 필요한 것"(`section#dream-waiting`)에 보류·물어보기 줄 **뒤에** 함께 보인다(제목은 `h3`에 `suggestions_count`). 구역은 `waiting_total > 0`이면 보인다(보류·물어보기가 없고 제안만 있어도). 구역 건수(`N건`)도 `waiting_total`이다. 제안 줄마다 종류 이름표(`kind_label`, 결 `tone`)·제목·근거(`detail`)·[진행]이 하는 일(`note`)·출처·밤·만든 때·기한, 그리고 [진행](`apply_action`이 `null`이 아닐 때만, 글 `apply_label`)과 [넘기기|확인](`skip_label`) 폼. 목록 아래에 `suggestions_note`(열린 제안이 있을 때만)와 `bundle_note`(늘), 접어 둔 "제안의 종류와 [진행]이 하는 일"(`suggestion_rules`, 열린 제안이 있을 때만). 정해진 제안(최근 30일)은 따로 구역 `section#dream-suggestions-decided`("정해진 제안")의 접어 둔 목록이다(열린 제안이 없어도 늘 있고, 폼은 없다). 줄마다 상태 이름표(`status_label`, 결 `tone`)·종류 이름표(`kind_label`)·제목·결과 글(`outcome_note`, 비면 줄을 그리지 않는다)·밤·정한 때·정한 이(`by_label`, 비면 뺀다). 제목·근거·결과 글은 바깥 글이 섞일 수 있어 글로만 넣는다. `night`·`kind`·`title`·`detail`·`note`·`expires`·`status`·`decided`가 null로 와도 그린다(`null` 글을 찍지 않고 빈 조각은 뺀다).

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.suggestions[]` | 열린 제안(새 것부터). `id`, `night`, `kind`(`mute_sender`·`drop_rule`·`revoke_grant`·`stalled_goal`·`stop_routine`·`stop_watch`·`skill_merge`·`structure`·`widen_bounds`·`gate_threshold`·`zone`. 뒤의 셋은 결정 0079 B4), `kind_label`, `tone`(진행할 수 있으면 `warn`, 구조·맡은 구역 제안은 `info`), `title`, `detail`, `note`(종류마다 같은 글), `from_label`("꿈의 점검"·"꿈의 자기 평가"), `created`("MM-DD HH:MM"), `expires`("MM-DD까지"), `apply_action`(`/dreams/suggestions/{id}/apply` 또는 `null`: 구조·맡은 구역 제안), `apply_label`("진행"), `skip_action`, `skip_label`("넘기기"·"확인") |
| `extra.suggestions_count`, `.suggestions_note`, `.bundle_note` | `string`. 개수 글("열린 제안 3개"), 제안 설명 글, 아침 묶음 카드 설명 글 |
| `extra.suggestion_rules[]` | `[이름, 글]` 짝 11개(종류마다 [진행]이 하는 일. 결정 0079 B4에서 "틀 넓히기"가 진행할 수 있게 되어 목록에 들어오고 "깨우는 문턱 조정"·"맡은 구역 제안"이 더해졌다) |
| `extra.suggestions_decided[]` | 최근 30일에 정해진 제안(최근 것부터). `id`, `night`, `kind_label`, `title`, `status`(`done`·`skipped`·`expired`), `status_label`("진행함"·"넘김"·"무시(기한 지남)"·"확인함"), `tone`(해낸 것 `ok`, 나머지 `muted`), `decided`("MM-DD HH:MM", 비거나 `null`일 수 있다), `by_label`("관리 화면"·"아침 묶음 카드"·"기한"·빈 글), `outcome_note`(결과 한 줄, 비어 있을 수 있다) |
| `extra.waiting_total`, `.waiting_href` | `number`·`string`. 보류·물어보기(`waiting.length`)와 열린 제안 수의 합(구역을 보일 조건과 건수), 아침 묶음 카드의 "하나씩 보기"가 가리키는 `/dreams#dream-waiting`(화면에서는 쓰지 않는다) |

시험 데이터의 `stress` 묶음은 정해진 제안의 `id`가 1031~1035로 더 있다(겹치지 않는다). `each`의 열쇠는 `id`다.

### 19.2 기억의 보관함

| JSON 경로 | 타입·뜻 |
|---|---|
| `snapshot.archived_memories[]` | 보관함의 기억 항목(최근에 보관한 것부터). 꼴은 `snapshot.memories[]`와 같다. `snapshot.memories`에는 보관한 항목이 없다 |
| `…memories[i].archived_at` | `string \| null`. 보관한 때 |
| `…memories[i].ui.archived`, `extra.entry.ui.archived` | `boolean`. 항목 화면이 [보관함으로]와 [되살리기] 가운데 하나를 고른다 |

쓰기 주소는 `/memory/{slug}/archive`, `/memory/{slug}/unarchive`다. 시험 데이터의 `memory/archived` 화면이 보관한 항목의 항목 화면이다.

## 20. 로그인 (새 화면, 결정 0080)

예전 화면 코드에 없던 것이라 "바꾼 호출" 칸이 없다. 값은 `admin/logins.rs`의 `extra`가 싣는다(스냅숏의 `browser.sites`에서 만든다). 화면은 `src/pages/Logins.svelte`, 타입은 `ExtraLoginsLogins`, 시험은 `tests/logins.test.ts`다. 비밀번호도 표지(쿠키 이름)도 싣지 않는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.enabled` | `boolean`. 브라우저가 켜져 있나(꺼져 있으면 계정을 보일 수 없다) |
| `extra.accounts[]` | 계정(내장 사이트, 그다음 로그인한 사이트) |
| `…accounts[i].id`, `.name`, `.label`, `.origin`, `.builtin`, `.login_host` | 계정 ID(쓰기 주소에 넣는다), 보일 이름(이름표가 있으면 이름표), 이름표, 출처, 내장 사이트인가, 로그인 호스트 |
| `…accounts[i].saved`, `.saved_text` | 비밀번호가 저장돼 있나, 저장된 것의 글("저장된 로그인: 아이디", "아이디만 남음…", "저장된 로그인 없음") |
| `…accounts[i].state`, `.state_label`, `.tone` | 세션 상태(`unknown`·`ok`·`expired`·`needs_human`), 그 이름, 배지의 결 |
| `…accounts[i].state_note`, `.state_when`, `.last_login` | 상태의 까닭(없으면 빈 글), 상태가 바뀐 때와 마지막 로그인한 때("MM-DD HH:MM", 없으면 빈 글) |
| `…accounts[i].marked`, `.marked_text` | "로그인됨" 표지를 잡았나와 그 글 |
| `…accounts[i].realm_rule`, `.realm[]` | 묻지 않고 영역인 곳의 글, 사용자가 확인한 영역 호스트 |
| `…accounts[i].can_confirm`, `.can_forget` | [로그인됨으로 표시]·[잊기]를 보일 것인가 |
| `extra.limits.label`, `.realm` | 이름표의 글자 수, 확인한 영역 호스트의 개수 상한 |
| `…accounts[i].factors.order`, `.order_label` | 2단계 수단의 차례(`card`·`totp`·`mail`·`totp_mail`·`mail_totp`, `extra.factor_orders`의 값 중 하나)와 그 이름("TOTP → 메일 → 카드" 등). 카드는 언제나 마지막 |
| `…accounts[i].factors.tone` | 배지의 결(고른 자동 수단을 쓸 수 있으면 `ok`, TOTP만 골랐는데 비밀이 없으면 `warn`, 카드만이면 `muted`) |
| `…accounts[i].factors.mail_sender` | 코드 메일의 발신자(주소나 `@도메인`, 없으면 빈 글) |
| `…accounts[i].factors.totp`, `.totp_text`, `.mail_text` | TOTP 비밀이 들어 있나(값은 싣지 않는다), TOTP와 메일 수단의 상태 글 |
| `extra.factor_orders[]` | `{value, label}`. 고를 수 있는 차례 다섯 가지 |
| `extra.factor_notes[]` | 2단계 수단 구역에 보일 알림 글 두 줄(TOTP 비밀이 비밀번호와 같은 금고에 든다는 것, 메일 코드를 데몬이 읽고 모델은 보지 않는다는 것) |
| `extra.limits.mail_sender` | 메일 발신자의 글자 수 상한 |

쓰기 주소는 `/logins/{id}/label`, `/logins/{id}/realm`(`host`), `/logins/{id}/realm/remove`(`host`), `/logins/{id}/confirm`, `/logins/{id}/forget`이다.
2단계 수단(C2-나)의 쓰기 주소는 `/logins/{id}/factors`(`order`, `mail_sender`), `/logins/{id}/totp`(`secret`, 집 네트워크의 세션에서만 받는다), `/logins/{id}/totp/remove`다.

레시피 구역(결정 0080 C2). 값은 `admin/logins/recipe.rs`의 `view`가 싣는다. 레시피가 없어도 같은 꼴이다(`has`가 거짓, 이름표 "없음"). 레시피에는 비밀이 없다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `…accounts[i].recipe.has` | `boolean`. 레시피가 있나([레시피 지우기]를 보일 것인가) |
| `…recipe.badge`, `.tone` | 이름표("없음"·"쓰는 중"·"확인 필요")와 그 결 |
| `…recipe.source_label` | 출처("Lucia가 짬"·"내장", 없으면 빈 글) |
| `…recipe.summary` | 지금 레시피를 어떻게 쓰는지의 한 줄 |
| `…recipe.lines[]` | 단계의 글(`recipe::describe`, 카드와 같은 줄) |
| `…recipe.approved_when`, `.last_ok`, `.last_fail` | 승인한 때, 마지막 성공·실패한 때("MM-DD HH:MM", 없으면 빈 글) |
| `…recipe.fail_text`, `.fail_note` | 이어 실패한 횟수의 글(0이면 빈 글), 마지막 실패의 글(몇 번째 단계에서 왜) |
| `…recipe.can_retry`, `.delete_question` | [다시 써 보기]를 보일 것인가(확인 필요일 때), [레시피 지우기]가 묻는 글(내장은 다시 생긴다고 적는다) |

레시피 쓰기 주소는 `/logins/{id}/recipe/delete`, `/logins/{id}/recipe/retry`다.

### 20.1 세션 지키기(결정 0080 C3)

`admin/logins_keep.rs`의 `attach`가 위의 자료에 덧붙인다(저장소의 `site_sessions`와 설정에서 만든다). 시험은 `tests/logins_keep.test.ts`다. 쿠키의 값도 이름도 오지 않는다(개수와 때만).

| 값 | 뜻 |
|---|---|
| `…accounts[i].keep.days`, `.choices[]` | 세션 쿠키 수명(날 수, 글)과 고르는 값(`value`, `label`: "7일(기본)"). 고를 수 없는 값이 저장돼 있으면 그것도 든다 |
| `…accounts[i].keep.stashed`, `.stash_text`, `.restore_text` | 갈무리가 있나, 그 글("쿠키 12개 · MM-DD HH:MM", 없으면 "갈무리한 쿠키가 아직 없습니다"), 마지막으로 되살린 글(없으면 빈 글) |
| `…accounts[i].keep.check.done`, `.label`, `.tone`, `.when`, `.note` | 밤의 로그인 점검을 한 적이 있나, 결과의 이름("살아 있음", "다시 로그인함", "풀림", "사람 필요", "저장된 로그인 거절", "보지 못함", "건너뜀")과 빛깔, 본 때, 까닭 |
| `extra.keeping.stash`, `.night` | 쿠키 갈무리·밤의 로그인 점검이 켜져 있나 |
| `extra.keeping.night_help`, `.default_days` | 밤 점검 설명 글(시간대 포함), 수명 기본값 |

쓰기 주소는 `/logins/{id}/keep`(`days`), `/logins/{id}/stash/forget`, `/logins/keeping`(`stash`, `night` 체크 칸)이다.

### 20.2 로그인 수단과 승인 대기(결정 0080 C4-가)

`admin/logins/via.rs`의 `view`가 위의 자료에 덧붙인다(저장소의 `site_accounts.via`와 승인 대기 상태에서 만든다). 화면은 `Logins.svelte`의 "로그인 수단" 구역(`section#login-via`)과 계정 줄, 시험은 `tests/logins.test.ts`의 "로그인 수단과 승인 대기"다. 선택지·경고·남은 시간 글은 모두 데몬이 싣고 화면은 그대로 쓴다.

| 값 | 뜻 |
|---|---|
| `extra.via_warning` | `string`. 다른 계정으로 로그인할 때의 경고 글(늘 같은 글). 구역 맨 위 안내로 보인다 |
| `…accounts[i].login_via.via` | `string \| null`. 로그인 수단인 그 회사 계정의 ID. null이면 아이디·비밀번호 |
| `…login_via.via_text` | 수단의 글("카카오 계정으로 로그인", "아이디·비밀번호로 로그인") |
| `…login_via.via_choices[]` | `{value, label}`. 첫 칸은 늘 `{value: "", label: "아이디·비밀번호"}`. 자기 자신과, 다른 계정으로 로그인하는 계정은 빠진다. 다른 계정이 이 계정을 수단으로 쓰면 첫 칸 하나뿐 |
| `…login_via.via_locked_text` | 위의 경우 고를 수 없는 까닭(아니면 빈 글). 있으면 화면은 고르기 폼을 주지 않고 이 글을 보인다 |
| `…login_via.via_warning` | 이 계정에 `via`가 있으면 경고 글, 없으면 빈 글. 그 계정의 줄에 보인다 |
| `…login_via.waiting`, `.waiting_text` | 다른 기기의 승인을 기다리는 중인가, 그 글("승인 기다리는 중(남은 2분 40초)", 아니면 빈 글). 계정 줄의 배지와 상태 칸, 로그인 수단 구역에 보인다 |

쓰기 주소는 `/logins/{id}/via`(`via`: 그 회사 계정의 ID, 빈 글이면 아이디·비밀번호로 돌린다)다. 거절(자기 자신, 모르는 계정, 사슬)은 안내 "정하지 못했습니다: …"로 돌아온다. 고르기 폼은 `via_locked_text`가 비고 `via_choices`가 둘 이상일 때만 그린다.

### 20.2 로그인 수단과 승인 대기(결정 0080 C4)

`admin/logins/via.rs`의 `view`가 위의 자료에 덧붙인다(저장소의 `site_accounts.via`와 브라우저의 승인 대기 상태에서 만든다). 화면은 글을 계산하지 않고 이 값을 그대로 쓴다. 비밀은 오지 않는다.

| JSON 경로 | 타입·뜻 |
|---|---|
| `extra.via_warning` | `string`. 경고 글("그 회사 계정의 세션은 그 회사의 다른 서비스(메일 등)에도 통합니다. 브라우저가 갈 수 있는 곳은 차단 목록과 사이트 위임이 정합니다"). 늘 같은 글 |
| `…accounts[i].login_via.via` | `string \| null`. 로그인 수단인 그 회사 계정의 ID. `null`이면 아이디·비밀번호로 로그인한다 |
| `…login_via.via_text` | 지금 수단의 글("카카오 계정으로 로그인", "아이디·비밀번호로 로그인") |
| `…login_via.via_choices[]` | `{value, label}`. 고를 수 있는 수단. 첫 칸은 늘 `{value: "", label: "아이디·비밀번호"}`, 그 뒤는 등록된 다른 계정("<이름> 계정으로"). 자기 자신과, 다른 계정으로 로그인하는 계정은 빠진다 |
| `…login_via.via_locked_text` | 다른 계정이 이 계정을 수단으로 쓰면 첫 칸 하나뿐이다. 그 까닭의 글("쇼핑이(가) 이 계정으로 로그인해서, 이 계정은 다른 계정으로 로그인할 수 없습니다."). 아니면 빈 글 |
| `…login_via.via_warning` | 이 계정에 `via`가 있으면 경고 글, 없으면 빈 글 |
| `…login_via.waiting` | `boolean`. 다른 기기의 승인을 기다리는 중인가 |
| `…login_via.waiting_text` | 기다리는 중의 글("승인 기다리는 중(남은 2분 40초)"). 기다리지 않으면 빈 글 |

쓰기 주소는 `/logins/{id}/via`(`csrf`, `via`)다. `via`는 그 회사 계정의 ID이고, 빈 글이면 아이디·비밀번호로 돌린다. 결과는 플래시 글이고 `/logins`로 돌아간다. 자기 자신, 모르는 계정, 사슬은 "정하지 못했습니다: …"(나쁨)로 거절한다.

활동 종류는 `login_approval`("로그인: 다른 기기 승인")과 `login_via`("로그인 수단")다(아이콘 `shield`). 시험 데이터(`healthy`)에는 계정 둘이 더 있다: `accounts.kakao.com`(수단으로 쓰임)과 `shop.example.net`(`via`가 카카오, 레시피에 `optional` 단계). 두 번째 계정(`www.example.com`)은 승인을 기다리는 중이다(남은 160초).

## 21. 에이전트 (새 화면, 결정 0077 단계 2)

데몬 코드: `crates/luciad/src/admin/agents.rs`(화면 자료·처리기), `crates/luciad/src/agents/`(등록부 쓰기 `registry.rs`, 자기 샌드박스 `sandbox.rs`, 점검·인사 `check.rs`). 화면은 이름·설명을 계산하지 않고 아래 값을 그대로 쓴다. 비밀은 오지 않는다.

### 21.0 공통

- Page 키: `agents`(`Page::Agents`), 주소 `/agents`, 제목 "에이전트", 메뉴 묶음 "Lucia"(nav.ts는 화면 쪽이 더한다). `consts.pages`에 자동으로 실린다.
- 네 화면 모두 같은 Page(`agents`)이고 `data.extra.view`로 가른다: `list` · `new` · `detail` · `revision` (+ 없는 것: `missing` = `{view, id, back:"/agents"}`, `revision_missing`, HTTP 404).
- 쓰기는 모두 POST 폼(`application/x-www-form-urlencoded`, 그림만 multipart)이고 `csrf` 칸이 있어야 한다. 답은 다른 처리기와 같다: 리다이렉트 + 안내(화면이 JSON으로 물으면 `{"redirect", "flash"}`).
- 시각은 RFC 3339 글(화면이 `Time`으로 적는다). 돈은 USD 숫자(화면이 `usd()`로 적는다).
- `tone`은 `"ok" | "muted" | "info" | "warn" | "bad"`.
- 그림 주소 `avatar_url`: `/agents/<id>/avatar/<그림 id>`(로그인한 사람만, 내용 해시라 영구 캐시). 그림이 없으면 `null`(화면이 기본 모습을 그린다).
- 홈 "확인할 것"(`data.notices`)에 확인 필요인 에이전트가 한 줄씩 더해진다: `{tone:"warn", text:"에이전트 ‘이름’ 확인 필요: 까닭", page:"/agents"}`. 스냅숏에는 `snapshot.agents_attention[] = {id, name, reason}`.

### 21.1 목록 `GET /agents` → `extra.view = "list"`

```
extra = {
  view: "list",
  lucia: {                       // 맨 앞 카드. 고치기 없음, 길만.
    name, avatar_url: string|null, rank_label: "주",
    one_line: "사용자와 말하는 주 에이전트입니다. 캐릭터와 이름·그림은 아래 화면에서 고칩니다.",
    model_label,                 // 지금 주 모델 이름
    links: [{label:"캐릭터", href:"/character"}, {label:"이름·그림(초기 설정)", href:"/start"}]
  },
  agents: [Card],                // 만든 순서
  count, max,                    // 지금 수, 상한(12)
  can_create: bool, create_block: string|null,   // 상한이면 까닭
  create_href: "/agents/new"
}
Card = {
  id, href: "/agents/<id>", name, avatar_url: string|null,
  rank: "superior"|"subordinate", rank_label: "상위"|"하위",
  one_line: string,              // 비었으면 빈 글
  harness, harness_label: "Claude Code", model_label: "기본"|"Sonnet"…, effort_label: string|null,
  isolation, isolation_label,
  status: "on"|"off"|"attention", status_label: "켜짐"|"꺼짐"|"확인 필요", status_tone: "ok"|"muted"|"warn",
  status_reason: string|null,
  spend_today_usd: number,       // 오늘(데몬 시간대 자정부터) 쓴 비용
  sandbox: string|null           // 자기 샌드박스면 그 이름
}
```

### 21.2 만들기 `GET /agents/new` → `extra.view = "new"`

```
extra = {
  view: "new",
  action: "/agents/new",
  can_create, create_block: string|null,
  form: {                        // 처음 값
    id:"", name:"", rank:"subordinate",
    one_line:"", specialty:"", strengths:"", weaknesses:"", brief_hints:"",
    harness:"claude-code", model:"", effort:"",
    isolation:"shared", memory_mib:2048,
    tools: [],                   // 켠 도구 value 목록
    max_grade:"read", data_boundary:"allow",
    room_budget_usd:3, run_timeout_secs:1800, daily_budget_usd:null,
    character: "<중립 캐릭터 글>"
  },
  options: Options,
  character_max_bytes: 16384, safety_heading: "## 캐릭터보다 우선하는 것",
  creating_note: string          // "저장하면 … 샌드박스를 만들고 점검합니다(1~2분 걸릴 수 있습니다)" 같은 안내
}
Options = {
  ranks:      [{value:"subordinate", label:"하위", about}, {value:"superior", label:"상위", about}],
  harnesses:  [{
     value:"claude-code", label:"Claude Code", provider:"anthropic", provider_label:"Anthropic",
     same_provider: true,        // Lucia와 같은 제공자
     models:  [{value:"", label:"기본", about}, {value:"fable", label:"Fable", about}, …],   // crate::models::CHOICES + 기본
     efforts: [{value:"", label:"기본"}, {value:"low", label:"low"}, …],
     data_boundaries: [{value:"allow", label:"허용", about}, {value:"block", label:"막기", about}],  // 같은 제공자면 ask 없음
     tools_note: "켠 도구가 읽은 자료는 Anthropic의 모델로 갑니다.",
     own_isolation: true,        // 자기 샌드박스를 고를 수 있나(결정 0077 단계 4: Antigravity CLI는 false)
     isolation_note: "",         // own_isolation이 false인 까닭(사용자가 읽는 글). Claude Code는 빈 글
     builtin_note: "",           // 하네스의 내장 도구 안내(Antigravity: 쉘·파일·웹 읽기는 늘 막고, 웹 검색·그림 만들기는 끌 수 없다). Claude Code는 빈 글
     cost_note: ""               // 비용 안내(Antigravity: 구독이라 청구는 없고 예산은 토큰 수로 어림한 금액). Claude Code는 빈 글
  }, {
     value:"antigravity", label:"Antigravity CLI", provider:"google", provider_label:"Google", same_provider: false,
     models:  [{value:"", label:"기본", about:"Antigravity CLI가 정한 기본 모델을 씁니다. 어느 모델인지 실행 기록에 나오지 않아 비용은 중간 단가로 어림합니다."},
               {value:"gemini-4-neon-high", label:"Gemini 4 Neon (High)", about:""}, …],   // lucia_runner::harness::antigravity::MODELS(노력 수준이 slug에 든다)
     efforts: [{value:"", label:"기본"}],                       // 노력은 고를 수 없다
     data_boundaries: [ask, allow, block],                      // 다른 제공자라 묻기가 있다(기본 묻기)
     tools_note, own_isolation: false, isolation_note, builtin_note, cost_note
  }],
  isolations: [{value:"shared", label:"나눠 쓰는 샌드박스", about}, {value:"own", label:"자기 샌드박스", about}],
  tools:      [{value, label, about}],   // AGENT_TOOLS: memory, google, browser, skills, code, web_search
  tools_always: "보고와 작업 진행은 늘 열려 있습니다.",
  grades:     [{value:"read", label:"읽기", about}, {value:"local_write", label:"로컬 쓰기", about}],
  memory_mib: {default:2048, min:1024, max:4096},
  limits: {
    room_budget_usd:  {default:3, min:0.1, max:20},
    run_timeout_secs: {default:1800, min:60, max:3600},
    daily_budget_usd: {default:null, min:0.1, max:50}      // 비우면 끔
  },
  id_rule:   "영어 소문자·숫자·붙임표 2~24자. 만든 뒤 바꿀 수 없습니다.",
  name_rule: "1~24자. 다른 에이전트·Lucia와 겹치지 않게."
}
```

화면이 하는 일(Antigravity CLI, 결정 0077 단계 4): 하네스를 고르면(`SelectField onpick`) 모델·노력 목록과 권한 안내가 그 하네스의 것으로 바뀌고, `own_isolation`이 false면 격리의 "자기 샌드박스" 선택지를 막고 `isolation_note`를 보인다. `builtin_note`·`cost_note`가 비지 않으면 하네스 구역(세부도)과 권한 칸에 보인다. 데몬도 같은 것을 거절한다(만들기, 자기 샌드박스가 있는 에이전트의 하네스 바꾸기).

폼 `POST /agents/new` 칸: `csrf, id, name, rank, one_line, specialty, strengths, weaknesses, brief_hints, harness, model, effort, isolation, memory_mib, tool_<value>=on(켠 도구마다), max_grade, data_boundary, room_budget_usd, run_timeout_secs, daily_budget_usd(비우면 끔), character(비우면 중립 틀)`.
- 성공 → `/agents/<id>`로(안내: 만들었음 + 점검 결과). 검증 실패·상한 → `/agents/new`로(안내 Bad, 입력은 남지 않는다).
- 만들기는 동기다: 자기 샌드박스면 샌드박스를 만들고 점검까지 마친 뒤 답한다(오래 걸릴 수 있어 단추를 누른 뒤 "만드는 중" 표시를 권한다).

### 21.3 세부 `GET /agents/<id>` → `extra.view = "detail"`

`lucia`면 `/agents`로 리다이렉트. 없거나 지운 id면 `view:"missing"`(404).

```
extra = {
  view: "detail",
  agent: {
    id, name, avatar_url: string|null,
    avatar: {width, height, size, set_at}|null,
    rank, rank_label,
    intro: {one_line, specialty, strengths, weaknesses, brief_hints},
    harness, harness_label, provider_label,
    model: string ("" = 기본), model_label,          // model_label: Claude Code key는 모델 이름, Antigravity slug는 표시 이름("Gemini 4 Hydrogen (High)")
    effort: string ("" = 기본), effort_label,
    // 하네스의 안내(isolation_note·builtin_note·cost_note)는 options.harnesses에서 지금 하네스의 것을 읽는다.
    isolation, isolation_label, memory_mib: number|null, sandbox: string|null,   // 격리·메모리는 만든 뒤 바꾸지 않는다(보기만)
    tools: [{value, label, about, on: bool}],
    max_grade, max_grade_label, data_boundary, data_boundary_label,
    room_budget_usd: number|null, run_timeout_secs: number|null, daily_budget_usd: number|null,
    status, status_label, status_tone, status_reason: string|null,
    harness_version: string|null,
    created_at, updated_at,
    spend_today_usd
  },
  options: Options,              // 2장과 같다
  record: {                      // 실적(tasks.agent, 원장). 맡긴 일이 없으면 모두 0/null, empty=true
    empty: bool, assigned, open, closed, done,
    done_ratio: number|null (0~1), done_ratio_label: "—"|"75%",
    avg_secs: number|null, avg_cost_usd: number|null,
    last_failure: {at, title, reason}|null
  },
  character: {
    content: string|null, error: string|null,       // 파일을 읽지 못하면 error
    fingerprint: string|null, content_bytes: number|null, max_bytes: 16384,
    safety_missing: bool,                            // "## 캐릭터보다 우선하는 것"이 없으면 true(경고)
    history: [{id, at, note, ui:{bytes}, href:"/agents/<id>/character/<rev>"}]
  },
  check: {                       // 마지막 점검(모델 없음). 한 번도 안 했으면 at·ok가 null, lines 빈 목록
    at: string|null, ok: bool|null,
    lines: [{ok: bool, name, detail}],
    live: {at, ok, text, cost_usd}|null    // 마지막 "인사 한 번"의 보고나 실패 까닭(없으면 null)
  },
  actions: {
    can_enable: bool, can_disable: bool,
    can_delete: bool, delete_block: string|null,     // 끝나지 않은 맡은 작업이 있으면 까닭
    delete_confirm: "<id>",                          // 지우기 폼의 confirm 칸에 넣어야 할 글
    delete_note: string,                             // 샌드박스·작업 공간을 어떻게 하는지
    can_check: true,
    can_greet: bool, greet_block: string|null,       // 꺼짐·확인 필요여도 인사는 된다(점검용). 실행기가 없으면 false
    greet_note: "모델을 한 번 부릅니다. 구독 사용량이 듭니다."
  },
  rooms: {recent: [Line], open_count, all_href},   // 이 에이전트의 최근 대화방(22.4)
  avatar_rules: "움직이지 않는 PNG·JPEG, 정사각형, 한 변 128~2048px, 3 MiB까지",
  urls: {
    profile, intro, harness, permissions, limits,   // POST /agents/<id>/<구역>
    character, avatar, avatar_remove, enable, disable, delete, check, greet
  }
}
```

### 21.4 캐릭터 개정 `GET /agents/<id>/character/<rev>` → `extra.view = "revision"`

```
extra = { view:"revision", agent:{id, name, href:"/agents/<id>"},
          revision:{id, at, note, content}, is_current: bool,
          restore_url: "/agents/<id>/character/<rev>/restore" }
```
없는 개정(또는 다른 에이전트의 개정): `{view:"revision_missing", agent:{id, name, href}}`(404).

### 21.5 처리기(POST, 모두 csrf·로그인)

활동 기록 종류(아이콘 `users`): `agent_create` "에이전트 만듦", `agent_edit` "에이전트 고침", `agent_enable` "에이전트 켜기", `agent_disable` "에이전트 끔", `agent_delete` "에이전트 지움", `agent_check` "에이전트 점검", `agent_greet` "에이전트 인사". 캐릭터를 고치면 Lucia와 같은 `character_edit`("에이전트 <id>의 캐릭터를 고쳤다…").

시험 데이터: 목록(`/agents`)은 묶음마다 다르다(`fresh` 비어 있음, `healthy` 켜짐·자기 샌드박스·그림 있는 `coder`와 꺼짐·나눠 씀·실적 없는 `advisor`, `troubled`·`full`·`alt`·`open`·`stress`는 확인 필요 `searcher`와 Antigravity CLI `scout`(나눠 씀, 모델 gemini-4-hydrogen-high, 점검의 "로그인" 줄이 실패하고 사용자가 할 명령이 그 줄에 있다)가 더해진다). 하위 화면: `agents?full`(상한까지 찬 목록), `agents/new`, `agents/new-full`, `agents/<id>`(에이전트마다: `advisor`는 캐릭터 읽기 오류·실행기 없음, `searcher`는 맡은 일이 남아 지우기 막힘), `agents/rev-current`, `agents/rev-old`, `agents/rev-missing`, `agents/missing`. 그림 주소는 시험 데이터 서버가 PNG로 답한다.

| 주소 | 칸 | 성공 뒤 |
|---|---|---|
| `/agents/new` | 2장 | `/agents/<id>` |
| `/agents/<id>/profile` | `name, rank` | `/agents/<id>` |
| `/agents/<id>/intro` | `one_line, specialty, strengths, weaknesses, brief_hints` | 〃 |
| `/agents/<id>/harness` | `harness, model, effort` | 〃 |
| `/agents/<id>/permissions` | `tool_<value>=on`(켠 것만), `max_grade, data_boundary` | 〃 |
| `/agents/<id>/limits` | `room_budget_usd, run_timeout_secs, daily_budget_usd`(비우면 끔) | 〃 |
| `/agents/<id>/character` | `content, base`(화면을 연 때의 fingerprint), `note` | 〃 |
| `/agents/<id>/character/<rev>/restore` | — | 〃 |
| `/agents/<id>/avatar` | multipart: `csrf, file` | 〃 |
| `/agents/<id>/avatar/remove` | — | 〃 |
| `/agents/<id>/enable` | — (점검을 돌려 통과하면 켠다) | 〃 |
| `/agents/<id>/disable` | — | 〃 |
| `/agents/<id>/delete` | `confirm`=id | `/agents` |
| `/agents/<id>/check` | — (모델 없음) | `/agents/<id>` |
| `/agents/<id>/greet` | — (모델 사용) | `/agents/<id>` |

- `lucia`에 대한 쓰기는 모두 거절(안내 Bad: "Lucia는 ‘캐릭터’·‘초기 설정’ 화면에서 고칩니다"), `/agents`로.
- 실패는 `/agents/<id>`로 안내 Bad.

## 22. 대화 (새 화면, 결정 0077 단계 3)

데몬 코드: `crates/luciad/src/admin/rooms.rs`(화면 자료·처리기), 저장소 `lucia-store/src/agent_rooms.rs`(`agent_rooms_page`·`agent_rooms_count`), 멈추기는 `Engine::stop_agent_room`(엔진은 `AdminState::set_room_stops`로 붙는다). Lucia와 다른 에이전트가 일을 두고 주고받은 방과 말을 들여다보고 열린 방을 멈춘다. 사용자가 끼어드는 한마디·참여는 아직 없다(단계 5). 화면은 이름·설명·결을 계산하지 않고 아래 값을 그대로 쓴다.

### 22.0 공통

- Page 키: `rooms`(`Page::Rooms`), 주소 `/rooms`, 제목 "대화", 메뉴에서 "에이전트" 바로 뒤(nav.ts는 화면 쪽이 더한다).
- 세 화면 모두 같은 Page이고 `data.extra.view`로 가른다: `list` · `detail` · `missing`(`{view, id, back:"/rooms"}`, HTTP 404).
- 시각은 RFC 3339 글, 돈은 USD 숫자. `tone`은 `"ok" | "muted" | "info" | "warn" | "bad"`.
- 거르기·쪽·앞의 말은 모두 GET 링크이고 주소는 데몬이 만든다(화면이 주소를 짜지 않는다). 거르기 주소의 순서는 `agent` → `state` → `page`로 늘 같다.

```
Who = {                          // 방의 에이전트, 말한 이
  kind: "lucia"|"agent"|"user"|"daemon",
  id, name,                      // 에이전트가 지워졌으면 id를 이름으로
  avatar_url: string|null,       // 그림이 없으면 null(화면이 icon을 그린다)
  rank_label: string|null,       // Lucia "주", 에이전트 "상위"|"하위", 사용자·데몬 null
  href: string|null,             // 에이전트면 "/agents/<id>"(지운 에이전트면 null), 그 밖 null
  icon: "chat"|"users"|"home"|"server"
}
Line = {                         // 방 한 줄(목록·세부·에이전트 세부가 같이 쓴다)
  id, href: "/rooms/<id>", agent: Who,
  kind: "assign"|"ask", kind_label: "맡김"|"물음",
  title,
  root: "human_chat"|"human_task"|"self", root_label: "사람이 대화 중"|"사람이 맡긴 작업"|"스스로",
  status: "queued"|"running"|"waiting_lucia"|"done"|"failed"|"cancelled"|"expired",
  status_label: "차례 기다림"|"도는 중"|"Lucia를 기다림"|"끝"|"실패"|"그만둠"|"만료",
  status_tone,                   // running info, waiting_lucia warn, done ok, failed bad, 그 밖 muted
  status_note: string|null,      // 닫힌 까닭(실패·멈춤·만료)
  open: bool,                    // queued·running·waiting_lucia
  cost_usd, budget_usd, turns, turns_max,   // turns_max = 12(방 하나의 에이전트 차례 상한)
  tainted: bool,                 // 외부 글에 닿은 실행이 이 방에서 말한 적이 있다
  created_at, updated_at, closed_at: string|null,
  last: {at, sender_name, kind_label, text}|null,   // 마지막 말(한 줄로 줄인 글), 말이 없으면 null
  task: {id, title, status_label, href:"/work#tasks"}|null   // 이어진 작업(맡김 방)
}
```

### 22.1 목록 `GET /rooms[?agent=<id>][&state=open|closed][&page=N]` → `extra.view = "list"`

열린 방이 먼저, 그다음 최근에 바뀐 순. 한 쪽에 20개. 이상한 `page`는 1로, 없는 `state`는 모두로 읽는다.

```
extra = {
  view: "list",
  rooms: [Line],
  filter: {
    agent: string|null, agent_name: string|null, state: "all"|"open"|"closed",
    states: [{key:"all"|"open"|"closed", label:"모두"|"열린 방"|"끝난 방", href, current}],   // 에이전트 거르기를 지킨다
    agents: [{key:"all"|<id>, label:"모든 에이전트"|<이름>, href, current}],             // 상태 거르기를 지킨다. 지운 에이전트는 없다
    any: bool,                   // 거르기가 하나라도 걸렸다
    clear_href: "/rooms"
  },
  pager: {page, pages, total, range_label: "45개 중 21~40", prev_href: string|null, next_href: string|null},
  limits: {open_max: 10, turns_max: 12, daily_wakes_max: 40, stale_days: 7}   // 설명 글에 쓴다
}
```

### 22.2 세부 `GET /rooms/<id>[?before=<말 id>]` → `extra.view = "detail"`

말은 오래된 것부터 한 번에 50개. `before`가 없으면 가장 최근 50개, 있으면 그 말보다 앞의 50개.

```
extra = {
  view: "detail",
  room: Line,
  messages: [{
    id, at, sender: Who,
    recipient_name: string|null, // 받는 이를 적은 말만
    kind: "instruction"|"request"|"message"|"question"|"progress"|"report"|"advice"|"user"|"notice",
    kind_label: "지시"|"요청"|"말"|"질문"|"진행"|"보고"|"조언"|"사용자의 말"|"알림",
    kind_tone,                   // 보고 ok, 질문 warn, 지시·요청·조언·사용자의 말 info, 그 밖 muted
    body,                        // 글 그대로(화면이 글로만 넣는다)
    fold: bool,                  // 진행이면 true(화면이 접어 둔다)
    one_line,                    // 접었을 때 보이는 한 줄
    files: [{id, name, href:"/files/<id>/download"}],   // 파일 목록에 없는 id는 id를 이름으로
    external: bool,              // 외부 글에 닿은 실행이 쓴 말
    external_note: string|null   // external이면 그 뜻("외부 글에 닿은 실행이 쓴 말입니다. …")
  }],
  earlier_href: string|null,     // 앞의 말이 더 있으면 "/rooms/<id>?before=<보이는 첫 말 id>"
  latest_href: string|null,      // 앞의 말을 보는 중이면 "/rooms/<id>"
  refresh_secs: number|null,     // 열린 방의 최근 말을 볼 때 10(화면이 조용히 다시 묻는다), 그 밖 null
  actions: {
    can_stop: bool,              // 열린 방이고 엔진이 붙어 있을 때
    stop_block: string|null,     // 열린 방인데 멈출 수 없으면 까닭("이 데몬에는 방을 멈출 엔진이 붙어 있지 않습니다."), 닫힌 방은 null
    stop_url: "/rooms/<id>/stop",
    stop_question: string        // 묻는 창의 글
  },
  back: "/rooms",
  agent_rooms_href: "/rooms?agent=<에이전트 id>"
}
```

### 22.3 처리기 `POST /rooms/<id>/stop`(csrf·로그인)

칸은 `csrf`뿐. 열린 방이면 `Engine::stop_agent_room`(도는 차례를 끝내고 이어진 작업을 그만둔다, 방 상태 `cancelled`, 까닭 "관리 화면에서 사용자가 멈췄다").

| 경우 | 안내 | 가는 곳 |
|---|---|---|
| 멈춤 | Ok "방을 멈췄습니다. 도는 차례를 끝내고 이어진 작업도 그만두었습니다." | `/rooms/<id>` |
| 그 사이 닫힘 | Warn "그 사이 방이 끝나 바꾸지 않았습니다." | 〃 |
| 이미 끝난 방 | Warn "이미 끝난 방이라 바꾸지 않았습니다(<상태>)." | 〃 |
| 엔진 없음(시험·도구 명령) | Bad "이 데몬에는 방을 멈출 엔진이 붙어 있지 않습니다." | 〃 |
| 없는 방 | Bad | `/rooms` |

### 22.4 다른 화면에서 잇기

- 에이전트 세부(21.3)에 `extra.rooms = {recent: [Line](최근 5개, 열린 방 먼저), open_count, all_href: "/rooms?agent=<id>"}`.
- 할 일 화면의 작업 줄: `snapshot.tasks_open[i].ui`·`tasks_closed[i].ui`에 `agent_name: string|null`(다른 에이전트가 맡은 작업이면 그 이름), `room_href: string|null`(그 작업의 맡김 방 `/rooms/<방 id>`). Lucia가 직접 하는 작업은 둘 다 null.

시험 데이터(묶음 `full`·`alt`·`stress` 등, `fresh`는 방이 없다): 도는 맡김 방 `r1a2b3c4d`(진행 접기, 외부 글 표지, 이어진 작업, 앞의 말 있음), Lucia를 기다리는 물음 방 `r2b3c4d5e`(질문), 상위 에이전트의 조언 방 `r3c4d5e6f`(태그·& ·긴 주소가 든 본문), 실패한 방 `r4d5e6f7a`(외부 글에 닿음, 예산 한도 알림), 끝난 맡김 방 `r5e6f7a8b`(파일 붙은 보고). 하위 화면: `rooms?open`, `rooms?agent`, `rooms?page`(2쪽, 모두 45개), `rooms/<id>`, `rooms/earlier`, `rooms/stop-blocked`(엔진 없음), `rooms/missing`(404).
