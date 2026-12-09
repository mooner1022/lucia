# PoC 결과

1단계(PoC — 실행 계층 검증) 실험 기록. 실험 정의와 통과 기준은 [docs/PLAN.md §5](../docs/PLAN.md#5-1단계--poc-실행-계층-검증)를 따른다.

각 실험마다 날짜, 환경(sbx 버전, VM 안 Claude Code 버전), 실행한 명령, 출력 요약, 결론, 후속 조치를 적는다. 인증 정보나 토큰이 들어간 출력은 남기지 않는다.

| # | 실험 | 상태 |
|---|---|---|
| P1 | sbx 호스트 측 Claude 로그인 | **통과**(데몬 전용 사용자·Docker 로그인 만료는 MVP 배포로 넘김) |
| P2 | `sbx run claude -- -p`와 stream-json, 권한 모드 상호작용 | **통과**(permission-prompt-tool 부분은 P6으로) |
| P3 | 샌드박스 백그라운드 유지와 재부팅 복구 | **부분 확인, 재부팅 시험 건너뜀**(호스트에 다른 서비스가 있어 재부팅 불가, 아래 참고) |
| P4 | VM → 호스트 MCP 접근과 네트워크 정책 | **통과** |
| P5 | 세션 재개 | **통과**(샌드박스 안, 대조군 포함) |
| P6 | 권한 승인 도구 왕복 | **통과** |
| P7 | VM 안 Claude Code 버전과 플래그 확인 | **통과**(API 키 백엔드 전환은 키가 없어 미시험) |
| P8 | 브라우저 샌드박스: 출구 IP, TLS, CDP·noVNC 노출(4단계 첫 실험) | **통과**(조건: 세션을 붙잡아 둬야 샌드박스가 멈추지 않는다) |
| PA1 | 애드온 격리: 데몬과 같은 사용자의 자식 프로세스를 Landlock·seccomp로 묶기(제안 addons.md 단계 0) | **통과**(x32 ABI가 켜진 커널에서는 런처가 실행하지 않는다) |
| PR2 | 꿈 한 밤의 비용과 시간(구조 재개발 B2) | **측정함**(opus: 되새김 0.45달러·23초, 통합 0.40~0.64달러·40~83초, 한 밤 1.08달러·2분. 밤 예산 1.5달러 안) |
| PR3 | 기억 통합의 질(구조 재개발 B2) | **통과, 넷을 고침**(중복은 합치고, 어긋난 것은 새 것을 지금으로·옛 것을 이력으로, ‘나’ 갈래는 사용자 확인, 큰 항목은 나눔, 멀쩡한 항목은 그대로. 고친 것: 임베딩 묶음, 이스케이프 불어남, 같은 후보의 되풀이, 보관 안내) |
| PR5 | 갈무리한 쿠키를 되살렸을 때 세션이 사는가(구조 재개발 C3) | **시험 페이지로 통과**(브라우저를 죽인 뒤 다시 뜰 때 쿠키 4개를 되살려 로그인이 이어짐, 속성 그대로. 실제 위임 사이트는 재지 않음: 사용자의 계정이 필요) |
| PR6 | 넘겨받기의 끌기·오른쪽·길게 누르기, 화면 밀어 주기, 가상 인증기(구조 재개발 C4) | **시험 페이지로 통과·측정함**(끌기·오른쪽·길게 누르기 모두 페이지가 알아봄. 화면 밀어 주기는 프레임이 오고 누른 뒤 20~180ms, 가만히 있으면 0장. 가상 인증기는 localhost에서만 패스키 만들기·쓰기가 됨, 127.0.0.1은 "invalid domain") |
| PR8 | 숙고 한 턴의 비용과 시간(구조 재개발 A2-라, 계획서 autonomy-remodel.md 단계 0) | **측정함, 값을 다시 정함**(opus 한 턴: 캐시가 식으면 0.37달러, 한 시간 안에 이어지면 0.14~0.17달러, 4~21초. 먼저 말 걸기가 끝까지 돎) |
| PM1 | Antigravity CLI(agy)의 샌드박스와 인증(멀티 에이전트 단계 0) | **조건부 통과**(sbx `shell` 킷 VM에서 돈다. 구독 로그인을 호스트가 대신할 길이 없어 **로그인 토큰이 VM 안 파일에 남는다**. 사용자가 이를 알고 Google 계정 로그인을 골랐다(2026-12-04). 그 VM은 agy 전용이고, 출구는 Google 주소 넷, 경로 둘, 데몬 MCP 포트뿐이다) |
| PM2 | agy가 데몬 MCP에 실행별 토큰으로 붙기 | **통과**(작업 디렉터리의 `.agents/mcp_config.json` `headers`. 실행 디렉터리를 지우면 VM에 토큰이 남지 않는다. 실제 데몬 MCP와의 왕복은 개발 데몬 시험에서 본다) |
| PM3 | 캐릭터 넣기와 대화 잇기 | **통과**(`.agents/AGENTS.md`. `--conversation`은 첫 실행 디렉터리를 지운 뒤 다른 디렉터리에서도 잇는다) |
| PM4 | 사용량·끝 이벤트, 내장 도구 끄기, 멈추기 | **통과, 둘은 못 끔**(쉘·파일·웹 읽기는 막힌다. 내장 웹 검색·그림 만들기는 끌 수 없다. 호스트에서 끊으면 VM 안 agy도 끝난다) |
| PM5 | 샌드박스 여럿의 자원 | **측정함**(agy VM: 쉴 때 150 MB, 실행 중 최대 280 MB / 2 GiB. 멈춘 VM을 `exec`가 1.3초쯤에 깨운다) |

## PM1~PM5 — Antigravity CLI(agy) 하네스 (2026-12-04, 멀티 에이전트 단계 0)

- 환경: sbx v0.51.0, agy 1.5.23, 개발 샌드박스 `lucia-agy-dev`(`shell` 킷, 2 GiB, 작업 공간·마운트 없음, `deploy/create-agy-sandbox.sh`로 만듦), 모델 `gemini-4-hydrogen-low`. MCP는 호스트에 띄운 가짜 서버(`127.0.0.1:47820`, 고정 토큰)로 봤다.
- 원본 기록은 가린 뒤 `crates/lucia-runner/tests/fixtures/vm-agy-1.5.23-*.jsonl`(어댑터 계약 시험)에 넣었다.
- 계정 이메일·토큰은 기록에 넣지 않았다.

### 결론

- agy는 sbx VM 안에서 헤드리스로 돈다. 데몬 MCP에는 실행마다 다른 토큰으로 붙는다. 캐릭터는 지침 파일로 넣고, 대화는 실행 디렉터리가 달라도 이어진다. 쉘·파일 도구는 설정으로 막는다.
- 계획서 PM1의 통과 기준 하나("VM 안에 실제 자격 증명이 없다")는 구독 로그인으로는 지킬 수 없다. 키 방식(sbx 서비스 시크릿)은 Google 구독이 아니라 유료 API 키다. 사용자는 토큰이 VM에 남는다는 것을 알고 Google 계정 로그인을 골랐다(결정 0077 단계 4). 그래서 토큰을 이렇게 받친다.
  - agy 전용 VM에만 둔다. 상주·브라우저·스크립트 VM에는 들어가지 않는다.
  - 출구를 Google 주소와 데몬 MCP 포트로 좁힌다.
  - 에이전트 실행에서 쉘과 파일 읽기를 막아, 모델이 토큰 파일을 읽지 못하게 한다.
  - 다른 에이전트는 이 VM을 나눠 쓰기만 한다. 자기 샌드박스는 열지 않는다(VM마다 로그인이 따로 필요하다).

### 설치와 네트워크(PM1)

- **설치**: sbx의 `gemini` 킷은 예전 Gemini CLI라 쓰지 않는다. VM은 기본이 모두 거절이라 공식 `install.sh`도 받지 못한다(403). 그래서 호스트가 받는다. 공식 설치 스크립트와 같은 매니페스트(`antigravity-cli-auto-updater-….run.app/manifests/linux_amd64.json`)에서 판·주소·sha512를 읽고, 체크섬을 맞춘 바이너리를 `sbx cp`로 `/home/agent/.local/bin/agy`에 넣는다. 바이너리는 Go 단일 파일이고 `agy --version`은 `1.5.23`을 낸다. VM 안 자동 업데이트는 `AGY_CLI_DISABLE_AUTO_UPDATE=true`로 끈다(`sbx create -e`, 실행마다 `-e`).
- **열어야 하는 곳**(하나씩 막아 보며 찾았다):

  | 주소 | 쓰임 | 막으면 |
  |---|---|---|
  | `oauth2.googleapis.com:443` | 로그인 코드 교환과 토큰 갱신 | 로그인·인증 실패 |
  | `daily-cloudcode-pa.googleapis.com:443` | 모델 요청 | `agy models`가 "Approval required for daily-cloudcode-pa.googleapis.com" |
  | `cloudcode-pa.googleapis.com:443` | 시작할 때 부른다(용도는 문서에 없다) | "Approval required for cloudcode-pa.googleapis.com" |
  | `aicode.googleapis.com:443` | 시작할 때 부른다(용도는 문서에 없다) | "Approval required for aicode.googleapis.com" |
  | `www.googleapis.com:443`의 `GET /oauth2/v2/userinfo`, `GET /oauth2/v3/tokeninfo`만(HTTP 규칙) | 헤드리스 실행이 계정 정보를 확인 | `-p`가 "failed to fetch user info" |

  - 호스트 전체를 열지 않은 것은 로그인 토큰에 다른 범위(Drive 등)가 있을 수 있어서다.
  - 막혀도 되는 곳: `play.googleapis.com`(원격 측정), `lh3.googleusercontent.com`(프로필 그림).
  - 막힌 곳은 결과 줄에 "Eligibility check failed: … Approval required for <호스트>"로 나온다.
- 확인 명령: `sbx policy check network <대상> --sandbox <이름>`. HTTP 규칙만 있는 호스트는 "HTTP authorization required"로 나온다. 같은 규칙을 다시 걸면 sbx가 "Already covered"로 넘어간다(겹치지 않는다).

### 로그인(PM1)

- VM에 D-Bus가 없어 agy는 토큰을 파일 `/home/agent/.gemini/antigravity-cli/antigravity-oauth-token`(0600, 갱신 토큰과 계정 이메일)에 둔다.
- 로그인 명령: `sbx exec -it -e SSH_CLIENT='127.0.0.1 0 0' -e AGY_CLI_DISABLE_AUTO_UPDATE=true <샌드박스> /home/agent/.local/bin/agy`. 'Google OAuth'를 고르고, 찍힌 주소를 브라우저로 열어 받은 코드를 붙여 넣은 뒤 `/quit`. `SSH_CLIENT`가 있으면 agy가 로컬 콜백 대신 주소와 코드를 붙여 넣는 흐름을 쓴다.
- **로그인 전**:
  - 실행은 결과 줄 `status: ERROR`, `error: "authentication failed or timed out"`을 내고 **종료 코드 0**으로 끝난다. stderr에는 "Error: authentication required. Run 'agy' to log in, then retry."가 찍힌다.
  - `agy models`는 "Please sign in to view available models"를 낸다.
- `~/.gemini/antigravity-cli/settings.json`의 `trustedWorkspaces`는 `/home/agent/workspace` 하나뿐이다. 그 밖의 실행 디렉터리에서도 지침·MCP 설정을 읽는다(실행마다 목록이 늘지 않는다).

### 헤드리스 실행

- 쓰는 꼴: `agy --input-format stream-json --output-format stream-json [--model <slug>] [--conversation <id>] --settings '<JSON>' -p=`. 표준 입력에 `{"event":"user","message":{"content":"…"}}` 한 줄을 넣고 닫으면 한 턴을 돌고 끝난다. 요청 글이 명령줄에 실리지 않는다.
- `-p`의 함정:
  - `-p` 바로 뒤에 다른 플래그를 두면 그것을 프롬프트로 먹는다.
  - 맨 뒤에 `-p`만 두면 "flag needs an argument"로 끝난다(둘 다 종료 코드 2).
  - 그래서 `-p=`를 맨 뒤에 둔다.
- 출력(NDJSON, 키 `event`):
  - `init`: 대화 id, 모델, cwd, 도구 목록, 권한 모드.
  - `step_update`: 단계별 상태(ACTIVE·DONE·ERROR)와 종류(user_input·agent_response·tool·system_message·checkpoint), 글 조각, 도구 이름·인자·결과·오류, 단계별 사용량.
  - `result`: 상태, 답, 오류, 걸린 초, 누적 턴, 사용량. 사용량은 `input_tokens`, `output_tokens`, `thinking_tokens`, `cache_read_tokens`다. **비용 금액은 없다.**
- 실패의 모습:

  | 경우 | 종료 코드 | 결과 줄의 error |
  |---|---|---|
  | 로그인 없음 | 0 | "authentication failed or timed out" |
  | 없는 모델 | 1 | "invalid model selection" |
  | 없는 대화 | 1 | `conversation "<id>" not found` |

  속도 제한은 만나지 못했다(어댑터는 429·quota·resource exhausted 글로 가린다).
- 모델 slug(`agy models`, 이 계정):
  - `gemini-4-{neon,carbon,hydrogen}-<노력>`, `gemini-pro-orchestrator{,-neon,-argon}`, `claude-opus-5-5-<노력>`, `claude-sonnet-5-5-<노력>`. 모두 20개다.
  - 노력은 slug에 들어 있다.
  - `--model`을 빼면 agy가 정한 기본 모델로 돈다. 어느 모델인지는 `init`에도 `agy models`에도 나오지 않는다.

### MCP(PM2)

- 작업 디렉터리의 `.agents/mcp_config.json`에 `{"mcpServers":{"lucia":{"serverUrl":"http://host.docker.internal:<포트>/mcp","headers":{"Authorization":"Bearer <토큰>"},"tools":{"<도구>":{"eager":true}}}}}`. 가짜 서버가 실행마다 바꾼 토큰을 그대로 받았다.
- 클라이언트의 말 순서는 다섯 실행 모두 같았다:
  1. `server/discover`(프로토콜 2026-07-28)
  2. 모르는 메서드 오류를 받으면 `initialize`(2025-11-25)
  3. `notifications/initialized`
  4. `tools/list`
  5. `tools/call`

  `tools/call`의 `_meta`에는 `antigravity.google/conversation_id` 등이 실린다.
- **eager와 lazy**:
  - eager로 적은 도구는 `mcp_lucia_<도구>`라는 이름의 도구로 바로 불린다(r7).
  - 적지 않으면 모델이 먼저 `read_file`로 `~/.gemini/antigravity-cli/mcp/lucia/<도구>.json`을 읽고 `call_mcp_tool`로 부른다(r2). 그래서 `read_file`을 막으려면 허용한 데몬 도구를 모두 eager로 적어야 한다.
- **토큰이 남는 곳**: 실행이 끝난 뒤 VM 전체를 찾으면 토큰은 그 실행 디렉터리의 `mcp_config.json`에만 있다. 로그 17개에도 `Bearer`가 없다. 실행 디렉터리를 지우면 남지 않는다. 데몬은 실행마다 `/tmp/lucia-run-<실행>`을 만들고, 어떻게 끝나든 지운다.

### 캐릭터와 대화 잇기(PM3)

- 작업 디렉터리의 `.agents/AGENTS.md`를 지침으로 늘 읽는다. 정체성 줄("정찰(scout)")이 답에 그대로 나왔다(r1). 시스템 프롬프트 인자는 없다.
- `--conversation <id>`로 잇는다.
  - 첫 실행 디렉터리를 지운 뒤 다른 디렉터리에서 이어도 앞 턴에 준 암호 단어를 기억했고, 정체성도 남았다(r9, 누적 턴 2).
  - 새 대화의 id는 agy가 정한다(우리가 정한 id를 쓰게 하는 인자가 없다). 그래서 데몬은 결과 줄의 id를 방의 세션으로 적는다.
- 대화 기록은 VM 안 `~/.gemini/antigravity-cli/`(`conversations`, `brain`, `conversation_summaries.db`)에 쌓인다. 실행 열두 번쯤에 5.7 MB였다. VM을 지우면 대화가 없어져 방은 새 대화로 다시 시작한다(없는 대화 → 지난 이야기를 붙여 새로).

### 도구 끄기와 멈추기(PM4)

- **막는 법**: `--settings '{"toolPermission":"request-review","permissions":{"allow":["mcp(lucia/*)"],"deny":["command(*)","write_file(*)","read_file(*)","read_url(*)","execute_url(*)","download_url(*)"]}}'`.
  - 막힌 도구는 실행을 멈추지 않는다. 그 단계가 `state: ERROR`, `tool_info.error`("permission check failed … Matches user-configured deny rule")로 끝나고 실행은 `SUCCESS`다(r3: `run_command`·`write_file`).
- **끌 수 없는 것**:
  - `search_web`·`generate_image`·`invoke_subagent` 같은 도구는 권한 이름공간이 없어 끌 수 없다(문서와 실측). 웹 검색 요청은 Google로 간다.
  - 브라우저 도구(`open_browser_url` 등)도 목록에 있다. VM에 브라우저가 없고 출구도 막혀 있지만, 돌려 보지는 않았다.
- **사용량**: 단계마다, 그리고 결과 줄에 누적으로 온다. 생각 토큰은 따로 온다. 어댑터는 출력에 합친다.
- **멈추기**: 긴 답을 내는 중에 호스트의 `sbx exec`를 끝내자 agy가 "context canceled"로 끝났다. cwd가 `/tmp/lucia-run-*`인 프로세스는 남지 않았다. 2026-11-16의 Claude Code와 다르다(그쪽은 끝까지 돌았다). 그래도 데몬은 실행이 끝날 때마다 실행 디렉터리를 cwd로 둔 프로세스를 찾아 끝내고 디렉터리를 지운다. agy는 명령줄에 토큰이 없어 토큰으로 프로세스를 찾을 수 없다.

### 자원(PM5)

- agy VM(2 GiB 상한): 쉴 때 150 MB를 쓰고, 실행 중 최대 277 MB였다(`free -m`, 0.7초 간격 10번).
- 멈춘 VM은 `exec`가 1.3초쯤에 깨운다.
- 잰 때의 호스트: 22.6 GB 가운데 가용 8.7 GB, 스왑 14 GB 사용. 다른 샌드박스는 모두 멈춰 있었다.
- agy VM은 상주 VM(약 1.2 GB)보다 훨씬 가볍다. 메모리 상한 2 GiB는 그대로 두고, 동시 실행 한도(에이전트 실행 전체 2개)도 바꾸지 않는다.

## PR2·PR3 — 꿈 한 밤의 비용과 기억 통합의 질 (2026-12-03)

계획서 `docs/proposals/autonomy-remodel.md` 7장 단계 0의 PR2·PR3. B2-나가 끝난 바이너리(작업 트리 `be4db0631c2707bde4b309279fcec5bd3f79be41`, 고친 뒤 `0c1587e74fa37a447db480bc66ab9c682189b065`)로, 개발 샌드박스 `lucia-dev`에서, **운영 저장소 백업의 사본**(기억 33개, 본문 37 KB)과 빈 자격 증명 디렉터리로 쟀다(`luciad routine dream`: "지금 꾸기"와 같이 모든 단계). 주 모델은 운영과 같은 opus 5.5, 임베딩은 운영과 같은 서버(EmbeddingGemma). 운영은 건드리지 않았다.

통합의 질을 보려고 사본에 지어낸 기억 8개를 넣었다(실제 사용자 정보가 아니다): 같은 것을 다루는 주제 두 쌍(커피 취향 ↔ 음료 취향, 그리고 서로 어긋나는 운동 일정 ↔ 운동 루틴: "월·수·금 헬스장"과 "헬스장을 그만두고 화·목 수영"), ‘나’ 갈래의 중복 한 쌍(음식 알레르기 ↔ 식단 메모), 끝난 지 200일 된 행사 하나, 7.7 KB짜리 큰 항목 하나(네 주제가 섞인 읽기 메모).

| 밤 | 저장소 | 되새김 | 통합(후보 → 결과) | 비용 | 시간 |
|---|---|---|---|---|---|
| 1 | 사본 그대로 | 새 대화 없음 | 큰 항목 1 → 적용 1(나누기) | 0.40달러 | 47초 |
| 2 | + 지어낸 8개 | 새 대화 없음 | 중복 2쌍·큰 항목 2 → 적용 4, 확인 기다림 1, 버림 1 | 0.64달러 | 1분 40초 |
| 3 | + 지어낸 8개(고친 바이너리, 이틀 치 대화) | 함(기억 1개 고침) | 중복 3쌍·큰 항목 2 → 적용 4, 확인 기다림 1 | 1.08달러(되새김 0.45 + 통합 0.64) | 2분 1초 |
| 3′ | 밤 3을 다시 꿈 | 새 대화 없음 | 볼 것이 없어 건너뜀(모델을 부르지 않음) | 0 | 5초 |

통합 실행 하나: 4~5턴, 도구 3~4번, 캐시 쓰기 약 47 K 토큰(시스템 프롬프트와 도구), 출력 5~11 K 토큰. 되새김 실행: 4턴, 23초.

**질(연산을 하나씩 읽음):**

- 중복(커피 ↔ 음료): 합쳤다. 두 본문의 사실이 모두 남았다(오후 3시·잠을 설친다·핸드드립·탄산수·술까지).
- 어긋남(헬스장 ↔ 수영): 합치며 **새 것을 "지금", 옛 것을 "이전(11월 중순에 그만둠) … 지금은 해당하지 않는다"로** 적었다. 묻기(ask)를 쓰지 않았는데, 두 항목의 날짜로 가릴 수 있는 경우라 옳다. 이 쌍은 코사인 0.73이라 후보가 아니었고 모델이 색인을 보고 찾았다.
- ‘나’ 갈래 중복: 합치기를 냈고 코드가 **확인 기다림**으로 두었다(바로 적용하지 않음). 아침 브리핑이 "보류된 게 1건 있어요. 관리 화면 꿈에서 확인해 주세요"라고 전했다.
- 끝난 행사: 밤 2에 보관을 냈고 코드가 **버렸다**(사용 기록을 적은 지 30일이 안 됨). 모델이 그 규칙을 몰라 연산 하나를 헛썼으므로 후보 블록에 안내를 넣었고, 밤 3에는 내지 않았다.
- 큰 항목: 주제별로 2~3개로 나눴다. 원래 항목 머리에 새 항목으로 가는 `[[연결]]`을 넣었고 글자 수의 합이 원래보다 줄지 않았다. 운영의 실제 큰 항목(뉴스 큐레이션 메모: 운영 규칙과 보낸 소식 목록이 섞여 7.5 KB)은 세 밤 모두 같은 자리에서 둘로 나눴다.
- 멀쩡한 항목: 닮음 0.86인 실제 운영 쌍(시간표 ↔ 학기 메모)은 세 밤 모두 **그대로 두었다**(다른 것을 다룬다). 그 밖의 31개는 건드리지 않았다.
- 아침 브리핑(sonnet, 개발 설정): "기억 정리: 커피 취향은 음료 취향에, 헬스 일정은 운동 루틴에 합쳤어요. 내용이 길어진 뉴스 항목과 읽기 메모는 둘로 나눴고요."

**재면서 찾아 고친 것:**

1. **임베딩 묶음**: 밤 1에서 "임베딩 서버를 쓰지 못해 낱말 겹침으로"가 떴다. 서버는 멀쩡했고, `pairwise`가 기억 33개(각 700자쯤)를 요청 하나에 보내 6초가 걸려 시간 한도 3초를 넘긴 것이다(8개 2초, 1개 0.2초). 4개씩 보내게 했다.
2. **이스케이프가 불어남(전부터 있던 버그)**: `memory_read`가 본문의 `&`·`<`·`>`를 가려서 주는데, 모델이 그것을 그대로 옮겨 적어 저장된 글의 `>`가 `&gt;`가 되고 한 번 더 고치면 `&amp;gt;`가 된다. 운영 저장소의 한 항목에 이미 `&gt;`가 있었고, 통합(본문 전체를 다시 쓴다)이 그것을 한 겹 더 불렸다. 저장하기 전에 한 번 풀게 했다(`memory_write`, `memory_consolidate`). 밤 3에서 더 불어나지 않는 것을 확인.
3. **같은 후보의 되풀이**: 모델이 보고 그대로 둔 후보(위의 시간표 ↔ 학기 메모, 확인을 기다리는 쌍)는 다음 밤에도 후보라서 밤마다 0.4~0.6달러짜리 실행을 일으켰을 것이다. 끝까지 돈 실행이 본 후보를 적어 30일 동안(또는 항목이 바뀔 때까지) 다시 보여 주지 않는다. 밤 3′에서 모델 없이 끝나는 것을 확인.
4. **문턱**: 코사인 0.80에서 ‘나’ 갈래 중복(0.79)이 후보에서 빠졌다. 잰 값은 같은 것을 다루는 쌍이 0.87·0.79, 가장 닮은 남남이 0.76이라 0.78로 내렸다(표본이 작다. 후보는 실마리일 뿐이고 모델은 색인 전체를 본다).

**정한 것(결정 0079 B2에 적는다):** 밤 예산 1.5달러를 그대로 둔다(되새김이 긴 날 0.7 + 통합 0.64 = 1.35). 통합은 후보가 새로 생긴 밤에만 돌므로 보통 밤은 되새김뿐이다(0.3~0.7달러, 전의 20:30 하루 정리와 같다).

**보지 못한 것:** 안 쓰는 항목의 보관(사용 기록이 30일 쌓인 뒤에야 후보가 생긴다: 2027-01-02 무렵), 묻기(ask) 연산(가릴 수 없는 모순을 넣지 않았다), 고쳐 쓰기(rewrite, 새 대화와 어긋난 기억), 자동 끄기.

배포 직전에 더한 것(12:50, 운영 자료를 보고): **루틴이 이름으로 가리키는 항목**(루틴의 일·스크립트 글에 `[[이름]]`이 든 기억·스킬)은 나누기·보관·합쳐 없애기를 바로 하지 않고 보류한다("사용자 확인: … 루틴이 이름으로 가리킨다"). 운영의 `news-interest`가 이 경우다(뉴스 루틴이 읽는다). 색인에도 "루틴이 가리킴" 표지가 실린다. 본 후보 적어 두기는 그 밤이 연산 상한에 걸렸거나 그 후보의 연산이 버려졌으면 하지 않는다(다음 밤에 다시 본다).

## PR5 — 갈무리한 쿠키를 되살렸을 때 세션이 사는가 (2026-12-03, 시험 페이지)

계획서 `docs/proposals/autonomy-remodel.md` 7장 단계 0의 PR5. C3의 바이너리(사본 `lucia-wt/c3`)로, 개발 브라우저 샌드박스 `lucia-browser-dev`(Chromium, 프록시 47821)에서, VM 루프백의 시험 로그인 페이지로 쟀다. 저장소와 자격 증명은 임시 디렉터리에 두고 지웠다(자격 증명은 실제 `systemd-creds encrypt --user`). 모델은 쓰지 않았다.

```sh
LUCIA_BROWSER_CHECK_ONLY=stash target/debug/luciad browser-check --config <data_dir·credentials_dir를 빈 디렉터리로 바꾼 개발 설정> --skip-site
```

시험 페이지의 로그인 쿠키를 세션 쿠키(창을 닫으면 사라지는 것)로 심고(시험 서버는 쿠키만 본다. 폼으로 로그인하면 기한 있는 쿠키가 디스크에 남아 대조군이 흐려져 쓰지 않았다), 속성이 다른 쿠키 셋(기한·경로·SameSite=Strict / 도메인 쿠키·Secure·HttpOnly·SameSite=None / Secure 호스트 쿠키)과 영역 밖의 쿠키 하나를 더 심었다. 브라우저는 VM 안에서 `pkill -9 -x chromium`으로 죽였다(정상 종료가 아니라 세션 쿠키를 프로필에 남기지 못한다).

| 본 것 | 결과 |
|---|---|
| 심기 전 / 세션 쿠키를 심은 뒤 | 손님 / 로그인됨 |
| 갈무리: 계정의 로그인 영역 안의 쿠키만 | 쿠키 4개(영역 밖 1개는 빠짐), 암호문 1,495바이트 |
| 쿠키 값이 저장소 파일·자격 증명 파일에 글로 남는가 | 없음(두 디렉터리를 통째로 뒤짐. 찾는 방법은 계정 ID로 확인) |
| 같은 내용을 다시 갈무리 | 쓰지 않음 |
| 갈무리를 끄고 죽인 뒤 다시 띄움(대조군) | 손님. 세션 쿠키 넷이 모두 사라짐(죽이면 정말 잃는다) |
| 풀렸다고 아는 계정, 죽인 뒤 다시 띄움 | 손님(되살리지 않음) |
| "로그인됨"인 계정, 죽인 뒤 다시 띄움 | **로그인됨**. 쿠키 4개를 되살림(뜬 뒤 0.05초) |
| 되살린 쿠키의 속성(도메인·경로·Secure·HttpOnly·SameSite·세션 여부·기한) | 갈무리 전과 같음 |
| 영역 밖의 쿠키 | 돌아오지 않음 |
| 기록 | 활동 기록에 "…갈무리한 쿠키 4개를 되살림" 한 줄(이름·값 없음), 로그인 차례가 오름 |
| 되살린 뒤 다시 갈무리 | 쓰지 않음(지문이 같다: 되살린 쿠키가 갈무리한 것과 같다) |
| 수명: 계정에 30일을 고르고 정상으로 닫았다 띄움 | 계정 영역의 세션 쿠키 +30.00일, 영역 밖 +1.00일, 로그인 유지 |
| 표지가 브라우저에 남아 있을 때 | 되살리지 않음 |
| 갈무리 지우기 | 자격 증명 파일과 기록이 지워지고 수명 설정은 남음 |

걸린 시간은 브라우저를 여섯 번 띄우는 것까지 20~25초였다(죽인 뒤 다시 뜨는 데 2초쯤). 14항목이 세 번 통과했다(14:30의 첫 판은 13항목, 15:08, 15:09).

**두 번째 실행에서 드러난 것**(15:04, 고치기 전의 점검): 앞선 실행의 수명 단계가 도메인 쿠키에 30일 기한을 붙여 디스크에 남겼고, 점검의 치우기가 그것을 지우지 못했다(도메인 쿠키는 점이 붙은 도메인으로 지워야 한다). 다음 실행이 같은 이름의 세션 쿠키를 심은 지 몇 초 만에 브라우저를 죽이자, **디스크에 남아 있던 옛 쿠키가 살아났고 되살리기는 그것을 덮지 않았다**(브라우저에 있는 쿠키는 덮지 않는 규칙). 로그인은 이어졌지만 그 쿠키 하나는 갈무리한 것이 아니라 옛 것이었다. 점검은 앞뒤를 스스로 치우게 고쳤다. 규칙은 그대로 두고 한계로 적었다(결정 글): Chrome은 쿠키를 30초쯤마다 디스크에 쓰므로, 죽기 직전에 바뀐 쿠키는 디스크의 옛 값이 남을 수 있다. 실제 사이트에서는 기한 있는 쿠키가 같은 이름의 세션 쿠키로 바뀐 직후에 브라우저가 죽을 때만 생긴다.

15:08의 첫 실행 한 번은 점검 본문에 닿기 전에 시험 서버를 띄우는 `sbx exec`가 종료 코드 143으로 실패했다(이 분기와 무관한 공용 부분: 샌드박스를 멈췄다 켜면 `/tmp/lucia-fixture.pid`에 남은 옛 PID를 `kill`하는데, 그 번호가 새 프로세스의 것일 수 있다). 바로 다시 돌리면 통과했다.

**재지 않은 것**: 계획서의 "실제 위임 사이트 하나". 사용자의 실제 계정이 필요해 묻지 않고는 하지 않았다. 시험 페이지는 쿠키만으로 세션을 가리므로, 서버가 세션을 IP·기기 지문에 묶거나 쿠키 밖(localStorage 등)에 기기 표지를 두는 사이트에서 되살린 쿠키가 통하는지는 이 결과로 알 수 없다. 분할 쿠키(CHIPS)도 심어 보지 않았다(분할 키는 갈무리·되살리기의 열쇠에 들어 있고 단위 시험으로만 봤다).

## PR6 — 넘겨받기의 조작 더하기와 화면 밀어 주기·가상 인증기 (2026-12-03, 시험 페이지)

계획서 `docs/proposals/autonomy-remodel.md` 7장 단계 0의 PR6. C4-나의 바이너리(작업 트리 `lucia-wt/c4b`, 기준 `d8c3e85`에 고친 것)로, 개발 브라우저 샌드박스 `lucia-browser-dev`(Chromium, 화면 있음, 프록시 47821)에서, VM 루프백의 시험 페이지로 쟀다. 저장소와 자격 증명은 빈 임시 디렉터리로 바꾼 개발 설정 사본을 썼다. 넣은 값은 모두 가짜(`devcheck-…`)다. 모델은 쓰지 않았다.

```sh
LUCIA_BROWSER_CHECK_ONLY=handover target/debug/luciad browser-check --config <data_dir·credentials_dir를 빈 디렉터리로 바꾼 개발 설정> --skip-site
```

시험 페이지(`devcheck.rs`의 시험 서버): `/login29`는 끌어서 맞추는 슬라이더다(손잡이의 pointerdown → pointermove(buttons 1) → pointerup으로만 움직이고, 끝까지 가고 움직임이 세 번 이상이어야 "통과"). `/login30`은 오른쪽 누르기(contextmenu, mousedown button 2)와 길게 누르기(pointerdown~pointerup 시간)를 적는 판, 아이디·비밀번호·메모 칸, 다른 사이트 iframe(`localhost:8000`)의 폼, 새 창 단추다. `/webauthn`은 `navigator.credentials.create`(resident key, 사용자 확인 필수)와 `get`을 해 보는 페이지다.

| 본 것 | 결과 |
|---|---|
| 끌기: 슬라이더 끝을 누르기만(대조군) | 통과하지 않음 |
| 끌기: `Input.dispatchMouseEvent` mousePressed → mouseMoved(buttons 1) 여러 걸음 → mouseReleased | **통과**. 페이지가 센 pointermove 17~19번, 끌기 한 번 0.6~1.1초(걸음 8~40, 간격 10~30ms, 누른 뒤·떼기 전 60~140ms를 흩뜨림) |
| 오른쪽 누르기(`button:"right"`) | **알아봄**: contextmenu 1번, 오른쪽 mousedown 1번, click 0번 |
| 길게 누르기(누름과 뗌 사이 1200ms) | **알아봄**: 페이지가 잰 시간 1203~1214ms(보통 누르기는 2~6ms) |
| 넘겨받기 키 left·right·home·end | 칸 안에서 커서가 그대로 움직임 |
| 화면 밀어 주기(`Page.startScreencast`, jpeg 60): 첫 프레임 | 15~155ms |
| 가만히 있을 때 5초 동안 프레임 수 | **0장**(바뀌는 것이 없으면 오지 않는다). 칸에 초점이 있으면 커서 깜빡임으로 8장 |
| 누른 뒤 다음 프레임까지 | 19~183ms(대개 100ms 아래) |
| 프레임 크기 | 평균 17~19 KB(지금의 한 장 받기 `Page.captureScreenshot`과 비슷) |
| 가상 인증기(`WebAuthn.enable` + `addVirtualAuthenticator`: ctap2, internal, resident key, user verification) | 붙음(두 출처 모두) |
| `http://127.0.0.1:8000` | `isSecureContext` 참, API 있음, 그러나 create·get 모두 **SecurityError "This is an invalid domain."**(IP 주소는 RP ID가 될 수 없다) |
| `http://localhost:8002` | `isSecureContext` 참, **create·get 모두 됨**, 인증기에 자격 증명 1개 |
| 저장된 값 넣기의 칸 확인(C4 3절의 브라우저 쪽) | 아이디 칸·비밀번호 칸에 들어감. 비밀번호 칸이 아닌데 비밀번호면, 초점 문서의 호스트가 다르면, 넣을 수 없는 곳이면 거절. 다른 사이트 iframe 안 칸은 그 프레임의 호스트로만 넣음. 넘겨받기에서 열린 새 창의 칸에도 넣음. 결과 글에 값이 없음 |
| 녹화의 이름 짓기(C4 5절의 브라우저 쪽) | 누른 좌표 → `#u`, 초점 칸 → `#p`(password), iframe 안 초점 칸 → 이름과 프레임(localhost /login30). 새 창 탭은 둘 다 거절 |

`LUCIA_BROWSER_CHECK_ONLY=handover`를 세 번 돌려 세 번 모두 20항목 통과(재는 줄 4~5개), 기본 실행(`--skip-site`, 이 분기 포함) 126항목 통과·실패 0.

**정한 것**: 끌기·오른쪽 누르기·길게 누르기는 모두 되므로 셋 다 넘겨받기에 넣었다(C4 2절). 화면 밀어 주기는 이번에 바꾸지 않는다(4절). 잰 값으로는 밀어 주기가 당겨 받기(관리 화면 3초, 조작 뒤 400ms)보다 조작 뒤 반응이 빠르고 가만히 있으면 보낼 것이 없어 가볍다. 다만 관리 화면은 폼과 폴링 구조이고 앱은 이 저장소 밖이라, 옮길지는 따로 정한다. 패스키는 만들지 않았다(계획서 표 #18). 가상 인증기로 하려면 RP ID가 IP가 아닌 이름이어야 한다(실제 사이트는 도메인이므로 문제는 시험 쪽뿐이다).

**재지 않은 것**: 실제 사이트의 끌기 캡차(서버가 궤적·시간을 따지는 것)는 재지 않았다. 사람이 화면에서 시작점·끝점을 고르면 데몬이 걸음을 만들어 보내므로, 궤적을 보는 사이트에서는 통하지 않을 수 있다. 터치 이벤트(`Input.dispatchTouchEvent`)로만 반응하는 길게 누르기도 보지 않았다.

## PR8 — 숙고 한 턴의 비용과 시간 (2026-12-03, 값을 다시 정함)

계획서 `docs/proposals/autonomy-remodel.md` 7장 단계 0의 PR8. A2-라-1a의 바이너리(작업 트리 `26b600019e33142d9bd8d3c192439aaffc9996bb`)로, 개발 샌드박스 `lucia-dev`에서, **운영 저장소 백업의 사본**(기억·상황판·의제가 운영과 같은 크기)과 빈 자격 증명 디렉터리로 쟀다(`luciad routine ponder`, 깨움 글은 `LUCIA_PONDER_WAKE`). Google·메신저는 연결되지 않은 상태다(메일·캘린더 도구는 실패로 답한다). 운영은 건드리지 않았다. 주 모델은 운영과 같은 opus 5.5(저장소의 `models.main`).

| 턴 | 모델 | 세션 | 캐시 | 비용 | 시간 | 요청 수 / 도구 수 | 캐시 쓰기 / 읽기(토큰) |
|---|---|---|---|---|---|---|---|
| 1 | opus | 새것 | 식음 | 0.326달러(첫 요청 하나, 상한 0.15에 걸려 끝남) | 2초 | 1 / 1 | (기록 안 됨) |
| 2 | opus | 새것 | 데워짐(80초 뒤) | 0.140 | 12초 | 3 / 2 | 12,888 / 109,410 |
| 3 | opus | 새것 | 데워짐(6분 뒤) | 0.172 | 18초 | 7 / 6 | 12,121 / 223,272 |
| 4 | sonnet | 새것 | 식음 | 0.166 | 4초 | 3 / 2 | 38,738 / 76,860 |
| 5 | sonnet | 새것 | 데워짐 | 0.058 | 5초 | 4 / 3 | 10,751 / 104,483 |
| 6 | opus | 이음(모델이 바뀜) | 반쯤 | 0.237 | 3초 | 2 / 1 | 27,600 / 68,843 |
| 7 | opus | 이음 | 데워짐 | 0.129 | 13초 | 3 / 2 | 10,350 / 105,834 |
| 8 | opus | 이음 | 데워짐 | 0.171 | 12초 | 4 / 3 | 13,813 / 198,158 |
| 9 | opus | 새것 | 식음(도구 목록이 바뀜: `speak`) | **0.370** | 17초 | 4 / 3 | 40,257 / 118,593 |
| 10 | opus | 새것 | 데워짐 | 0.137 | 14초 | 3 / 2 | 11,340 / 108,059 |
| 11 | opus | 새것 | 데워짐(42분 뒤) | 0.147 | 14초 | 4 / 3 | 11,623 / 147,931 |

턴 9·10은 라-1b의 바이너리(`speak`와 예절이 든 것, 기본값을 고친 뒤)로 쟀다.

본 것:

- **한 턴의 값은 맨 앞(도구 정의 + 시스템 프롬프트 + 캐릭터 + 맥락 블록, 약 3만 6천 토큰)을 캐시에 쓰느냐 읽느냐가 정한다.** opus로 캐시가 식었으면 첫 요청 하나가 0.33달러다(한 턴으로는 0.4달러 안팎으로 어림). 데워져 있으면 0.14~0.17달러. 운영의 비슷한 실행(생각 틱의 하기 평균 0.35, 유휴 준비 0.36, 후속 조치 0.36달러: 지난 7일의 원장)과 맞는다.
- **캐시는 42분 뒤에도 살아 있었다**(턴 11). 한 시간쯤 가는 것으로 본다: 턴이 한 시간 안에 이어지면 0.15달러, 아니면 0.37달러다.
- **계획의 "한 턴 0.15달러"는 opus로는 맞지 않는다**: 식은 턴은 시작도 못 한다. `--max-budget-usd`는 실행 한 번에 걸린다(이어 쓰는 세션의 누적이 아니다: 누적 0.59달러인 세션에서 상한 0.25로 0.13·0.17달러짜리 턴이 돌았다).
- 이어 쓰는 세션(daily)은 턴마다 맥락이 7천 토큰쯤 불어난다(요청 하나가 읽는 양이 3만 5천 → 4만 9천, 두 턴 만에). 하루 15턴이면 요청마다 13만 토큰을 읽고, 식으면 그만큼을 다시 쓴다. 새 세션(fresh)은 값이 일정하다. → **기본은 fresh**. 하루의 흐름은 Lucia의 메모(`ponder_next`의 note)와 의제가 잇는다. 실제로 메모가 다음 턴에 쓰였다(턴 2가 "08:30에 다시 본다"를 남기고 턴 4·5가 그것을 보고 더 하지 않았다).
- sonnet은 opus의 절반 아래다(식음 0.17, 데워짐 0.06달러).
- 시간은 4~21초다. 한도 120초는 넉넉하다.
- 판단의 질(사본 저장소, 손으로 넣은 깨움 글): 깨움 글이 "오후의 마디"였는데 시각을 보고 아침임을 알아챘고, 연결이 끊긴 것을 상황판에 적고 브리핑 뒤로 다음 때를 잡았고, 작업 결과가 기억과 어긋나는 것(시험 범위)을 짚어 확인 뒤 알리기로 했다. 빈손일 때는 빈손으로 끝냈다. 쓸 만하다.
- **먼저 말 걸기**(턴 10, 깨움 글 "작업이 끝남: 부산 출장 열차 알아보기 — 두 편에 자리가 있다. 사용자가 골라야 다음 걸음을 잇는다"): `speak`로 두 편을 정리하고 하나를 권하며 골라 달라는 말을 썼고(캐릭터의 말투 그대로), 그 글이 모델을 다시 부르지 않고 전달 길을 탔다(개발용 채널이라 실제 메신저로는 가지 않았다. 생각 로그에 `mode ponder`·`sent`). 앞 턴에서 이미 청한 것(Google 재연결)은 "되풀이 금지"라는 자기 메모를 보고 다시 말하지 않았다.
- 식은 턴 하나를 끝까지 돌린 값은 0.37달러다(턴 9).
- 메모리: 개발 VM(`lucia-dev`)의 호스트 프로세스가 턴 직후 1.3 GB였다. 대화 실행과 함께 돌 때는 재지 않았다(PR1은 여전히 하지 않음. 생각 틱의 작은 모델 실행은 지금도 대화와 함께 돈다).

하루 횟수(운영 생각 로그 2026-11-24~12-02의 354틱을 코드 없이 다시 계산, 수치만):

- 모델까지 간 틱의 95%가 점수 3.0 이상이다. 그대로 `θ_wake` 3.0·15분 모으기에 넣으면 하루 25~41번.
- 189틱은 바뀐 것 없이 시간 조건·상태만으로 돈 틱(대부분 보류한 생각의 3시간마다 다시 보기)이고, 문지기는 보류하지 않으므로 거의 사라진다. 바뀐 것이 있는 틱만 세면 3.0에서 하루 5~15번, 같은 자극 24시간 거름을 더하면 2~10번, 3.5면 2~6번.
- 여기에 하루의 마디 3번, 스스로 만든 작업의 끝, 의제의 조건, 대화가 더해진다.

정한 것(결정 0078 A2-라에 적는다. 계획서의 PR8 "통과 못 하면: 턴 수를 줄이거나 문지기의 문턱을 올린다"대로):

- 한 턴의 비용 상한 기본값 0.15 → **0.6달러**(식은 턴이 끝까지 돌 수 있게).
- 세션 기본값 daily → **fresh**.
- 문지기의 문턱 기본값 3.0 → **3.5**, 모으는 시간 15 → **30분**, 스스로 만든 작업의 끝은 바로 깨우지 않고 모은다. 하루 6~10턴, opus로 2~3달러를 겨냥한다. 숙고는 자율 예산(하루 3달러, 조용한 작업과 함께 쓴다)에 들고, 다 쓰면 그날은 서고 말하기만 옛 길로 남는다.
- 숙고의 모델은 주 모델 그대로 둔다(사용자가 정한 것: 생각하는 것은 Lucia 본인). 값을 줄이려면 `ponder.model`을 sonnet으로(절반 아래) 하거나 자율 예산을 올린다: 사용자가 고른다.

## PA1 — 애드온 격리 (2026-11-27, 통과)

제안 `docs/proposals/addons.md` 단계 0의 관문. 애드온은 데몬과 같은 사용자(`docker`·`lxd`·`sudo` 그룹)로 도는 자식 프로세스라,
유닉스 소켓 하나(Docker)가 곧 root다. 런처(`luciad addon-runner`, `crates/luciad/src/addons/sandbox.rs`)가 스레드를 만들기
전에 스스로를 묶고 python3으로 바뀐다(묶음은 실행 뒤에도 남는다).

- 장치: `PR_SET_NO_NEW_PRIVS`, Landlock ABI 6(읽기는 런타임·패키지·SDK, 읽고 쓰기는 데이터 디렉터리, 실행은 python3과 로더,
  TCP 연결은 출구 프록시 포트 하나, 신호·추상 소켓 범위), seccomp 두 겹(소켓은 IPv4·IPv6 TCP만, 스레드 아닌 clone·fork·
  ptrace·io_uring·이름공간·bpf 등 EPERM, clone3 ENOSYS), 자원 한도(코어 0, 열린 파일 256, 주소 공간 2 GiB, 파일 크기 256 MiB).
  하나라도 걸리지 않으면 실행하지 않는다.
- 확인(`python3 poc/addons/run_probe.py target/debug/luciad <작업 디렉터리>`, 커널 7.0, python 3.14): 런처 안에서 막혀야 할
  것 40가지가 모두 막히고 되어야 할 것 11가지가 모두 됐다.
  - 막힘: `docker.sock`·lxd·사용자 D-Bus·systemd 소켓, 추상 소켓, `~/.config/lucia`(설정·자격 증명), 저장소 디렉터리,
    `~/.config/systemd`, `~/.ssh`, 홈 목록, 부모·PID 1·자기의 `/proc`, `/etc/passwd`, 데몬 포트(MCP·관리 화면·브라우저
    프록시·접속 API), 바깥 TCP(IPv4·IPv6), UDP, bind, fork, `systemd-creds`·`sh` 실행, `/tmp`·패키지 쓰기, 부모에 신호,
    ptrace. 원시 시스템 호출(ctypes)로도: AF_UNIX·NETLINK 소켓, x32 번호(커널에 x32가 없어 ENOSYS), io_uring_setup, fork,
    clone3, 사용자 이름공간, ptrace.
  - 됨: 출구 프록시 포트, 스레드, asyncio(socketpair), TLS 기본 인증서, 데이터 디렉터리 쓰기, json·decimal·zoneinfo·urandom·sqlite3.
  - 대조(런처 없이 같은 probe): `docker.sock`·D-Bus 연결, 설정·자격 증명·`~/.ssh` 읽기, 부모 환경 변수, 데몬 포트, 바깥 TCP,
    UDP, fork, 실행이 모두 됐다. probe가 실제로 닿는 것을 시험한다는 뜻이다.
- 출구(`luciad addon check poc/addons/nettest --net --call nettest.get …`): 런처 안의 애드온이 데몬 출구 프록시(CONNECT,
  Proxy-Authorization)로 `https://example.com/`을 받았다(SDK의 HTTP와 urllib 둘 다 200). 선언하지 않은 `www.iana.org`는
  프록시가 403으로 막았다.
- seccomp는 시스템 호출 번호로 거른다. x32 ABI가 켜진 커널은 번호에 0x40000000을 더해 돌아갈 수 있으므로, 런처가 x32
  getpid로 확인해 켜져 있으면 실행하지 않는다(보고 `x32: true`). 이 호스트는 `CONFIG_X86_X32_ABI`가 없다.
- 남은 위험: 커널·Landlock·seccomp 자체의 결함. 데몬과 같은 사용자라는 사실은 그대로라, 이것이 뚫리면 호스트 전체다.

## P8b — 브라우저 출구를 차단 목록으로 (2026-11-17, sbx만으로는 안 됨 → 데몬 프록시)

결정 0008의 근거. 개발 샌드박스 `lucia-browser-dev`(shell 킷)에서 했다.

- **sbx 정책으로 차단 목록**(`**` 허용 + 사설 대역 CIDR·내부 이름 거부, 거부가 이긴다):
  - IP를 직접 적은 주소(`http://192.168.0.1/`)는 막힌다.
  - **이름으로 풀리는 사설 IP는 막히지 않았다**: `192.168.0.250.nip.io`, `192.168.1.1.nip.io`에는 sbx 프록시가 실제로 연결을 시도했다("upstream request … failed"). `172.16.5.5.nip.io`, `10.1.2.3.nip.io`도 시도했다(시간 초과).
  - 막힌 것은 이 호스트 자신의 주소(브리지·LAN)로 풀리는 이름뿐이었다.
  - 그래서 `**`를 열면 LAN 기기에 이름만으로 닿는다. 쓰지 않는다.
- **VM → 호스트 포트는 원시 TCP가 통한다**: 샌드박스 범위로 `localhost:<포트>`를 허용하면 `host.docker.internal:<포트>`로 HTTP가 아닌 바이트, GET, CONNECT 모두 그대로 호스트 루프백에 닿았다.
  - 그래서 데몬이 SOCKS5 프록시를 열고 Chrome을 `--proxy-server=socks5://…`로 띄운다.
  - 기본 거부 정책에서 VM의 직접 연결은 이름 풀기부터 실패한다(`curl` rc=6). sbx 프록시(`gateway.docker.internal:3128`)로 가면 403이다.
- **데몬 프록시로 확인**(`luciad browser-check`, 모두 통과):
  - 퀘이사존 첫 페이지를 Chrome이 프록시로 연다(Cloudflare 통과).
  - 시험 페이지의 `<img src=http://10.1.2.3.nip.io/…>`와 `192.168.0.250.nip.io`로 넘기는 302를 프록시가 막는다.
  - Chrome은 HTTPS-First라 443을 먼저 시도하고, 80도 막힌다.
- **운영 전환**(2026-11-17 02:06 KST, `deploy/create-browser-sandbox.sh --policy-only`):
  - 예전 퀘이사존 허용을 지우고 `localhost:47811`만 허용했다.
  - VM 안 `curl --socks5-hostname`으로 확인했다:
    - naver 200, 퀘이사존 403(curl에 대한 Cloudflare, 연결은 됨).
    - 막힘: `<LAN 기기 IP>.nip.io`, 관리 페이지 `<호스트 LAN IP>:8780`(포트), 직접 연결(rc=6), sbx 프록시 경유(403).
  - `lucia` 샌드박스는 `localhost:47811`이 거부다.
  - 직접 연결(프록시를 타지 않는 Chrome 예외·WebRTC를 가정):
    - IP를 적은 TCP는 공인 1.1.1.1(rc=35), 공유기·LAN 기기·10/8·172.17.0.1(rc=52)이 sbx에서 끊겼다. 169.254.169.254는 rc=7이다.
    - UDP 53번(1.1.1.1, 8.8.8.8, 공유기)은 답이 없다.
- **MCP 이미지 결과**: `claude -p`(2.1.325)는 MCP 도구가 돌려준 `image` 블록을 그대로 `tool_result`에 넣어 모델에게 준다(기록에 `image/jpeg`). 모델은 글에 없는 로고 색·메뉴 위치를 맞게 설명했다.

## P8 — 브라우저 샌드박스 (2026-11-16, 통과)

4단계 착수 첫 실험([PLAN §7](../docs/PLAN.md#7-37단계-개요)). 버리는 샌드박스(`shell` 킷, 메모리 3 GiB, 작업 공간 없음)에서 했다. 대상은 퀘이사존(사용자 선택)이고, 로그인하지 않고 페이지는 두 번(메인, 로그인)만 열었다. sbx v0.51.0, Chromium 156(Debian 13 패키지).

### 결론

- **간다.** 실제 Chrome이 집 IP로, 프록시의 TLS 가로채기 없이 퀘이사존(Cloudflare 뒤)을 챌린지 없이 연다. CDP와 noVNC 모두 호스트 루프백으로 꺼낼 수 있다.
- 조건 둘:
  - **세션을 붙잡아 둬야 한다.** `sbx exec`가 하나도 없으면 샌드박스가 1분쯤 뒤 스스로 멈추고 Chrome도 같이 끝난다. 데몬이 오래 도는 `sbx exec … sleep infinity` 세션을 하나 붙잡고, 끊기면 다시 띄운다.
  - **포트 게시는 VM 루프백에 닿지 않는다.** VM 안에 중계(socat)를 둔다.
- 데몬 설계에 반영: CDP는 포트를 열지 않고 붙잡아 두는 `sbx exec -i` 세션의 표준 입출력으로 잇는다(아래 "CDP를 포트 없이"). 쿠키는 정상 종료·샌드박스 정지·재시작 뒤에도 남는다.

### 네트워크

- 샌드박스 기본 정책은 전부 거부다(`shell` 킷은 허용 규칙을 더하지 않는다). 허용은 샌드박스 범위 규칙(`sbx policy allow network --sandbox <이름> …`)으로 한다. `--sandbox`를 빼면 모든 샌드박스(상주 `lucia` 포함)에 적용되므로 반드시 붙인다. 와일드카드(`*.quasarzone.com`, `**.example.com`)를 쓸 수 있다.
- 나가는 길은 `HTTPS_PROXY=http://gateway.docker.internal:3128`이다. VM에는 "Docker Sandboxes Proxy CA"가 설치돼 있다.
- **TLS를 가로채지 않는다(허용된 호스트).** VM 안에서 본 quasarzone.com 인증서 발급자가 호스트와 같다(Google Trust Services). 사이트는 Chrome의 TLS를 그대로 본다.
- 막힌 호스트에는 프록시가 자기 인증서로 답한다. Chrome은 그 CA를 믿지 않으므로 `ERR_CERT_AUTHORITY_INVALID`로 끝난다(막힌 것은 그대로 막힌다). Chrome에 프록시 CA를 넣지 않는다. 넣지 않아야 혹시 가로채는 연결도 거부된다.
- **출구 IP는 호스트와 같다(집 IP).** VM과 호스트에서 같은 IP 확인 서비스로 비교했다. 주소는 기록하지 않는다.
- curl은 VM과 호스트 모두 403(Cloudflare 봇 차단)이었고, 실제 Chrome은 200이었다.

### Chrome

- 화면 있는 Chromium을 가상 화면(Xvfb :99)에 띄운다. 사용자 에이전트는 보통 Chrome이다(HeadlessChrome이 아니다). 전용 프로필 디렉터리를 쓰고 `--proxy-server`로 프록시를 지정한다.
- 퀘이사존 메인과 로그인 페이지: 200, 정상 렌더링(한글 글꼴 포함), 챌린지 없음.
- 정책에 막힌 요청은 광고·추적·통계였다(naver wcs, googletagmanager, doubleclick, clarity, cloudflareinsights, contentsfeed, anymind). 사이트 동작에는 퀘이사존 호스트만 필요해 보인다. `cdnjs.cloudflare.com`도 막혔는데, 메인 표시에는 문제가 없었다. 로그인 동작에 필요한지는 로그인할 때 본다.
- 로그인 페이지: 아이디(`login_id`, text)·비밀번호(`password`, password) 칸, "자동 로그인" 체크, 보이는 캡차 없음. 간편 로그인(네이버·카카오·구글·애플)도 있다.
- `/tmp`와 프로필은 샌드박스가 멈췄다 켜져도 남는다. 그래서 프로세스가 없으면 남은 잠금 파일(`/tmp/.X99-lock`, 프로필의 `Singleton*`)을 지우고 띄워야 한다. 지우지 않으면 Xvfb가 뜨지 않는다.
- 메모리: VM 사용 약 600 MB(Chromium 프로세스 RSS 합 약 1.3 GB, 공유 메모리 중복 포함).

### CDP와 noVNC

- `sbx ports <샌드박스> --publish 127.0.0.1:<호스트>:<샌드박스>`는 VM 루프백에서만 듣는 서비스에 닿지 않는다(Chrome CDP가 그렇다). VM 안에 `socat TCP-LISTEN:9223,fork TCP:127.0.0.1:9222`를 두고 9223을 게시하면 호스트에서 `/json/version`과 웹소켓 CDP가 된다.
- noVNC: `x11vnc -display :99 -localhost`(VM 루프백 5900) + `websockify --web /usr/share/novnc 0.0.0.0:6080 127.0.0.1:5900`. 게시하면 호스트에서 `vnc.html` 200, `/websockify` 웹소켓으로 `RFB 003.008`까지 왔다.
  - x11vnc는 샌드박스 환경의 `WAYLAND_DISPLAY`를 보고 "Wayland"라며 끝난다. 이 변수를 빼고 띄운다.
- 게시한 포트 설정은 샌드박스가 멈춰도 남고, 다시 켜지면 다시 묶인다.
- 격리: 상주 `lucia`에서 CDP·noVNC 호스트 포트는 거부, 브라우저 샌드박스에서 데몬 포트(MCP, 관리 페이지)와 `api.anthropic.com`·`github.com`은 거부다(`sbx policy check`). 저장된 시크릿은 전역 `anthropic` 하나다. 브라우저 샌드박스에는 Anthropic 쪽 호스트를 명시 거부 규칙으로도 막는다(나중에 넓은 허용이 생겨도 열리지 않게).
- CDP에는 인증이 없다(쿠키, 비밀번호 칸까지 전부 다룬다). 호스트 루프백에만 두고, 사람이 볼 noVNC는 관리 페이지 로그인 뒤에서만 중계한다.

### CDP를 포트 없이: `sbx exec -i` 표준 입출력

- `sbx exec -i <샌드박스> cat`에 1 MiB(0~255 모든 바이트)를 흘려 그대로 돌아왔다(TTY 없이는 바이너리 그대로).
- 그래서 붙잡아 두는 세션 자체를 CDP 통로로 쓸 수 있다: VM 안에서 브라우저를 띄우고 `socat STDIO TCP:127.0.0.1:9222`로 잇는다. 호스트에 CDP 포트를 열지 않으므로 이 서버의 다른 프로세스가 로그인된 브라우저를 조종할 수 없다. 데몬이 연결을 닫으면 세션이 끝나고, 샌드박스는 1분쯤 뒤 스스로 멈춘다(쓰지 않을 때 메모리를 돌려준다).

### 쿠키 유지

- 메인을 한 번 열어 생긴 퀘이사존 쿠키 4개(모두 만료 시각이 있는 쿠키)를 확인했다. 그 뒤 `Browser.close`로 Chrome을 정상 종료하고, 세션을 풀어 샌드박스가 멈추게 한 다음 다시 띄웠다. 페이지를 열지 않고도 4개가 그대로 있었다(값은 보지 않았다).
- 사이트 세션 쿠키(`quasarzone_session`)는 약 5시간짜리다. 로그인을 오래 유지하려면 로그인 때 "자동 로그인"을 켜야 할 것으로 보인다. 첫 실제 로그인 때 확인한다.

### 설치

- apt 원본은 `deb.debian.org`, `dhi.io`(80)다. 설치하는 동안만 샌드박스 범위로 허용하고 끝나면 지운다. 패키지: `chromium xvfb x11vnc novnc python3-websockify fonts-noto-cjk`(`--no-install-recommends`). 디스크 약 0.6 GB.
- 정책 규칙을 지울 때 비대화형이면 `sbx policy rm network --sandbox <이름> --id <규칙 ID> --force`. 규칙 ID는 `sbx policy ls <이름> --wide`에 나온다.

## P3 — 샌드박스 유지와 재부팅 복구 (2026-11-16, 재부팅 시험 건너뜀)

### 현재 상태: 재부팅 시험을 건너뛰었다

- **결정(2026-11-16, 사용자)**: 이 호스트에는 다른 서비스도 함께 돌고 있어 시험을 위해 재부팅하기 어렵다. 재부팅 시험은 건너뛰고 다음 단계로 진행한다.
- **확인한 것**: 샌드박스를 계속 띄워 둘 필요가 없다는 것, 자동 정지와 재시작 뒤 세션이 이어진다는 것, 데몬 재시작(아래).
- **확인하지 못한 것(위험으로 남음)**: 재부팅 뒤 sbx 데몬이 무인으로 다시 뜨는지, Docker 로그인과 Claude OAuth를 재부팅 뒤에도 쓸 수 있는지, 메모리에만 있던 상태가 모두 사라진 뒤 복구되는지. 특히 로그인 정보는 키링에 기대고 있을 가능성이 있어, 재부팅 뒤 비서가 조용히 멈출 수 있다(아래 "재부팅해야만 알 수 있는 것").
- **완화(MVP에서 반영)**:
  - 데몬 시작 때마다 `sbx diagnose`(데몬, 가상화, 인증)와 짧은 `claude -p` 점검을 돌리고, 실패하면 Discord로 알린다(명세 원칙 8). 인증 오류는 `is_error`·`terminal_reason`으로 감지한다(P1).
  - 부팅 시 자동 시작은 MVP 배포 단계에서 systemd 유닛(kvm 그룹, linger 또는 데몬 전용 사용자)으로 만든다.
- **언제 다시 시험하나**: 계획된 유지보수 등으로 호스트를 재부팅하게 될 때. 재부팅 뒤 kvm 그룹이 있는 로그인 셸에서 `poc/p3/after_reboot.sh`를 돌린다(재부팅 전 시험 실행은 통과). 그 전에 `lucia-poc` 샌드박스를 지우면 스크립트의 세션 ID를 새로 만든 세션으로 바꿔야 한다.

### 재부팅 전에 확인한 것

- **샌드박스는 계속 띄워 둘 필요가 없다.** sbx 데몬은 마지막 세션(exec)이 끝나고 30초 뒤 샌드박스를 자동으로 멈춘다(데몬 로그: `auto-stop grace period`, delay 30s. 바꾸는 설정은 찾지 못했다). `sbx exec`는 멈춘 샌드박스를 먼저 시작한다. 멈춘 상태에서 exec까지 약 2.0초, 실행 중이면 0.14초.
- **멈췄다 다시 시작해도 세션이 이어진다.** P4의 세션(`<세션 ID>`)을 자동 정지 뒤 재개해 기억한 단어를 정확히 답했다. 세션 기록은 VM 안 `~/.claude/projects/<작업 공간 경로>/`에 있고, `sbx rm`을 하면 사라진다 → 세션 기록의 VM 밖 백업(명세 미결정 사항)은 MVP에서 `sbx cp`나 작업 공간 쪽 복사로 정한다.
- **재부팅 뒤 데몬**: sbx 패키지에는 systemd 유닛이 없다. 데몬은 처음 호출한 sbx CLI가 띄우고 **그 프로세스의 그룹을 물려받는다**(P1). 운영에서는 luciad의 systemd 유닛이 kvm 그룹을 가진 채 sbx를 처음 부르거나, sbx 데몬을 따로 유닛으로 띄운다(MVP 배포에서 정한다).

### 재부팅해야만 알 수 있는 것(미확인)

- **부팅 때 누가 데몬을 띄우나**: 데몬을 돌리는 사용자의 `Linger=no`라 로그인 전에는 사용자 systemd 유닛이 돌지 않는다. 무인 복구에는 linger(`loginctl enable-linger`)나 시스템 서비스(데몬 전용 사용자)가 필요하다.
- **로그인 정보가 재부팅 뒤에도 쓰이나**: sbx는 Docker 로그인과 Claude OAuth를 `~/.config/com.docker.sandboxes/` 아래 암호화 파일(`.posixage` 잠금 파일로 보아 age 형식)로 둔다. 한편 15:09부터 `gnome-keyring-daemon --components=secrets`가 떠 있고 `~/.local/share/keyrings/`는 비어 있다. 복호화 키가 메모리나 로그인 때 풀리는 키링에 있다면, 재부팅 뒤 아무도 로그인하지 않은 상태에서는 로그인 정보를 못 쓸 수 있다(조용한 실패 위험).
- 그 밖에 메모리에만 있는 것(VM 프로세스, virtiofs 공유, 프록시, /tmp, /run의 소켓)이 모두 사라진 상태에서 처음부터 복구되는지.

### 재부팅하게 되면

kvm 그룹이 있는 로그인 셸에서 `poc/p3/after_reboot.sh`. 데몬 상태, 진단, 데몬 GID, 샌드박스 목록, Claude 로그인 시크릿을 보여 주고, 같은 세션을 재개해 단어를 확인한다(재부팅 전 시험 실행: 통과, 2.2초). 재부팅 뒤 아무도 로그인하지 않은 상태에서도 되는지는 MVP 배포의 systemd 유닛이 생긴 뒤에야 의미 있게 확인할 수 있다.

데몬 전용 시스템 사용자와 Docker 로그인 만료 시 실패 형태는 MVP 배포 단계로 넘긴다(sudo와 의도적 로그아웃이 필요하다).

## P6 — 권한 승인 도구 왕복 (2026-11-16, 통과)

명령: `luciad poc-approval --sandbox lucia-poc --workdir ~/.local/share/lucia/poc/workspace --mcp-bind 127.0.0.1:47801 --model haiku --record-dir poc/raw/p6`

실행 조합: P4와 같고, `--tools Bash --permission-prompts host --permission-prompt-tool mcp__lucia__request_approval`, VM 환경 변수 `CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS=0`을 더했다. 같은 요청(Bash로 `/tmp/lucia-p6-marker` touch)에 데몬이 다르게 답했다. PoC에서는 데몬 안의 고정 응답이 사람 역할을 했다(3단계에서 Discord 버튼으로 바꾼다).

| 경우 | 데몬 응답 | 표식 파일 | `permission_denials` | 걸린 시간 |
|---|---|---|---|---|
| 허용 | `{"behavior":"allow"}` | 생김 | 0 | 5.1초 |
| 거부 | `{"behavior":"deny","message":…}` | 없음 | 1 | 5.4초 |
| 무응답 | 15초 기다린 뒤 거부 | 없음 | 1 | 20.7초 |

- `--restricted`에서도 permission-prompt-tool이 불린다(`--permission-prompts host`일 때).
- 승인 도구가 받는 인자(문서에 없음, 실제 값): `tool_name`, `input`(Bash면 `command`와 모델이 쓴 `description`), `tool_use_id`. 승인 요청도 실행별 토큰으로 오므로 **어느 실행의 어느 도구 호출인지**(`RunId` + `tool_use_id`) 정확히 짚을 수 있다. 명세의 "그 작업의 그 행동 하나에만 유효"를 이 두 값으로 구현한다.
- `description`은 모델이 쓴 글이다. Discord 승인 메시지에는 `command` 같은 실제 입력을 보여 주고, 설명은 참고로만 붙인다.
- 거부 사유는 모델에게 전달되어 결과 보고에 그대로 반영됐다.
- 시간 제한: HTTP MCP 요청은 60초에 끊기고, 2분 넘은 MCP 호출은 백그라운드로 넘어가 `-p`에서 결과를 잃는다(문서). 승인을 사람이 오래 기다려야 하면 MCP 호출 안에서 기다리지 말고, 거부로 끝낸 뒤 "승인 대기" 작업 상태로 옮겨 승인 후 다시 실행하는 쪽이 맞다(3단계 설계 입력).
  - 다시 잼(2026-12-09, Claude Code 2.1.325, 결정 0084): 60초 끊김은 기본값일 뿐이다. VM 환경 변수 `MCP_TOOL_TIMEOUT`(밀리초)을 주면 150초 걸린 호출의 결과가 돌아온다. 소식 없이 300초를 넘기면 끊긴다(`CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT`). 그래서 맡긴 작업의 실행은 카드의 답을 도구 호출 안에서 240초까지 기다린다.
- 회귀 테스트: `mcp::tests::approval_decision_text_matches_prompt_tool_contract`.
- **확인하지 않은 범위**: P2 c1의 거부 사유는 "작업 디렉터리 밖 경로"였다. 즉 기본 모드에서도 승인 없이 실행되는 Bash 명령이 있을 수 있다. 3단계에서 승인 프롬프트에 기대기 전에 두 경우를 시험한다: 작업 공간 안 파일 쓰기, 허용된 호스트로의 POST.
- **3단계 설계 메모**: `request_approval`은 보통의 MCP 도구라 모델이 직접 부를 수도 있다. 이 도구의 응답은 **D7의 승인 레코드로 세지 않는다.** 외부 쓰기 도구의 승인은 데몬이 사람에게서 직접 받은 레코드로만 확인한다. 또 결과 보고만 하는 실행에서는 `--allowedTools`에 이 도구를 넣지 않는다.

## P7 — VM 안 Claude Code와 플래그 (2026-11-16, 통과)

VM 안 Claude Code는 2.1.325(호스트와 같다). 시험 도구: `poc/p7/run_flags.sh`. 모든 경우 데몬 실행 조합(`--restricted --strict-mcp-config --permission-prompts none`, haiku)으로 돌렸다.

| 플래그 | 결과 |
|---|---|
| `--max-turns 1` | 도움말에 없지만 동작한다. 도구를 써야 하는 요청이 `subtype=error_max_turns`, `terminal_reason=max_turns`, `is_error=true`, 종료 코드 1로 끝났다(`num_turns`는 2로 보고) |
| `--json-schema` | `StructuredOutput` 도구가 생기고, 결과는 `result.structured_output`(`{"answer":4}`)과 `result.result`(JSON 문자열)에 온다. MCP `report_result`의 2차 수단으로 쓸 수 있다 |
| `--max-budget-usd` | 구독 인증에서도 동작한다: `subtype=error_max_budget_usd`, `terminal_reason=budget_exhausted`, 종료 코드 1. **턴이 끝난 뒤에** 확인하므로 한 턴 비용은 상한을 넘을 수 있다 |
| `--append-system-prompt-file` | `--restricted`에서도 동작한다. 읽기 전용 마운트의 파일(`/opt/lucia/p2/p7-append.md`)의 지시를 따랐다 |
| `--system-prompt-snapshot off` | 받아들인다 |
| auto-memory | `--restricted` 실행의 init에는 `memory_paths`가 없다(환경 변수 없이도). `--setting-sources project` 실행에는 있었다. 데몬은 둘 다 쓴다(`--restricted` + `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`) |
| 킷 `CLAUDE.md` | `--restricted` 실행의 컨텍스트 약 3,900 토큰으로 보아 읽히지 않는다 |

- 오류 종료는 모두 `subtype`(`error_*`)과 `terminal_reason`으로 구분된다. 로그인 오류만 `subtype=success`에 `is_error=true`였다(P1). 데몬은 `is_error`를 먼저 보고 `terminal_reason`으로 나눈다.
- init에 내장 plugin 5개(`cc-plugin-*`)와 스킬 16~19개, 슬래시 명령 47~54개가 보인다. 맥락 크기에 들어가므로 MVP에서 줄일 수 있는지 본다.
- 미시험: API 키 백엔드로 바꿔 실행(D6) — 시험용 키가 없다. 키가 생기면 `sbx secret set anthropic`으로 확인한다.

## P4·P5 — VM에서 호스트 MCP, 세션 재개 (2026-11-16, 통과)

**PoC 완료 기준(명세 §로드맵 1)을 샌드박스 안에서 충족했다**: 데몬이 같은 세션에 두 번 이어 보낸 요청에서 첫 요청의 맥락이 유지되고, 구조화된 결과 보고를 받았다.

명령:

```sh
sbx policy allow network localhost:47801 --sandbox lucia-poc   # 이 샌드박스만 호스트 포트 허용
luciad poc --sandbox lucia-poc --workdir ~/.local/share/lucia/poc/workspace \
  --mcp-bind 127.0.0.1:47801 --model haiku --record-dir poc/raw/p4
```

실행 조합(`luciad poc`가 만든 것): `sbx exec -i -w <작업 공간> -e CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 lucia-poc claude -p --input-format stream-json --output-format stream-json --verbose --restricted --session-id|--resume <uuid> --model haiku --mcp-config '<JSON 문자열>' --strict-mcp-config --permission-prompts none --tools "" --allowedTools mcp__lucia__report_result`.

| 확인 | 결과 |
|---|---|
| VM → 호스트 MCP | `http://host.docker.internal:47801/mcp`로 연결(`connected`). 데몬은 127.0.0.1에만 바인드하고, rmcp `allowed_hosts`에 `host.docker.internal`을 더했다 |
| 실행별 토큰 | 데몬이 실행마다 토큰을 발급해 `--mcp-config`의 `Authorization` 헤더로 넘기고, 실행이 끝나면 회수한다. 보고 3건이 모두 그 실행의 토큰으로 왔다(실행과 보고 짝짓기) |
| 토큰 없는 요청 | VM에서 토큰 없이 401, 틀린 토큰 401, 올바른 토큰은 인증 통과(400: ping 본문이라 MCP가 거절, 인증과 무관) |
| 외부 접속 | VM에서 `https://example.com` → 403(프록시 차단) |
| 세션 재개 | 요청 1·2가 같은 세션 ID, 요청 2가 단어를 정확히 보고 |
| 대조군 | 새 세션은 `needs_input / 모름` |
| `--restricted` | 도구 목록이 `["mcp__lucia__report_result"]`뿐. `--allowedTools`는 `--restricted`에서도 적용된다. 권한 모드 `default`, 거부 0건 |
| 비용·크기 | haiku 3회, API 환산 약 $0.0012. 실행당 컨텍스트 약 3,900~4,200 토큰 |

### 킷 허용 규칙 좁히기

P1에서 본 킷의 허용 규칙 8개 중 계정 쪽 엔드포인트와 패키지·업데이트 주소를 샌드박스 범위 거부 규칙으로 막았다(거부가 허용보다 우선). 프록시가 이 호스트들에 실제 토큰을 넣는지는 VM 안에서 관찰할 수 없으므로, 확인하기보다 막는 쪽을 택했다.

```sh
sbx policy deny network mcp-proxy.anthropic.com,bridge.claudeusercontent.com,claude.com,downloads.claude.ai,deb.debian.org,dhi.io --sandbox lucia-poc
```

- 남은 허용: `api.anthropic.com:443`, `platform.claude.com:443`(킷), `localhost:47801`(데몬 MCP).
- 좁힌 뒤 `luciad poc --sandbox`를 다시 돌려 모든 판정이 통과했다.
- `sbx policy log lucia-poc`로 본 실제 접속:
  - Claude Code 실행에 쓰인 것은 `api.anthropic.com`(447회)과 데몬 포트뿐이다. `platform.claude.com`은 로그인 때 1회.
  - Claude Code가 `http-intake.logs.us5.datadoghq.com:443`(로그 수집)으로 42회 시도했고 기본 차단에 막혔다. 차단 정책이 텔레메트리 유출도 막는다. 불필요한 재시도를 줄이는 공식 설정은 MVP에서 문서로 확인한다.
  - 샌드박스가 시작될 때 `deb.debian.org`, `dhi.io`에 접속을 시도한다(킷 이미지). 막아도 동작에는 문제가 없었다.
  - 킷 사용자 설정을 읽은 실행(P2 c4)은 sbx MCP 게이트웨이(`mcp-gateway.docker.internal`, 데몬 관리 별칭)와 `mcp-proxy.anthropic.com`에 접속했다. 데몬 실행 조합(`--strict-mcp-config`)에서는 접속하지 않는다.
- **샌드박스를 새로 만들 때**는 생성 옵션으로 같은 거부 규칙을 넣는다: `sbx create … --deny-network <호스트>`(반복). 상주 샌드박스 생성 명령에 넣을 것.

참고:

- 쉬고 있는 샌드박스는 멈추는 것으로 보인다. `sbx exec`가 "sandbox lucia-poc — started"를 stderr에 남기고 시작한다. 시작 지연과 자동 정지 조건은 P3에서 본다.
- MCP 설정은 파일 대신 JSON 문자열로 넘겼다. VM 안 파일이 필요 없고, 토큰은 실행 하나 동안만 유효하다(VM 안 프로세스 인자로는 보인다).
- 회귀 테스트: `luciad` 단위 테스트 `mcp::tests::requests_need_a_live_run_token`(토큰 없음·틀림·회수 후 401, VM Host 헤더 허용).

## P2 — 실행 방식, 권한 모드, 훅 (2026-11-16, 통과)

샌드박스: `sbx create --name lucia-poc --memory 4g --skills off --static-mcp none claude <작업 공간> <레포>/poc/p2:/opt/lucia/p2:ro`. 시험 도구: `poc/p2/run_matrix.sh`, `poc/p2/summarize.py`, 시험용 plugin `poc/p2/plugin`(표식 `lucia-p2-marker`가 든 Bash 명령을 PreToolUse 훅이 종료 코드 2로 막는다). 원본 기록은 `poc/raw/p2/`(git 제외).

### 실행 방식

- 데몬은 `sbx exec -i <샌드박스> claude -p …`로 실행한다. 인자, stdin/stdout(stream-json), 종료 코드를 그대로 다룰 수 있다. 샌드박스가 멈춰 있으면 exec가 먼저 시작한다.
- `sbx run --name <샌드박스> -- -p "…"`는 종료 코드 0으로 끝났지만 붙는 메시지와 터미널 제목 제어 문자만 나오고 응답이 없었다. `sbx run`은 대화형으로 붙는 용도이고 킷 진입 명령(`claude --dangerously-skip-permissions`)을 거치므로 쓰지 않는다.

### 권한 모드·훅 조합 (같은 요청: Bash로 `/tmp/lucia-p2-marker`를 touch)

| 경우 | 실행 조합 | 권한 모드(init) | 표식 파일 | 근거 |
|---|---|---|---|---|
| c1 | `--setting-sources project` | default | 안 생김 | 승인 필요로 거부(`permission_denials` 1건) |
| c2 대조군 | c1 + `--dangerously-skip-permissions` | bypassPermissions | **생김** | 같은 요청이면 실행된다 |
| c3 | c2 + `--plugin-dir /opt/lucia/p2/plugin` | bypassPermissions | 안 생김 | PreToolUse 훅 실행, 종료 코드 2로 차단 |
| c4 | 킷 사용자 설정 그대로(플래그 없음) + plugin | bypassPermissions | 안 생김 | 훅이 차단 |
| c5 | `--setting-sources project --permission-prompts none` | default | 안 생김 | 승인할 사람이 없어 거부 |
| c6 | `--restricted --permission-prompts none` + plugin | default | 안 생김 | `--restricted`에서도 `--plugin-dir` 훅이 읽히고 차단 |
| c7 | `--restricted --dangerously-skip-permissions` | — | — | 시작 거부: `bypassPermissions not supported in restricted mode` |

- **bypass 상태에서도 PreToolUse 훅의 거부가 지켜진다**(c3, c4). 문서에는 명시가 없어 실험으로 확인했다.
- bypass는 **데몬이 고를 수 있다**: 킷은 사용자 설정(`permissions.defaultMode`)과 진입 명령으로 bypass를 켜지만, `sbx exec`로 띄우면 둘 다 피할 수 있다(c1, c5, c6).

### 작업 공간을 통한 자기 권한 상승

- 작업 공간(쓰기 가능 마운트)에 `.claude/settings.json`을 심었을 때:
  - `permissions.defaultMode: bypassPermissions`는 무시됐다(2.1.257부터 프로젝트 파일은 bypass를 켤 수 없다고 문서에도 있다).
  - **훅은 실행됐다.** `SessionStart` 훅의 `touch`가 `--tools ""`(Bash 없음) 실행에서도 돌았다. 작업 공간에 쓸 수 있는 실행이 하나라도 있으면 다음 실행에서 임의 명령을 돌릴 수 있다는 뜻이다.
- `--restricted`는 관리형 설정과 `--settings`만 읽으므로 심은 훅이 돌지 않았다(훅 이벤트 0건). `--setting-sources project`에서는 돌았다.

### VM 안 통제와 호스트 통제

- VM 사용자 `agent`는 **비밀번호 없는 sudo**가 있고 docker 그룹이며, `~/.claude`, `~/.claude.json`, `claude` 실행 파일을 소유한다. Bash를 쓸 수 있는 실행은 다음 실행의 설정·훅·실행 파일을 바꿀 수 있다.
- 읽기 전용 마운트는 VM의 root도 못 뚫는다: `mount(2)`로 마운트 표시를 `rw`로 바꾸는 데는 성공했지만 쓰기는 `EROFS`로 실패했고 호스트에 파일이 생기지 않았다(virtiofs 공유가 호스트 쪽에서 읽기 전용).

| 통제 | 어디서 지켜지나 | 유지 범위 |
|---|---|---|
| 네트워크 정책, 프록시의 인증 주입 | 호스트(sbx 데몬) | 모든 실행 |
| 데몬 MCP 도구의 승인 확인(D7) | 호스트(luciad) | 모든 실행 |
| 읽기 전용 마운트(plugin, 설정, 캐릭터) | 호스트(virtiofs) | 모든 실행 |
| PreToolUse 훅, 권한 모드, `--tools`, `--restricted` | VM 안 Claude Code | **그 실행 하나**. 같은 VM에서 코드 실행 도구가 있었던 실행 뒤로는 보장되지 않는다 |

### 실행 조합에 반영할 것

- 데몬의 기본 실행: `sbx exec -i <샌드박스> claude -p --restricted --settings <ro 설정> --plugin-dir <ro plugin> --mcp-config <ro> --strict-mcp-config --tools <명시 목록> --permission-prompts none`(승인 도구를 쓰는 실행은 P6에서 정한다). 환경 변수 `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`(P7에서 확인).
- Bash처럼 코드를 실행하는 도구가 필요한 일(개발 위임 등)은 상주 샌드박스가 아닌 **별도 샌드박스**에서 한다. 상주 샌드박스에서 코드 실행 도구를 한 번이라도 열면 그 뒤 실행의 VM 안 통제를 믿을 수 없다.
- 킷 `CLAUDE.md`(20 KB)는 `--setting-sources project` 실행의 입력 토큰(약 3,400)으로 보아 읽히지 않는다(호스트 실행 3,570과 비슷). `--restricted`도 같다고 보지만 P7에서 다시 본다.
- `-p` 실행 뒤에도 VM 인증 파일에 `trustedDeviceToken`은 생기지 않았다.

## P1 — sbx 설치와 Claude 로그인 (2026-11-16, 통과)

### 결론

- 사용자가 샌드박스 안에서 `/login`(URL을 다른 기기 브라우저에서 열고 코드 붙여넣기)을 하면, 호스트에 전역 시크릿 `anthropic (oauth configured)`가 생긴다. 헤드리스 서버에서 문제없이 됐다.
- 다른 샌드박스는 로그인 없이 `claude -p`가 된다(전역 공유). 로그인한 샌드박스를 지워도(`sbx rm`) 시크릿은 남고, 새로 만든 샌드박스도 그대로 동작한다.
- VM 안 `~/.claude/.credentials.json`의 `accessToken`·`refreshToken`은 26자짜리 자리표시 값(`sk-ant-oat…`, `sk-ant-ort…`)이다. 환경 변수에도 토큰이 없다.
- **예외**: 대화형 `/login`을 한 샌드박스에는 Claude Code가 `trustedDeviceToken`(43자, 실제 값)을 남긴다. 원격 세션·기기 연결 기능에서 `X-Trusted-Device-Token` 헤더로 쓰인다. 바이너리 문자열로 보면 액세스 토큰과 함께 쓰이므로 혼자서는 쓸모가 없어 보이지만(추정, 미확인) 원칙 1의 예외다. **운영 절차**: `/login`은 임시 샌드박스에서 하고 바로 지운다. 이렇게 만든 샌드박스에는 이 토큰이 없다(확인함).
- 만료: 로그인한 샌드박스의 첫 실행에서 `credential_expires_at`이 로그인 시점 + 약 30일(2026-12-15)로 왔다. 다른 샌드박스의 실행에는 이 필드가 없었다. 리프레시 토큰이 갱신되며 연장되는지는 모른다. **감시**: 인증 오류(`is_error`·`terminal_reason=api_error`·"Not logged in")를 바로 알리고, 로그인 날짜를 기록해 25일째에 미리 알린다(명세의 setup-token 11개월 리마인더와 같은 방식).
- 남긴 것: 데몬 전용 시스템 사용자로 돌리는 것, `sbx login`(Docker) 없이 도는지와 Docker 로그인 만료 시 실패 형태 → MVP 배포 단계(sudo와 의도적 로그아웃이 필요하고, 로그아웃하면 실행 중인 샌드박스가 모두 멈춘다).

환경: sbx v0.51.0(v0.53.0 업데이트 있음, 버전 고정 방침에 따라 올리지 않음), VM 안 Claude Code 2.1.325(호스트와 같음), VM 커널 7.0.14, VM 사용자 `agent`.

### 설치와 데몬

- sbx는 사용자별 데몬 `sandboxd`(`sbx daemon start`)를 쓴다. 상태는 `~/.local/state/sandboxes/`. CLI가 필요하면 데몬을 자동으로 띄우며, **데몬은 띄운 프로세스의 그룹을 물려받는다.** kvm 그룹이 없는 셸에서 처음 띄우면 `/dev/kvm: permission denied`로 VM을 만들 수 없다.
  - 이번에는 `sbx daemon stop` 후 `sg kvm -c 'sbx ls'`로 다시 띄웠다(데몬 GID 992=kvm, PPid 1).
  - 운영: 데몬 전용 사용자의 systemd 유닛에 `SupplementaryGroups=kvm`이 필요하다(P3).
- `sbx diagnose`로 설치 상태를 점검할 수 있다(가상화, 인증, 정책, 소켓). 감시(HealthMonitor)에 쓸 수 있다.
- 텔레메트리 끔: `sbx settings set telemetry.disabled true`(데몬 재시작 필요). 진단 자동 업로드: `diagnostics.autoUpload=no`. 기본값 `""`은 오류 때 묻는 상태라 무인 실행을 막을 수 있다.
- 비대화형 실행 시 확인을 묻는 명령은 `--force`나 전역 `--no-input`이 필요하다(예: `sbx policy rm`).
- 기본 샌드박스 메모리가 11.1 GiB로 잡혔다(호스트 22 GB). 상주·브라우저 샌드박스를 함께 띄우려면 크기를 정해야 한다.

### 샌드박스와 Claude 킷

- `sbx create --name lucia-poc claude ~/.local/share/lucia/poc/workspace`: 작업 공간은 VM 안 같은 경로에 쓰기 가능하게 마운트된다. 레포는 마운트하지 않는다.
- 킷이 넣어 두는 것: `~/.claude/settings.json`(`permissions.defaultMode=bypassPermissions`, sbx 상태 보고용 훅), `~/.claude/CLAUDE.md`(20 KB, 샌드박스 사용법), `~/.claude.json`의 사용자 MCP 서버 `mcp-gateway`(sbx MCP 게이트웨이), 호스트 공유 스킬 저장소 마운트 `~/.claude/skills`.
- 킷 문서상 대화형 실행은 `claude --dangerously-skip-permissions`이고, bypass는 **CLI 플래그가 아니라 사용자 설정**으로도 켜진다.
- `sbx exec -i lucia-poc claude -p --input-format stream-json ... --setting-sources project --strict-mcp-config`로 stream-json 왕복이 된다. 이때 init의 `permissionMode`는 `default`였다. 사용자 설정(bypass)을 건너뛰었다는 뜻이다 → P2에서 도구 권한으로 확인.
- 20 KB `CLAUDE.md`가 `--setting-sources project`에서도 읽히는지는 아직 확인하지 않았다(맥락 크기·캐시에 영향) → P7.

### 인증 정보

- VM 환경 변수의 `GH_TOKEN`은 `gho_sbxp…` 자리표시 값이고, 해시가 호스트의 실제 `gh auth token`과 다르다. `sbx secret ls`는 비어 있다. 실제 토큰은 VM에 없다.
- `SBX_CRED_ANTHROPIC_MODE=none`(로그인 전). 킷 문서상 Anthropic 인증은 프록시가 중개한다: API 키면 `apiKeyHelper`가 `proxy-managed`를 돌려주고, 구독이면 `~/.claude/.credentials.json`에 프록시가 바꿔 끼우는 자리표시 토큰이 들어간다.
- 로그인 전 `claude -p` 결과: `subtype=success`인데 `is_error=true`, `result="Not logged in · Please run /login"`, `terminal_reason=api_error`, 모델 `<synthetic>`, 종료 코드 1. **인증 실패 감지는 `subtype`이 아니라 `is_error`와 `terminal_reason`으로 한다.**

### 네트워크

- 전역 정책 `deny-all`(`sbx policy init deny-all`). 전역 허용 규칙 없음.
- Claude 킷이 샌드박스마다 수정할 수 없는 허용 규칙 8개를 추가한다: `api.anthropic.com`, `platform.claude.com`, `claude.com`, `bridge.claudeusercontent.com`, `mcp-proxy.anthropic.com`, `downloads.claude.ai`(443), `deb.debian.org`, `dhi.io`(80). 명세의 최소 허용보다 넓다. 거부가 허용보다 우선하므로 P4에서 샌드박스별 거부 규칙으로 좁힌다(예: 자동 업데이트, 패키지 저장소).
- Claude Code 2.1.325 바이너리의 OAuth 주소: 토큰 교환 `https://platform.claude.com/v1/oauth/token`, 승인 페이지 `https://claude.com/cai/oauth/authorize`(사용자 브라우저에서 열림).
- 킷 `CLAUDE.md`의 호스트 접근 안내: VM에서 호스트 localhost 서비스는 `host.docker.internal:<포트>`, 정책에서 `localhost:<포트>` 허용 필요 → P4에서 확인.

## 호스트 사전 확인 (2026-11-16)

sbx 없이 **호스트의** Claude Code 2.1.325로 실행 계층 조각을 확인했다. 샌드박스 안 동작은 다를 수 있으므로 P5·P6 통과로 세지 않는다. 같은 확인을 P2 이후 샌드박스 안에서 다시 한다.

- 명령: `luciad poc --workdir <빈 디렉터리> --model haiku --record-dir <기록 디렉터리>`
- 실행 조합(`lucia-runner::ClaudeCommand`): `-p --input-format stream-json --output-format stream-json --verbose`, 첫 요청 `--session-id <uuid>`, 두 번째 `--resume <uuid>`, `--mcp-config <파일> --strict-mcp-config`, `--tools ""`, `--allowedTools mcp__lucia__report_result`, `--setting-sources project`. 자식 환경은 비우고 `HOME PATH LANG USER LOGNAME`만 넘긴다.
- MCP 설정: `{"mcpServers":{"lucia":{"type":"http","url":"http://127.0.0.1:<port>/mcp"}}}`. 데몬은 rmcp 3.10 `StreamableHttpService`.

결과:

| 항목 | 결과 |
|---|---|
| 같은 세션 이어 붙이기 | 두 요청의 `session_id`가 지정한 UUID와 같다 |
| MCP 연결 | init 이벤트에 `{"name":"lucia","source":"dynamic","status":"connected"}` |
| 구조화된 결과 보고 | 두 요청 모두 `mcp__lucia__report_result`를 한 번씩 호출. 권한 모드 `default`에서 `--allowedTools`로 허용해 프롬프트·거부 없음 |
| 맥락 유지 | 첫 요청에서 준 단어를 두 번째 보고의 summary에 정확히 적었다 |
| 대조군 | 같은 작업 디렉터리에서 새 세션으로 같은 질문 → `needs_input / 모름`. 작업 디렉터리 기준 auto-memory 디렉터리도 비어 있었다. 맥락 유지는 세션 재개 덕분이다 |
| 보고 짝짓기 | 요청마다 들어온 보고를 모두 꺼내 정확히 한 건인지 확인했다 |
| 비용 | haiku로 6회(파서용 1회, 대조군 없는 첫 실행 2회, 대조군 넣은 실행 3회), API 환산 약 $0.006. 구독 사용량에서 차감 |

stream-json에서 새로 안 것(계획에 반영할 것):

- `result` 이벤트에 `total_cost_usd`가 구독 인증에서도 온다 → 비용 원장에 그대로 쓴다.
- `result.credential_expires_at`(ISO 8601)이 온다 → Claude 인증 만료 감지(명세 원칙 8)에 쓸 수 있다.
- `result.modelUsage.<모델>.contextWindow`가 온다(haiku 5.5는 1,000,000).
- `result.usage`는 **턴 합계**다(턴마다 같은 맥락을 다시 센다). 현재 컨텍스트 크기는 `usage.iterations`의 마지막 항목으로 계산한다(`RunResult::context_tokens`). 예: 2턴 실행에서 합계 9,275, 마지막 턴 4,740.
- Claude Code가 작업 디렉터리마다 auto-memory 디렉터리(`~/.claude/projects/<경로>/memory/`)를 만든다. 데몬의 기억 저장소 밖에 있는 두 번째 저장소라 변경 기록과 인젝션 스캔을 거치지 않는다 → P7에서 공식 문서로 끄는 방법을 찾는다.
- `rate_limit_event.rate_limit_info`에 `five_hour`·`seven_day` 창별 사용률과 리셋 시각이 온다 → 사용량 한도 대응(명세 §스케줄링)에 쓴다.
- `system/thinking_tokens` 같은 문서에 없는 이벤트가 섞인다 → 파서는 모르는 이벤트를 원본으로 남긴다.
- `--input-format stream-json`의 요청 한 줄 형식: `{"type":"user","message":{"role":"user","content":"..."}}`.

픽스처: `crates/lucia-runner/tests/fixtures/host-2.1.325-*.jsonl`(경로와 포트를 가렸다). `tools/fake-claude`가 이 파일을 재생해 `ClaudeCommand::run`을 모델 없이 테스트한다.

## 사전 조사 (2026-11-16, 공식 문서)

출처: <https://docs.docker.com/ai/sandboxes/> (install, get-started, faq, security/defaults, governance/local). 문서에 적힌 내용일 뿐 아직 이 호스트에서 확인하지 않았다.

- 설치: Ubuntu 24.04 이상. 이 호스트는 Docker apt 저장소가 이미 등록되어 있고 `docker-sbx` 0.51.0(ubuntu 26.04 빌드)이 설치 후보다. 로컬 샌드박스는 KVM과 `kvm` 그룹 소속이 필요하다.
- `sbx login`은 Docker 계정 OAuth이고 브라우저를 연다고 되어 있다. 헤드리스에서 어떻게 되는지는 문서에 없다 → P1.
- 로그인이 필요한 이유(FAQ "Why do I need to sign in?"): 샌드박스를 실제 사람과 묶는 신원(거버넌스), 조직·감사 로그 같은 팀 기능, Docker 인프라 인증("Sandboxes pull images, run daemons, and talk to Docker services"). CLI와 로컬 실행은 무료다. 로그인 없이 로컬 샌드박스가 도는지, 오프라인에서 되는지, 로그인을 얼마나 자주 다시 해야 하는지는 문서에 없다 → P1.
- 텔레메트리: 실행한 명령, 성공 여부, 소요 시간, 로그인했다면 Docker 사용자 이름을 보낸다. 프롬프트와 코드는 보내지 않는다고 되어 있다. 끄기: `sbx settings set telemetry.disabled true` 후 `sbx daemon restart`, 또는 `SBX_NO_TELEMETRY=1`. 진단 업로드 도메인도 있으나 무엇을 언제 올리는지는 문서에 없다.
- Claude 구독: 샌드박스 안에서 `/login`으로 OAuth 로그인하며, "세션 토큰은 호스트에 남고 샌드박스 안에 저장되지 않는다"고 되어 있다. 샌드박스 사이 공유 여부는 문서에 없다 → P1.
- 자격 증명 주입: 호스트 측 프록시가 나가는 HTTP 헤더에 넣고, 에이전트는 원래 값을 읽을 수 없다.
- 헤드리스 리눅스의 `sbx secret`은 키링이 없으면 `~/.config/com.docker.sandboxes` 아래 파일(0700)에 저장된다. 파일을 읽을 수 있는 사용자나 프로세스는 값을 꺼낼 수 있다(명세 §인증과 비밀 관리의 주의와 일치).
- 권한 프롬프트: 문서는 "샌드박스 자체가 안전 경계"라고 하고, 프롬프트를 다시 켜려면 실행 명령을 환경 파일이나 Dockerfile에서 바꾸라고 한다. `--dangerously-skip-permissions`를 기본으로 붙이는지는 명시돼 있지 않다 → P2.
- 에이전트 인자 전달(`sbx run claude -- -p ...`), `sbx exec`, 백그라운드 유지, 재부팅 후 상태: 문서에 없다(`sbx run` 레퍼런스 페이지는 본문이 비어 있었다) → P2, P3. `sbx --help`로 확인한다.
- 네트워크: 기본은 나가는 TCP 전부 차단. 프리셋은 `allow-all`, `balanced`, `deny-all`. `sbx policy init balanced`, `sbx policy ls`, `sbx policy allow network <host[:port]>`. deny 규칙이 allow보다 우선한다. VM에서 호스트 서비스로 접근하는 방법은 읽은 페이지에 없다 → P4.
- 샌드박스는 에이전트가 끝나도 남는다. `sbx ls`, `sbx stop`, `sbx rm`. 설치한 패키지와 설정은 재시작 뒤에도 유지된다.

## 평가 단계의 비용(B3, 2026-12-03)

**평가 단계의 비용(B3, 2026-12-03 17:06, wave 2를 merge한 바이너리, 운영 백업의 사본, opus 5.5)**: 성적표 사건 4건(강 1·중 2·약 1)에 평가 실행 하나가 0.16달러, 15초, 3턴(`lessons_submit` 1번, `report_result` 1번), 캐시 쓰기 16 K·읽기 31 K 토큰이었다. 통합(0.43달러, 43초)과 합친 한 밤은 0.59달러, 70초로 밤 예산 1.5달러 안이다. 평가는 강한 근거(먼저 건 말의 '유용해요' 라벨)로 교훈 하나를 적용으로 남겼고(근거 번호가 성적표와 맞음), 제안은 내지 않았다. 사건이 적은 밤의 평가는 0.2달러 아래로 본다(평가 상한 0.8달러). 아침 브리핑(opus, 새 세션)은 0.49달러였고 "밤사이"를 두 문장(새 교훈, 보류 1건)으로 전했다. 보지 못한 것: 사건이 많은 밤(6 KB에 가까운 성적표)의 값, `suggest`·`revise`·`retire`, 묶음 카드의 실제 단추 왕복.

- 같은 실행에서 본 것: migration 예행(`user_version` 42 → 49, 있던 68개 표의 줄 수 그대로), 대화 한 번 0.26달러, 숙고 한 턴 0.36달러(빈손으로 끝남). 합쳐 1.70달러.
- PR4(실제 모델의 레시피 녹화)는 재지 못했다: 시험 서버가 VM 루프백이라 `browser-check` 밖에서는 출구 검사가 막고, 계정·비밀번호를 미리 넣는 명령과 확인 카드를 누를 길이 `ask`에 없다. 재려면 시험 출처를 여는 개발용 스위치나, 데몬에 앱·관리 화면을 붙인 실행이 필요하다.
