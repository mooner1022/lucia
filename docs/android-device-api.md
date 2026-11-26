# Lucia 안드로이드 기기 사양서

- 대상: Lucia가 조작할 격리된 안드로이드 기기 쪽 프로그램(기기 안의 에이전트 앱, 또는 격리된 호스트에서 adb로 기기를 다루는 중계 프로그램)을 만드는 개발자
- 기준 구현: `crates/luciad/src/gateway.rs`(기기 역할의 `android`), `crates/luciad/src/android.rs`(명령과 막기), `gateway/http.rs`(화면 그림 올리기). 이 문서와 코드가 다르면 코드가 맞고, 이 문서를 고친다.
- 설계 까닭: 결정 0073. 접속 정보·인증·공통 규칙은 `docs/app-api.md` 2~4장, 기기 역할의 다른 프레임(`event`, `activity`)은 16장과 같다.
- 참고 시뮬레이터: `tools/reference-clients/android-sim.mjs`(그림 한 장과 화면 요소 몇 개를 가진 가짜 기기. 받은 명령을 찍는다)

---

## 1. 무엇을 하나

- 기기 쪽 프로그램은 데몬에 **바깥으로** 붙는다. 기기에 받는 포트를 열지 않는다.
- 데몬이 `command`를 보내면 기기에서 하고 `command_result`로 답한다. 무엇을 해도 되는지는 데몬이 판정한다(보내기·결제 같은 누르기는 소유자 승인을 받은 뒤에 명령이 온다). 기기 쪽은 받은 명령을 그대로 한다.
- 기기는 사람이 아니다. 말 보내기(`message`), 카드 누르기는 없다.

## 2. 기기 준비(권장)

- 소유자의 휴대폰이 아닌 **격리된 기기**(전용 휴대폰, 에뮬레이터, 컨테이너 안드로이드)를 쓴다.
- 기기의 Google 계정은 Lucia 전용으로 둔다. 소유자의 개인 계정은 소유자가 일부러 맡길 때만 로그인한다.
- 화면 잠금은 기기 쪽 프로그램이 풀 수 있게 두거나 끈다(잠겨 있으면 명령은 `locked`로 실패한다).
- 기기 안의 앱으로 만들 때 필요한 권한: 접근성 서비스(화면 요소 읽기, 누르기, 글 넣기, 전역 동작), 화면 캡처(MediaProjection, 또는 Android 11+의 `AccessibilityService.takeScreenshot`).

## 3. 토큰과 연결

- 관리 페이지 → 연결 → "앱·기기 연결"에서 역할 **안드로이드 기기**로 발급한다(기기 역할 + 범위 `android_control`).
- 연결과 `hello`는 앱과 같다(`/v1/ws`, 첫 프레임 10초 안). `hello`에 `android`를 싣는다.

```json
{"type": "hello", "token": "lucia_…",
 "android": {"model": "Pixel 8", "sdk": 35,
             "screen": {"width": 1080, "height": 2400, "density": 2.625},
             "abilities": ["info", "screen", "ui", "tap", "long_press", "swipe", "type", "key", "launch", "apps"],
             "agent": "lucia-android-agent 0.1"}}
```

| 필드 | 뜻 |
|---|---|
| `model`, `sdk` | 기기 이름(80자)과 API 수준 |
| `screen` | 화면 픽셀 크기와 밀도. 좌표는 모두 이 픽셀 기준이다 |
| `abilities` | 할 수 있는 명령(4장의 `op`). 모르는 이름은 무시한다 |
| `agent` | 프로그램 이름과 판(80자) |

```json
{"type": "welcome", "v": 2, "client": "cl-…", "name": "Lucia 폰", "role": "device",
 "capabilities": {"events": true, "max_event_chars": 1000, "activity": true, "short_files": true},
 "android": {"accepted": true, "max_result_bytes": 61440, "max_screen_bytes": 4194304, "max_nodes": 300}}
```

- `max_screen_bytes`는 바이트 수다(4 MiB = 4,194,304바이트). `capabilities.short_files`는 5장의 `keep=short` 올리기를 받는다는 뜻이고, `android.accepted`가 `true`이면 늘 있다.

- 토큰에 `android_control` 범위가 없으면 `"android": {"accepted": false, "reason": "android_control 범위가 없다"}`이고 명령은 오지 않는다(이벤트는 그대로 보낼 수 있다).

## 4. 명령

### 프레임

데몬 → 기기:

```json
{"type": "command", "id": "c-5b0e1f3a", "op": "tap", "args": {"x": 540, "y": 2210}, "timeout_ms": 20000}
```

기기 → 데몬:

```json
{"type": "command_result", "id": "c-5b0e1f3a", "ok": true, "data": {}}
{"type": "command_result", "id": "c-5b0e1f3a", "ok": false, "error": {"code": "locked", "message": "화면이 잠겨 있다"}}
```

- `timeout_ms` 안에 답한다(기본 20초). 데몬은 늦은 답을 버린다. 기기는 시간이 지난 명령을 그만두는 것이 좋다(이미 한 누르기는 되돌릴 수 없으니, 오래 걸릴 일은 시작하기 전에 남은 시간을 본다).
- 한 번에 명령 하나만 온다(데몬이 앞 명령의 답이나 시간 초과를 기다린 뒤 다음을 보낸다).
- `command_result` 프레임은 `welcome.android.max_result_bytes`(60 KiB, 61,440바이트)를 넘지 않는다. 넘으면 데몬이 그 명령을 실패로 보고 `too_large` 오류 프레임을 보낸다. `ui`가 넘칠 것 같으면 아래쪽 요소부터 빼고 `truncated: true`로 답한다. 노드에서 기본값인 필드(`false`, `null`, 빈 글)는 빼도 된다.
- 오류 `code`(기기의 명령 결과 전용이다. 앱 메서드의 `bad_params`와 따로 센다):
  - `unsupported`(그 명령을 못 한다), `bad_args`(인자가 틀림)
  - `not_permitted`(접근성·캡처 권한이 없다), `locked`(화면이 잠겨 있다. `info`는 잠겨 있어도 답한다)
  - `no_focus`(`type`인데 초점이 있는 글 칸이 없다), `not_found`(그 패키지가 없다), `failed`(그 밖)

### `op`마다

| `op` | `args` | `data` |
|---|---|---|
| `info` | 없음 | `{"package": "com.kakao.talk", "activity": "…", "screen_on": true, "locked": false, "battery": 82}` |
| `screen` | `{"format": "jpeg"}`(`png`도 된다. 바라는 것일 뿐, 기기가 다른 형식으로 올려도 된다) | `{"file": "f_…", "width": 540, "height": 1200, "screen": {"width": 1080, "height": 2400}}`. 5장대로 먼저 올린다. `width`·`height`는 올린 그림의 픽셀, `screen`은 지금 화면의 좌표 크기(회전을 반영한다). 그림을 줄여 올려도 데몬이 좌표를 맞춘다 |
| `ui` | 없음 | `{"package": "…", "activity": "…", "nodes": [노드…], "truncated": false}` |
| `tap` | `{"x": 540, "y": 2210}` | `{}` |
| `long_press` | `{"x": …, "y": …, "duration_ms": 600}` | `{}` |
| `swipe` | `{"x1": …, "y1": …, "x2": …, "y2": …, "duration_ms": 300}` | `{}` |
| `type` | `{"text": "…", "submit": false, "append": false}`. 초점이 있는 글 칸의 글을 **바꾼다**(`ACTION_SET_TEXT`). `append`이면 뒤에 붙인다. `submit`이면 이어서 Enter·IME 동작. 초점 칸이 없으면 `no_focus` | `{}` |
| `key` | `{"key": "back" \| "home" \| "recents" \| "enter" \| "notifications"}` | `{}` |
| `launch` | `{"package": "com.kakao.talk"}` | `{}` |
| `apps` | 없음 | `{"apps": [{"package": "…", "label": "카카오톡"}]}`(실행할 수 있는 앱, 300개까지) |

### 노드(`ui`)

접근성 트리를 화면에 보이는 것만 위에서 아래 순서로 납작하게 편다. 300개까지(넘으면 `truncated: true`).

```json
{"id": "a7", "text": "보내기", "desc": "", "res": "com.kakao.talk:id/send", "class": "android.widget.Button",
 "bounds": [930, 2150, 1060, 2270], "clickable": true, "long_clickable": false, "editable": false,
 "focused": false, "password": false, "checked": null, "scrollable": false, "enabled": true}
```

- `id`: 이번 `ui` 답 안에서만 쓰는 짧은 ID(기기가 정한다).
- `text`·`desc`: 200자까지. **비밀번호 칸의 글은 싣지 않는다**(`password: true`, `text: ""`).
- `bounds`: `[왼쪽, 위, 오른쪽, 아래]` 픽셀.
- 글도 설명도 없고 누를 수도 없는 배치용 요소는 빼도 된다.

## 5. 화면 그림 올리기(HTTP)

- `POST /v1/files?name=screen.jpg&keep=short`, `Authorization: Bearer <기기 토큰>`, 본문은 JPEG·PNG·WebP. 4 MiB(`welcome.android.max_screen_bytes`)까지.
- 답은 `app-api.md` 8.4와 같다(`{"id": "f_…", …}`). 그 ID를 `screen` 명령의 `data.file`로 답한다.
- 기기 토큰으로 되는 HTTP는 이것뿐이다(`android_control` 범위가 있을 때). 그 밖은 `403`.
- 그림은 늘 짧게만 남는다(`keep=short`를 빼도 그렇다).
- 기기 하나가 한 시간에 600장을 넘게 올리면 `429 too_many_uploads`다(고장 난 기기가 저장소를 채우지 않게).

## 6. 보안 요구 사항

- 토큰은 기기의 안전한 저장소에 둔다. 새면 관리 페이지에서 취소한다(열린 연결도 끊긴다).
- 받은 명령만 한다. 스스로 누르거나 입력하지 않는다.
- 화면 글과 그림에는 남의 대화가 들어 있을 수 있다. 데몬에만 보내고 기기에 오래 남기지 않는다.
- 비밀번호 칸의 글은 `ui`에 싣지 않는다. 화면 그림에 보이는 것은 데몬이 사람만 보게 다루지 않으니, 기기 쪽에서 비밀번호 입력 중에는 `screen`을 `failed`로 답해도 된다.

## 7. 예시 흐름

```
→ {"type":"hello","token":"lucia_…","android":{"model":"Pixel 8","sdk":35,"screen":{"width":1080,"height":2400,"density":2.625},"abilities":["info","screen","ui","tap","type","key","launch"]}}
← {"type":"welcome","v":2,…,"android":{"accepted":true,…}}
(Lucia가 android_look을 부름)
← {"type":"command","id":"c-1","op":"ui","args":{},"timeout_ms":20000}
→ {"type":"command_result","id":"c-1","ok":true,"data":{"package":"com.kakao.talk","nodes":[…]}}
← {"type":"command","id":"c-2","op":"screen","args":{"format":"jpeg"},"timeout_ms":20000}
(POST /v1/files?name=screen.jpg&keep=short → {"id":"f_9a…"})
→ {"type":"command_result","id":"c-2","ok":true,"data":{"file":"f_9a…","width":1080,"height":2400}}
(Lucia가 "보내기"를 누르려 함 → 데몬이 승인 카드를 소유자에게, 승인 뒤)
← {"type":"command","id":"c-3","op":"ui","args":{},"timeout_ms":20000}
→ {"type":"command_result","id":"c-3","ok":true,"data":{…}}
← {"type":"command","id":"c-4","op":"tap","args":{"x":995,"y":2210},"timeout_ms":20000}
→ {"type":"command_result","id":"c-4","ok":true,"data":{}}
```
