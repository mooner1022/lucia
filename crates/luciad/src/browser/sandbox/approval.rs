//! 기다리는 로그인(결정 0080 C4)의 알아보기: 로그인 제출 뒤 화면이 "다른 기기의 승인을 기다리는 화면"(앱에서 승인,
//! QR, 휴대폰 확인)인가. 캡차·본인인증처럼 화면을 조작해야 하는 것은 [`super::CHALLENGE_JS`]가 맡는다(둘 다 맞으면
//! 그쪽: 사람 필요).

/// 다른 기기의 승인을 기다리는 화면으로 보이면 그 문구(아니면 빈 글). `PRELUDE` 뒤에 쓴다.
/// "QR"만으로는 보지 않는다(결제·안내 글에도 흔하다): 스캔·로그인과 함께 나올 때만.
pub(super) const APPROVAL_JS: &str = r#"(() => {
    const t = (document.body ? document.body.innerText : '').slice(0, 20000);
    const w = /앱에서\s*(로그인\s*)?(요청을?\s*)?(승인|확인)|휴대(폰|전화)에서\s*(로그인\s*)?(요청을?\s*)?(승인|확인)|(기기|모바일|스마트폰)에서\s*(로그인\s*)?(요청을?\s*)?승인|알림을\s*확인|QR\s*(코드)?\s*(를|을|로|으로)?\s*(스캔|찍|로그인|인증)|approve (the |this )?(sign.?in |login )?(request )?(on|from|in|with) your|check your (phone|device|mobile)|confirm (it'?s you |the sign.?in )?on your (phone|device)|scan (the |this )?QR|QR code to (sign|log) ?in|waiting for (your )?approval/i;
    const m = t.match(w);
    return m ? one(m[0]) : '';
  })()"#;

/// 화면에 QR로 보이는 큰 정사각 그림(canvas·img·svg)이 있는가(어림). 승인 대기 화면일 때만 본다.
pub(super) const QR_JS: &str = r#"(() => [...document.querySelectorAll('canvas,img,svg')].some(e => {
    if (!vis(e)) return false;
    const r = e.getBoundingClientRect();
    return r.width >= 100 && r.width <= 700 && Math.abs(r.width - r.height) <= r.width * 0.12;
  }))()"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// 문구 목록만 본다(실제 판정은 브라우저 점검 `LUCIA_BROWSER_CHECK_ONLY=wait`). JS 정규식을 그대로 Rust 정규식으로 읽는다.
    fn words() -> regex::Regex {
        let start = APPROVAL_JS.find("const w = /").unwrap() + "const w = /".len();
        let end = APPROVAL_JS[start..].find("/i;").unwrap() + start;
        regex::Regex::new(&format!("(?i){}", &APPROVAL_JS[start..end])).unwrap()
    }

    #[test]
    fn approval_words_cover_korean_and_english_but_not_bare_qr() {
        let w = words();
        for s in [
            "카카오톡 앱에서 로그인 요청을 승인해 주세요",
            "앱에서 승인해 주세요",
            "휴대폰에서 확인해 주세요",
            "등록된 기기에서 승인하면 로그인됩니다",
            "휴대폰의 알림을 확인하세요",
            "QR코드를 스캔해 로그인",
            "Approve the sign-in request on your phone",
            "Check your phone",
            "Scan the QR code to sign in",
        ] {
            assert!(w.is_match(s), "{s}");
        }
        for s in [
            "QR 결제 안내",
            "로그인되었습니다",
            "비밀번호를 확인해 주세요",
        ] {
            assert!(!w.is_match(s), "{s}");
        }
        assert!(QR_JS.contains("canvas"));
    }
}
