"""addon.toml의 도구 16개를 SDK에 건다. 진입 파일(main.py)은 이 함수만 부르고, 시험은 같은 함수로 가짜 서버에 붙는다.

- 비밀(앱 키·시크릿)이 비어 있어도 죽지 않는다: 시작하고, 상태를 failing으로 알리고, 도구를 부르면 no_credentials로 답한다.
  (`luciad addon check`는 비밀도 네트워크도 없이 hello와 ping만 본다.)
- 시작할 때 네트워크를 부르지 않는다. 토큰은 첫 호출에서 받는다.
- 도구는 모두 늘 건다(선언한 도구에 처리 함수가 없으면 점검이 실패한다).
"""

import time

from lucia_addon import AddonError

from .client import BASE_URL, TossClient
from .tools import Service

NO_CREDENTIALS = "앱 키(client_id)와 시크릿(client_secret)이 비어 있다. 관리 화면 › 애드온 › 토스증권에서 넣는다"

READ_TOOLS = ("accounts", "holdings", "buying_power", "quote", "candles", "stock_search", "market", "orders",
              "transactions", "conditional_orders", "budget")
# 돈 도구 이름 → Actions의 준비 메서드
ACTION_TOOLS = {
    "order_place": "prepare_place",
    "order_modify": "prepare_modify",
    "order_cancel": "prepare_cancel",
    "conditional_order_place": "prepare_conditional_place",
    "conditional_order_cancel": "prepare_conditional_cancel",
}


class Holder:
    def __init__(self):
        self.service = None


def register(addon, base_url=BASE_URL, sleep=time.sleep, clock=time.monotonic):
    holder = Holder()

    def svc():
        if holder.service is None:
            raise AddonError("no_credentials", NO_CREDENTIALS)
        return holder.service

    @addon.on_start
    def started():
        client_id = str(addon.secrets.get("client_id") or "").strip()
        secret = str(addon.secrets.get("client_secret") or "").strip()
        if not client_id or not secret:
            holder.service = None
            addon.status("failing", NO_CREDENTIALS)
            return
        client = TossClient(base_url, addon.http, client_id, secret, status=addon.status, sleep=sleep, clock=clock)
        holder.service = Service(client, lambda: addon.settings, addon.path, sleep=sleep)

    @addon.on_config
    def config_changed(names):
        if holder.service is not None and "account_seq" in names:
            holder.service.client.forget_account()

    def reader(method):
        def handle(params, ctx):
            return getattr(svc(), method)(params or {})
        return handle

    def preparer(method):
        def handle(params, ctx):
            return getattr(svc().actions, method)(params or {}, ctx)
        return handle

    def committer(tool):
        def handle(payload, ctx):
            return svc().actions.commit(tool, payload, ctx)
        return handle

    for name in READ_TOOLS:
        addon.tool("toss." + name)(reader(name))
    for name, method in ACTION_TOOLS.items():
        addon.action("toss." + name, prepare=preparer(method), commit=committer("toss." + name))
    return holder
