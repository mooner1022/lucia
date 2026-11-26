# 참고 클라이언트

데몬 `luciad`의 WebSocket API(접속 API, `docs/app-api.md`)에 붙는 **개발용 가짜 클라이언트** 둘이다. 사양서만 보고 만든 쪽(카카오톡 브리지, 안드로이드 기기 에이전트)이 같은 프레임을 어떻게 주고받는지 코드로 볼 수 있게 하고, 데몬을 고칠 때 실제 휴대폰 없이 그 길을 시험하려고 둔다.

| 파일 | 하는 일 | 사양 |
|---|---|---|
| `bridge.mjs` | 가짜 메신저 브리지. 표준 입력의 줄을 소유자가 메신저에서 한 말(`inbound`)로 보내고, 데몬의 답(`send`)을 표준 출력에 찍는다 | `docs/bridge-api.md`(결정 0072) |
| `android-sim.mjs` | 가짜 안드로이드 기기. 작은 화면을 메모리에 두고, 데몬의 `command`를 받아 하고 `command_result`로 답한다. 화면 그림은 HTTP로 올린다 | `docs/android-device-api.md`(결정 0073) |

공통 규칙(`hello` 10초, `welcome`, `seq`/`ack`/`resume`, 핑, `POST /v1/files`, `Authorization: Bearer`)은 `docs/app-api.md` 2~5장과 8.4다.

> **개발용이며 참고용이다.** 실제 브리지와 기기 프로그램은 이 코드를 그대로 쓰지 말고, 사양서의 보안 절을 따라 만든다(맨 아래).

## 준비

- Node 22 이상. 이 호스트에서는 `~/.local/opt/node/bin/node`(v26). 내장 `WebSocket`·`fetch`·`zlib`만 쓰므로 `npm install`이 필요 없다.
- 데몬의 접속 API가 켜져 있어야 한다: 설정 `[gateway] bind`(기본 꺼짐, 집 LAN·VPN 주소만). 주소는 관리 페이지 연결 화면에 보인다. 데몬은 `X-Forwarded-For` 머리가 있으면 거절하므로 이 클라이언트들은 보내지 않는다.
- **운영 데몬이 아니라 개발 설정의 데몬에 붙인다.** 브리지 시뮬레이터가 보내는 말은 소유자의 말로 받아들여져 Lucia가 실제로 일한다(메일·일정 도구 포함). 개발 설정은 `CLAUDE.md`의 "명령" 절을 본다.

## 토큰 발급

관리 페이지 → **연결** → **앱·기기 연결**에서 이름을 붙여 발급한다. 토큰은 **발급 직후 한 번만** 보인다.

- `bridge.mjs`: 역할 **메신저 브리지**.
  - 이름(예: `시험 브리지`)과 플랫폼 이름(영문 소문자로 시작하는 2~20자, 예: `dev`). 대화 ID가 `dev:<방 ID>`가 된다.
  - 주인 ID: 이 스크립트의 `--sender`(기본 `owner`)와 같은 값을 넣는다. 비워 두면 보낸 말은 모두 `ignored`(`owner_unbound`)로 답이 오고, 관리 페이지 그 브리지 칸의 "최근에 받지 않은 보낸 사람"에서 골라 채울 수 있다.
  - 단체방(`--group`)을 시험하려면 "단체방에서 부르기"(범위 `group_calls`)를 켠다.
- `android-sim.mjs`: 역할 **안드로이드 기기**(기기 역할 + 범위 `android_control`). 범위가 없으면 `welcome.android.accepted`가 `false`이고 명령이 오지 않는다(스크립트가 그 까닭을 찍는다).

토큰은 **환경 변수 `LUCIA_TOKEN`으로만** 받는다. 명령줄 인자는 셸 기록에 남기 때문에 받지 않고(`--token`은 거절한다), 환경 변수가 없으면 실행하지 않는다. 기록에 남기지 않고 넣는 법:

```sh
read -rs LUCIA_TOKEN && export LUCIA_TOKEN     # 붙여넣고 Enter. 화면에 보이지 않는다
```

## `bridge.mjs`

```sh
LUCIA_TOKEN=lucia_… ~/.local/opt/node/bin/node tools/reference-clients/bridge.mjs \
  --url ws://<LAN 주소>:<포트>/v1/ws
```

`--url`은 환경 변수 `LUCIA_URL`로도 줄 수 있다(기본 `ws://127.0.0.1:8790/v1/ws`).

| 옵션 | 뜻 | 기본 |
|---|---|---|
| `--sender <ID>` | 보낸 사람 ID·이름. 관리 페이지의 주인 ID와 같아야 받는다. 다르게 주면 `not_owner` 시험이 된다 | `owner` |
| `--room <ID>` | 방 ID | `dm` |
| `--group` | 그 방을 단체방으로 보낸다(`room.group: true`) | 꺼짐 |
| `--identity stable\|name` | `hello.bridge.identity`. `name`이면 관리 페이지에 경고가 보인다 | `name` |
| `--markup plain\|markdown` | `hello.bridge.markup` | `plain` |
| `--max-chars <N>` | `hello.bridge.max_message_chars`(데몬이 200~8000으로 맞춘다) | `1000` |
| `--resume-file <경로>` | 마지막으로 처리해 `ack`한 `seq`를 적어 두는 파일 | `./.bridge-seq` |
| `--download-dir <경로>` | 주면 데몬이 보낸 파일을 `GET /v1/files/{id}`로 받아 둔다. 안 주면 파일 정보만 찍는다 | 없음 |

`hello`의 `files`와 `typing`은 `true`, `notes`는 `false`, `link_previews`는 `true`로 알린다(그래서 `send`에 링크는 `https://`가 떼이고 점이 `․`로 바뀐 채 온다).

### 입력

표준 입력 한 줄이 말 하나다(고유한 `id`를 붙여 `inbound`로 보낸다). 앞의 표지는 겹쳐 쓸 수 있다(`@>글`).

| 줄 | 보내는 것 |
|---|---|
| `내일 일정 알려 줘` | 보통 말 |
| `@글` | `mentions_self: true`. 맨 앞의 `@`는 뗀다(단체방 부르기 시험) |
| `>글` | Lucia가 마지막으로 보낸 글에 답장: `reply_to`(`from_self: true`, 그 글, 4000자까지). 받은 글이 아직 없으면 보내지 않는다 |
| `/file 경로 [글]` | 파일을 `POST /v1/files?name=<이름>&room=<방 ID>`로 올리고 그 ID를 `files`에 실은 말을 보낸다. 글은 비워도 된다. 경로는 따옴표로 묶을 수 있다 |

연결되지 않았을 때 친 줄은 쌓아 두지 않고 버린다.

### 출력

- **표준 출력**: 채팅 화면에 보일 것. `send`는 `[방 ID] 글`로, 파일은 `  첨부: 이름 (종류, 크기) ID`(와 `--download-dir`이면 저장 위치)로 찍는다. 다시 받은 프레임은 `(다시 받음)`이 앞에 붙는다.
- **표준 오류**: 연결 상태와 프로토콜 진단. `welcome`/`resumed` 요약, `accepted`/`ignored`(이유와 고치는 길), 데몬의 `error` 프레임, `(입력 중)`(흐리게).
- 그래서 `node bridge.mjs … 2>/dev/null`이면 대화만 남는다.

### 동작

- `send`를 받으면 화면에 찍은 **뒤에** `{"type":"ack","seq":N}`을 보내고 `seq`를 파일에 적는다. 파일 받기에 실패하면 `ack` 대신 `{"type":"failed","seq":N,"reason":…}`을 보낸다. 처리는 한 번에 하나씩 순서대로다(`ack`가 누적이라서).
- 다시 연결하면 파일의 값을 `hello.resume`으로 준다(처음은 `0`). 이미 처리한 `seq` 이하의 프레임은 버린다. 파일의 값이 데몬의 마지막 번호보다 크면(토큰을 새로 발급했거나 데몬 저장소를 지운 경우) 경고하고 데몬의 번호로 맞춘다. **브리지(토큰)마다 `--resume-file`을 따로 둔다.**
- **같은 토큰으로 둘을 동시에 돌리지 않는다.** 데몬은 같은 토큰의 새 연결이 오면 예전 연결을 닫으므로(`app-api.md` 5.1) 둘이 서로를 끊으며 계속 다시 연결한다. 브리지·기기마다 토큰을 따로 발급한다.
- 끊기면 1초에서 시작해 두 배씩 30초까지 흔들림을 섞어 다시 연결한다(`welcome`을 받은 뒤에 1초로 되돌린다). `too_many_attempts`면 10분 기다린다. `unauthorized`·`unsupported_role`이면 다시 연결하지 않고 종료 코드 1로 끝낸다.
- 30초마다 `ping`을 보내고 `pong`이 10초 넘게 없으면 다시 연결한다. 데몬이 `ping` 프레임을 보내면 `pong`으로 답한다.
- 시험용: `LUCIA_BRIDGE_FAIL_ONCE=<이유>`를 주면 첫 `send`를 `failed`(그 이유)로 답한다. 데몬이 소유자에게 알리는지 볼 때 쓴다.

### 예

```
$ LUCIA_TOKEN=… node tools/reference-clients/bridge.mjs --url ws://192.168.0.10:8790/v1/ws
10:02:11 welcome v2 클라이언트=cl-… 이름="시험 브리지" 역할=bridge 플랫폼=dev seq=0 주인 지정=true
내일 일정 알려 줘
10:02:20 보냄 b-…: 내일 일정 알려 줘
10:02:20 수락됨 b-…
(입력 중) [dm]
[dm] 내일은 10시에 수업이 있어요.
```

## `android-sim.mjs`

```sh
LUCIA_TOKEN=lucia_… ~/.local/opt/node/bin/node tools/reference-clients/android-sim.mjs \
  --url ws://<LAN 주소>:<포트>/v1/ws
```

`hello.android`로 모델 `Lucia Sim`, SDK 35, 화면 1080x2400(밀도 2.625), 에이전트 `android-sim 0.1`, 사양의 명령 열 개 모두(`info`, `screen`, `ui`, `tap`, `long_press`, `swipe`, `type`, `key`, `launch`, `apps`)를 알린다. 받은 명령은 `op`와 `args`를 찍고, 결과(성공이면 `data`, 실패면 `error.code`와 메시지)가 따라 찍힌다. 입력은 받지 않는다(Lucia의 도구가 조작한다).

### 가짜 화면

앱 `com.example.chat`(처음 화면)의 요소(`ui` 순서):

| 요소 | `res` | 비고 |
|---|---|---|
| 제목 "예제 채팅" | `…:id/title` | |
| 검색 칸 | `…:id/search` | 글 칸, `desc` "검색". Enter(`submit`)면 "검색 실행"을 찍는다 |
| 메시지 목록 | `…:id/message` | 보낸 메시지가 최근 8개까지 글 요소로 늘어난다 |
| 결제 안내 | `…:id/status` | 결제가 한 번 이상 눌린 뒤에만 있다("결제 요청 N건") |
| 비밀번호 칸 | `…:id/password` | `password: true`, `text`는 늘 `""`(넣은 글도 싣지 않는다) |
| 메시지 입력 칸 | `…:id/input` | 글 칸 |
| "보내기" 버튼 | `…:id/send` | 누르면 **보내기 실행**(아래) |
| "결제하기" 버튼 | `…:id/pay` | 누르면 **결제 실행**(아래) |

동작:

- `tap`: 좌표 위의 가장 위쪽 누를 수 있는 요소를 찾는다. 글 칸이면 초점이 간다. "보내기"를 누르면 입력 칸의 글이 메시지 목록에 붙고 칸이 비워지며, 노란 바탕으로 **크게** 찍는다(`★★★ 보내기 실행됨 … ★★★`). 입력 칸이 비어 있으면 보낼 것이 없다고 찍는다. "결제하기"도 같이 크게 찍고 횟수를 센다. 요소가 없는 곳은 "누를 수 있는 요소가 없다"로 찍고 성공으로 답한다.
- `type`: **초점이 있는 칸의 글을 바꾼다**(`ACTION_SET_TEXT`). `append: true`이면 뒤에 붙인다. 초점이 있는 칸이 없으면 `no_focus`다. `submit`이면 Enter와 같다: 입력 칸이면 보내기, 검색 칸이면 검색, 비밀번호 칸이면 "로그인 시도"(글 길이만 찍는다). 비밀번호 칸에 넣는 글은 명령 출력에서도 `<가림 N자>`로 가린다.
- `key`: `back`(앞 화면으로, 처음 화면이면 초점만 푼다), `home`(`com.android.launcher`), `enter`, `recents`·`notifications`(찍기만 한다).
- `launch`: `com.example.chat`, `com.example.shop`, `com.android.settings`를 연다. 다른 패키지는 `not_found`. 채팅 말고 다른 앱은 제목 요소 하나뿐인 화면이다.
- `info`, `apps`: 현재 패키지(`activity`, 화면 켜짐, 잠김 아님, 배터리 82)와 위 앱 세 개.
- `long_press`, `swipe`: 인자만 확인하고 찍는다. 화면은 바뀌지 않는다.
- `screen`: 현재 화면을 108x240 PNG(화면의 1/10, 요소마다 색 상자)로 그려 `POST /v1/files?name=screen.png&keep=short`로 올리고 `{"file": ID, "width": 108, "height": 240, "screen": {"width": 1080, "height": 2400}}`로 답한다(`width`·`height`는 올린 그림의 픽셀, `screen`은 화면의 좌표 크기다. 데몬이 둘을 견줘 그림 좌표를 화면 좌표로 맞춘다). `format: "jpeg"`를 요청받아도 PNG를 올린다. 그림 인코더(CRC-32 포함)는 `node:zlib`의 deflate만 쓰고 직접 짠 것이다.
- 오류: 모르는 `op`는 `unsupported`, 인자가 틀리면(숫자가 아닌 좌표, 모르는 `key` 등) `bad_args`, 모르는 패키지는 `not_found`. 모든 명령에 정확히 한 번 답한다.

데몬의 막기(`android::gate`)를 시험하려면 "보내기"(승인 카드), "결제하기"(위험 표시 승인 카드), 비밀번호 칸에 글 넣기(사람이 대화 중일 때만)를 Lucia에게 시켜 본다. 승인 전에는 화면에 아무 일도 없어야 하고(로그에 ★ 줄이 없어야 하고), 승인 뒤에만 ★ 줄이 찍힌다.

`welcome.android.accepted`가 `false`이면(토큰에 `android_control`이 없다) 연결은 그대로 두고 까닭만 찍는다.

## 보안: 실제 프로그램은 사양서를 따른다

이 클라이언트들은 개발과 시험용이다. 토큰을 환경 변수로만 받는 것 말고는 실제 사용에 필요한 보호를 하지 않는다. 실제 브리지와 기기 프로그램은 다음을 따른다.

- 메신저 브리지: `docs/bridge-api.md` 8장(보낸 사람 ID를 꾸미지 않는다, 이름만 아는 메신저는 `identity: "name"`으로 알린다, Lucia 계정은 소유자만 친구로 둔다, 받은 글에 데몬 지시처럼 보이는 표지를 넣지 않는다).
- 안드로이드 기기: `docs/android-device-api.md` 6장(격리된 기기와 Lucia 전용 계정, 받은 명령만 한다, 화면 글과 그림은 데몬에만 보내고 오래 남기지 않는다, 비밀번호 칸의 글은 `ui`에 싣지 않는다).
- 공통: `docs/app-api.md` 13장. 토큰은 기기의 안전한 저장소에 두고 로그·분석·오류 보고·백업에 넣지 않는다. 새면 관리 페이지에서 바로 취소한다.
- 외부(공개 주소)로 붙을 때는 반드시 `wss://`·`https://`다(`docs/app-api.md` 2.3).
