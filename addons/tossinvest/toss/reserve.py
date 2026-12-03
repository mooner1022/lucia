"""루시아 몫 예약 금액: 예상 금액에 수수료와 여유(시장가·환율)를 얹는다.

카드 없이(자율) 돌 때는 애드온의 한도가 곧 안전 경계라, 체결 뒤에 실제로 드는 돈(수수료 포함)과 어림이 틀릴 수 있는 만큼을
미리 잡아 둔다. 여유는 이름 붙인 상수이고 README에 적어 둔다.

    예약 = 예상 금액(원) × (1 + 수수료율) × (달러 종목이면 1 + FX_MARGIN) × (시장가면 1 + MARKET_MARGIN)

체결되면 예약은 풀리고 실제 원가(수수료 포함)가 보유 원가로 들어간다. 매도는 받을 돈에서 수수료·세금이 빠질 뿐이라 예약하지
않는다(국내 매도 세금의 율은 API에 없다).
"""

from decimal import Decimal

from .util import ceil_int, plain

MARKET_MARGIN = Decimal("0.03")  # 시장가: 체결가가 예상(현재가)과 달라질 수 있어 3%를 더 잡는다
FX_MARGIN = Decimal("0.02")  # 달러 종목: 환율이 예약·체결·정산 사이에 달라질 수 있어 2%를 더 잡는다
FEE_FALLBACK_RATE = Decimal("0.002")  # /commissions를 받지 못했을 때의 수수료율(0.2%: 국내·미국 실제 율보다 크게)


def reserve_krw(native, currency, fx, market, rate):
    """예약 원화 금액(올림 정수). native는 거래 통화 금액, fx는 달러 종목의 환율(원/USD), rate는 수수료율(소수 비율)."""
    krw = Decimal(native) * (fx if currency == "USD" and fx else 1)
    factor = Decimal(1) + Decimal(rate)
    if currency == "USD":
        factor *= Decimal(1) + FX_MARGIN
    if market:
        factor *= Decimal(1) + MARKET_MARGIN
    return ceil_int(krw * factor)


def parts_text(currency, market, rate):
    """카드 줄에 보일 '무엇을 더 잡았나'."""
    parts = ["수수료 %s%%" % plain(Decimal(rate) * 100)]
    if currency == "USD":
        parts.append("환율 +%s%%" % plain(FX_MARGIN * 100))
    if market:
        parts.append("시장가 +%s%%" % plain(MARKET_MARGIN * 100))
    return "·".join(parts)
