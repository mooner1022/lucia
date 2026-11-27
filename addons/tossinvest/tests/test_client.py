import threading
import unittest

from lucia_addon import AddonError

from fake_toss import FakeToss
from helpers import FakeClock, make_client, wall_at
from helpers import StatusLog as StatusLogLocal
from toss.client import MSG_IP_NOT_ALLOWED, RateLimiter, TossApiError, TossClient


class ClientTokenTest(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)

    def test_one_token_is_reused(self):
        client, _, status = make_client(self.fake)
        for _ in range(4):
            self.assertEqual(client.get("/api/v1/accounts", "ACCOUNT")[0]["accountSeq"], 1)
        self.assertEqual(self.fake.tokens_issued, 1)
        self.assertEqual(client.token_issues, 1)
        self.assertEqual(status.last, ("ok", "정상"))
        # 토큰 발급은 form 본문으로, 비밀은 URL에 없다
        call = self.fake.calls_to("POST", "/oauth2/token")[0]
        self.assertEqual(call["form"]["grant_type"], "client_credentials")
        self.assertIn("x-www-form-urlencoded", call["content_type"])

    def test_revoked_token_is_reissued_once(self):
        client, _, _ = make_client(self.fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        self.fake.issue_token_elsewhere()  # 다른 곳이 같은 키로 토큰을 받아 내 토큰이 끊긴다
        self.assertEqual(client.get("/api/v1/accounts", "ACCOUNT")[0]["accountSeq"], 1)
        self.assertEqual(self.fake.tokens_issued, 3)  # 처음 1 + 다른 곳 1 + 다시 받기 1
        failed = [c for c in self.fake.calls_to("GET", "/api/v1/accounts")]
        self.assertEqual(len(failed), 3)  # 성공, 401, 성공

    def test_expired_token_is_reissued_once(self):
        client, _, _ = make_client(self.fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        self.fake.expire_current()
        client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(self.fake.tokens_issued, 2)

    def test_second_revocation_is_an_error_and_status_fails(self):
        client, _, status = make_client(self.fake)
        orig = self.fake._token_endpoint

        def endpoint(form):  # 받자마자 다른 곳이 또 받아 끊기는 상황
            out = orig(form)
            self.fake.revoked.add(self.fake.current_token)
            return out

        self.fake._token_endpoint = endpoint
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "token_revoked")
        self.assertEqual(status.last[0], "failing")
        self.assertIn("token-revoked", status.last[1])
        self.assertEqual(client.token_issues, 2)  # 처음 1 + 다시 받기 1: 더 받지 않는다(서로 끊는 싸움을 하지 않는다)

    def test_near_expiry_refreshes_before_the_call(self):
        self.fake.expires_in = 1000
        client, clock, _ = make_client(self.fake, token_margin=600)
        client.get("/api/v1/accounts", "ACCOUNT")
        clock.advance(300)  # 아직 여유(margin 500초 = min(600, 1000/2))
        client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(self.fake.tokens_issued, 1)
        clock.advance(300)  # 이제 남은 400초 < 500초
        client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(self.fake.tokens_issued, 2)

    def test_parallel_401s_reissue_only_once(self):
        client, _, _ = make_client(self.fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        self.fake.issue_token_elsewhere()
        results, errors = [], []

        def worker():
            try:
                results.append(client.get("/api/v1/prices", "MARKET_DATA", params={"symbols": "005930"}))
            except Exception as e:  # noqa: BLE001
                errors.append(e)

        threads = [threading.Thread(target=worker) for _ in range(6)]
        [t.start() for t in threads]
        [t.join() for t in threads]
        self.assertEqual(errors, [])
        self.assertEqual(len(results), 6)
        # 처음 1 + 다른 곳 1 + 다시 받기는 딱 1(스레드가 서로의 토큰을 끊지 않는다)
        self.assertEqual(self.fake.tokens_issued, 3)

    def test_bad_credentials(self):
        client, _, status = make_client(self.fake, client_secret="wrong")
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "bad_credentials")
        self.assertIn("invalid_client", cm.exception.message)
        self.assertEqual(status.last[0], "failing")
        self.assertIn("앱 키", status.last[1])

    def test_ip_not_allowed_on_token_endpoint(self):
        self.fake.ip_blocked = True
        client, _, status = make_client(self.fake)
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "ip_not_allowed")
        self.assertEqual(status.last, ("failing", MSG_IP_NOT_ALLOWED))
        self.assertIn("403 ip-not-allowed", status.last[1])

    def test_token_endpoint_403_edge_blocked_is_not_reported_as_ip(self):
        self.fake.token_edge_blocked = True
        client, _, status = make_client(self.fake)
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "edge_blocked")
        self.assertEqual(status.last[0], "failing")
        self.assertNotIn("허용 IP", status.last[1])
        self.assertIn("edge-blocked", status.last[1])

    def test_token_endpoint_403_from_a_proxy_is_not_reported_as_ip(self):
        from lucia_addon import HttpResponse

        class Http403:
            def request(self, *a, **kw):
                return HttpResponse(403, {}, b"<html>proxy refused</html>")

        status = StatusLogLocal()
        client = TossClient("http://x", Http403(), "id", "secret", status=status, sleep=lambda s: None)
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "http_403")
        self.assertNotIn("허용 IP", status.last[1])
        self.assertIn("proxy refused", status.last[1])

    def test_ip_not_allowed_on_api_call(self):
        client, _, status = make_client(self.fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        self.fake.ip_blocked = True
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "ip_not_allowed")
        self.assertEqual(status.last, ("failing", MSG_IP_NOT_ALLOWED))

    def test_success_after_failure_reports_ok_again(self):
        client, _, status = make_client(self.fake)
        self.fake.ip_blocked = True
        with self.assertRaises(AddonError):
            client.get("/api/v1/accounts", "ACCOUNT")
        self.fake.ip_blocked = False
        client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(status.last, ("ok", "정상"))


class ClientRequestTest(unittest.TestCase):
    def setUp(self):
        self.fake = FakeToss().start()
        self.addCleanup(self.fake.stop)

    def test_429_waits_retry_after_capped_and_retries_once(self):
        self.fake.force_429 = 1
        self.fake.retry_after = "30"
        client, clock, _ = make_client(self.fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        self.assertIn(5.0, clock.sleeps)  # Retry-After 30초는 5초로 자른다
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 2)

    def test_429_twice_is_rate_limited(self):
        self.fake.force_429 = 2
        self.fake.retry_after = "2"
        client, clock, _ = make_client(self.fake)
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "rate_limited")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 2)
        self.assertIn(2.0, clock.sleeps)

    def test_error_mapping_korean_hint_and_request_id(self):
        client, _, _ = make_client(self.fake)
        with self.assertRaises(TossApiError) as cm:
            client.get("/api/v1/prices", "MARKET_DATA", params={"symbols": "NOPE"})
        e = cm.exception
        self.assertEqual((e.status, e.toss_code, e.code), (404, "stock-not-found", "stock_not_found"))
        self.assertIn("종목을 찾지 못했다", e.message)
        self.assertIn("REQ-TEST", e.message)

    def test_invalid_request_shows_field_hint(self):
        client, _, _ = make_client(self.fake)
        with self.assertRaises(TossApiError) as cm:
            client.get("/api/v1/candles", "MARKET_DATA_CHART", params={"symbol": "005930", "interval": "5m"})
        self.assertEqual(cm.exception.code, "invalid_request")
        self.assertIn("allowedValues", cm.exception.message)

    def test_204_returns_none(self):
        client, _, _ = make_client(self.fake)
        acct = client.account_seq("")
        cid = self.fake.next_id("COND")
        self.fake.cond[cid] = {"conditionalOrderId": cid, "status": "WATCHING"}
        self.assertIsNone(client.delete("/api/v1/conditional-orders/" + cid, "CONDITIONAL_ORDER", account=acct))

    def test_account_header_and_default_account(self):
        client, _, _ = make_client(self.fake)
        self.assertEqual(client.account_seq(""), "1")
        self.assertEqual(client.account_seq(""), "1")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 1)  # 한 번만 받아 둔다
        client.get("/api/v1/holdings", "ASSET", account="1")
        self.assertEqual(self.fake.calls_to("GET", "/api/v1/holdings")[0]["account"], "1")
        self.assertEqual(client.account_seq("7"), "7")  # 설정이 우선
        with self.assertRaises(AddonError) as cm:
            client.account_seq("abc")
        self.assertEqual(cm.exception.code, "bad_settings")
        client.forget_account()
        client.account_seq("")
        self.assertEqual(len(self.fake.calls_to("GET", "/api/v1/accounts")), 2)

    def test_unknown_account_is_404(self):
        client, _, _ = make_client(self.fake)
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/holdings", "ASSET", account="9")
        self.assertEqual(cm.exception.code, "account_not_found")

    def test_network_error_is_addon_error(self):
        client, _, _ = make_client(self.fake, timeout=1)
        self.fake.stop()
        with self.assertRaises(AddonError) as cm:
            client.get("/api/v1/accounts", "ACCOUNT")
        self.assertEqual(cm.exception.code, "network")


class RateLimiterTest(unittest.TestCase):
    def test_bucket_allows_burst_then_waits(self):
        clock = FakeClock()
        rl = RateLimiter(clock.monotonic, wall_at(12))
        self.assertEqual([rl.reserve("ACCOUNT") for _ in range(1)], [0.0])  # 초당 1
        self.assertAlmostEqual(rl.reserve("ACCOUNT"), 1.0)
        self.assertAlmostEqual(rl.reserve("ACCOUNT"), 2.0)  # 줄을 선다
        clock.advance(2.5)
        self.assertAlmostEqual(rl.reserve("ACCOUNT"), 0.5)

    def test_burst_capacity_equals_rate(self):
        clock = FakeClock()
        rl = RateLimiter(clock.monotonic, wall_at(12))
        waits = [rl.reserve("MARKET_DATA") for _ in range(16)]  # 초당 15
        self.assertEqual(waits[:15], [0.0] * 15)
        self.assertAlmostEqual(waits[15], 1 / 15)

    def test_groups_are_independent(self):
        clock = FakeClock()
        rl = RateLimiter(clock.monotonic, wall_at(12))
        rl.reserve("ACCOUNT")
        self.assertEqual(rl.reserve("ASSET"), 0.0)

    def test_order_info_halves_during_opening(self):
        clock = FakeClock()
        self.assertEqual(RateLimiter(clock.monotonic, wall_at(9, 5)).limit("ORDER_INFO"), 3)
        self.assertEqual(RateLimiter(clock.monotonic, wall_at(9, 10)).limit("ORDER_INFO"), 6)
        self.assertEqual(RateLimiter(clock.monotonic, wall_at(8, 59)).limit("ORDER_INFO"), 6)
        self.assertEqual(RateLimiter(clock.monotonic, wall_at(9, 5)).limit("ORDER"), 10)
        rl = RateLimiter(clock.monotonic, wall_at(9, 5))
        waits = [rl.reserve("ORDER_INFO") for _ in range(4)]
        self.assertEqual(waits[:3], [0.0, 0.0, 0.0])
        self.assertAlmostEqual(waits[3], 1 / 3)

    def test_penalize_empties_the_bucket(self):
        clock = FakeClock()
        rl = RateLimiter(clock.monotonic, wall_at(12))
        rl.penalize("ORDER")
        self.assertGreater(rl.reserve("ORDER"), 0)

    def test_client_waits_for_bucket(self):
        fake = FakeToss().start()
        self.addCleanup(fake.stop)
        client, clock, _ = make_client(fake)
        client.get("/api/v1/accounts", "ACCOUNT")
        client.get("/api/v1/accounts", "ACCOUNT")  # 초당 1: 두 번째는 기다린다
        self.assertTrue(any(abs(s - 1.0) < 1e-6 for s in clock.sleeps), clock.sleeps)


if __name__ == "__main__":
    unittest.main()
