# Lucia

홈서버에서 상시 구동하는 1인용 개인 비서 에이전트. Claude Code를 실행 엔진으로 쓰고, 그 바깥(기억, 스케줄, 상태, 알림, 승인)을 Rust 데몬 `luciad`가 맡는다.

## 먼저 읽을 문서

- `docs/spec.pdf`: 작업 명세(기준 문서). 이 호스트에는 poppler가 없어 Read 도구로 PDF를 바로 열 수 없으므로 `docs/spec.txt`(뽑아 둔 텍스트, 표 두 개는 맨 위에 다시 정리)를 읽는다. 시스템 구성도(2쪽)는 그림이라 텍스트에 없다.
- `docs/PLAN.md`: 개발 계획. 단계, PoC 실험, 미결정 사항 대응표.
- `docs/decisions/`: 확정된 결정. 계획과 다르게 가려면 여기에 기록을 남긴다.
- `poc/RESULTS.md`: PoC 실험 결과와 sbx 사전 조사.
- `docs/STATUS.md`: 구현 현황(기능과 권한 체계). 바깥 프로그램과의 사양: `docs/app-api.md`(전용 앱), `docs/bridge-api.md`(메신저 브리지), `docs/android-device-api.md`(안드로이드 기기), `docs/addon-api.md`(애드온).

## 레포 구조

- `crates/luciad`: 데몬 바이너리(tokio, SQLite 하나). Lucia의 도구는 `mcp.rs`·`tools.rs`(도구 표), 실행 조립은 `engine*`, 승인 카드는 `approvals*`, 관리 화면 데이터는 `admin/`, 접속 API는 `gateway*`, 애드온은 `addons/`, 브라우저·스크립트·Code mode는 `browser/`·`script/`·`repl/`.
- `crates/lucia-store`: 저장소(SQLite)와 마이그레이션(`migrations/NNNN_*.sql`).
- `crates/lucia-core`(플랫폼 중립 타입: 메시지, 작업 상태, 권한 등급), `crates/lucia-runner`(`claude -p` 실행, stream-json), `crates/lucia-channel`(Discord 어댑터와 공통 계약 시험), `crates/lucia-precheck`(모델 없는 사전 체크).
- `web/admin`: 관리 화면(정적 Svelte, 바이너리에 들어간다).
- `addons/`: 애드온 패키지(`echo` 시험용, `tossinvest` 토스증권)와 SDK(`addons/sdk/lucia_addon.py`, 데몬이 바이너리에 넣어 애드온에게 준다).
- `plugin/`: 상주 VM에 읽기 전용으로 마운트하는 Claude Code plugin(훅, 쉘 환경 파일, 스킬). 보호 영역.
- `character/character.md`: 캐릭터 본체(`--append-system-prompt-file`). 보호 영역.
- `tools/fake-claude`(기록된 stream-json 재생기), `tools/reference-clients`(브리지·안드로이드 기기 흉내, 개발용), `deploy/`(설치·샌드박스·Traefik), `poc/`.

## 명령

```sh
cargo build --workspace && cargo test --workspace && cargo clippy --workspace --all-targets && cargo fmt --all
# target은 /mnt/data/lucia-build/main/target의 심링크다(루트 디스크를 아끼려고 옮겼다. worktree를 만들면 빌드 전에
# /mnt/data/lucia-build/<이름>/target으로 심링크부터 건다). 에이전트 여럿이 함께 빌드할 때는 lucia-cargo-slot <명령>(~/.local/bin,
# 동시에 둘까지)으로 돌리고 CARGO_PROFILE_DEV_DEBUG=0을 쓴다(메모리).
# 운영 데몬은 systemd 사용자 서비스다(결정 0012): luciad.service(바이너리 ~/.local/lib/lucia/luciad)와
# lucia-sbx.service(sbx 데몬). 배포 = 관리 화면 빌드·시험 → 릴리스 빌드 → 운영 저장소 백업 → 설치 → 재시작
# (직전 바이너리는 luciad.prev로 남는다. 되돌리기: mv luciad.prev luciad 뒤 재시작):
deploy/install.sh
journalctl --user -u luciad -f        # 로그
systemctl --user restart luciad       # 재시작(VM은 멈추지 않는다)
# 데몬을 직접 띄우기(관리 페이지 http://<LAN 주소>:8780, Discord, 스케줄러). 운영 서비스가 MCP 포트(47810)와
# 브라우저 프록시 포트(47811)를 쥐므로, 운영 설정으로는 돌리지 않는다. 개발용 ask·briefing도 포트를 바꾼 개발 설정으로.
cargo run -p luciad -- run --config <개발용 설정>
# 관리 페이지 초기 비밀번호 링크(터미널에만 찍힌다. 사용자가 직접 실행한다)
cargo run -p luciad -- admin-setup
# 접속 API(자체 앱, 결정 0021·0043, 설명 docs/app-api.md): 설정 [gateway] bind(기본 꺼짐, 집 LAN·VPN 주소만). 토큰은 관리 페이지 "연결"에서.
# 외부 노출(결정 0043): 설정 [public](공개 주소·믿는 프록시, 기본 비어 있음). Traefik은 라벨 컨테이너로 잇는다: docker compose -f deploy/traefik/docker-compose.yml up -d.
# 데몬은 Traefik이나 운영 [public]을 스스로 바꾸지 않는다. 밖의 관리 페이지 로그인에는 집 안에서 켠 2단계 인증이 필요하다.
# 운영 점검(모델 호출 없음). 설정: ~/.config/lucia/lucia.toml(예시: deploy/lucia.example.toml)
cargo run -p luciad -- check
# Discord 서버 점검(결정 0024): 저장된 봇 토큰으로 REST만 읽는다(게이트웨이에 붙지 않아 운영 데몬과 함께 돌려도 된다).
# 봇이 들어간 서버·관리자 권한·메시지 내용 intent가 켜졌는지. 메시지 내용은 출력하지 않는다.
cargo run -p luciad -- discord-check
# 스크립트 샌드박스(결정 0025): 만들기(없을 때만, 네트워크 허용 없음) → 설정 [scripts] enabled = true → 점검.
# 점검은 모델·데몬 없이 실제 샌드박스에서 코드·도구 다리, 네트워크 막힘, 시간 초과 끝내기를 본다(운영과 함께 돌려도 된다).
# 개발 샌드박스: LUCIA_SCRIPT_SANDBOX=lucia-script-dev deploy/create-script-sandbox.sh (개발 설정의 [scripts] sandbox)
deploy/create-script-sandbox.sh
cargo run -p luciad -- script-check [--config <설정>]
# 개발용: Code mode 점검(결정 0070). 실제 실행기와 설정의 상주 샌드박스로 훅·셸·파일·시간 한도를 본다(모델 없음, 개발 설정으로).
cargo run -p luciad -- repl-check --config <개발 설정>
# 애드온(결정 0074, 사양 docs/addon-api.md): 데몬이 격리된 자식 프로세스(Landlock·seccomp)로 띄우는 바깥 서비스 기능 묶음.
# 패키지 점검: 실제 런처로 띄워 시작 인사·생존 확인(모델·네트워크·비밀 없음). --net --call <도구> --args '<JSON>'이면
# 출구 프록시를 띄워 선언한 호스트로 실제로 나가며 읽기 도구 하나를 부른다.
cargo run -p luciad -- addon check addons/echo
# 설치는 검토 대기로만 넣는다(켜지 않는다). 검토·도구 등급·설정·비밀·켜기는 관리 페이지 "애드온"에서.
# 데몬이 꺼져 있거나 개발 설정이면 addon confirm <id> <판> [--accept-declared] / addon enable|disable <id>.
cargo run -p luciad -- addon install <디렉터리|zip> --config <설정>
cargo run -p luciad -- addon list --config <설정>
# 멀티 에이전트(결정 0077): 등록부 보기와 에이전트 점검(모델 없음. --live면 인사 한 번 = 모델 사용, MCP를 이 명령 안에서 띄우므로
# 운영 데몬과 다른 [mcp] bind의 개발 설정으로). 둘 다 저장소를 열어 마이그레이션한다.
cargo run -p luciad -- agent list --config <설정>
cargo run -p luciad -- agent-check <id> [--live] --config <개발 설정>
# 애드온 격리 확인(PoC PA1): python3 poc/addons/run_probe.py target/debug/luciad <작업 디렉터리>
# 토스 애드온 시험(가짜 서버, 실제 API를 부르지 않는다):
#   PYTHONPATH=addons/sdk:addons/tossinvest python3 -m unittest discover -s addons/tossinvest/tests
# 상주 세션 기록을 지금 VM 밖으로 백업(데몬은 매일 04:00 루틴으로 한다)
cargo run -p luciad -- backup
# 상주 샌드박스 만들기(없을 때만)
deploy/create-sandbox.sh
# 브라우저 샌드박스 만들기(없을 때만, 결정 0006·0008). 만든 뒤 설정 [browser] enabled = true.
# 네트워크는 데몬 프록시 포트(기본 47811) 하나만 허용한다. 규칙만 다시 걸 때: --policy-only
deploy/create-browser-sandbox.sh
# Antigravity CLI 샌드박스 만들기(없을 때만, 결정 0077 단계 0·4): 하네스가 Antigravity CLI인 다른 에이전트가 나눠 쓰는 VM.
# 호스트가 agy를 받아(체크섬 확인) 넣고, Google 주소·데몬 MCP 포트만 연다. 만든 뒤 사용자가 한 번 로그인한다(끝에 명령이 찍힌다).
# 규칙만 다시: --policy-only, agy 새 판: --update. 개발: LUCIA_AGY_SANDBOX=lucia-agy-dev LUCIA_MCP_PORT=47820 (개발 설정 [agents] antigravity_sandbox)
deploy/create-agy-sandbox.sh
# 개발용: 브라우저 점검(프록시를 띄우고 내장 사이트 첫 페이지 한 번 + VM 안 시험 페이지로 로그인·조작·차단).
# 실제 계정으로는 로그인하지 않는다. 프록시 포트를 쓰므로 데몬과 같은 설정으로 동시에 돌리지 않는다.
# 개발 샌드박스: LUCIA_BROWSER_SANDBOX=<이름> LUCIA_BROWSER_PROXY_PORT=<포트> deploy/create-browser-sandbox.sh 로
# 만들고, 설정의 [browser] sandbox·proxy_bind를 그것에 맞춘다.
cargo run -p luciad -- browser-check [--config <설정>] [--skip-site]
# 좌표·iframe 부분만(결정 0023): LUCIA_BROWSER_CHECK_ONLY=frames cargo run -p luciad -- browser-check --config <개발 설정> --skip-site
# 로그인 폼 찾기만(결정 0080: 프레임·새 창·가려 둔 폼·섀도 DOM): LUCIA_BROWSER_CHECK_ONLY=forms 로 같은 명령
# 세션 지키기만(결정 0080 C3: 갈무리 → 브라우저 죽이기 → 되살리기, 세션 쿠키 수명): LUCIA_BROWSER_CHECK_ONLY=stash 로 같은 명령
# 로그인 레시피만(결정 0080 C2: 녹화 → 확인 카드 → 재생): LUCIA_BROWSER_CHECK_ONLY=recipe, 2단계 수단만(TOTP·메일 코드): LUCIA_BROWSER_CHECK_ONLY=otp
# (저장소·자격 증명은 임시 디렉터리에 두고 지운다. 브라우저를 여러 번 죽였다 띄운다)
# 개발용: 실제 샌드박스로 채팅 한 번·브리핑 한 번(모델 사용). 운영 서비스가 돌고 있어도 되게 개발용 상주
# 샌드박스(lucia-dev, MCP 포트 47820)와 개발용 설정(~/.config/lucia/lucia-dev.toml: 저장소·포트·샌드박스를
# 따로, 브라우저 끔)을 쓴다. 채팅이 작업을 맡기면(task_start) 그 작업도 이어 돌린다(결정 0014). 다른 에이전트에게
# 맡기면(agent_assign·agent_ask) 에이전트 줄과 에이전트의 말로 깨우기도 대화방이 조용해질 때까지 돌린다(결정 0077).
# 개발 샌드박스 만들기: LUCIA_SANDBOX=lucia-dev LUCIA_WORKSPACE=~/.local/share/lucia-dev/workspace \
#   LUCIA_MCP_PORT=47820 deploy/create-sandbox.sh
# 개발용 브라우저 샌드박스(lucia-browser-dev, 프록시 포트 47821, 개발 설정의 [browser]가 가리킨다):
#   LUCIA_BROWSER_SANDBOX=lucia-browser-dev LUCIA_BROWSER_PROXY_PORT=47821 deploy/create-browser-sandbox.sh
# 개발 샌드박스는 다 쓰면 멈춘다(호스트 메모리를 다른 서비스와 나눈다): sbx stop lucia-dev lucia-browser-dev lucia-script-dev lucia-agy-dev
cargo run -p luciad -- ask --config <개발용 설정> [--file <파일>]... "말"
# stdout 원본을 픽스처용으로 남기려면 LUCIA_RECORD_DIR=<디렉터리>(개발용만, 홈 경로·포트는 가린 뒤 넣는다)
cargo run -p luciad -- briefing --config <개발용 설정>
# 개발용: 내장 루틴 하나를 지금(daily_wrapup, periodic_check, retro, task:<작업 ID>, push:<작업 ID>, dev_cleanup,
# routine:<루틴 ID> — 반복 루틴 하나를 스크립트부터, 깨우면 Lucia까지, 결정 0025, ponder — 숙고 한 턴, 결정 0078 A2-라:
# 직접 깨움 하나를 넣고(글은 LUCIA_PONDER_WAKE) 모드·모으기를 건너뛰어 돌린 뒤 그 턴의 기록을 찍는다, dream — 꿈 한 밤,
# 결정 0079: "지금 꾸기"와 같이 모든 단계(되새김은 모델 사용)를 돌고 단계별 결과·비용·걸린 시간을 찍는다, coherence — 보내기 전
# 앞뒤 맞추기, 결정 0085: 사례 파일(JSON, 레포 밖, LUCIA_COHERENCE_CASES)의 사례마다 설정의 저장소에서 앞의 말을 찾고 판정기를
# 한 번 부른다(모델 사용). 운영 기록으로 볼 때는 운영 저장소를 sqlite3 -readonly로 떠 둔 사본을 가리키는 설정으로)
cargo run -p luciad -- routine --config <개발용 설정> daily_wrapup

# 실행 계층 확인: 같은 세션에 요청 두 번 + report_result 수신. 실제 모델을 부르므로 구독 사용량이 든다.
# 작업 디렉터리는 레포 밖의 빈 디렉터리를 쓴다.
cargo run -p luciad -- poc --workdir <빈 디렉터리> --model haiku [--record-dir <기록 디렉터리>]
```

테스트는 모델을 부르지 않는다. 실행 계층은 `tools/fake-claude`가 `crates/lucia-runner/tests/fixtures/`의 기록을 재생해 검증한다. 새 기록을 픽스처로 넣을 때는 홈 경로, 작업 디렉터리, 포트를 가린다.

## sbx(Docker Sandboxes) 다룰 때

- sbx는 사용자별 데몬(`sbx daemon start`)을 쓰고, **처음 호출한 sbx CLI가 데몬을 자동으로 띄우며 그 프로세스의 그룹을 물려받는다.** kvm 그룹이 없는 셸(예: 로그인 전에 시작한 Claude Code 세션)에서 처음 부르면 VM을 못 만든다. 그때는 `sbx daemon stop` 후 `sg kvm -c 'sbx ls'`로 다시 띄운다. 확인: `pgrep -x sbx`의 `/proc/<PID>/status` Gid가 kvm(992)인지.
- 비대화형으로 부를 때 확인을 묻는 명령은 `--force`나 `--no-input`이 필요하다.
- **호스트를 재부팅하지 않는다.** 이 서버에는 다른 서비스도 돌고 있어, P3(재부팅 복구) 시험은 건너뛰었다. 재부팅이 필요한 작업은 제안하지 말고, 사용자가 유지보수로 재부팅할 때 `poc/p3/after_reboot.sh`를 돌린다.
- PoC 샌드박스 `lucia-poc`의 세션을 그 스크립트가 쓴다(세션 ID와 단어는 레포에 올리지 않는 `poc/p3/.env`에 있다). 샌드박스를 지우면 그 파일의 값을 새로 만든 것으로 바꾼다.
- 개발 작업(결정 0020)은 작업마다 임시 샌드박스 `lucia-task-<작업>`을 만들고, 작업이 끝나면 데몬이 지운다. 이 이름의 샌드박스만 데몬이 지운다.
- 다른 에이전트의 자기 샌드박스는 `lucia-agent-<id>`(결정 0077). 관리 화면에서 그 에이전트를 지울 때만 데몬이 지운다(작업 공간은 먼저 압축해 둔다). 나눠 쓰는 에이전트는 상주 샌드박스에서 `/tmp`를 작업 디렉터리로 돈다.
- 개발용 샌드박스는 `lucia-dev`(상주, MCP 47820), `lucia-browser-dev`(브라우저, 프록시 47821), `lucia-script-dev`(스크립트), `lucia-agy-dev`(Antigravity CLI, MCP 47820)다. 운영 설정·포트와 겹치지 않는다. 다 쓰면 `sbx stop`으로 멈춘다.
- 스크립트 샌드박스는 `lucia-script`(`deploy/create-script-sandbox.sh`, 결정 0025). 허용 규칙은 데몬 출구 프록시 포트(`localhost:47812`) 하나다(결정 0058: 사람이 대화 중인 `code_run`만 통행증을 받아 나가고, 루틴·스킬 스크립트는 데몬 다리로만 닿는다). Lucia가 `lib_install`로 Python 패키지를 설치하는 동안만 데몬이 `pypi.org`·`files.pythonhosted.org`를 이 샌드박스에 열었다 닫는다(결정 0047). 설치한 패키지 말고는 안에 남길 것이 없어 다시 만들어도 된다(패키지는 Lucia가 다시 설치한다). sbx는 막힌 곳의 TCP 연결도 받아 두고 끊으므로, 막혔는지는 응답으로 본다(`luciad script-check`).
- 브라우저 샌드박스는 `lucia-browser`(`deploy/create-browser-sandbox.sh`). 로그인된 프로필(쿠키)이 들어 있으므로 함부로 `sbx rm`하지 않는다. 네트워크 규칙은 반드시 `--sandbox lucia-browser`로 건다(빼면 모든 샌드박스에 적용된다).
- 브라우저 출구는 데몬 SOCKS5 프록시 하나다(결정 0008). **sbx 정책에 `**`나 사이트 허용을 더하지 않는다**: sbx는 이름으로 풀린 사설 IP를 막지 못한다(PoC P8b). 갈 곳은 관리 페이지의 차단 목록으로 정한다. 상주 샌드박스 `lucia`에 브라우저 프록시 포트(47811)를 허용하지 않는다(로그인된 브라우저 출구가 된다). 출구 프록시 포트(47812)는 허용한다(결정 0059: 사람이 대화 중인 실행의 쉘이 통행증으로 나간다).
- Antigravity CLI 샌드박스는 `lucia-agy`(`deploy/create-agy-sandbox.sh`, 결정 0077 단계 0·4). **Google 로그인 토큰이 그 안 파일(`~/.gemini/antigravity-cli/antigravity-oauth-token`)에 있다**(사용자 결정 2026-12-04, "인증 정보는 호스트만"의 유일한 예외). 그래서 지킬 것:
  - 함부로 `sbx rm`하지 않는다. 다시 만들면 사용자가 다시 로그인해야 한다.
  - 토큰 파일 내용을 찍지 않는다.
  - 네트워크 허용은 스크립트의 Google 주소 넷, `www.googleapis.com`의 GET 경로 둘, 데몬 MCP 포트뿐이다. 다른 허용(`www.googleapis.com` 전체, `**`, 브라우저·출구 프록시 포트)을 더하지 않는다.
  - Antigravity 에이전트는 이 VM을 나눠 쓰기만 한다(자기 샌드박스 없음).
  - 데몬은 실행마다 `/tmp/lucia-run-<실행>`(지침 파일·MCP 설정, 실행별 토큰)을 만들고, 어떻게 끝나든 그 디렉터리를 cwd로 둔 프로세스를 끝낸 뒤 지운다.
- 상주 샌드박스는 `lucia`(`deploy/create-sandbox.sh`). 상주 세션 기록이 그 안에 있으므로 함부로 `sbx rm`하지 않는다. 사람이 대화 중인 실행은 이 VM에서 Bash 등 내장 도구를 쓴다(결정 0059). VM 안 통제(훅)는 그 실행에만 보장되므로(PoC P2) 지켜야 할 경계는 호스트(데몬 도구의 권한 검사, 출구 프록시, 승인 카드)에 둔다. 개발 시험은 운영 VM이 아니라 `lucia-dev`에서 한다.
- 실험 결과와 sbx 동작은 `poc/RESULTS.md`에 있다.

## 지켜야 할 것

- **보호 영역**: `plugin/hooks/`, plugin의 권한 설정, `character/`는 운영 중인 에이전트와 학습 루프가 고칠 수 없는 영역이다. 개발 중에도 사용자가 요청할 때만 바꾼다.
  - 사용자는 캐릭터 파일을 관리 페이지 "캐릭터" 화면에서 고친다(결정 0009). 그 화면은 레포의 `character/character.md`를 직접 고치고 변경 기록을 저장소에 남긴다. 그래서 git 작업 트리에 변경이 보일 수 있다. 사용자 변경이므로 되돌리지 않는다.
- **`character/character.md`는 파일 전체가 매 실행마다 모델에 들어간다**(`--append-system-prompt-file`). 관리용 메모나 주석을 넣지 않는다. 바뀌는 맥락(기억, 진행 상태)도 넣지 않는다. 그건 데몬이 요청 메시지 앞부분에 넣는다. v0는 중립 말투이고, 이름·말투·관계는 사용자가 정해 채운다(D5).
  - 이어 쓰는 상주 대화는 시스템 프롬프트를 압축될 때까지 기록해 둔 그대로 쓴다(`--system-prompt-snapshot` 기본 on). 그래서 캐릭터 변경은 다음 압축이나 새 세션부터 적용된다.
- **인증 정보는 호스트만 가진다**: 토큰, 비밀번호, API 키를 코드, 테스트 픽스처, 로그, PoC 기록에 넣지 않는다. 기록 전에 마스킹한다.
- **`claude --bare`를 쓰지 않는다**: 훅을 건너뛰고 구독 인증(OAuth)을 읽지 않는다.
- **sbx 명령은 공식 문서(<https://docs.docker.com/ai/sandboxes/>)나 `sbx --help`로 확인한 것만 쓴다**. 기억에 의존해 적지 않는다.
- **관리 화면은 정적 Svelte 빌드다**(`web/admin`, 결정 0061). 데몬(`crates/luciad/src/admin`)은 화면 데이터를 JSON으로 답하고(`spa.rs`, `derive.rs`), 빌드한 화면을 바이너리에 넣는다. 고칠 때 지킬 것:
  - **있던 기능과 글을 없애지 않는다**(결정 0041). `web/admin/tests`의 기능 보존(`parity.test.ts`, 기준 목록 `parity_baseline.txt`)·글 보존(`text.test.ts`)·접근성(`a11y.test.ts`) 시험이 지킨다. 기준 목록은 의도한 제거일 때만 고치고 결정 문서에 까닭을 적는다.
  - **화면(`src/pages`, `src/standalone`)은 부품(`src/ui`)만으로 짠다.** `class`·`style`·날 폼 요소를 쓰지 않는다(`lint.test.ts`). 짜는 법은 `web/admin/docs/pages.md`, 데몬이 주는 값은 `web/admin/docs/derived.md`.
  - 화면이 데몬의 값으로 이름·설명을 계산하지 않는다. 필요한 값은 `derive.rs`가 JSON에 싣는다. 데이터 꼴을 바꾸면 시험 데이터를 다시 만든다: `cargo test -p luciad write_ui_fixtures -- --ignored` 뒤 `web/admin`에서 `npm run types`.
  - 배치가 깨지지 않는지는 실제 브라우저로 본다: `web/admin/e2e/run.sh --sets stress,full,alt --shots`(가로 넘침·글자 겹침·CSP 위반), `web/admin/e2e/run.sh --flows`(로그인·폼 왕복).
  - 바깥 글은 글로만 넣는다(`{@html}` 금지, `escape.test.ts`). CSP는 `script-src 'self'`다(인라인 스크립트·스타일을 만들지 않는다).
  - 모습은 디자인 언어를 따른다(결정 0062, `web/admin/docs/design.md`): 색은 토큰으로만, 금색은 장식에만, 문양은 가장자리와 카드 뒤의 바탕에만(`mask`로 걸고 `::before`/`::after`나 `aria-hidden` 요소로 그린다. 움직이는 장식은 바탕의 꽃잎 `Petals` 하나뿐이다). 모습을 고칠 때는 개발 서버로 본다(`LUCIA_UI_DEV_PROXY`, 그 문서의 끝).
  - Node는 빌드·시험에만 쓴다(`deploy/build-ui.sh`가 `~/.local/opt/node/bin`이나 `LUCIA_NODE_BIN`에서 찾는다).
- **개발 설정은 운영과 자격 증명 디렉터리가 같다**: `~/.config/lucia/lucia-dev.toml`의 `credentials_dir`는 운영 것(운영 Discord 토큰 등)이다. 개발 데몬을 띄우거나 비밀을 넣는 시험은 `credentials_dir`를 빈 디렉터리로 바꾼 사본으로 한다. 같은 키로 토큰을 받는 서비스(토스증권: 클라이언트마다 토큰 하나)는 운영 토큰을 끊는다.
- **운영 저장소는 배포로만 마이그레이션한다**: `deploy/lucia.example.toml`의 `data_dir`·`credentials_dir`는 운영 경로다. 배포 전의 새 바이너리를 운영 경로를 가리키는 설정으로 돌리지 않는다(`check`도 저장소를 열어 마이그레이션한다. 2026-11-27 마이그레이션 0035가 이렇게 먼저 적용됐다). 운영에 적용된 마이그레이션은 고치지 않고 새 번호로 더한다.
- **특정 바깥 서비스를 아는 기능은 데몬이 아니라 애드온으로 만든다**(결정 0074, `docs/addon-api.md`): 데몬은 등급·카드·격리·출구만 맡는다. 애드온의 비밀은 관리 페이지에서 넣고 코드·선언·시험에 넣지 않는다. 쓰기·돈 동작은 준비 → 카드 → 카드의 payload만으로 실행하는 계약을 지킨다. 카드 없는 자율 실행(결정 0075)은 `self_limited`를 선언한 도구를 사용자가 켰을 때만이고, 그때는 애드온의 한도 코드가 경계다(한도 밖은 `proposal.confirm`으로 카드).
- **명세에 없는 설계**는 PLAN.md에서 [제안]으로 표시하고, 확정되면 `docs/decisions/`에 남긴다.
- 문서와 코드 주석은 한국어로 쓴다. 식별자는 영어.
