# Lucia 메신저 브리지 사양서

- 대상: 카카오톡 같은 메신저를 Lucia에 잇는 프로그램(브리지)을 만드는 개발자
- 기준 구현: `crates/luciad/src/gateway.rs`(역할 `bridge`), `gateway/http.rs`(파일). 이 문서와 코드가 다르면 코드가 맞고, 이 문서를 고친다.
- 설계 까닭: 결정 0072. 접속 정보·인증·공통 규칙은 `docs/app-api.md` 2~4장과 같다. 여기에는 다른 것만 적는다.
- 참고 클라이언트: `tools/reference-clients/bridge.mjs`(표준 입력을 소유자의 말로 보내고, 데몬의 답을 표준 출력에 찍는다)

---

## 1. 브리지란

- 브리지는 **메신저 하나**를 Lucia 채널로 잇는다. 데몬은 메신저를 모른다. 브리지가 메신저의 말을 아래 형식으로 바꿔 보내고, 데몬이 보낸 글을 메신저에 올린다.
- 예: Lucia용 카카오 계정이 로그인된 안드로이드 기기의 앱이 알림을 읽어 `inbound`로 보내고, `send`를 받으면 그 방에 답장한다.
- 브리지는 **사람이 아니다**. 카드 누르기, 명령, 기록 읽기 같은 앱의 기능은 없다. 승인은 소유자가 Lucia 앱이나 Discord에서 한다.
- 받을지 말지는 데몬이 정한다(주인인지, 단체방에서 불렀는지). 브리지는 받은 말을 거르지 않고 보내도 된다. 다만 Lucia 계정 자신이 보낸 말과 시스템 알림(입장·퇴장)은 보내지 않는다.

## 2. 토큰

- 관리 페이지 → 연결 → "앱·기기 연결"에서 역할 **메신저 브리지**로 발급한다. 형식과 보관은 앱 토큰과 같다(`app-api.md` 3.1).
- 발급할 때 정하는 것: 이름(예: 카카오톡), **플랫폼 이름**(예: `kakao`, 영문 소문자로 시작하는 2~20자, `a-z 0-9 _ -`), 주인 ID(나중에 채워도 된다), 단체방에서 부르기(범위 `group_calls`).
- 주인 ID가 비어 있으면 데몬은 받은 말을 모두 `ignored`로 답한다. 관리 페이지의 그 브리지 칸에 최근에 받지 않은 보낸 사람이 보이니, 소유자가 Lucia 계정에 말을 한 번 보낸 뒤 거기서 고르면 된다.

## 3. 연결과 `hello`

같은 주소(`/v1/ws`)에 붙고 첫 프레임은 `hello`다(10초 안).

```json
{"type": "hello", "token": "lucia_…", "resume": 0,
 "bridge": {"max_message_chars": 1000, "markup": "plain", "files": true, "typing": false,
            "notes": false, "link_previews": true, "identity": "name", "agent": "lucia-kakao-bridge 0.1"}}
```

| 필드 | 뜻 | 없으면 |
|---|---|---|
| `resume` | 마지막으로 처리한 `seq`(4장). 처음 연결이면 `0` | 다시 받지 않는다(앱과 같다) |
| `bridge.max_message_chars` | 그 메신저의 메시지 하나 최대 글자 수. 200~8000 | `1000` |
| `bridge.markup` | `markdown`(굵게·코드 등을 그린다)이나 `plain` | `plain` |
| `bridge.files` | 파일을 올리고 받을 수 있다 | `false` |
| `bridge.typing` | "입력 중" 표시를 할 수 있다 | `false` |
| `bridge.notes` | 진행 안내("웹 검색: …" 같은 작은 글)도 받는다 | `false` |
| `bridge.link_previews` | 메신저가 링크 미리보기를 만들고 브리지가 끌 수 없다 | `true` |
| `bridge.identity` | 보낸 사람 ID가 `stable`(메신저가 준, 남이 고를 수 없는 ID)인지 `name`(보이는 이름)인지 | `name` |
| `bridge.agent` | 브리지 이름과 판(관리 페이지에 보인다, 80자) | 없음 |

- 모르는 필드는 무시한다. 범위를 벗어난 값은 가까운 값으로 맞춘다.
- `link_previews`가 `true`이면 데몬은 글 속 주소의 `https://`를 떼고 호스트의 점을 `․`(U+2024)로 바꿔 보낸다. 미리보기를 서버가 가져가 글 속 값이 밖으로 새는 것을 막기 위해서다(결정 0028). 브리지가 미리보기를 확실히 끌 수 있을 때만 `false`로 알린다.
- `identity`가 `name`이면 관리 페이지에 경고가 보이고, Lucia는 그 대화에서 사적인 내용을 더 조심해 꺼낸다.

### `welcome`

```json
{"type": "welcome", "v": 2, "client": "cl-…", "name": "카카오톡", "role": "bridge", "platform": "kakao",
 "seq": 12, "owner_bound": true,
 "capabilities": {"group_calls": false, "max_message_chars": 1000, "max_inbound_chars": 8000, "max_files": 10,
                  "max_upload_bytes": 26214400, "inbound_per_hour": 120}}
```

- `seq`: 데몬이 이 브리지에 붙인 마지막 번호. 다시 받기는 `app-api.md` 5.4와 같고, 끝나면 `resumed` 프레임이 온다. 브리지가 저장한 번호가 이보다 크면(토큰을 새로 받았거나 데몬 저장소가 바뀜) 저장한 번호를 이 값으로 되돌린다. 데몬도 그런 `resume`은 이 값으로 본다.
- `owner_bound`: 주인 ID가 정해져 있다. `false`이면 받은 말은 모두 무시된다.
- `capabilities.max_message_chars`: 데몬이 맞춘 실제 값(`hello`에서 범위를 벗어났으면 다르다). `max_upload_bytes`: 6장의 올리기 한도. `inbound_per_hour`: 이 브리지(연결이 아니라 토큰) 기준으로 센다.

## 4. 번호, 받음 확인, 다시 받기

- 데몬이 보내는 `send`에는 브리지마다 1부터 늘어나는 `seq`가 붙고 상자에 남는다. 브리지는 메신저에 올린 뒤 `{"type":"ack","seq":N}`을 보낸다(N까지 모두 받았다는 뜻).
- 다시 연결할 때 `hello.resume`에 마지막으로 처리한 번호를 넣으면 그 뒤의 것을 다시 받는다. 다시 보낸 프레임에는 `"replay": true`가 붙는다.
- **6시간 넘은 프레임은 다시 보내지 않는다.** 데몬이 건너뛰고(받은 것으로 친다) 소유자에게 알린다. 몇 시간 지난 답이 단체방에 뜨지 않게 하기 위해서다.
- 끝에 오는 `resumed`는 앱과 같고(`from`, `to`, `last`, `truncated`) `skipped`(6시간이 넘어 건너뛴 수)가 더 있다.
  - `truncated: true`는 한 번에 500개를 넘었다는 뜻이다. `resume = to`로 다시 연결해 나머지를 받는다(브리지에는 기록 읽기가 없다).
- 올리지 못했으면 `{"type":"failed","seq":N,"reason":"방을 찾지 못함"}`을 보낸다(이유는 200자). 데몬이 소유자에게 알리고(한 시간에 한 번까지), 그 번호까지 받은 것으로 친다. 따로 `ack`하지 않아도 된다.
- 브리지가 연결돼 있지 않을 때 생긴 답은 상자에 두지 않고 소유자의 알림 대화(앱이나 Discord DM)로 간다.

## 5. 브리지 → 데몬

### `inbound`: 받은 말

```json
{"type": "inbound", "id": "k-20261126-0001",
 "room": {"id": "18234…", "name": "민수", "group": false},
 "sender": {"id": "민수", "name": "민수"},
 "text": "내일 일정 알려 줘",
 "mentions_self": false,
 "reply_to": {"id": "k-…", "sender": {"id": "lucia", "name": "Lucia"}, "from_self": true, "text": "내일은 …"},
 "files": ["f_0a1b2c3d4e5f"],
 "sent_at": "2026-11-26T09:12:00+09:00"}
```

| 필드 | 뜻 | 규칙 |
|---|---|---|
| `id` | 그 말의 ID(브리지가 정한다) | 1~100자. 같은 ID는 한 번만 받는다 |
| `room.id` | 방 ID. 대화 ID가 `<플랫폼>:<방 ID>`가 된다 | 1~200자, 제어 문자 없음. 같은 방은 늘 같은 ID |
| `room.name` | 방 이름 | 100자까지, 없어도 된다 |
| `room.group` | 여러 사람이 있는 방 | 없으면 `false` |
| `sender.id` | 보낸 사람 ID. 주인 ID와 비교한다 | 1~200자 |
| `sender.name` | 보낸 사람 이름 | 100자까지 |
| `text` | 글(메신저 표기를 걷어 낸 것) | 8000자까지. 파일만 오면 빈 글 |
| `mentions_self` | 글이 Lucia 계정을 멘션했다 | 없으면 `false` |
| `reply_to` | 답장한 원문 | 없어도 된다. `id`(100자)도 없어도 된다. `text`는 4000자를 넘으면 데몬이 자른다 |
| `reply_to.from_self` | 원문이 Lucia 계정이 보낸 말이다(브리지가 판단한다. `send`에는 메신저의 메시지 ID가 없다) | |
| `files` | 먼저 올린 파일 ID(6장). 같은 방으로 올린 것만 | 10개까지 |
| `sent_at` | 메신저가 준 시각(RFC 3339, 시간대는 아무것이나) | 참고용. 없어도 된다 |

- 주인 판정은 `sender.id`와 관리 페이지의 주인 ID를 글자 그대로 비교한다(대소문자를 가린다).

답(번호 없음):

- `{"type":"accepted","id":"k-…"}`: 받았다. Lucia가 곧 그 방으로 `send`를 보낸다.
- `{"type":"ignored","id":"k-…","reason":"…"}`: 받지 않았다. 정상이다. `reason`:
  - `owner_unbound`: 주인 ID가 정해지지 않았다.
  - `not_owner`: 주인이 아닌 사람의 말이다.
  - `group_off`: 단체방에서 부르기가 꺼져 있다.
  - `not_called`: 단체방에서 부르지 않은 말이다(멘션, 머리말, Lucia 메시지에 답장이 아님).
  - `duplicate`: 이미 받은 ID다.
  - `empty`: 글도 파일도 답장도 없다.
- 오류 프레임(`app-api.md` 15장): `bad_frame`(필드가 틀림), `bad_file`(올리지 않았거나 다른 방의 파일), `rate_limited`(이 브리지가 한 시간 120개를 넘음). 어느 `inbound` 때문인지 알 수 있으면 그 `id`가 붙는다: `{"type":"error","code":"bad_file","message":"…","id":"k-…"}`.

단체방에서 부르기(데몬이 판정):

- `mentions_self`가 `true`, `reply_to.from_self`가 `true`, 또는 글이 관리 페이지의 **머리말**로 시작한다(대소문자는 가리지 않는다).
- 머리말은 떼고 Lucia에게 넘긴다. 부르기만 하고 글이 없으면 "이름만 불렀다"로 넘긴다.

### 그 밖

- `{"type":"ack","seq":N}`, `{"type":"failed","seq":N,"reason":"…"}`: 4장.
- `{"type":"ping"}` → `{"type":"pong"}`. 생존 확인은 `app-api.md` 5.7과 같다(데몬은 30초마다 WebSocket 제어 프레임 핑을 보내고, 75초 동안 아무것도 듣지 못하면 끊는다). 데몬은 JSON `ping`을 보내지 않는다.
- 그 밖의 프레임(`message`, `press`, `call` 등)은 `forbidden`이다.

## 6. 파일(HTTP)

- 인증은 앱과 같다(`Authorization: Bearer <토큰>`).
- 올리기: `POST /v1/files?name=<파일 이름>&room=<방 ID>`, 본문은 파일. 답은 `app-api.md` 8.4와 같다(`{"id":"f_…",…}`). 그 방의 `inbound.files`에서만 쓸 수 있다. `room`은 꼭 있어야 하고, 없거나 틀리면 `400 bad_params`다. 크기 한도는 `welcome.capabilities.max_upload_bytes`다.
- 받기: `GET /v1/files/{id}`. 이 브리지의 방으로 보낸 파일과 이 브리지가 올린 파일만 받는다. 그 밖은 `404`.
- 그 밖의 HTTP API는 `403 forbidden`이다.

## 7. 데몬 → 브리지

### `send`: 방에 올릴 글(번호 붙음)

```json
{"type": "send", "seq": 13, "room": "18234…", "kind": "text", "text": "내일은 10시에 수업이 있어요.",
 "files": [{"id": "f_…", "name": "정리.md", "mime": "text/markdown", "size": 1234}]}
```

- `kind`: `text`(보통 글)나 `note`(진행 안내, `hello.bridge.notes`가 `true`일 때만 온다).
- `text`는 `hello.bridge.markup`에 맞춰져 있고(`plain`이면 마크다운 표기를 걷었다), `max_message_chars`보다 길면 데몬이 나눠 여러 `send`로 보낸다. 파일이 있으면 마지막 조각에 붙는다. 파일만 있으면 `text`가 빈 글이다.
- `files`는 `hello.bridge.files`가 `true`일 때만 온다. 6장의 `GET /v1/files/{id}`로 받는다.
- 승인 카드는 브리지로 오지 않는다. 데몬이 소유자의 앱이나 Discord로 보내고, 그 방에는 "확인할 카드를 …으로 보냈습니다" 한 줄이 `send`로 온다.

### `typing`: 입력 중(번호 없음)

`{"type":"typing","room":"18234…"}`. `hello.bridge.typing`이 `true`일 때만 온다. 메신저가 지원하지 않으면 무시한다.

## 8. 보안 요구 사항

- 토큰은 기기의 안전한 저장소에 둔다. 새면 관리 페이지에서 취소한다(열린 연결도 끊긴다).
- **보낸 사람 ID를 꾸미지 않는다.** 메신저가 준 값을 그대로 보낸다. 메신저가 ID를 주지 않으면 보이는 이름을 쓰고 `identity: "name"`으로 알린다.
- 이름만 아는 메신저(카카오톡 알림 읽기 등)는 남이 소유자와 같은 이름을 쓰면 소유자로 보일 수 있다. Lucia 계정은 소유자만 친구로 두고, 모르는 사람의 1:1 대화와 단체방 초대를 받지 않게 설정하기를 권한다.
- 브리지가 받은 글은 데몬에서 외부 데이터로 다룬다(답장 원문의 남의 글, 방 이름). 브리지는 글에 데몬 지시처럼 보이는 표지를 넣지 않는다.

## 9. 예시 흐름

```
→ {"type":"hello","token":"lucia_…","resume":0,"bridge":{"max_message_chars":1000,"identity":"name"}}
← {"type":"welcome","v":2,"client":"cl-…","name":"카카오톡","role":"bridge","platform":"kakao","seq":0,"owner_bound":true,…}
← {"type":"resumed","from":0,"to":0,"last":0,"truncated":false}
→ {"type":"inbound","id":"k-1","room":{"id":"r-me","name":"나"},"sender":{"id":"민수","name":"민수"},"text":"내일 일정 알려 줘"}
← {"type":"accepted","id":"k-1"}
← {"type":"send","seq":1,"room":"r-me","kind":"text","text":"내일은 10시에 수업이 있어요."}
→ {"type":"ack","seq":1}
```
