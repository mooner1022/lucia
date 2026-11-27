"""설정 칸(addon.toml의 [[setting]])을 읽은 값. 값이 없거나 이상하면 기본값을 쓰되, 한도는 이상한 값을 0으로 본다."""

from decimal import Decimal, InvalidOperation

DEFAULT_MAX_ORDER_KRW = Decimal("1000000")
DEFAULT_DAILY_MAX_KRW = Decimal("3000000")


def _limit(v, default):
    if v is None or (isinstance(v, str) and not v.strip()):
        return default
    try:
        d = Decimal(str(v).strip())
    except (InvalidOperation, ValueError):
        return Decimal(0)  # 읽을 수 없는 한도는 주문을 막는 쪽으로
    return d if d.is_finite() and d >= 0 else Decimal(0)


class Settings:
    def __init__(self, raw):
        raw = raw or {}
        self.account_seq = str(raw.get("account_seq") or "").strip()
        self.max_order_krw = _limit(raw.get("max_order_krw"), DEFAULT_MAX_ORDER_KRW)
        self.daily_max_krw = _limit(raw.get("daily_max_krw"), DEFAULT_DAILY_MAX_KRW)
        self.lucia_principal_krw = _limit(raw.get("lucia_principal_krw"), Decimal(0))  # 0이면 루시아는 매수하지 않는다
        markets = raw.get("markets")
        if markets is None:
            self.markets = {"KR", "US"}
        else:
            self.markets = {m.strip().upper() for m in str(markets).split(",") if m.strip().upper() in ("KR", "US")}
        self.allow_market_orders = raw.get("allow_market_orders") is True
        self.allow_high_value = raw.get("allow_high_value") is True
