"""패키지 전체 시험: 선언(addon.toml)이 데몬 규칙을 지키는지, SDK를 거친 도구 호출, 실제 자식 프로세스(비밀·네트워크 없이)."""

import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest

from lucia_addon import Addon

from fake_toss import FakeToss
from toss import wiring

PKG = os.path.normpath(os.path.join(os.path.dirname(__file__), ".."))
SDK = os.path.normpath(os.path.join(PKG, "..", "sdk"))
BOOTSTRAP = ("import sys, runpy\npkg, sdk, entry = sys.argv[1], sys.argv[2], sys.argv[3]\nsys.argv = [entry]\n"
             "sys.path[:0] = [sdk, pkg + '/vendor', pkg + '/src', pkg]\nrunpy.run_path(pkg + '/' + entry, run_name='__main__')\n")


def manifest():
    with open(os.path.join(PKG, "addon.toml"), "rb") as f:
        return tomllib.load(f)


class ManifestTest(unittest.TestCase):
    """데몬의 선언 확인(crates/luciad/src/addons/manifest.rs)과 같은 규칙을 이 패키지에 건다."""

    def setUp(self):
        self.m = manifest()
        self.tools = {t["name"]: t for t in self.m["tool"]}

    def test_header(self):
        m = self.m
        self.assertEqual((m["id"], m["name"], m["version"]), ("toss", "토스증권", "0.3.1"))
        self.assertTrue(re.fullmatch(r"[a-z][a-z0-9_]{1,23}", m["id"]))
        self.assertLessEqual(len(m["about"]), 200)
        self.assertNotIn("\n", m["about"])
        self.assertEqual(m["python"], ">=3.12")
        self.assertEqual(m["entry"], "main.py")
        self.assertTrue(os.path.isfile(os.path.join(PKG, m["entry"])))
        self.assertEqual(m["hosts"], ["openapi.tossinvest.com"])

    def test_tools(self):
        expected = {
            "accounts": "read", "holdings": "read", "buying_power": "read", "quote": "read", "candles": "read",
            "stock_search": "read", "market": "read", "orders": "read", "transactions": "read",
            "conditional_orders": "read", "budget": "read", "order_place": "money", "order_modify": "money", "order_cancel": "money",
            "conditional_order_place": "money", "conditional_order_cancel": "money"}
        self.assertEqual({n.split(".", 1)[1]: t["effect"] for n, t in self.tools.items()}, expected)
        for name, t in self.tools.items():
            self.assertTrue(re.fullmatch(r"toss\.[a-z][a-z0-9_]{0,39}", name), name)
            self.assertTrue(t["description"].strip() and "\n" not in t["description"], name)
            self.assertLessEqual(len(t["description"]), 300, name)
            self.assertIs(t.get("private"), True, name)  # 자료 사용 조건: 모든 도구가 비공개
            params = json.loads(t["params"])
            self.assertEqual(params["type"], "object", name)
            self.assertLessEqual(len(json.dumps(params, ensure_ascii=False, separators=(",", ":"))), 4096, name)
            for req in params.get("required", []):
                self.assertIn(req, params["properties"], name)
            if "timeout" in t:
                self.assertTrue(1 <= t["timeout"] <= 120, name)
            if t["effect"] == "money":
                self.assertEqual(t["approval_ttl"], 300, name)
                self.assertIs(t.get("self_limited"), True, name)  # 애드온이 스스로 한도를 지킨다고 선언해야 사용자가 자율로 둘 수 있다
            else:
                self.assertNotIn("approval_ttl", t, name)
                self.assertNotIn("self_limited", t, name)

    def test_settings_and_secrets(self):
        names = set()
        for s in self.m["setting"]:
            self.assertTrue(re.fullmatch(r"[a-z][a-z0-9_]{0,31}", s["name"]))
            self.assertNotIn(s["name"], names)
            names.add(s["name"])
            self.assertLessEqual(len(s["label"]), 40, s["name"])
            self.assertLessEqual(len(s.get("about", "")), 200, s["name"])
            self.assertIn(s["type"], ("text", "textarea", "number", "decimal", "toggle", "select"))
            if s["type"] == "select":
                self.assertIn(s["default"], [o["value"] for o in s["options"]])
            if s["type"] == "toggle":
                self.assertIs(s["default"], False)
            if s["type"] == "decimal":
                self.assertTrue(re.fullmatch(r"\d+(\.\d+)?", s["default"]))
        self.assertEqual(
            names, {"account_seq", "lucia_principal_krw", "max_order_krw", "daily_max_krw", "markets", "allow_market_orders",
                    "allow_high_value"})
        defaults = {s["name"]: s["default"] for s in self.m["setting"]}
        self.assertEqual(defaults["lucia_principal_krw"], "0")
        self.assertEqual(defaults["max_order_krw"], "1000000")
        self.assertEqual(defaults["daily_max_krw"], "3000000")
        self.assertEqual(defaults["markets"], "KR,US")
        self.assertEqual([x["name"] for x in self.m["secret"]], ["client_id", "client_secret"])
        self.assertTrue(all(x.get("required") for x in self.m["secret"]))
        for x in self.m["secret"]:
            self.assertLessEqual(len(x["label"]), 40)
            self.assertNotIn(x["name"], names)

    def test_settings_defaults_parse_like_the_service(self):
        from toss.settings import Settings

        s = Settings({x["name"]: x["default"] for x in self.m["setting"]})
        self.assertEqual((str(s.max_order_krw), str(s.daily_max_krw)), ("1000000", "3000000"))
        self.assertEqual(s.markets, {"KR", "US"})
        self.assertEqual(s.lucia_principal_krw, 0)  # 기본은 매수하지 않는다
        self.assertFalse(s.allow_market_orders)
        self.assertFalse(s.allow_high_value)

    def test_readme_lists_every_tool(self):
        with open(os.path.join(PKG, "README.md"), encoding="utf-8") as f:
            readme = f.read()
        for name in self.tools:
            self.assertIn(name, readme)

    def test_no_secrets_or_sdk_copy_in_package(self):
        self.assertFalse(os.path.exists(os.path.join(PKG, "lucia_addon.py")))
        for dirpath, _, files in os.walk(PKG):
            if "__pycache__" in dirpath:
                continue
            for f in files:
                if f.endswith((".py", ".toml", ".md")):
                    with open(os.path.join(dirpath, f), encoding="utf-8") as fh:
                        text = fh.read()
                    self.assertNotRegex(text, r"tsck_live_[A-Za-z0-9]{8,}", f)


class Capture:
    """SDK의 표준 출력 대신 프레임을 모은다."""

    def __init__(self):
        self.frames = []

    def write(self, s):
        for line in s.splitlines():
            if line.strip():
                self.frames.append(json.loads(line))

    def flush(self):
        pass

    def results(self):
        return [f for f in self.frames if f["type"] == "result"]


def init_frame(fake, data_dir, secrets=True, settings=None):
    return {"type": "init", "api": 1, "addon": {"id": "toss", "name": "토스증권", "version": "0.1.0"},
            "settings": settings or {"max_order_krw": "1000000", "daily_max_krw": "3000000", "markets": "KR,US",
                                     "allow_market_orders": False, "allow_high_value": False, "account_seq": "",
                                     "lucia_principal_krw": "100000000000"},
            "secrets": {"client_id": fake.client_id, "client_secret": fake.client_secret} if secrets else {},
            "data_dir": data_dir, "proxy": None, "timezone": "Asia/Seoul"}


class WiringTest(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def build(self, secrets=True):
        addon = Addon()
        addon._out = Capture()
        holder = wiring.register(addon, base_url=self.fake.url, sleep=lambda s: None)
        addon._init(init_frame(self.fake, self.tmp.name, secrets))
        addon._on_start()
        return addon, holder

    def call(self, addon, tool, params=None, phase="read", **extra):
        n = len(addon._out.results())
        frame = {"type": "invoke", "id": "r%d" % n, "tool": tool, "phase": phase, "params": params or {},
                 "context": {"initiator": "human"}}
        frame.update(extra)
        addon._handle(frame)
        return addon._out.results()[-1]

    def test_declared_tools_match_registered_handlers(self):
        addon, _ = self.build()
        registered = set(addon._tools) | set(addon._actions)
        self.assertEqual(registered, {t["name"] for t in manifest()["tool"]})
        self.assertEqual(len(registered), 16)
        money = {t["name"] for t in manifest()["tool"] if t["effect"] == "money"}
        self.assertEqual(set(addon._actions), money)
        self.assertEqual(set(addon._tools), registered - money)

    def test_start_makes_no_network_call_and_sets_no_status_with_credentials(self):
        self.build()
        self.assertEqual(self.fake.calls, [])

    def test_read_tool_through_sdk_frames(self):
        addon, _ = self.build()
        res = self.call(addon, "toss.accounts")
        self.assertTrue(res["ok"])
        self.assertIn("accountSeq 1", res["text"])
        self.assertEqual(res["data"][0]["accountSeq"], 1)
        ok = [f for f in addon._out.frames if f["type"] == "status"]
        self.assertEqual(ok[-1]["auth"], "ok")

    def test_money_flow_prepare_then_commit(self):
        addon, _ = self.build()
        prep = self.call(addon, "toss.order_place", {"symbol": "005930", "side": "BUY", "quantity": "10", "price": "70000"},
                         phase="prepare")
        self.assertTrue(prep["ok"], prep)
        proposal = prep["proposal"]
        self.assertIs(proposal["confirm"], False)  # 루시아 몫 안의 동작: 자율이면 카드 없이
        self.assertTrue(proposal["title"].startswith("삼성전자(005930) 매수 10주"))
        self.assertLessEqual(len(proposal["lines"]), 12)
        done = self.call(addon, "toss.order_place", phase="commit", action="c" * 32, payload=proposal["payload"])
        self.assertTrue(done["ok"], done)
        self.assertIn("주문을 접수했다", done["text"])
        sent = [c for c in self.fake.calls if c["method"] == "POST" and c["path"] == "/api/v1/orders"]
        self.assertEqual(len(sent), 1)
        self.assertEqual(sent[0]["body"]["clientOrderId"], "c" * 32)

    def test_confirm_and_autonomous_travel_through_the_sdk_frames(self):
        addon, _ = self.build()
        owner = {"symbol": "005930", "side": "SELL", "quantity": "1", "price": "70000", "from_owner": True}
        prep = self.call(addon, "toss.order_place", owner, phase="prepare")
        self.assertTrue(prep["ok"], prep)
        self.assertIs(prep["proposal"]["confirm"], True)  # 내 주식 매도는 자율이어도 카드
        self.assertEqual(prep["proposal"]["payload"]["book"], "owner")
        big = {"symbol": "005930", "side": "BUY", "quantity": "1429", "price": "70000"}
        auto = {"initiator": "autonomous", "autonomous": True}
        self.fake.buying_power["KRW"] = "100000000000"
        addon.settings = dict(addon.settings, max_order_krw="5000000000", daily_max_krw="9000000000",
                              lucia_principal_krw="100000000000", allow_high_value=True)
        res = self.call(addon, "toss.order_place", big, phase="prepare", context=auto)
        self.assertTrue(res["ok"], res)
        self.assertIs(res["proposal"]["payload"]["body"]["confirmHighValueOrder"], True)
        self.assertIs(res["proposal"]["confirm"], True)  # 고액 확인 플래그가 들면 자율이어도 카드로
        payload = res["proposal"]["payload"]
        done = self.call(addon, "toss.order_place", phase="commit", action="d" * 32, payload=payload, context=auto)
        self.assertFalse(done["ok"])
        self.assertEqual(done["error"]["code"], "high_value_refused")  # 실행 프레임의 autonomous가 닿았다: 카드 없이는 하지 않는다
        sent = [c for c in self.fake.calls if c["method"] == "POST" and c["path"] == "/api/v1/orders"]
        self.assertEqual(sent, [])
        done = self.call(addon, "toss.order_place", phase="commit", action="e" * 32, payload=payload,
                         context={"initiator": "approved", "autonomous": False})
        self.assertTrue(done["ok"], done)  # 카드로 승인된 실행이면 된다

    def test_errors_become_error_frames(self):
        addon, _ = self.build()
        res = self.call(addon, "toss.order_place", {"symbol": "005930", "side": "BUY", "quantity": "10", "price": 70000.5},
                        phase="prepare")
        self.assertFalse(res["ok"])
        self.assertEqual(res["error"]["code"], "bad_params")
        res = self.call(addon, "toss.quote", {"symbols": ["NOPE"]})
        self.assertEqual(res["error"]["code"], "stock_not_found")

    def test_missing_credentials_do_not_crash(self):
        addon, holder = self.build(secrets=False)
        statuses = [f for f in addon._out.frames if f["type"] == "status"]
        self.assertEqual(statuses[0]["auth"], "failing")
        self.assertIn("앱 키", statuses[0]["detail"])
        self.assertIsNone(holder.service)
        for tool, phase in (("toss.accounts", "read"), ("toss.order_place", "prepare"), ("toss.order_cancel", "commit")):
            res = self.call(addon, tool, {}, phase=phase, payload={})
            self.assertFalse(res["ok"])
            self.assertEqual(res["error"]["code"], "no_credentials")
        self.assertEqual(self.fake.calls, [])

    def test_whitespace_only_credentials_count_as_missing(self):
        addon = Addon()
        addon._out = Capture()
        wiring.register(addon, base_url=self.fake.url)
        frame = init_frame(self.fake, self.tmp.name)
        frame["secrets"] = {"client_id": "  ", "client_secret": ""}
        addon._init(frame)
        addon._on_start()
        self.assertEqual([f for f in addon._out.frames if f["type"] == "status"][0]["auth"], "failing")

    def test_config_change_forgets_default_account(self):
        addon, holder = self.build()
        self.call(addon, "toss.holdings")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 1)
        self.call(addon, "toss.holdings")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 1)
        addon.settings = dict(addon.settings, account_seq="")
        addon._on_config(["account_seq"])
        self.call(addon, "toss.holdings")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 2)

    def test_settings_are_read_live(self):
        addon, _ = self.build()
        addon.settings = dict(addon.settings, max_order_krw="100")  # 설정이 바뀌면 다음 호출부터 적용
        res = self.call(addon, "toss.order_place", {"symbol": "005930", "side": "BUY", "quantity": "10", "price": "70000"},
                        phase="prepare")
        self.assertEqual(res["error"]["code"], "limit_exceeded")


@unittest.skipUnless(os.path.isfile(os.path.join(SDK, "lucia_addon.py")), "SDK 디렉터리가 없다")
class ProcessTest(unittest.TestCase):
    """데몬이 하는 대로 python3을 띄운다(비밀·네트워크 없음): hello, 상태, ping, 호출, 끝내기."""

    def test_starts_without_secrets_says_hello_and_answers_ping(self):
        manifest_tools = sorted(t["name"] for t in manifest()["tool"])
        with tempfile.TemporaryDirectory() as data:
            env = {"HOME": data, "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1",
                   "PYTHONIOENCODING": "utf-8"}
            proc = subprocess.Popen(
                [sys.executable, "-I", "-u", "-X", "utf8", "-c", BOOTSTRAP, PKG, SDK, "main.py"],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, cwd=data, env=env)
            self.addCleanup(lambda: proc.poll() is None and proc.kill())
            init = init_frame(FakeToss(), data, secrets=False)
            proc.stdin.write(json.dumps(init) + "\n")
            proc.stdin.flush()
            hello = None
            while hello is None:  # hello까지 읽는다(그 앞에 상태 프레임이 올 수 있다)
                line = proc.stdout.readline()
                self.assertTrue(line, "프로세스가 hello 전에 끝났다")
                frame = json.loads(line)
                if frame["type"] == "hello":
                    hello = frame
                elif frame["type"] == "status":
                    self.assertEqual(frame["auth"], "failing")
            self.assertEqual(sorted(hello["tools"]), manifest_tools)
            for frame in ({"type": "ping", "id": "p1"},
                          {"type": "invoke", "id": "r1", "tool": "toss.holdings", "phase": "read", "params": {}},
                          {"type": "shutdown"}):
                proc.stdin.write(json.dumps(frame) + "\n")
            proc.stdin.flush()
            out, err = proc.communicate(timeout=15)  # 답과 끝내기: 순서는 정해져 있지 않다
            frames = [json.loads(x) for x in out.splitlines() if x.strip()]
            self.assertEqual([f["id"] for f in frames if f["type"] == "pong"], ["p1"])
            res = [f for f in frames if f["type"] == "result"][0]
            self.assertFalse(res["ok"])
            self.assertEqual(res["error"]["code"], "no_credentials")
            self.assertEqual(proc.returncode, 0)
            self.assertNotIn("Traceback", err)


if __name__ == "__main__":
    unittest.main()
