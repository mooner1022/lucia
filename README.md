<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/banner-dark.png">
    <img src="docs/assets/readme/banner-light.png" alt="Lucia: 홈서버에서 늘 켜 두는 한 사람용 개인 비서 에이전트" width="100%">
  </picture>
</p>

**Lucia**는 홈서버에서 늘 켜 두는 한 사람용 개인 비서 에이전트다. Claude Code를 실행 엔진으로 쓰고, 기억·일정·알림·승인은 Rust 데몬 `luciad`가 맡는다.

- **대화**: Discord DM이나 [안드로이드 앱](#앱-lucent)으로 말을 걸면 답하고, 맡긴 일을 기억한다.
- **자동 실행**: 아침 브리핑, 메일·일정 변화 알림, 후속 조치, 반복 루틴, 페이지 감시.
- **승인**: 메일 발송이나 폼 제출처럼 바깥에 남는 일은 승인 카드로 먼저 묻는다.
- **격리**: 에이전트는 가상 머신([Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)) 안에서 돌고, 계정과 자료에 닿는 일은 호스트의 데몬이 확인하고 대신 한다.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/showcase-dark.png">
    <img src="docs/assets/readme/showcase-light.png" alt="관리 화면: 데스크톱의 홈과 휴대폰의 초기 설정" width="100%">
  </picture>
</p>

<p align="center"><sub>관리 화면(시험 데이터)</sub></p>

## 설치

준비물:

- x86-64 리눅스 서버, KVM, systemd 256 이상(Ubuntu 26.04에서 확인. 24.04는 안 된다)
- Docker 계정과 [`sbx`](https://docs.docker.com/ai/sandboxes/)(Ubuntu면 설치 스크립트가 허락을 받고 설치한다)
- Claude 구독

```sh
curl -fsSL https://github.com/mooner1022/lucia/releases/latest/download/install.sh | bash
```

릴리스를 받아 `~/.local/lib/lucia/release`에 풀고, `deploy/setup.sh`가 로그인·설정·샌드박스·설치를 차례로 안내한다. 중간에 멈춰도 다시 돌리면 이어서 한다. 이미 설치돼 있으면 같은 명령이 업데이트다.

끝에 찍히는 링크에서 관리 페이지 비밀번호를 정하면 초기 설정 화면이 뜬다. 필수는 대화할 곳 하나(Discord 봇이나 앱)다.

레포에서 빌드하려면 Rust 1.93 이상과 Node.js가 더 필요하다.

```sh
git clone https://github.com/mooner1022/lucia.git ~/lucia && cd ~/lucia
deploy/setup.sh
```

| 할 일 | 명령 |
|---|---|
| 상태 확인 | `deploy/setup.sh --check` |
| 걷어 내기 | `deploy/uninstall.sh` |

받아서 설치했다면 두 스크립트는 `~/.local/lib/lucia/release/deploy/`에 있다. 선택 기능(브라우저, 코드 실행, 앱 접속, 밖에서 접속), 되돌리기, 문제 해결은 [배포 가이드](docs/DEPLOY.md)를 본다.

## 앱: Lucent

[Lucent](https://github.com/mooner1022/lucent)는 Lucia의 안드로이드 클라이언트다.

- 대화, 파일, 승인 카드를 받는다. 꺼져 있으면 푸시(FCM)로 깨운다.
- 사이트 로그인 정보를 앱에서 넣고, 캡차 화면을 넘겨받아 푼다.
- 사용자가 켠 휴대폰 기능(위치, 알림 읽기 등)만 Lucia에게 내준다.

쓰려면 설정 `[gateway]`를 켜고 관리 화면에서 토큰을 발급한다([배포 가이드 7장](docs/DEPLOY.md)). 규격은 [`docs/app-api.md`](docs/app-api.md)다.

## 구성

| 경로 | 내용 |
|---|---|
| `crates/luciad` | 데몬: 채널, 스케줄러, 저장소(SQLite), MCP 서버, 승인, 관리 페이지, 앱 접속 API |
| `crates/lucia-*` | 공통 타입, Discord 어댑터, Claude Code 실행 계층, 저장소, 사전 체크 |
| `web/admin` | 관리 화면(Svelte, 데몬 바이너리에 들어간다) |
| `addons/` | 바깥 서비스 애드온과 SDK |
| `plugin/` | 샌드박스에 읽기 전용으로 붙는 훅 |
| `character/character.md` | 캐릭터(이름, 말투). 관리 페이지에서 고친다 |
| `deploy/` | 설치 스크립트, 샌드박스 만들기, 서비스 유닛, 설정 예시 |

샌드박스는 상주 대화(`lucia`)가 필수이고, 브라우저(`lucia-browser`)와 코드 실행(`lucia-script`)은 선택이다.

## 문서

- [배포 가이드](docs/DEPLOY.md): 설치, 업데이트, 문제 해결
- [구현 현황](docs/STATUS.md): 기능과 권한
- [앱 접속 API](docs/app-api.md), [브리지 API](docs/bridge-api.md), [애드온 API](docs/addon-api.md)
- [결정 기록](docs/decisions/), [개발 계획](docs/PLAN.md), [PoC 결과](poc/RESULTS.md)

## 개발

```sh
cargo test --workspace                                # 모델을 부르지 않는다
deploy/build-ui.sh                                    # 관리 화면: 타입 검사, 시험, 빌드
web/admin/e2e/run.sh --sets stress,full,alt --shots   # 실제 브라우저로 배치 검사
```

개발 규칙은 [`CLAUDE.md`](CLAUDE.md)에 있다.

## 알아 둘 것

- 소유자 한 명용이다. 여러 사용자를 나누는 기능은 없다.
- 대화와 정기 실행이 Claude 구독 사용량을 쓴다.
- 관리 페이지와 접속 API는 집 LAN·VPN 주소에만 연다. 밖으로 열 때는 TLS 리버스 프록시와 2단계 인증을 쓴다.
