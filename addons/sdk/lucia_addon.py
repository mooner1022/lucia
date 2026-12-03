"""Lucia 애드온 SDK(프로토콜 판 1). 데몬이 애드온마다 이 파일을 경로에 넣어 준다(패키지에 복사하지 않는다).

애드온은 표준 입출력의 JSON 줄로 데몬과 말한다(사양: docs/addon-api.md). 이 모듈이 그 일을 맡고, 애드온은 처리
함수만 쓴다. 표준 라이브러리만 쓴다.

    from lucia_addon import Addon, AddonError, Proposal

    addon = Addon()

    @addon.tool("echo.say")              # 읽기 도구: (params, ctx) → 결과
    def say(params, ctx):
        return {"text": params["text"]}  # dict·list는 data, str은 text, Result(text, data)로 둘 다

    @addon.action("echo.buy")            # 쓰기·돈 도구: 준비와 실행을 나눈다
    class Buy:
        def prepare(self, params, ctx):  # 부수 효과 없이 확인·계산만
            return Proposal(title="사과 3개 사기", lines=["값 3,000원"], payload={"item": "apple", "qty": 3})
        def commit(self, payload, ctx):  # 사용자가 카드에서 승인한 payload 그대로 실행한다
            return f"샀다: {payload['item']}"

    addon.run()

- 데몬의 출구 프록시로만 바깥에 나간다. `addon.http`가 프록시를 쓰고, `urllib.request`도 이 모듈이 프록시를 깔아 둔다.
- `print`는 로그(표준 오류)로 간다. 표준 출력은 프로토콜 전용이다.
- 비밀(`addon.secrets`)을 로그나 결과에 넣지 않는다.
"""

import base64
import concurrent.futures
import json
import os
import sys
import threading
import traceback
import urllib.error
import urllib.parse
import urllib.request

API = 1
__all__ = ["Addon", "AddonError", "Proposal", "Result", "Context", "Http", "HttpResponse", "API"]


class AddonError(Exception):
    """사용자·모델에게 보일 실패. code는 짧은 영문(예: bad_params, denied, unavailable, rate_limited)."""

    def __init__(self, code, message):
        super().__init__(message)
        self.code = str(code)
        self.message = str(message)


class Proposal:
    """준비 단계의 결과: 카드 제목, 정리한 줄, 실행될 내용 전체(payload). payload는 그대로 카드에 보이고, 승인되면
    그대로 commit에 돌아온다. 1,500자(보기 좋게 편 JSON)를 넘으면 데몬이 받지 않는다.

    confirm=True: 이 동작은 사용자의 승인(카드)을 거쳐야 한다. 사용자가 도구를 "자율"(카드 없이)로 둔 때에도 데몬이
    카드로 돌린다. 애드온이 지키는 한도 밖의 동작(예: 사용자가 원래 가진 주식 팔기)에 쓴다."""

    def __init__(self, title, payload, lines=None, confirm=False):
        self.title = str(title)
        self.payload = payload
        self.lines = [str(x) for x in (lines or [])]
        self.confirm = bool(confirm)


class Result:
    """도구의 결과. text는 모델이 읽을 글(8 KB까지), data는 스크립트·Code mode가 받을 JSON."""

    def __init__(self, text=None, data=None):
        self.text = text
        self.data = data


class Context:
    """부탁 하나의 정보."""

    def __init__(self, addon, frame):
        self.addon = addon
        self.tool = frame.get("tool", "")
        self.phase = frame.get("phase", "read")
        self.initiator = (frame.get("context") or {}).get("initiator", "autonomous")
        # 카드 없이 실행되는 자율 호출인가(사용자가 도구를 자율로 두었다). 한도는 애드온이 지킨다.
        self.autonomous = bool((frame.get("context") or {}).get("autonomous", False))
        # 실행 단계의 승인 id(바깥 서비스의 중복 막기 키로 쓴다. 36자 이하).
        self.action = frame.get("action")

    @property
    def settings(self):
        return self.addon.settings


class HttpResponse:
    def __init__(self, status, headers, body):
        self.status = status
        self.headers = headers
        self.body = body

    @property
    def ok(self):
        return 200 <= self.status < 300

    @property
    def text(self):
        return self.body.decode("utf-8", "replace")

    def json(self):
        return json.loads(self.body.decode("utf-8")) if self.body else None


class Http:
    """데몬 출구 프록시를 거치는 작은 HTTP 클라이언트. 상태 코드와 상관없이 응답을 돌려준다(연결 실패만 AddonError)."""

    def __init__(self, proxy):
        handlers = []
        if proxy:
            u = urllib.parse.urlsplit(proxy["url"])
            netloc = "%s:%s@%s" % (
                urllib.parse.quote(proxy.get("username", "lucia"), safe=""),
                urllib.parse.quote(proxy.get("password", ""), safe=""),
                u.netloc,
            )
            url = urllib.parse.urlunsplit((u.scheme, netloc, "", "", ""))
            handlers.append(urllib.request.ProxyHandler({"http": url, "https": url}))
        else:
            handlers.append(urllib.request.ProxyHandler({}))
        self.opener = urllib.request.build_opener(*handlers)

    def request(self, method, url, params=None, headers=None, json_body=None, form=None, data=None, timeout=20):
        if params:
            q = urllib.parse.urlencode({k: v for k, v in params.items() if v is not None}, doseq=True)
            url = url + ("&" if "?" in url else "?") + q
        hdrs = dict(headers or {})
        body = data
        if json_body is not None:
            body = json.dumps(json_body, ensure_ascii=False).encode("utf-8")
            hdrs.setdefault("Content-Type", "application/json")
        elif form is not None:
            body = urllib.parse.urlencode(form).encode("utf-8")
            hdrs.setdefault("Content-Type", "application/x-www-form-urlencoded")
        hdrs.setdefault("User-Agent", "lucia-addon/1")
        req = urllib.request.Request(url, data=body, headers=hdrs, method=method.upper())
        try:
            with self.opener.open(req, timeout=timeout) as resp:
                return HttpResponse(resp.status, dict(resp.headers.items()), resp.read())
        except urllib.error.HTTPError as e:
            return HttpResponse(e.code, dict(e.headers.items()) if e.headers else {}, e.read() or b"")
        except (urllib.error.URLError, OSError) as e:
            reason = getattr(e, "reason", e)
            raise AddonError("network", "바깥 서비스에 닿지 못했다: %s" % reason) from None

    def get(self, url, **kw):
        return self.request("GET", url, **kw)

    def post(self, url, **kw):
        return self.request("POST", url, **kw)

    def delete(self, url, **kw):
        return self.request("DELETE", url, **kw)


class Addon:
    def __init__(self):
        self._tools = {}
        self._actions = {}
        self._on_start = None
        self._on_stop = None
        self._on_config = None
        self.id = ""
        self.name = ""
        self.version = ""
        self.settings = {}
        self.secrets = {}
        self.data_dir = os.getcwd()
        self.timezone = "UTC"
        self.http = Http(None)
        self._out = None
        self._out_lock = threading.Lock()
        self._stopping = threading.Event()

    # ── 선언 ───────────────────────────────────────────────

    def tool(self, name):
        """읽기 도구를 건다. 처리 함수: (params, ctx) → str | dict | list | Result."""

        def deco(fn):
            self._tools[name] = fn
            return fn

        return deco

    def action(self, name, prepare=None, commit=None):
        """쓰기·돈 도구를 건다. 클래스(prepare·commit 메서드)를 장식하거나 함수 둘을 준다.
        prepare(params, ctx) → Proposal, commit(payload, ctx) → 결과."""
        if prepare is not None and commit is not None:
            self._actions[name] = (prepare, commit)
            return None

        def deco(cls_or_obj):
            obj = cls_or_obj() if isinstance(cls_or_obj, type) else cls_or_obj
            self._actions[name] = (obj.prepare, obj.commit)
            return cls_or_obj

        return deco

    def on_start(self, fn):
        """init을 받은 뒤 한 번(설정·비밀이 채워진 뒤). 예외면 끝난다."""
        self._on_start = fn
        return fn

    def on_stop(self, fn):
        self._on_stop = fn
        return fn

    def on_config(self, fn):
        """설정이 바뀌었다: fn(changed_names). self.settings는 이미 새 값이다."""
        self._on_config = fn
        return fn

    # ── 보내기 ─────────────────────────────────────────────

    def _send(self, frame):
        line = json.dumps(frame, ensure_ascii=False, default=str)
        with self._out_lock:
            self._out.write(line + "\n")
            self._out.flush()

    def status(self, auth, detail=""):
        """인증 상태를 알린다: auth는 "ok" 또는 "failing". 관리 화면과 점검에 보인다(비밀을 넣지 않는다)."""
        self._send({"type": "status", "auth": auth, "detail": str(detail)[:300]})

    def path(self, *parts):
        """데이터 디렉터리 안의 경로(읽고 쓸 수 있는 유일한 곳)."""
        return os.path.join(self.data_dir, *parts)

    # ── 처리 ───────────────────────────────────────────────

    def _result_frame(self, rid, value):
        if isinstance(value, Proposal):
            return {"type": "result", "id": rid, "ok": True,
                    "proposal": {"title": value.title, "lines": value.lines, "payload": value.payload,
                                 "confirm": value.confirm}}
        if isinstance(value, Result):
            return {"type": "result", "id": rid, "ok": True, "text": value.text, "data": value.data}
        if isinstance(value, str):
            return {"type": "result", "id": rid, "ok": True, "text": value}
        if value is None:
            return {"type": "result", "id": rid, "ok": True, "text": "완료"}
        return {"type": "result", "id": rid, "ok": True, "data": value}

    def _handle(self, frame):
        rid = frame.get("id")
        tool = frame.get("tool", "")
        phase = frame.get("phase", "read")
        ctx = Context(self, frame)
        try:
            if phase == "read":
                fn = self._tools.get(tool)
                if fn is None:
                    raise AddonError("unknown_tool", "이 애드온에 읽기 도구 %s가 없다" % tool)
                value = fn(frame.get("params") or {}, ctx)
            elif phase == "prepare":
                pair = self._actions.get(tool)
                if pair is None:
                    raise AddonError("unknown_tool", "이 애드온에 동작 도구 %s가 없다" % tool)
                value = pair[0](frame.get("params") or {}, ctx)
                if not isinstance(value, Proposal):
                    raise AddonError("bad_prepare", "prepare는 Proposal을 돌려줘야 한다")
            elif phase == "commit":
                pair = self._actions.get(tool)
                if pair is None:
                    raise AddonError("unknown_tool", "이 애드온에 동작 도구 %s가 없다" % tool)
                # 실행은 카드에 보인 payload만으로 한다(준비 때의 상태를 쓰지 않는다).
                value = pair[1](frame.get("payload"), ctx)
            else:
                raise AddonError("bad_phase", "모르는 단계: %s" % phase)
            out = self._result_frame(rid, value)
        except AddonError as e:
            out = {"type": "result", "id": rid, "ok": False, "error": {"code": e.code, "message": e.message}}
        except Exception as e:  # noqa: BLE001
            traceback.print_exc(file=sys.stderr)
            out = {"type": "result", "id": rid, "ok": False,
                   "error": {"code": "failed", "message": "%s: %s" % (type(e).__name__, e)}}
        try:
            self._send(out)
        except (TypeError, ValueError) as e:
            self._send({"type": "result", "id": rid, "ok": False,
                        "error": {"code": "bad_result", "message": "결과를 JSON으로 바꾸지 못했다: %s" % e}})

    def _init(self, frame):
        if int(frame.get("api", 0)) > API:
            raise SystemExit("이 SDK보다 새 프로토콜(%s)이다" % frame.get("api"))
        info = frame.get("addon") or {}
        self.id = info.get("id", "")
        self.name = info.get("name", "")
        self.version = info.get("version", "")
        self.settings = frame.get("settings") or {}
        self.secrets = frame.get("secrets") or {}
        self.data_dir = frame.get("data_dir") or os.getcwd()
        self.timezone = frame.get("timezone") or "UTC"
        self.http = Http(frame.get("proxy"))
        # 애드온이 urllib을 직접 써도 프록시로 나가게 한다.
        urllib.request.install_opener(self.http.opener)

    def run(self, workers=4):
        """데몬과의 주고받기를 시작한다(돌아오지 않는다)."""
        # 표준 출력은 프로토콜 전용: 원래 fd 1을 따로 쥐고, fd 1과 sys.stdout은 표준 오류로 돌린다.
        self._out = os.fdopen(os.dup(1), "w", buffering=1, encoding="utf-8")
        os.dup2(2, 1)
        sys.stdout = sys.stderr
        stdin = sys.stdin
        first = stdin.readline()
        if not first:
            return
        self._init(json.loads(first))
        if self._on_start:
            self._on_start()
        names = sorted(set(self._tools) | set(self._actions))
        self._send({"type": "hello", "api": API, "tools": names})
        pool = concurrent.futures.ThreadPoolExecutor(max_workers=workers)
        for line in stdin:
            line = line.strip()
            if not line:
                continue
            try:
                frame = json.loads(line)
            except ValueError:
                continue
            kind = frame.get("type")
            if kind == "invoke":
                pool.submit(self._handle, frame)
            elif kind == "ping":
                self._send({"type": "pong", "id": frame.get("id")})
            elif kind == "config":
                self.settings = frame.get("settings") or self.settings
                if self._on_config:
                    try:
                        self._on_config(frame.get("changed") or [])
                    except Exception:  # noqa: BLE001
                        traceback.print_exc(file=sys.stderr)
            elif kind == "shutdown":
                break
        self._stopping.set()
        pool.shutdown(wait=True, cancel_futures=True)
        if self._on_stop:
            try:
                self._on_stop()
            except Exception:  # noqa: BLE001
                traceback.print_exc(file=sys.stderr)
        self._out.flush()
        os._exit(0)


def b64(s):
    return base64.b64encode(s.encode("utf-8")).decode("ascii")
