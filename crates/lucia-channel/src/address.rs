//! 메신저와 상관없는 말 부르기·글 다듬기 규칙(결정 0072).
//!
//! 여러 사람이 있는 방에서 "Lucia를 불렀는가"를 정하는 규칙(머리말, 멘션, Lucia 메시지에 답장)과, 마크다운을
//! 못 쓰는 메신저를 위한 글 다듬기가 여기 있다. Discord 어댑터도 다른 메신저의 다리(bridge)도 같은 규칙을 쓴다.
//! 멘션을 알아보는 일(`<@id>` 같은 표기)은 메신저마다 달라서 각 어댑터가 하고, 여기서는 결과(`mentioned`)만 받는다.

/// 머리말이 될 수 있는 글인가(결정 0024): 1~20자, 앞뒤 공백 없음, 줄바꿈·백틱 없음.
pub fn valid_prefix(prefix: &str) -> bool {
    let n = prefix.chars().count();
    (1..=20).contains(&n)
        && prefix.trim() == prefix
        && !prefix.chars().any(|c| c.is_control() || c == '`')
}

/// 글 맨 앞의 머리말을 떼고 남은 글. 대소문자는 가리지 않는다. 머리말이 글자(숫자)로 끝나면 바로 뒤에
/// 글자가 붙은 경우는 아니다("!lucia"가 "!luciaX"에 맞지 않게).
pub fn strip_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if !valid_prefix(prefix) {
        return None;
    }
    let text = text.trim_start();
    let mut rest = text.char_indices();
    let mut want = prefix.chars();
    loop {
        match (want.next(), rest.next()) {
            (None, next) => {
                let cut = next.map(|(i, _)| i).unwrap_or(text.len());
                let after = &text[cut..];
                let glued = prefix.chars().last().is_some_and(char::is_alphanumeric)
                    && after.chars().next().is_some_and(char::is_alphanumeric);
                return (!glued).then(|| after.trim_start());
            }
            (Some(w), Some((_, c))) if w.to_lowercase().eq(c.to_lowercase()) => {}
            _ => return None,
        }
    }
}

/// 여러 사람이 있는 방에서 Lucia를 불렀는가(결정 0024), 그리고 부른 표시(머리말)를 뗀 글.
///
/// 부른 것으로 치는 경우: 멘션했다(`mentioned`), Lucia의 메시지에 답장했다(`replied_to_self`), 글이 머리말로
/// 시작한다. 머리말이 맞으면 [`strip_prefix`]가 돌려주는 글(앞 공백도 뗀다)을, 아니면 원문 그대로를 돌려준다.
/// 멘션 표기를 지우는 일은 호출하는 쪽이 한다(메신저마다 표기가 다르다).
pub fn address<'a>(
    text: &'a str,
    prefix: Option<&str>,
    mentioned: bool,
    replied_to_self: bool,
) -> (bool, &'a str) {
    let after_prefix = prefix.and_then(|p| strip_prefix(text, p));
    (
        mentioned || replied_to_self || after_prefix.is_some(),
        after_prefix.unwrap_or(text),
    )
}

/// 마크다운을 못 쓰는 메신저를 위해, 데몬이 쓰는 마크다운 부분집합을 읽기 좋은 글로 바꾼다.
///
/// - 강조 표시 `**` `__` `~~` `||`를 없애고 안의 글은 남긴다.
/// - 인라인 코드의 백틱을 없애고 안의 글은 남긴다. 코드 블록은 ``` 줄(언어 이름 포함)만 없애고 코드 줄은 그대로 둔다.
/// - 줄 맨 앞의 작은 글 표시 `-# `와 제목 표시(`# `~`### `)를 없앤다. 인용(`> `)과 목록(`- `, `1. `) 표시는 남긴다.
/// - `[글](주소)`와 `[글](<주소>)`는 `글 (주소)`로, `<https://…>`는 `https://…`로 바꾼다.
/// - 백슬래시 이스케이프(`\*` `\_` `\|` `\.` `\\` 등)는 그 문자로 되돌린다.
///
/// 한 글자짜리 `*`와 `_`는 건드리지 않는다(snake_case 같은 낱말을 해치지 않으려고).
/// 코드(블록과 인라인) 안의 글은 그대로 둔다.
pub fn plain_text(markdown: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in markdown.split('\n') {
        if is_fence_line(line) {
            // 여는 줄이든 닫는 줄이든 표시 줄 전체(언어 이름 포함)를 건너뛴다.
            in_fence = !in_fence;
        } else if in_fence {
            lines.push(line.to_owned());
        } else {
            lines.push(plain_line(line));
        }
    }
    lines.join("\n")
}

/// 코드 블록을 여닫는 표시 줄인가: ```로 시작하고 그 뒤(언어 이름)에 백틱이 더 없다. 한 줄에 열고 닫은
/// ```` ```코드``` ````는 표시 줄이 아니라 글이다(줄 전체를 버리거나 블록 상태를 뒤집지 않게).
fn is_fence_line(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("```")
        .is_some_and(|after| !after.contains('`'))
}

/// 줄 하나(코드 블록 밖)를 바꾼다.
fn plain_line(line: &str) -> String {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, rest) = line.split_at(indent_len);
    // `-# `를 제목 규칙보다 먼저 본다.
    let rest = if let Some(r) = rest.strip_prefix("-# ") {
        r
    } else if let Some(r) = strip_heading(rest) {
        r
    } else {
        rest
    };
    format!("{indent}{}", plain_inline(rest))
}

/// `# `, `## `, `### ` 제목 표시를 뗀다(# 뒤에 공백이 있어야 한다. `#태그`는 제목이 아니다).
fn strip_heading(text: &str) -> Option<&str> {
    for marker in ["### ", "## ", "# "] {
        if let Some(r) = text.strip_prefix(marker) {
            return Some(r);
        }
    }
    None
}

/// 줄 안의 표시를 바꾼다.
fn plain_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let c = rest.chars().next().expect("비어 있지 않다");
        // 이스케이프: 다음 문자가 ASCII 문장부호면 그 문자만 남긴다.
        if c == '\\'
            && let Some(next) = rest[1..].chars().next()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            rest = &rest[1 + next.len_utf8()..];
            continue;
        }
        // 맨 주소: 안의 `__`나 `~~` 같은 글자를 표시로 읽지 않게 그대로 내보낸다. 주소 끝에 붙은 강조 표시는 주소가 아니다.
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let len = url_len(rest);
            let url = rest[..len].trim_end_matches('|');
            if url.len() > "https://".len() {
                out.push_str(url);
                rest = &rest[url.len()..];
                continue;
            }
        }
        // 인라인 코드: 닫는 백틱이 있으면 백틱만 없애고 안은 그대로 둔다.
        if c == '`' {
            if let Some(close) = rest[1..].find('`') {
                out.push_str(&rest[1..1 + close]);
                rest = &rest[close + 2..];
            } else {
                out.push(c);
                rest = &rest[1..];
            }
            continue;
        }
        // 강조 표시 두 글자.
        if let Some(m) = ["**", "__", "~~", "||"]
            .iter()
            .find(|m| rest.starts_with(**m))
        {
            rest = &rest[m.len()..];
            continue;
        }
        // 링크 `[글](주소)`, `[글](<주소>)`.
        if c == '['
            && let Some((label, url, used)) = parse_link(rest)
        {
            out.push_str(&plain_inline(label));
            out.push_str(" (");
            out.push_str(url);
            out.push(')');
            rest = &rest[used..];
            continue;
        }
        // `<https://…>`.
        if (rest.starts_with("<https://") || rest.starts_with("<http://"))
            && let Some(close) = rest.find('>')
            && !rest[1..close].contains(char::is_whitespace)
        {
            out.push_str(&rest[1..close]);
            rest = &rest[close + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `[글](주소)` 또는 `[글](<주소>)`로 시작하면 (글, 주소, 쓴 바이트 수).
fn parse_link(text: &str) -> Option<(&str, &str, usize)> {
    let after_open = text.strip_prefix('[')?;
    let label_end = after_open.find(']')?;
    let label = &after_open[..label_end];
    // 글 안에 줄바꿈이나 또 다른 `[`가 있으면 링크로 보지 않는다.
    if label.contains('[') || label.contains('\n') {
        return None;
    }
    let after_label = after_open[label_end + 1..].strip_prefix('(')?;
    let (url, tail) = if let Some(wrapped) = after_label.strip_prefix('<') {
        let end = wrapped.find('>')?;
        (&wrapped[..end], wrapped[end + 1..].strip_prefix(')')?)
    } else {
        // 짝이 맞는 괄호는 주소에 남긴다.
        let mut depth = 0usize;
        let mut end = None;
        for (i, ch) in after_label.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' if depth == 0 => {
                    end = Some(i);
                    break;
                }
                ')' => depth -= 1,
                c if c.is_whitespace() => return None,
                _ => {}
            }
        }
        let end = end?;
        (&after_label[..end], &after_label[end + 1..])
    };
    if url.is_empty() || url.contains(char::is_whitespace) {
        return None;
    }
    let used = text.len() - tail.len();
    Some((label, url, used))
}

/// `rest` 맨 앞의 주소(스킴으로 시작한다고 보고)가 차지하는 바이트 수. [`crate::quiet_links`]와 같은 규칙이다:
/// 공백, ASCII 밖 문자(한국어 조사 등), `<` `>`에서 끝나고, 끝의 문장부호는 주소에 넣지 않으며, 짝이 맞는 괄호는 남긴다.
fn url_len(rest: &str) -> usize {
    let end = rest
        .char_indices()
        .find(|&(_, ch)| ch.is_whitespace() || !ch.is_ascii() || ch == '<' || ch == '>')
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    let mut url = &rest[..end];
    while let Some(last) = url.chars().last() {
        let trim = match last {
            '.' | ',' | '!' | '?' | ';' | ':' | '\'' | '"' | '*' | '_' | '~' | ']' | '}' => true,
            ')' => url.matches('(').count() < url.matches(')').count(),
            _ => false,
        };
        if !trim {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    url.len()
}

/// 서버가 링크 미리보기를 가져가는데 다리가 끌 수 없는 메신저를 위해, 모든 `http://`·`https://` 주소를 눌러도
/// 열리지 않고 미리보기도 만들어지지 않는 글로 바꾼다(결정 0028의 위험: 주입된 글이 답에 `https://공격자/?d=<비공개 자료>`를
/// 붙이게 하면 메신저 서버가 사용자가 누르지 않아도 그 주소를 가져간다).
///
/// 주소의 스킴(`https://`)을 떼고, 호스트 부분(첫 `/` `?` `#` 앞)의 `.`만 U+2024(`․`, ONE DOT LEADER)로 바꾼다.
/// 사용자는 읽고 직접 주소창에 옮겨 적을 수 있다.
/// - 주소의 끝은 [`crate::quiet_links`]와 같다: 공백, ASCII 밖 문자(한국어 조사 등), `<` `>`에서 끝나고, 끝의
///   문장부호는 주소에 넣지 않으며, 짝이 맞는 괄호는 남긴다.
/// - 주소를 감싼 `<…>`는 걷는다.
/// - 코드 안의 주소도 바꾼다(미리보기는 마크다운을 가리지 않는다).
/// - 스킴은 대소문자를 가리지 않는다(`HTTPS://`). 메신저는 스킴 없는 도메인(`evil.com/?d=…`)도 링크로 만들기 때문에,
///   도메인 꼴의 낱말([`domain_len`])도 호스트의 점을 바꾼다. 파일 이름(`README.md`)이 함께 바뀌지만 보이는 모양은
///   거의 같다. 메일 주소의 도메인(`@` 뒤)은 미리보기가 없어 두고, 버전 번호(`1.2.3`)는 도메인 꼴이 아니다.
pub fn defang_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let scheme = ["https://", "http://"].into_iter().find(|s| {
            rest.is_char_boundary(s.len().min(rest.len()))
                && rest.len() >= s.len()
                && rest[..s.len()].eq_ignore_ascii_case(s)
        });
        let Some(scheme) = scheme else {
            // 스킴 없는 도메인 꼴: 낱말의 처음에서만 본다(`snake_case.md`의 `case.md`나 메일 주소의 도메인은 아니다).
            let boundary = out.chars().last().is_none_or(|p| {
                !(p.is_ascii_alphanumeric() || matches!(p, '.' | '-' | '_' | '@' | '\u{2024}'))
            });
            let host = if boundary { domain_len(rest) } else { 0 };
            if host > 0 {
                out.push_str(&rest[..host].replace('.', "\u{2024}"));
                rest = &rest[host..];
                continue;
            }
            let c = rest.chars().next().expect("비어 있지 않다");
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let url = &rest[..url_len(rest)];
        // 스킴만 있는 것은 주소가 아니다.
        if url.len() <= scheme.len() {
            out.push_str(url);
            rest = &rest[url.len()..];
            continue;
        }
        // 주소를 `<…>`로 감쌌으면 둘 다 걷는다(앞의 `<`는 이미 내보냈다).
        let wrapped = out.ends_with('<') && rest[url.len()..].starts_with('>');
        let mut consumed = url.len();
        if wrapped {
            out.pop();
            consumed += 1;
        }
        let body = &url[scheme.len()..];
        let host_end = body.find(['/', '?', '#']).unwrap_or(body.len());
        out.push_str(&body[..host_end].replace('.', "\u{2024}"));
        out.push_str(&body[host_end..]);
        rest = &rest[consumed..];
    }
    out
}

/// 글의 맨 앞이 도메인 꼴(`마디.마디`, 마디는 영숫자와 `-`, 마지막 마디는 영문자 2~24자)이면 그 호스트의 바이트 길이,
/// 아니면 0. 끝의 `.`·`-`는 문장부호로 보고 넣지 않는다.
fn domain_len(text: &str) -> usize {
    let run = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'.' || *b == b'-')
        .count();
    let host = text[..run].trim_end_matches(['.', '-']);
    let mut labels = host.split('.');
    let Some(last) = host.rsplit('.').next() else {
        return 0;
    };
    let enough = host.contains('.')
        && labels.all(|l| !l.is_empty() && !l.starts_with('-'))
        && (2..=24).contains(&last.len())
        && last.bytes().all(|b| b.is_ascii_alphabetic());
    if enough { host.len() } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_rules() {
        assert!(valid_prefix("!루시아"));
        assert!(!valid_prefix(""));
        assert!(!valid_prefix(" 앞공백"));
        assert!(!valid_prefix("a`b"));
        assert!(!valid_prefix(&"가".repeat(21)));
        assert_eq!(strip_prefix("!Lucia 안녕", "!lucia"), Some("안녕"));
        assert_eq!(strip_prefix("!luciaX 안녕", "!lucia"), None);
        assert_eq!(strip_prefix("!루시아 안녕", "!루시아"), Some("안녕"));
        assert_eq!(strip_prefix("그냥 말", "!루시아"), None);
    }

    #[test]
    fn address_by_prefix_mention_or_reply() {
        // 머리말: 맞으면 뗀 글, 아니면 원문 그대로.
        assert_eq!(
            address("!루시아  오늘 일정", Some("!루시아"), false, false),
            (true, "오늘 일정")
        );
        assert_eq!(
            address("  오늘 일정", Some("!루시아"), false, false),
            (false, "  오늘 일정")
        );
        assert_eq!(
            address("오늘 일정", None, false, false),
            (false, "오늘 일정")
        );
        // 멘션이나 답장이면 머리말이 없어도 부른 것이고 글은 그대로다.
        assert_eq!(address("오늘 일정", None, true, false), (true, "오늘 일정"));
        assert_eq!(address("오늘 일정", None, false, true), (true, "오늘 일정"));
        // 멘션이면서 머리말도 있으면 머리말은 뗀다.
        assert_eq!(
            address("!lucia 안녕", Some("!lucia"), true, false),
            (true, "안녕")
        );
        // 머리말이 글자로 끝나고 바로 글자가 붙으면 부른 것이 아니다.
        assert_eq!(
            address("!luciaX", Some("!lucia"), false, false),
            (false, "!luciaX")
        );
        // 머리말만 있고 글이 없어도 부른 것이다.
        assert_eq!(
            address("!루시아", Some("!루시아"), false, false),
            (true, "")
        );
        // 쓸 수 없는 머리말은 맞지 않는다.
        assert_eq!(address("안녕", Some(""), false, false), (false, "안녕"));
    }

    #[test]
    fn plain_text_drops_markers_and_keeps_words() {
        assert_eq!(
            plain_text("**중요**한 일과 __밑줄__, ~~취소~~, ||스포일러||"),
            "중요한 일과 밑줄, 취소, 스포일러"
        );
        assert_eq!(
            plain_text("`cargo test`를 돌려 보세요"),
            "cargo test를 돌려 보세요"
        );
        assert_eq!(
            plain_text("-# 작은 글\n# 큰 제목\n## 중간\n### 작은 제목\n#태그는 그대로"),
            "작은 글\n큰 제목\n중간\n작은 제목\n#태그는 그대로"
        );
        assert_eq!(
            plain_text("> 인용\n- 하나\n- 둘\n1. 첫째"),
            "> 인용\n- 하나\n- 둘\n1. 첫째"
        );
        // 한 글자짜리 *와 _는 건드리지 않는다.
        assert_eq!(
            plain_text("snake_case와 2*3=6, *기울임*"),
            "snake_case와 2*3=6, *기울임*"
        );
    }

    #[test]
    fn plain_text_handles_code_fences() {
        assert_eq!(
            plain_text("예시입니다\n```rust\nlet a = **b;\n```\n끝"),
            "예시입니다\nlet a = **b;\n끝"
        );
        // 코드 줄 안의 표시는 그대로 둔다.
        assert_eq!(
            plain_text("```\n# 주석\n- 목록 같은 줄\n```"),
            "# 주석\n- 목록 같은 줄"
        );
        // 닫히지 않은 블록도 끝까지 코드다.
        assert_eq!(plain_text("```\n**코드"), "**코드");
        // 한 줄에 열고 닫은 ```는 표시 줄이 아니다: 글이 남고 뒤의 줄이 코드로 바뀌지 않는다.
        assert_eq!(
            plain_text("```echo hi``` 를 실행\n**굵게**"),
            "echo hi 를 실행\n굵게"
        );
        // 글 한복판의 인라인 코드 안은 그대로.
        assert_eq!(plain_text("`**두 별**`"), "**두 별**");
    }

    #[test]
    fn plain_text_turns_links_into_words_and_addresses() {
        assert_eq!(
            plain_text("[공지](https://a.com/n)를 보세요"),
            "공지 (https://a.com/n)를 보세요"
        );
        assert_eq!(
            plain_text("[공지](<https://a.com/n?x=1>)"),
            "공지 (https://a.com/n?x=1)"
        );
        assert_eq!(
            plain_text("[위키](https://en.wikipedia.org/wiki/Rust_(language))"),
            "위키 (https://en.wikipedia.org/wiki/Rust_(language))"
        );
        assert_eq!(
            plain_text("주소는 <https://a.com/x> 입니다"),
            "주소는 https://a.com/x 입니다"
        );
        // 링크 글 안의 강조도 풀린다.
        assert_eq!(
            plain_text("[**굵은** 글](https://a.com)"),
            "굵은 글 (https://a.com)"
        );
        // 맨 주소 안의 글자는 표시로 읽지 않고, 주소 끝의 강조 표시는 걷는다.
        assert_eq!(
            plain_text("**https://a.com/x__y~~z**와 ||https://b.com/q||"),
            "https://a.com/x__y~~z와 https://b.com/q"
        );
        // 링크가 아닌 대괄호는 그대로.
        assert_eq!(plain_text("[메모] 내일 (오전)"), "[메모] 내일 (오전)");
    }

    #[test]
    fn plain_text_resolves_escapes_before_markers() {
        assert_eq!(
            plain_text(r"\*별\* \_밑\_ \|막대\| \@이름 3\."),
            "*별* _밑_ |막대| @이름 3."
        );
        assert_eq!(plain_text(r"경로 C:\\temp"), r"경로 C:\temp");
        // 이스케이프한 표시는 다시 지워지지 않는다.
        assert_eq!(plain_text(r"\*\*굵게 아님\*\*"), "**굵게 아님**");
        // ASCII 문장부호가 아닌 것 앞의 백슬래시는 그대로.
        assert_eq!(plain_text(r"\가"), r"\가");
    }

    #[test]
    fn defang_replaces_host_dots_and_drops_scheme() {
        assert_eq!(
            defang_links("자세히는 https://www.example.com/a.b?c=1. 끝"),
            "자세히는 www․example․com/a.b?c=1. 끝"
        );
        assert_eq!(defang_links("http://a.co.kr"), "a․co․kr");
        // 호스트는 첫 `/` `?` `#` 앞까지: 쿼리·조각의 점은 그대로.
        assert_eq!(defang_links("https://a.com?x=1.2"), "a․com?x=1.2");
        assert_eq!(defang_links("https://a.com#v1.2"), "a․com#v1.2");
        // 포트와 사용자 정보도 호스트 쪽이다.
        assert_eq!(
            defang_links("https://user@a.b.com:8080/p.q"),
            "user@a․b․com:8080/p.q"
        );
    }

    /// 대문자 스킴과 스킴 없는 도메인도 바꾼다(메신저가 링크로 만든다). 메일 주소·버전·낱말 속 점은 그대로.
    #[test]
    fn defang_covers_upper_case_schemes_and_bare_domains() {
        assert_eq!(defang_links("HTTPS://A.COM/x"), "A․COM/x");
        assert_eq!(defang_links("Http://a.com"), "a․com");
        assert_eq!(
            defang_links("여기 evil.com/?d=비밀 보세요"),
            "여기 evil․com/?d=비밀 보세요"
        );
        assert_eq!(defang_links("sub.secret.evil.io"), "sub․secret․evil․io");
        assert_eq!(defang_links("문장 끝 naver.com."), "문장 끝 naver․com.");
        assert_eq!(defang_links("README.md 파일"), "README․md 파일");
        assert_eq!(defang_links("메일 me@example.com"), "메일 me@example.com");
        assert_eq!(
            defang_links("버전 1.2.3, e.g. 예시"),
            "버전 1.2.3, e.g. 예시"
        );
        assert_eq!(defang_links("snake_case.md"), "snake_case.md");
        assert_eq!(defang_links("점 하나."), "점 하나.");
    }

    #[test]
    fn defang_follows_quiet_links_url_end_rules() {
        // 한국어 조사에서 끝난다.
        assert_eq!(defang_links("https://a.com에서 봤어요"), "a․com에서 봤어요");
        // 끝의 문장부호는 주소가 아니다.
        assert_eq!(
            defang_links("보세요 https://a.com/x?q=1. 끝"),
            "보세요 a․com/x?q=1. 끝"
        );
        assert_eq!(defang_links("(https://a.com/x)"), "(a․com/x)");
        // 짝이 맞는 괄호는 주소에 남는다.
        assert_eq!(
            defang_links("(https://en.wikipedia.org/wiki/Rust_(language))"),
            "(en․wikipedia․org/wiki/Rust_(language))"
        );
        // `<…>`로 감싼 주소는 감싼 것을 걷는다.
        assert_eq!(
            defang_links("이미 <https://a.com/x> 감쌈"),
            "이미 a․com/x 감쌈"
        );
        assert_eq!(defang_links("[공지](<https://a.com/n>)"), "[공지](a․com/n)");
        assert_eq!(defang_links("[공지](https://a.com/n)"), "[공지](a․com/n)");
        // 스킴만 있으면 주소가 아니다.
        assert_eq!(defang_links("http:// 만"), "http:// 만");
        assert_eq!(
            defang_links("주소 없음. 점은 그대로"),
            "주소 없음. 점은 그대로"
        );
    }

    #[test]
    fn defang_applies_inside_code_and_to_many_links() {
        assert_eq!(defang_links("`https://a.com/x`"), "`a․com/x`");
        assert_eq!(
            defang_links("```\ncurl https://a.com\n```\nhttps://b.org/y"),
            "```\ncurl a․com\n```\nb․org/y"
        );
        assert_eq!(
            defang_links("http://a.com 그리고 https://b.com/c.d"),
            "a․com 그리고 b․com/c.d"
        );
        // 대문자 스킴도 주소다(quiet_links와 달리: 메신저는 대문자 스킴도 링크로 만든다).
        assert_eq!(defang_links("HTTPS://A.COM"), "A․COM");
    }
}
