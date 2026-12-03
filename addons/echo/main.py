"""시험용 애드온. 바깥에 나가지 않는다."""
import decimal
import json
import os
import time

from lucia_addon import Addon, AddonError, Proposal, Result

addon = Addon()


@addon.tool("echo.say")
def say(params, ctx):
    text = str(params.get("text", ""))
    if not text:
        raise AddonError("bad_params", "text가 비었다")
    return Result(
        text=f"{addon.settings.get('greeting', '')}: {text}",
        data={"text": text, "initiator": ctx.initiator, "has_token": bool(addon.secrets.get("token"))},
    )


@addon.tool("echo.slow")
def slow(params, ctx):
    time.sleep(int(params.get("seconds", 1)))
    return "늦게 답했다"


@addon.action("echo.note")
class Note:
    def prepare(self, params, ctx):
        line = str(params.get("line", "")).strip()
        if not line:
            raise AddonError("bad_params", "line이 비었다")
        return Proposal(title=f"메모 남기기: {line[:40]}", lines=["데이터 디렉터리의 notes.txt에 한 줄"], payload={"line": line})

    def commit(self, payload, ctx):
        if payload["line"] == "결과 모름":
            # 프로토콜의 약속된 코드: 바깥에서 받았는지 모른다(시험용).
            raise AddonError("unknown_result", "시험: 받았는지 모른다")
        with open(addon.path("notes.txt"), "a", encoding="utf-8") as f:
            f.write(payload["line"] + "\n")
        return "메모를 남겼다"


@addon.action("echo.buy")
class Buy:
    def prepare(self, params, ctx):
        qty = int(params.get("qty", 0))
        if qty < 1:
            raise AddonError("bad_params", "qty는 1 이상")
        price = decimal.Decimal(str(addon.settings.get("price", "1000")))
        total = price * qty
        # 5개까지가 정해 둔 한도다(시험용). 넘으면 카드를 청한다.
        return Proposal(
            title=f"{params['item']} {qty}개 사기(가짜)",
            lines=[f"값 {price}원 × {qty} = {total}원"],
            payload={"item": params["item"], "qty": qty, "total": str(total)},
            confirm=qty > 5,
        )

    def commit(self, payload, ctx):
        receipt = {"action": ctx.action, "autonomous": ctx.autonomous, **payload}
        with open(addon.path("receipts.jsonl"), "a", encoding="utf-8") as f:
            f.write(json.dumps(receipt, ensure_ascii=False) + "\n")
        return Result(text=f"샀다(가짜): {payload['item']} {payload['qty']}개", data=receipt)


@addon.on_start
def started():
    addon.status("ok", "바깥 서비스 없음(시험용)")


addon.run()
