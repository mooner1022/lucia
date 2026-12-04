//! 비용 어림 [제안](결정 0077 단계 4): 비용을 보고하지 않는 하네스(Antigravity CLI)의 실행 비용을 토큰 수로 어림한다.
//!
//! Antigravity CLI는 구독(Google 계정 로그인)이라 실행마다 청구되는 돈은 없다. 그래도 방 예산·하루 예산(결정 0077
//! 단계 3)은 원장의 금액으로 세므로, 비용이 0으로 남으면 한도가 듣지 않는다. 그래서 공개 API 단가와 비슷한 값으로
//! 어림해 원장에 적는다. 실제 청구액이 아니다(관리 화면도 그렇게 적는다).
//!
//! - 단가는 1M 토큰당 USD (입력, 출력). 모르는 모델과 기본 모델(빈 값)은 중간 값을 쓴다.
//! - 출력에는 생각 토큰이 이미 들어 있다(하네스 어댑터가 합친다).
//! - 캐시에서 읽은 입력은 입력 단가의 10%, 캐시에 쓴 입력은 입력 단가로 센다.

use crate::agent::RunUsage;

/// 1M 토큰당 USD (입력, 출력).
pub type Rate = (f64, f64);

/// 모르는 모델·기본 모델의 단가.
pub const DEFAULT_RATE: Rate = (2.50, 15.0);

/// 모델 이름 앞머리 → 단가. 앞의 것부터 맞춘다.
const RATES: &[(&str, Rate)] = &[
    ("gemini-4-hydrogen", (0.30, 2.50)),
    ("gemini-4-neon", (2.50, 15.0)),
    ("gemini-4-carbon", (2.50, 15.0)),
    ("gemini-4-argon", (2.50, 15.0)),
    ("gemini-pro-orchestrator", (2.50, 15.0)),
    ("claude-opus-5-5", (5.0, 25.0)),
    ("claude-sonnet-5-5", (3.0, 15.0)),
];

/// 캐시에서 읽은 입력의 비율(입력 단가 대비).
const CACHE_READ_RATIO: f64 = 0.1;

/// 모델의 단가. slug(`gemini-4-neon-high`)와 표시 이름(`Gemini 4 Neon (High)`) 모두 받는다.
pub fn rate(model: Option<&str>) -> Rate {
    let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else {
        return DEFAULT_RATE;
    };
    // 표시 이름을 slug 꼴로: 소문자, 공백·점은 붙임표.
    let norm: String = model
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c == ' ' || c == '.' { '-' } else { c })
        .collect();
    if norm.starts_with("orchestrator") {
        return DEFAULT_RATE;
    }
    RATES
        .iter()
        .find(|(prefix, _)| norm.starts_with(prefix))
        .map_or(DEFAULT_RATE, |(_, r)| *r)
}

/// 사용량 → 어림 비용(USD). `model`이 없으면 사용량의 모델 이름(하네스가 알린 것)을 쓴다.
pub fn estimate_usd(model: Option<&str>, usage: &RunUsage) -> f64 {
    let model = model
        .filter(|m| !m.trim().is_empty())
        .or(usage.model.as_deref());
    let (input, output) = rate(model);
    let per = |tokens: u64, usd: f64| tokens as f64 * usd / 1_000_000.0;
    per(usage.input_tokens, input)
        + per(usage.cache_creation_tokens, input)
        + per(usage.cache_read_tokens, input * CACHE_READ_RATIO)
        + per(usage.output_tokens, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64, cache_read: u64) -> RunUsage {
        RunUsage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: cache_read,
            ..RunUsage::default()
        }
    }

    #[test]
    fn rates_follow_the_model_family() {
        assert_eq!(rate(Some("gemini-4-hydrogen-high")), (0.30, 2.50));
        assert_eq!(rate(Some("gemini-4-neon-xhigh")), (2.50, 15.0));
        assert_eq!(rate(Some("gemini-4-carbon-low")), (2.50, 15.0));
        assert_eq!(rate(Some("gemini-pro-orchestrator-argon")), (2.50, 15.0));
        assert_eq!(rate(Some("claude-opus-5-5-low")), (5.0, 25.0));
        assert_eq!(rate(Some("claude-sonnet-5-5-high")), (3.0, 15.0));
        // 표시 이름도 받는다.
        assert_eq!(rate(Some("Gemini 4 Hydrogen (High)")), (0.30, 2.50));
        assert_eq!(rate(Some("Claude Opus 5.5 (Low)")), (5.0, 25.0));
        assert_eq!(rate(Some("Orchestrator (Neon)")), DEFAULT_RATE);
        assert_eq!(rate(Some("mystery-model")), DEFAULT_RATE);
        assert_eq!(rate(Some("  ")), DEFAULT_RATE);
        assert_eq!(rate(None), DEFAULT_RATE);
    }

    #[test]
    fn estimate_counts_cache_reads_at_a_tenth() {
        // 입력 1M·출력 1M: 0.30 + 2.50.
        let u = usage(1_000_000, 1_000_000, 0);
        assert!((estimate_usd(Some("gemini-4-hydrogen-high"), &u) - 2.80).abs() < 1e-9);
        // 캐시 읽기 1M은 입력 단가의 10%: 0.25.
        let u = usage(0, 0, 1_000_000);
        assert!((estimate_usd(None, &u) - 0.25).abs() < 1e-9);
        // 모델을 주지 않으면 사용량의 모델 이름으로.
        let mut u = usage(10_000, 2_000, 0);
        u.model = Some("claude-sonnet-5-5-medium".into());
        assert!((estimate_usd(None, &u) - (0.03 + 0.03)).abs() < 1e-9);
        assert!((estimate_usd(Some(""), &u) - 0.06).abs() < 1e-9);
        assert_eq!(estimate_usd(None, &RunUsage::default()), 0.0);
    }
}
