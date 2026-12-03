# Lucia 애드온 사양서(프로토콜 판 1)

애드온은 Lucia에 바깥 서비스 기능(예: 증권 계좌·시세·주문)을 붙이는 작은 패키지다. 데몬이 설치본을 격리된 자식 프로세스로
띄우고 표준 입출력의 JSON 줄로 주고받는다. 설계와 까닭은 결정 0074(`docs/decisions/0074-addons.md`)에 있다.

- 패키지는 선언 파일 `addon.toml`과 Python 코드다.
- 데몬이 SDK(`lucia_addon.py`)를 준다. 패키지에 복사하지 않는다(StarLight의 PluginCore처럼 호스트가 준다).
- 예: `addons/echo/`(시험용), `addons/tossinvest/`(토스증권).

## 1. 패키지

```
<디렉터리>/
  addon.toml        선언(아래 2장)
  main.py           진입 파일(선언의 entry)
  src/ vendor/      있으면 경로에 들어간다(순수 Python 의존성만, 설치할 때 네트워크에서 받지 않는다)
  README.md
```

- 20 MB, 파일 2,000개까지. 링크는 받지 않는다. `__pycache__`·`.git`·`*.pyc`는 복사하지 않는다.
- 런타임은 호스트의 python3(이 호스트는 3.14)이다. 호스트의 python3을 올리면 바이너리 의존성은 깨질 수 있으니 쓰지 않는다.

## 2. 선언 `addon.toml`

```toml
id = "toss"                    # 영문 소문자로 시작, 소문자·숫자·밑줄 2~24자. 도구 이름의 앞마디
name = "토스증권"               # 한 줄 40자
version = "0.1.0"              # 영문·숫자·.+-_ 32자. 같은 번호는 다시 설치하지 않는다(올려서 설치한다)
about = "토스증권 계좌·시세·주문"  # 한 줄 200자. Lucia의 맥락(<addons>)에 들어간다
api = 1                        # 필요한 최소 프로토콜 판(기본 1)
python = ">=3.12"              # 선택
entry = "main.py"              # 패키지 안 상대 경로
hosts = ["openapi.tossinvest.com"]   # 나가는 https 호스트(16개까지, 정확한 이름, 와일드카드·IP·포트 없이)

[[setting]]                    # 관리 화면 폼이 그린다(32개까지)
name = "max_order_krw"
label = "한 건 상한(원)"
about = "이보다 큰 주문은 준비 단계에서 거절한다"
type = "decimal"               # text | textarea | number | decimal | toggle | select
default = "1000000"
required = false
# min = 0, max = 100, options = [{ value = "KR", label = "국내" }]  (select)

[[secret]]                     # 관리 화면에서 넣는다(다시 보이지 않는다, 8개까지)
name = "client_id"
label = "앱 키"
required = true

[[tool]]                       # 64개까지
name = "toss.quote"            # "<id>.<동작>"(동작은 소문자로 시작 40자)
description = "종목 현재가를 본다"  # 한 줄 300자: 언제 쓰는지와 무엇이 돌아오는지
effect = "read"                # read | write | money
private = true                 # 사용자의 비공개 자료를 돌려준다
timeout = 20                   # 답 시간(초, 1~120, 기본 40)
params = '{"type": "object", "properties": {"symbols": {"type": "array", "items": {"type": "string"}}}, "required": ["symbols"]}'
# 쓰기·돈 도구: approval_ttl = 300  (카드 수명 초. 돈 60~1800 기본 300, 쓰기 60~86400 기본 1800)
# 쓰기·돈 도구: self_limited = true  (스스로 한도를 지킨다. 그래야 사용자가 "자율"을 켤 수 있다, 3장·결정 0075)
```

- `params`는 JSON Schema 객체(`type = "object"`)다. TOML 표(`[tool.params]`)나 JSON 글로 쓴다. 4 KB까지.
- **`effect`는 애드온의 주장일 뿐이다.** 사용자가 관리 화면에서 도구마다 등급을 확정해야 부를 수 있다(3장).
- 선언이 바뀌면(설명·인자·효과·비공개·한도 선언) 그 도구는 다시 확인 전으로 돌아간다.
- `self_limited`는 쓰기·돈 도구에만 쓴다. 적으면 애드온이 약속하는 것: 사용자가 정한 한도(설정)를 넘는 동작은 준비에서
  거절하고, 한도 밖의 동작(예: 맡기지 않은 자산을 건드림)은 `proposal.confirm = true`로 카드를 청하고, 실행 직전에 한도를
  다시 본다. 데몬은 서비스를 모르므로 이 한도를 셀 수 없다. **카드 없이 실행할 때는 이 코드가 곧 경계다.**

## 3. 등급과 부르는 실행

| 확정 등급 | 사람이 대화 중 | 맡긴 일(작업·대화에서 건 후속 조치) | 맡긴 일의 스크립트 | 사람 없는 실행(브리핑·루틴·루틴이 깨운 실행) | 사람 없는 스크립트 |
|---|---|---|---|---|---|
| 읽기 + "사람 없이도" | 부른다 | 부른다 | 부른다 | 부른다 | 부른다 |
| 읽기 | 부른다 | 부른다 | 부른다 | 거부 | 거부 |
| 쓰기·돈 + 자율 + "사람 없이도" | 카드 없이 실행 | 카드 없이 실행 | 거부 | 카드 없이 실행 | 거부 |
| 쓰기·돈 + 자율 | 카드 없이 실행 | 카드 없이 실행 | 거부 | 거부 | 거부 |
| 쓰기 | 승인 카드 | 승인 카드 | 거부 | 거부 | 거부 |
| 돈 | 승인 카드(권한 모드 무관) | 거부 | 거부 | 거부 | 거부 |
| 확인 전·끔 | 거부 | 거부 | 거부 | 거부 | 거부 |

- 선언이 읽기면 읽기·끔만 둘 수 있다(쓰기로 올리면 준비 단계가 없어 부를 수 없다). 쓰기는 읽기·쓰기·돈·끔, 돈은 돈·끔만.
- **자율**(결정 0075): 사용자가 관리 화면에서 도구마다 켠다(기본 꺼짐). `self_limited`를 선언한 쓰기·돈 도구만 켤 수 있고,
  CLI `--accept-declared`는 켜지 않는다. 자율 도구는 승인 카드 대신 버튼 없는 기록 카드를 남기고 바로 실행한다. 애드온이
  `proposal.confirm`으로 카드를 청하면 그 한 건은 카드로 간다(카드를 올릴 수 없는 실행이면 거부). 엄격 모드면 자율이 꺼진다.
  스크립트는 자율로 실행하지 않는다(읽기로 조건을 보고 `lucia.wake`로 Lucia를 깨운다). Code mode 포그라운드는 대화로 본다.
- `private` 도구는 여러 사람이 보는 대화(서버 채널, 단체방)에서 거부한다. 돈 도구는 공개 대화이거나 이름으로만 보낸 사람을
  아는 브리지 대화면 거부하고, 카드로 갈 때는 어느 대화인지 확인하지 못해도 거부한다.
- 돈 동작(카드와 자율을 함께)은 애드온마다 하루 상한이 있다. 기본 20번, 관리 화면에서 1~500으로 바꾼다.
- 같은 내용(도구·실행 내용)의 요청이 카드로 기다리거나 실행 중이면 새로 만들지 않는다.

## 4. 프로토콜

표준 입출력의 JSON 줄(UTF-8, 한 줄 2 MB까지)이다. 표준 오류는 로그다(관리 화면에 가려서 보인다). SDK가 다 맡으므로 보통은
읽지 않아도 된다.

### 데몬 → 애드온

```json
{"type": "init", "api": 1, "addon": {"id": "toss", "name": "토스증권", "version": "0.1.0"},
 "settings": {"max_order_krw": "1000000"}, "secrets": {"client_id": "…", "client_secret": "…"},
 "data_dir": "/…/addons/toss/data", "proxy": {"url": "http://127.0.0.1:47812", "username": "lucia", "password": "…"},
 "timezone": "Asia/Seoul", "tools": ["toss.quote", "…"]}
{"type": "invoke", "id": "d-1a2b3c4d5e6f", "tool": "toss.quote", "phase": "read", "params": {…},
 "context": {"initiator": "human"}, "timeout": 20}
{"type": "invoke", "id": "d-…", "tool": "toss.order_place", "phase": "prepare", "params": {…},
 "context": {"initiator": "human", "autonomous": true}, "timeout": 30}
{"type": "invoke", "id": "d-…", "tool": "toss.order_place", "phase": "commit", "action": "<승인 id 32자>",
 "params": {…가린 인자…}, "payload": {…카드에 보인 그대로…}, "context": {"initiator": "approved", "autonomous": true}, "timeout": 40}
{"type": "config", "settings": {…새 값 전부…}, "changed": ["max_order_krw"]}
{"type": "ping", "id": 7}
{"type": "shutdown"}
```

- `init`은 첫 줄 하나다. **비밀은 이 줄로만 간다**(환경 변수·명령줄에 없다).
- `initiator`: `human`(사람이 대화 중), `delegated`(맡긴 일), `autonomous`(사람 없는 실행), `approved`(승인된 실행).
- `context.autonomous`(쓰기·돈의 `prepare`·`commit`): 참이면 카드 없이 실행되는 호출이다(사용자가 그 도구를 자율로 뒀다).
  애드온은 이때 한도를 더 엄격히 보고, 한도 밖이면 거절하거나 `proposal.confirm`으로 카드를 청한다.
- `commit`은 사용자가 카드에서 승인했거나 자율 도구의 준비가 끝난 뒤에만 온다. **`payload`만으로 실행한다**(준비 때의
  상태나 `params`를 쓰지 않는다). `action`은 바깥 서비스의 중복 막기 키로 쓴다. 자율 실행이면 데몬이 그 사이 자율이
  꺼지지 않았는지 다시 보고 보낸다.
- 비밀이 바뀌면 데몬이 애드온을 다시 띄운다. 설정은 `config`로 온다.

### 애드온 → 데몬

```json
{"type": "hello", "api": 1, "tools": ["toss.quote", "toss.order_place"]}
{"type": "result", "id": "d-…", "ok": true, "text": "삼성전자 71,000원", "data": {…}}
{"type": "result", "id": "d-…", "ok": true, "proposal": {"title": "삼성전자 10주 지정가 매수", "lines": ["…"], "payload": {…}}}
{"type": "result", "id": "d-…", "ok": false, "error": {"code": "insufficient_buying_power", "message": "…"}}
{"type": "status", "auth": "failing", "detail": "허용 IP가 아니다(403 ip-not-allowed)"}
{"type": "pong", "id": 7}
```

- `hello`는 10초 안에 보낸다. 선언에 없는 도구는 받지 않는다.
- `commit`의 오류 코드 `unknown_result`는 "바깥 서비스가 받았는지 모른다"는 뜻으로 약속돼 있다. 데몬은 실패가 아니라
  **결과 모름**으로 카드와 기록에 남기고, Lucia에게 조회 도구로 확인하라고 한다(다시 보내지 않는다).
- 답은 도구의 `timeout` 안에. 모델은 45초까지 기다리고, 그 뒤에는 데몬이 계속 기다려 `addon_result`로 준다.
- `text`는 모델이 읽는 글(8 KB까지), `data`는 스크립트·Code mode가 받는 JSON(64 KB까지). 둘 다 외부 데이터로 감싸진다.
- `proposal`: `title`은 한 줄 120자, `lines`는 12줄·200자까지, `payload`는 보기 좋게 편 JSON 1,500자까지(넘으면 데몬이
  카드를 만들지 않는다). **`payload`는 실행될 내용 전체다**: 카드에 그대로 보이고 승인되면 그대로 `commit`에 온다.
  바깥 서비스에 보낼 요청 말고 애드온의 장부용 칸(예: 토스 애드온의 `est_krw`·`book`)을 함께 실어도 되지만, `commit`은
  이 `payload`만으로 실행해야 한다. `confirm: true`는 "이 한 건은 사용자가 승인해야 한다"는 뜻이다(자율 도구여도 카드).
- 30초마다 오는 `ping`에 10초 안에 `pong`하지 않으면 끝낸다. 분당 60번, 한꺼번에 4개까지 부탁한다.

## 5. SDK

```python
from lucia_addon import Addon, AddonError, Proposal, Result

addon = Addon()

@addon.tool("echo.say")                      # 읽기: (params, ctx) → str | dict | list | Result
def say(params, ctx):
    return Result(text="…", data={…})

@addon.action("echo.buy")                    # 쓰기·돈
class Buy:
    def prepare(self, params, ctx):          # 부수 효과 없이 확인·계산만 → Proposal. ctx.autonomous = 카드 없는 호출
        return Proposal(title="…", lines=["…"], payload={…}, confirm=False)  # confirm=True: 이 건은 카드로
    def commit(self, payload, ctx):          # 카드에 보인 payload 그대로 실행. ctx.action = 승인 id
        return Result(text="…", data={…})

@addon.on_start                              # init 뒤 한 번
def started():
    addon.status("ok", "…")                  # 인증 상태: "ok" | "failing"

addon.run()
```

- `addon.settings`, `addon.secrets`, `addon.path(…)`(데이터 디렉터리, 유일하게 쓸 수 있는 곳), `addon.timezone`.
- `addon.http.get/post/delete(url, params=, headers=, json_body=, form=, timeout=)` → `HttpResponse(status, headers, body, .json(), .text)`.
  데몬 출구 프록시를 거친다. 연결 실패만 `AddonError("network")`다. `urllib.request`를 직접 써도 같은 프록시로 나간다.
- `AddonError(code, message)`: 모델·사용자에게 보일 실패. 그 밖의 예외는 `failed`가 되고 표준 오류에 traceback이 남는다.
- `print`는 로그로 간다(표준 출력은 프로토콜 전용). 비밀을 로그나 결과에 넣지 않는다.

## 6. 격리(애드온이 할 수 없는 것)

데몬은 애드온을 같은 사용자로 띄우되 런처(`luciad addon-runner`)가 묶는다(`poc/RESULTS.md` PA1):

- 파일: 런타임·패키지·SDK는 읽기만, 데이터 디렉터리만 읽고 쓰기. 홈·설정·자격 증명·`/proc`·`/tmp`에 닿지 않는다.
- 네트워크: TCP 연결은 데몬 출구 프록시 하나. 프록시는 선언한 `hosts`만 연다(사용자 차단 목록과 사설 주소 검사는 그대로).
  UDP·유닉스 소켓(Docker 등)·bind는 없다. 이름 풀이는 프록시가 한다.
- 프로세스: 새 프로세스·다른 프로그램 실행·ptrace·io_uring·이름공간이 없다. 스레드는 된다.
- 선언한 호스트는 다른 길(Lucia의 쉘·스크립트·브라우저)에서 막힌다. 그 서비스는 이 애드온으로만 쓴다.

## 7. 설치와 점검

```sh
# 점검: 실제 런처로 띄워 시작 인사·생존 확인을 본다(모델·네트워크·비밀 없음)
luciad addon check addons/echo
# 출구 프록시를 띄워 선언한 호스트로 실제로 나가며 읽기 도구 하나를 부른다(비밀은 주지 않는다)
luciad addon check <디렉터리> --net --call <도구> --args '{"…": "…"}'
# 설치(검토 대기로 넣는다. 켜지 않는다)
luciad addon install <디렉터리|zip> --config <설정 파일>
luciad addon list --config <설정 파일>
# 데몬이 꺼져 있을 때(또는 개발 설정): 관리 화면의 [설치 확인]·[켜기]·[끄기]와 같다. 도는 데몬에는 다음 시작 때 반영된다
luciad addon confirm <id> <판> [--accept-declared] --config <설정 파일>
luciad addon enable|disable <id> --config <설정 파일>
```

그 뒤 관리 화면 "애드온"에서: 선언(호스트·도구·효과·바뀐 점)을 검토하고 [설치 확인] → 비밀·설정을 넣고 → [켜기].
업데이트는 판을 올려 다시 설치하고 검토한다. [이전 판으로]로 바로 앞 판으로 돌아간다.

## 8. 쓰기·돈 동작의 흐름

1. Lucia가 `addon_call(tool, args)`를 부른다.
2. 데몬이 등급과 실행 범위를 본다. 쓰기·돈이면 `prepare`를 보낸다.
3. 애드온이 `proposal`을 돌려준다(부수 효과 없이).
4. 데몬이 승인 카드를 올린다: 애드온 이름·판·도구, 제목, 줄, **실행될 payload 전체**. 수명은 `approval_ttl`이다.
5. 사용자가 [실행]을 누르면 데몬이 판·선언·등급이 그대로인지 보고 `commit`을 보낸다(늦은 승인은 실행하지 않는다).
6. 결과가 카드에 남고, 기다리던 대화 실행이 받거나(35초 안), 아니면 1분 뒤 이어 하기 후속 조치가 그 대화에서 알린다.
7. `commit` 중에 프로세스가 죽거나 시간을 넘기면 "결과 모름"이다. 데몬은 다시 보내지 않는다. 애드온의 조회 도구로 확인한다.

자율 도구는 3·4·5 대신(결정 0075):

- 데몬이 `context.autonomous = true`로 `prepare`를 보내고, `proposal.confirm`이 거짓이면 카드 없는 승인 요청을 만든다.
  데스크가 바로 판·선언·등급·자율이 그대로인지 보고 `commit`을 보낸다.
- 결과는 같은 `addon_call`이 받는다(시간 안에 끝나지 않으면 부탁 id로 `addon_result`). 알림 받을 곳에는 버튼 없는 기록
  카드가 남는다. 방해 금지 시간에 한 것은 모아 뒀다가 끝나면 한 메시지로 보낸다.
