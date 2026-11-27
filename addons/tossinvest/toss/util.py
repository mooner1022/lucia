"""인자 확인과 글 꾸미기. 금액은 Decimal·글로만 다룬다(float를 받지 않는다)."""

import re
import urllib.parse
from datetime import date, datetime
from decimal import ROUND_CEILING, ROUND_HALF_UP, Decimal, InvalidOperation

from lucia_addon import AddonError

from .client import KST

SYMBOL_RE = re.compile(r"^[A-Za-z0-9.\-]{1,12}$")
DEC_RE = re.compile(r"^\d+(\.\d+)?$")
TEXT_LIMIT = 6000  # 모델에 주는 글의 상한(데몬은 8 KB까지 받는다)

STATUS_KO = {
    "PENDING": "체결 대기", "PENDING_CANCEL": "취소 대기", "PENDING_REPLACE": "정정 대기", "PARTIAL_FILLED": "일부 체결",
    "FILLED": "체결 완료", "CANCELED": "취소됨", "REJECTED": "거부됨", "CANCEL_REJECTED": "취소 거부",
    "REPLACE_REJECTED": "정정 거부", "REPLACED": "정정됨",
}
COND_STATUS_KO = {
    "WATCHING": "감시 중", "PAUSED": "일시중지", "ORDERING": "주문 진행 중", "ORDERED": "주문 냄", "COMPLETED": "완료",
    "EXPIRED": "만료", "HOLDING": "선행 조건 대기", "CANCELED": "취소됨",
}
SIDE_KO = {"BUY": "매수", "SELL": "매도"}
TYPE_KO = {"LIMIT": "지정가", "MARKET": "시장가"}
TXN_KO = {
    "BUY": "매수", "SELL": "매도", "SECURITIES_TRANSFER_IN": "증권 입고", "SECURITIES_TRANSFER_OUT": "증권 출고",
    "DEPOSIT": "입금", "WITHDRAWAL": "출금", "EXCHANGE_IN": "환전 입금", "EXCHANGE_OUT": "환전 출금",
    "DIVIDEND": "배당", "INTEREST": "이자", "FEE": "수수료",
}
WARNING_KO = {
    "LIQUIDATION_TRADING": "정리매매", "OVERHEATED": "단기과열", "INVESTMENT_WARNING": "투자경고",
    "INVESTMENT_RISK": "투자위험", "VI_STATIC_AND_DYNAMIC": "VI 발동(정적+동적)", "VI_STATIC": "VI 발동(정적)",
    "VI_DYNAMIC": "VI 발동(동적)", "STOCK_WARRANTS": "신주인수권",
}
KR_MARKETS = ("KOSPI", "KOSDAQ", "KR_ETC")
US_MARKETS = ("NYSE", "NASDAQ", "AMEX", "US_ETC")


def country_of(market):
    """상장 시장 → 국가(KR·US). 모르면 None."""
    if market in KR_MARKETS:
        return "KR"
    if market in US_MARKETS:
        return "US"
    return None


# ── 인자 확인 ─────────────────────────────────────────────

def bad(msg):
    return AddonError("bad_params", msg)


def get_str(params, key, required=True, upper=False, choices=None, default=None):
    v = params.get(key)
    if v is None or (isinstance(v, str) and not v.strip()):
        if required and default is None:
            raise bad("%s가 필요하다" % key)
        return default
    if not isinstance(v, str):
        raise bad("%s는 글이어야 한다" % key)
    v = v.strip()
    if upper:
        v = v.upper()
    if choices and v not in choices:
        raise bad("%s는 %s 중 하나여야 한다" % (key, "·".join(choices)))
    return v


def get_symbol(params, key="symbol", required=True):
    v = get_str(params, key, required=required)
    if v is None:
        return None
    v = v.upper()
    if not SYMBOL_RE.match(v):
        raise bad("%s는 종목 코드(국내 6자리, 미국 티커)여야 한다: %r" % (key, v))
    return v


def get_dec(params, key, required=True, allow_zero=False):
    """소수 글(또는 정수)을 Decimal로. float·음수·지수 표기는 받지 않는다."""
    v = params.get(key)
    if v is None or (isinstance(v, str) and not v.strip()):
        if required:
            raise bad("%s가 필요하다" % key)
        return None
    if isinstance(v, bool) or isinstance(v, float):
        raise bad('%s는 따옴표로 감싼 글(예: "120.50")로 줘야 한다(소수를 숫자로 보내면 오차가 생긴다)' % key)
    text = str(v).strip()
    if not DEC_RE.match(text) or len(text) > 30:  # 토스의 decimal 글은 30자까지. 쉼표는 받지 않는다("1,5"를 15로 읽으면 안 된다)
        raise bad("%s는 쉼표 없는 0 이상의 소수 글이어야 한다: %r" % (key, str(v)[:30]))
    d = Decimal(text)
    if d == 0 and not allow_zero:
        raise bad("%s는 0보다 커야 한다" % key)
    return d


def get_int(params, key, default, lo, hi):
    v = params.get(key)
    if v is None or v == "":
        return default
    if isinstance(v, bool) or isinstance(v, float) and v != int(v):
        raise bad("%s는 정수여야 한다" % key)
    try:
        n = int(v)
    except (TypeError, ValueError):
        raise bad("%s는 정수여야 한다" % key) from None
    if not lo <= n <= hi:
        raise bad("%s는 %d~%d 사이여야 한다" % (key, lo, hi))
    return n


def get_bool(params, key, default=False):
    v = params.get(key)
    if v is None:
        return default
    if not isinstance(v, bool):
        raise bad("%s는 true·false여야 한다" % key)
    return v


def get_date(params, key, required=False):
    v = get_str(params, key, required=required)
    if v is None:
        return None
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise bad("%s는 YYYY-MM-DD 꼴이어야 한다: %r" % (key, v)) from None


def get_symbols(params, key="symbols", limit=200):
    v = params.get(key)
    if isinstance(v, str):
        v = [x for x in re.split(r"[,\s]+", v) if x]
    if not isinstance(v, list) or not v:
        raise bad("%s는 종목 코드 목록이어야 한다" % key)
    out = []
    for x in v:
        if not isinstance(x, str) or not SYMBOL_RE.match(x.strip().upper()):
            raise bad("종목 코드가 올바르지 않다: %r" % (x,))
        s = x.strip().upper()
        if s not in out:
            out.append(s)
    if len(out) > limit:
        raise bad("%s는 %d개까지다" % (key, limit))
    return out


def to_dec(v, default=None):
    """API가 준 글을 Decimal로(없거나 이상하면 default)."""
    if v is None or v == "":
        return default
    try:
        return Decimal(str(v))
    except (InvalidOperation, ValueError):
        return default


# ── 글 꾸미기 ─────────────────────────────────────────────

def plain(d):
    """지수 표기 없이, 뒤 0을 뗀 글."""
    d = Decimal(d)
    text = format(d, "f")
    if "." in text:
        text = text.rstrip("0").rstrip(".")
    return text or "0"


def fmt_qty(d):
    d = to_dec(d)
    if d is None:
        return "-"
    return format_thousands(plain(d))


def format_thousands(text):
    sign = ""
    if text.startswith("-"):
        sign, text = "-", text[1:]
    whole, _, frac = text.partition(".")
    whole = "{:,}".format(int(whole or "0"))
    return sign + whole + ("." + frac if frac else "")


def fmt_krw(d):
    d = to_dec(d)
    if d is None:
        return "-"
    if d != d.to_integral_value():
        d = d.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        return format_thousands(plain(d)) + "원"
    return format_thousands(plain(d.to_integral_value())) + "원"


def fmt_usd(d):
    d = to_dec(d)
    if d is None:
        return "-"
    neg = d < 0
    d = abs(d)
    text = plain(d)
    whole, _, frac = text.partition(".")
    frac = frac.ljust(2, "0")
    return ("-" if neg else "") + "$" + format_thousands(whole + "." + frac)


def fmt_money(d, currency):
    return fmt_usd(d) if currency == "USD" else fmt_krw(d)


def signed(d, currency):
    d = to_dec(d)
    if d is None:
        return "-"
    return ("+" if d > 0 else "") + fmt_money(d, currency)


def fmt_pct(ratio, signed_=True):
    """소수 비율(0.0769) → '+7.69%'."""
    r = to_dec(ratio)
    if r is None:
        return "-"
    pct = (r * 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    return ("+" if signed_ and pct > 0 else "") + plain(pct) + "%"


def round2(d):
    """소수 둘째 자리 반올림(0.5는 올림)."""
    return Decimal(d).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def ceil_int(d):
    return Decimal(d).to_integral_value(rounding=ROUND_CEILING)


def kst_text(s, with_date=True):
    """ISO 시각 → 'MM-DD HH:MM'(KST). 해석하지 못하면 원문."""
    if not s:
        return "-"
    try:
        dt = datetime.fromisoformat(s)
    except ValueError:
        return str(s)
    if dt.tzinfo is not None:
        dt = dt.astimezone(KST)
    return dt.strftime("%m-%d %H:%M" if with_date else "%H:%M")


def clip_lines(lines, limit=TEXT_LIMIT, note="줄"):
    """줄을 limit자 안에서 이어 붙인다. 넘치면 뒤를 자르고 몇 줄 생략했는지 적는다."""
    out, size = [], 0
    for i, line in enumerate(lines):
        if size + len(line) + 1 > limit - 60:
            out.append("…(%d%s 생략, 전체는 data에 있다)" % (len(lines) - i, note))
            break
        out.append(line)
        size += len(line) + 1
    return "\n".join(out)


def quote(s):
    """경로 조각 인코딩."""
    return urllib.parse.quote(str(s), safe="")


def mask_account(no):
    no = str(no or "")
    return "*" * max(0, len(no) - 4) + no[-4:]
