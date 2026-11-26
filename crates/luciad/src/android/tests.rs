//! 안드로이드 화면 요소와 막기(결정 0073)의 시험: 읽기·이름·좌표 맞추기·표의 모든 갈래·엄격·해제·사람 없음.

use super::*;
use serde_json::json;

fn node(res: &str, text: &str, bounds: [i32; 4]) -> Node {
    Node {
        id: "a1".into(),
        text: text.into(),
        desc: String::new(),
        res: res.into(),
        class: "android.widget.Button".into(),
        bounds,
        clickable: true,
        long_clickable: false,
        editable: false,
        focused: false,
        password: false,
        checked: None,
        scrollable: false,
        enabled: true,
    }
}

fn field(res: &str, bounds: [i32; 4]) -> Node {
    Node {
        class: "android.widget.EditText".into(),
        clickable: false,
        editable: true,
        focused: true,
        ..node(res, "", bounds)
    }
}

fn ui(package: &str, nodes: Vec<Node>) -> Ui {
    Ui {
        package: package.into(),
        activity: String::new(),
        nodes,
        truncated: false,
    }
}

fn tap(x: i32, y: i32) -> Act {
    Act::Tap { x, y, long: false }
}

fn tap_gate(package: &str, n: Node) -> Gate {
    let screen = ui(package, vec![n.clone()]);
    gate(&tap(10, 10), &screen, Some(&n))
}

fn type_act(text: &str, submit: bool) -> Act {
    Act::Type {
        text: text.into(),
        submit,
        append: false,
        tap: None,
    }
}

fn is_free(g: &Gate) -> bool {
    matches!(g, Gate::Free)
}

// ---------- 읽기 ----------

#[test]
fn the_ui_answer_is_read_cleaned_and_capped() {
    let long = "가".repeat(500);
    let data = json!({
        "package": "com.kakao.talk", "activity": ".Main",
        "nodes": [
            {"id": "a7", "text": "보내기", "desc": "", "res": "com.kakao.talk:id/send",
             "class": "android.widget.Button", "bounds": [930, 2150, 1060, 2270],
             "clickable": true, "enabled": true},
            {"id": "a8", "text": long, "bounds": [0, 0, 10, 10]},
            {"id": "a9", "text": "넓이 없음", "bounds": [5, 5, 5, 50]},
            {"id": "a10", "text": "좌표 틀림", "bounds": [0, 0, "x", 5]},
            {"id": "a11", "text": "좌표 모자람", "bounds": [0, 0, 5]},
            {"id": "a12", "text": "비밀", "desc": "비밀", "password": true, "editable": true,
             "bounds": [0, 100, 500, 200]},
            {"id": "a13", "text": "줄\n바꿈\t탭", "bounds": [0, 0, 10.0, 10.0], "checked": true, "enabled": false}
        ]
    });
    let ui = Ui::parse(&data).unwrap();
    assert_eq!(ui.package, "com.kakao.talk");
    assert_eq!(ui.nodes.len(), 4, "틀린 요소는 버린다");
    assert_eq!(ui.nodes[0].label(), "보내기 send");
    assert_eq!(ui.nodes[1].text.chars().count(), 200, "200자까지");
    let secret = &ui.nodes[2];
    assert!(
        secret.password && secret.text.is_empty() && secret.desc.is_empty(),
        "비밀번호 칸의 글은 버린다"
    );
    assert_eq!(ui.nodes[3].text, "줄 바꿈 탭", "한 줄로");
    assert_eq!(ui.nodes[3].checked, Some(true));
    assert!(!ui.nodes[3].enabled);
    assert!(
        Ui::parse(&json!({"package": "x"})).is_err(),
        "nodes가 없으면 읽지 못한다"
    );
    // 300개를 넘으면 자르고 알린다.
    let many: Vec<Value> = (0..350)
        .map(|i| json!({"id": format!("a{i}"), "text": "x", "bounds": [0, i, 10, i + 5]}))
        .collect();
    let capped = Ui::parse(&json!({"package": "p", "nodes": many})).unwrap();
    assert_eq!((capped.nodes.len(), capped.truncated), (300, true));
    let flagged = Ui::parse(&json!({"nodes": [], "truncated": true})).unwrap();
    assert!(flagged.truncated && flagged.nodes.is_empty());
}

#[test]
fn a_label_is_text_description_and_the_resource_id_tail() {
    let mut n = node("com.kakao.talk:id/send_btn", "보내기", [0, 0, 10, 10]);
    assert_eq!(n.label(), "보내기 send_btn");
    n.desc = "메시지 보내기".into();
    assert_eq!(n.label(), "보내기 메시지 보내기 send_btn");
    n.desc = "보내기".into();
    assert_eq!(n.label(), "보내기 send_btn", "같은 말은 한 번");
    assert_eq!(node("", "", [0, 0, 1, 1]).label(), "");
    assert_eq!(node("noslash", "x", [0, 0, 1, 1]).res_tail(), "");
    // 기기가 비밀번호 표시를 빠뜨려도 이름·종류가 가리키는 글 넣는 칸이면 비밀번호 칸이다.
    let mut unflagged = field("com.bank:id/login_password", [0, 0, 10, 10]);
    assert!(unflagged.is_password());
    unflagged.res = "com.bank:id/pw".into();
    assert!(!unflagged.is_password());
    unflagged.desc = "비밀번호 입력".into();
    assert!(unflagged.is_password());
    // 글 넣는 칸이 아니면(비밀번호 보기 단추) 칸으로 보지 않는다.
    let mut show = node("com.bank:id/show_password", "", [0, 0, 10, 10]);
    show.desc = "비밀번호 보기".into();
    assert!(!show.is_password());
}

#[test]
fn a_point_resolves_to_the_smallest_clickable_node_that_covers_it() {
    let mut container = node("c", "목록 항목", [0, 0, 1000, 200]);
    container.clickable = true;
    let inner = node("i", "답장", [800, 20, 980, 180]);
    let mut text_only = node("t", "글", [790, 10, 990, 190]);
    text_only.clickable = false;
    let mut long_only = node("l", "길게", [0, 300, 100, 400]);
    long_only.clickable = false;
    long_only.long_clickable = true;
    let screen = ui("p", vec![container, text_only, inner, long_only]);
    // 안쪽 단추가 가장 작다. 누를 수 없는 글 요소는 덮고 있어도 뽑지 않는다.
    assert_eq!(resolve_point(&screen, 900, 100).unwrap().res, "i");
    assert_eq!(resolve_point(&screen, 100, 100).unwrap().res, "c");
    assert_eq!(
        resolve_point(&screen, 50, 350).unwrap().res,
        "l",
        "길게 누르기만 되는 것도"
    );
    assert!(
        resolve_point(&screen, 500, 900).is_none(),
        "맞는 요소가 없다"
    );
    // 가장자리: 왼쪽·위는 안, 오른쪽·아래는 밖이다.
    assert!(resolve_point(&screen, 0, 0).is_some());
    assert!(
        resolve_point(&screen, 1000, 100).is_none() && resolve_point(&screen, 100, 200).is_none()
    );
    // 넓이가 같으면 나중 것(화면에서 위에 그려진 것).
    let same = ui(
        "p",
        vec![
            node("a", "아래", [0, 0, 100, 100]),
            node("b", "위", [0, 0, 100, 100]),
        ],
    );
    assert_eq!(resolve_point(&same, 50, 50).unwrap().res, "b");
}

#[test]
fn the_same_node_is_found_again_by_resource_id_label_and_overlap() {
    let original = node("com.app:id/reply", "답장", [800, 100, 980, 180]).target();
    // 조금 밀려도(겹치면) 같은 요소다. 이름이나 리소스 ID가 다르면 아니다.
    let moved = ui(
        "p",
        vec![node("com.app:id/reply", "답장", [800, 130, 980, 210])],
    );
    assert!(find_same(&moved, &original).is_some());
    let renamed = ui(
        "p",
        vec![node("com.app:id/reply", "삭제", [800, 100, 980, 180])],
    );
    assert!(find_same(&renamed, &original).is_none());
    let other_id = ui(
        "p",
        vec![node("com.app:id/other", "답장", [800, 100, 980, 180])],
    );
    assert!(find_same(&other_id, &original).is_none());
    let far = ui(
        "p",
        vec![node("com.app:id/reply", "답장", [800, 1000, 980, 1080])],
    );
    assert!(
        find_same(&far, &original).is_none(),
        "겹치지 않으면 다른 자리다"
    );
    // 같은 이름이 여럿이면(목록의 "답장") 가장 같은 자리의 것을 고른다.
    let list = ui(
        "p",
        vec![
            node("com.app:id/reply", "답장", [800, 100 - 90, 980, 180 - 90]),
            node("com.app:id/reply", "답장", [800, 100, 980, 180]),
            node("com.app:id/reply", "답장", [800, 100 + 90, 980, 180 + 90]),
        ],
    );
    assert_eq!(
        find_same(&list, &original).unwrap().bounds,
        [800, 100, 980, 180]
    );
    assert!(overlaps([0, 0, 10, 10], [9, 9, 20, 20]));
    assert!(
        !overlaps([0, 0, 10, 10], [10, 0, 20, 10]),
        "맞닿기만 하면 겹치지 않는다"
    );
}

#[test]
fn list_lines_are_compact_and_scaled() {
    let mut n = node("com.kakao.talk:id/send", "보내기", [930, 2150, 1060, 2270]);
    assert_eq!(
        list_line(12, &n, 1.0),
        "n12 [버튼] \"보내기\" #send 930,2150–1060,2270 누름"
    );
    assert_eq!(
        list_line(12, &n, 0.5),
        "n12 [버튼] \"보내기\" #send 465,1075–530,1135 누름",
        "그림을 줄였으면 그림 좌표로 보인다"
    );
    n.desc = "전송".into();
    n.checked = Some(false);
    n.enabled = false;
    assert!(list_line(1, &n, 1.0).contains("(전송)"));
    assert!(list_line(1, &n, 1.0).ends_with("누름 체크 안 됨 비활성"));
    let f = field("com.x:id/input", [0, 0, 100, 50]);
    assert_eq!(list_line(2, &f, 1.0), "n2 [입력칸] #input 0,0–100,50 초점");
    let mut pw = field("com.x:id/password", [0, 0, 100, 50]);
    pw.password = true;
    assert!(list_line(3, &pw, 1.0).contains("비밀번호"));
}

// ---------- 표의 갈래 ----------

#[test]
fn opening_apps_keys_and_vertical_swipes_are_free() {
    let screen = ui("p", vec![]);
    assert!(is_free(&gate(
        &Act::Launch {
            package: "com.kakao.talk".into()
        },
        &screen,
        None
    )));
    for key in ["back", "home", "recents", "notifications"] {
        assert!(
            is_free(&gate(&Act::Key { key: key.into() }, &screen, None)),
            "{key}"
        );
    }
    let swipe = |x1, y1, x2, y2| Act::Swipe { x1, y1, x2, y2 };
    assert!(
        is_free(&gate(&swipe(540, 1700, 540, 700), &screen, None)),
        "위로"
    );
    assert!(
        is_free(&gate(&swipe(540, 700, 540, 1700), &screen, None)),
        "아래로"
    );
    assert!(
        is_free(&gate(&swipe(500, 700, 600, 1700), &screen, None)),
        "세로가 더 길면 세로"
    );
    // 좌우 스와이프는 묻는다(넘기기·삭제 같은 동작일 수 있다).
    for (a, b) in [((900, 1200), (100, 1200)), ((100, 1200), (900, 1200))] {
        assert!(
            matches!(
                gate(&swipe(a.0, a.1, b.0, b.1), &screen, None),
                Gate::Approval(_)
            ),
            "{a:?}"
        );
    }
    assert!(matches!(
        gate(
            &Act::Key {
                key: "volume_up".into()
            },
            &screen,
            None
        ),
        Gate::Forbidden(_)
    ));
}

#[test]
fn pay_words_make_a_critical_tap_in_korean_and_english() {
    for label in [
        "결제하기",
        "바로 구매",
        "주문하기",
        "송금",
        "이체하기",
        "충전",
        "구독하기",
        "선물하기",
        "후원하기",
        "Pay now",
        "Buy",
        "Purchase",
        "Checkout",
        "Subscribe",
        "Place order",
    ] {
        let g = tap_gate("com.shop", node("", label, [0, 0, 100, 100]));
        assert!(matches!(g, Gate::Critical(_)), "{label}: {g:?}");
    }
    // 이름이 리소스 ID에만 있어도 본다.
    let g = tap_gate(
        "com.shop",
        node("com.shop:id/btn_pay", "", [0, 0, 100, 100]),
    );
    assert!(matches!(g, Gate::Critical(_)), "{g:?}");
    // 돈 말이 쓰기 말보다 먼저다("송금 보내기").
    assert!(matches!(
        tap_gate("p", node("", "송금 보내기", [0, 0, 100, 100])),
        Gate::Critical(_)
    ));
}

#[test]
fn write_words_make_a_publish_tap() {
    for label in [
        "보내기",
        "전송",
        "등록",
        "게시",
        "올리기",
        "삭제",
        "공유",
        "댓글",
        "답글",
        "설치",
        "제거",
        "수락",
        "차단",
        "신고",
        "Send",
        "Post",
        "Delete",
        "Share",
        "Install",
        "Uninstall",
        "Accept",
        "Block",
        "Report",
        "Reply",
    ] {
        let g = tap_gate("com.chat", node("", label, [0, 0, 100, 100]));
        assert!(matches!(g, Gate::Publish(_)), "{label}: {g:?}");
    }
    let g = tap_gate(
        "com.kakao.talk",
        node("com.kakao.talk:id/send", "", [0, 0, 100, 100]),
    );
    assert!(matches!(g, Gate::Publish(_)), "리소스 ID만 있어도: {g:?}");
    let mut by_desc = node("", "", [0, 0, 100, 100]);
    by_desc.desc = "메시지 전송".into();
    assert!(matches!(tap_gate("com.chat", by_desc), Gate::Publish(_)));
}

#[test]
fn logout_and_account_deletion_are_human_only_before_the_write_words() {
    for label in [
        "로그아웃",
        "회원탈퇴",
        "탈퇴하기",
        "계정 삭제",
        "Log out",
        "Sign out",
        "Logout",
        "Delete account",
        "Delete Account",
    ] {
        let g = tap_gate("com.app", node("", label, [0, 0, 100, 100]));
        assert!(matches!(g, Gate::HumanOnly(_)), "{label}: {g:?}");
    }
    // 그냥 "삭제"는 쓰기 말이다.
    assert!(matches!(
        tap_gate("com.app", node("", "삭제", [0, 0, 100, 100])),
        Gate::Publish(_)
    ));
}

#[test]
fn system_windows_ask_for_any_tap() {
    for package in [
        "com.google.android.permissioncontroller",
        "com.android.permissioncontroller",
        "com.android.packageinstaller",
        "com.google.android.packageinstaller",
        "com.android.settings",
    ] {
        let g = tap_gate(package, node("", "허용", [0, 0, 100, 100]));
        assert!(matches!(g, Gate::Approval(_)), "{package}: {g:?}");
    }
    // 그 안에서도 돈·쓰기 말은 더 센 판정이 먼저다.
    assert!(matches!(
        tap_gate(
            "com.android.packageinstaller",
            node("", "설치", [0, 0, 100, 100])
        ),
        Gate::Publish(_)
    ));
    // 다른 앱이면 같은 이름도 그냥 한다.
    assert!(is_free(&tap_gate(
        "com.chat",
        node("", "허용", [0, 0, 100, 100])
    )));
}

#[test]
fn a_tap_that_matches_no_node_asks() {
    let screen = ui("com.chat", vec![node("a", "목록", [0, 0, 100, 100])]);
    let g = gate(&tap(500, 500), &screen, resolve_point(&screen, 500, 500));
    assert!(matches!(g, Gate::Approval(_)), "{g:?}");
    // 맞는 요소가 있으면 그 이름으로 정한다.
    let g = gate(&tap(50, 50), &screen, resolve_point(&screen, 50, 50));
    assert!(is_free(&g), "{g:?}");
    // 좌표로 눌러도 안쪽의 보내기 단추에 맞으면 쓰기다.
    let screen = ui(
        "com.chat",
        vec![
            node("row", "대화", [0, 0, 1000, 300]),
            node("com.chat:id/send", "보내기", [800, 100, 980, 200]),
        ],
    );
    let g = gate(&tap(900, 150), &screen, resolve_point(&screen, 900, 150));
    assert!(matches!(g, Gate::Publish(_)), "{g:?}");
    // 길게 누르기도 같은 규칙이다.
    let long = Act::Tap {
        x: 900,
        y: 150,
        long: true,
    };
    assert!(matches!(
        gate(&long, &screen, resolve_point(&screen, 900, 150)),
        Gate::Publish(_)
    ));
}

#[test]
fn ordinary_taps_and_typing_without_enter_are_free() {
    assert!(is_free(&tap_gate(
        "com.chat",
        node("", "프로필", [0, 0, 100, 100])
    )));
    assert!(is_free(&tap_gate(
        "com.chat",
        node("com.chat:id/tab_home", "홈", [0, 0, 100, 100])
    )));
    let input = field("com.chat:id/message_input", [0, 0, 500, 100]);
    let screen = ui("com.chat", vec![input.clone()]);
    assert!(is_free(&gate(
        &type_act("안녕하세요", false),
        &screen,
        Some(&input)
    )));
    let append = Act::Type {
        text: "x".into(),
        submit: false,
        append: true,
        tap: None,
    };
    assert!(is_free(&gate(&append, &screen, Some(&input))));
}

#[test]
fn typing_in_a_password_field_is_human_only_even_without_enter() {
    let mut pw = field("com.bank:id/pw", [0, 0, 500, 100]);
    pw.password = true;
    let screen = ui("com.bank", vec![pw.clone()]);
    for submit in [false, true] {
        let g = gate(&type_act("secret", submit), &screen, Some(&pw));
        assert!(matches!(g, Gate::HumanOnly(_)), "submit={submit}: {g:?}");
    }
    // 기기가 표시를 빠뜨린 비밀번호 칸도 같다.
    let unflagged = field("com.bank:id/login_password", [0, 0, 500, 100]);
    assert!(matches!(
        gate(&type_act("x", false), &screen, Some(&unflagged)),
        Gate::HumanOnly(_)
    ));
}

#[test]
fn enter_asks_except_in_a_search_field() {
    let chat = field("com.kakao.talk:id/message_input", [0, 0, 500, 100]);
    let search = field("com.kakao.talk:id/search_input", [0, 0, 500, 100]);
    let mut by_desc = field("com.x:id/q", [0, 0, 500, 100]);
    by_desc.desc = "검색어 입력".into();
    let mut by_class = field("com.x:id/q2", [0, 0, 500, 100]);
    by_class.class = "androidx.appcompat.widget.SearchView$SearchAutoComplete".into();
    let screen = ui("com.kakao.talk", vec![]);
    // 글 넣고 Enter와 키 Enter는 같다: 메신저에서는 보내기다.
    {
        let f = &chat;
        assert!(matches!(
            gate(&type_act("hi", true), &screen, Some(f)),
            Gate::Publish(_)
        ));
        assert!(matches!(
            gate(
                &Act::Key {
                    key: "enter".into()
                },
                &screen,
                Some(f)
            ),
            Gate::Publish(_)
        ));
    }
    for f in [&search, &by_desc, &by_class] {
        assert!(
            is_free(&gate(&type_act("맛집", true), &screen, Some(f))),
            "{f:?}"
        );
        assert!(is_free(&gate(
            &Act::Key {
                key: "enter".into()
            },
            &screen,
            Some(f)
        )));
    }
    // 칸 안의 글에 "검색"이 들어 있다고 검색 칸이 되지 않는다.
    let mut typed = field("com.kakao.talk:id/message_input", [0, 0, 500, 100]);
    typed.text = "검색해 줘".into();
    assert!(matches!(
        gate(&type_act("x", true), &screen, Some(&typed)),
        Gate::Publish(_)
    ));
    // 초점 칸을 모르면 Enter는 묻는다(보내기일 수 있다).
    assert!(matches!(
        gate(
            &Act::Key {
                key: "enter".into()
            },
            &screen,
            None
        ),
        Gate::Publish(_)
    ));
    assert!(matches!(
        gate(&type_act("x", true), &screen, None),
        Gate::Approval(_) | Gate::Publish(_)
    ));
}

#[test]
fn typing_without_a_known_field_asks_and_a_non_field_is_refused() {
    let screen = ui("com.chat", vec![]);
    assert!(matches!(
        gate(&type_act("x", false), &screen, None),
        Gate::Approval(_)
    ));
    let button = node("com.chat:id/ok", "확인", [0, 0, 10, 10]);
    assert!(matches!(
        gate(&type_act("x", false), &screen, Some(&button)),
        Gate::Forbidden(_)
    ));
}

#[test]
fn a_confirm_button_on_a_payment_screen_is_critical() {
    let pay_title = {
        let mut title = node("com.shop:id/title", "결제하시겠습니까?", [0, 0, 1000, 100]);
        title.clickable = false;
        title
    };
    let confirm = node("com.shop:id/positive", "확인", [500, 900, 900, 1000]);
    let cancel = node("com.shop:id/negative", "취소", [100, 900, 500, 1000]);
    let screen = ui("com.shop", vec![pay_title, cancel.clone(), confirm.clone()]);
    let g = gate(&tap(700, 950), &screen, Some(&confirm));
    assert!(matches!(g, Gate::Critical(_)), "{g:?}");
    assert!(
        is_free(&gate(&tap(300, 950), &screen, Some(&cancel))),
        "취소는 그냥"
    );
    // 돈 말이 없는 화면의 "확인"은 그냥 한다.
    let calm = ui("com.shop", vec![confirm.clone()]);
    assert!(is_free(&gate(&tap(700, 950), &calm, Some(&confirm))));
}

// ---------- 엄격·해제·사람 없음 ----------

fn decide_tap(label: &str, package: &str, mode: Mode, human: bool) -> Decision {
    let n = node("", label, [0, 0, 100, 100]);
    let screen = ui(package, vec![n.clone()]);
    let act = tap(10, 10);
    decide(&act, gate(&act, &screen, Some(&n)), mode, human)
}

fn asks(d: &Decision) -> bool {
    matches!(d, Decision::Ask { .. })
}

#[test]
fn strict_mode_asks_for_taps_and_typing_but_not_for_launch_keys_and_vertical_swipes() {
    let n = node("", "프로필", [0, 0, 100, 100]);
    let screen = ui("com.chat", vec![n.clone()]);
    let act = tap(10, 10);
    assert!(matches!(
        strict_gate(&act, gate(&act, &screen, Some(&n))),
        Gate::Approval(_)
    ));
    let input = field("com.chat:id/in", [0, 0, 100, 100]);
    let typing = type_act("hi", false);
    assert!(matches!(
        strict_gate(&typing, gate(&typing, &screen, Some(&input))),
        Gate::Approval(_)
    ));
    for act in [
        Act::Launch {
            package: "com.kakao.talk".into(),
        },
        Act::Key { key: "back".into() },
        Act::Key { key: "home".into() },
        Act::Swipe {
            x1: 5,
            y1: 900,
            x2: 5,
            y2: 100,
        },
    ] {
        assert!(
            is_free(&strict_gate(&act, gate(&act, &screen, None))),
            "{act:?}"
        );
    }
    // 이미 묻는 것은 그대로 묻는다(이유를 덮지 않는다).
    assert_eq!(
        strict_gate(&act, Gate::Publish("쓰기".into())),
        Gate::Publish("쓰기".into())
    );
    // 풀이: 엄격에서는 그냥 하던 누르기가 카드다.
    assert!(asks(&decide_tap("프로필", "com.chat", Mode::Strict, true)));
    assert!(asks(&decide_tap("프로필", "com.chat", Mode::Strict, false)));
    assert_eq!(
        decide(
            &Act::Launch {
                package: "p".into()
            },
            Gate::Free,
            Mode::Strict,
            true
        ),
        Decision::Run { skipped: None }
    );
}

#[test]
fn open_mode_skips_only_light_checks_and_only_when_a_human_is_in_the_conversation() {
    // 가벼운 확인(권한 창, 좌표가 요소에 안 맞음, 좌우 스와이프)은 해제 + 사람이면 묻지 않고 까닭을 남긴다.
    match decide_tap("허용", "com.android.permissioncontroller", Mode::Open, true) {
        Decision::Run { skipped: Some(why) } => assert!(why.contains("권한 창"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(
        asks(&decide_tap(
            "허용",
            "com.android.permissioncontroller",
            Mode::Open,
            false
        )),
        "사람이 없으면 묻는다"
    );
    assert!(asks(&decide_tap(
        "허용",
        "com.android.permissioncontroller",
        Mode::Standard,
        true
    )));
    let swipe = Act::Swipe {
        x1: 900,
        y1: 500,
        x2: 100,
        y2: 500,
    };
    let g = gate(&swipe, &ui("p", vec![]), None);
    assert!(matches!(
        decide(&swipe, g.clone(), Mode::Open, true),
        Decision::Run { skipped: Some(_) }
    ));
    assert!(asks(&decide(&swipe, g, Mode::Standard, true)));
    // 바깥에 남는 쓰기·돈·사람만 하는 동작은 해제에서도 카드다.
    for label in ["보내기", "결제하기", "로그아웃"] {
        let d = decide_tap(label, "com.chat", Mode::Open, true);
        assert!(asks(&d), "{label}: {d:?}");
    }
    // Enter는 해제에서도 묻는다(보내기일 수 있다).
    let chat = field("com.kakao.talk:id/message_input", [0, 0, 500, 100]);
    let act = type_act("hi", true);
    let g = gate(&act, &ui("com.kakao.talk", vec![]), Some(&chat));
    assert!(asks(&decide(&act, g, Mode::Open, true)));
}

#[test]
fn critical_asks_with_a_money_warning_for_everyone_and_human_only_needs_a_human() {
    match decide_tap("결제하기", "com.shop", Mode::Standard, true) {
        Decision::Ask { critical, .. } => assert!(critical),
        other => panic!("{other:?}"),
    }
    // 사람 없는 실행(맡긴 작업)도 돈은 카드로 소유자에게 간다. 하지는 않는다.
    match decide_tap("결제하기", "com.shop", Mode::Standard, false) {
        Decision::Ask { critical, .. } => assert!(critical),
        other => panic!("{other:?}"),
    }
    match decide_tap("보내기", "com.chat", Mode::Standard, true) {
        Decision::Ask { critical, .. } => assert!(!critical),
        other => panic!("{other:?}"),
    }
    // 사람만 하는 동작: 사람이 대화 중이면 카드, 아니면 하지 않는다.
    assert!(asks(&decide_tap(
        "로그아웃",
        "com.app",
        Mode::Standard,
        true
    )));
    match decide_tap("로그아웃", "com.app", Mode::Standard, false) {
        Decision::Refuse(why) => assert!(why.contains("사람이 대화 중일 때만"), "{why}"),
        other => panic!("{other:?}"),
    }
    // 할 수 없는 동작은 늘 거절이다.
    assert!(matches!(
        decide(
            &Act::Key { key: "x".into() },
            Gate::Forbidden("모르는 키".into()),
            Mode::Open,
            true
        ),
        Decision::Refuse(_)
    ));
    // 평범한 누르기는 모드와 사람과 상관없이 그냥 한다(엄격만 묻는다).
    for (mode, human) in [
        (Mode::Standard, true),
        (Mode::Standard, false),
        (Mode::Open, true),
        (Mode::Open, false),
    ] {
        assert_eq!(
            decide_tap("프로필", "com.chat", mode, human),
            Decision::Run { skipped: None },
            "{mode:?} {human}"
        );
    }
}

#[test]
fn acts_round_trip_and_summaries_never_carry_typed_text() {
    let act = Act::Type {
        text: "비밀 메모".into(),
        submit: true,
        append: false,
        tap: Some((5, 6)),
    };
    let back: Act = serde_json::from_value(serde_json::to_value(&act).unwrap()).unwrap();
    assert_eq!(back, act);
    let line = act.summary();
    assert!(
        line.contains("5자") && line.contains("Enter") && !line.contains("비밀"),
        "{line}"
    );
    assert_eq!(tap(1, 2).summary(), "누르기 (1, 2)");
    assert_eq!(
        Act::Tap {
            x: 1,
            y: 2,
            long: true
        }
        .summary(),
        "길게 누르기 (1, 2)"
    );
    assert_eq!(
        Act::Launch {
            package: "com.a".into()
        }
        .summary(),
        "앱 열기 com.a"
    );
}

// ---------- 이름 없는 요소, 겹침, 판정의 세기 ----------

#[test]
fn an_unnamed_clickable_is_classified_by_what_it_contains_or_asks() {
    let mut row = node("", "", [0, 100, 1000, 300]);
    row.class = "android.view.ViewGroup".into();
    // 안에 든 것이 아무것도 없으면 무엇을 누르는지 모른다: 묻는다.
    let g = tap_gate("com.chat", row.clone());
    assert!(matches!(g, Gate::Approval(_)), "{g:?}");
    // 안에 든 요소의 이름으로 본다(카드 안의 글).
    let mut title = node("", "철수", [20, 120, 500, 200]);
    title.clickable = false;
    let screen = ui("com.chat", vec![row.clone(), title.clone()]);
    assert!(is_free(&gate(&tap(10, 10), &screen, Some(&row))));
    let mut buy = node("", "구매하기", [600, 120, 900, 200]);
    buy.clickable = false;
    let screen = ui("com.chat", vec![row.clone(), title.clone(), buy]);
    assert!(matches!(
        gate(&tap(10, 10), &screen, Some(&row)),
        Gate::Critical(_)
    ));
    // 이름이 있는 요소는 제 이름만 본다(안에 무엇이 들었든).
    let mut named = node("", "항목", [0, 100, 1000, 300]);
    named.class = "android.view.ViewGroup".into();
    let mut del = node("", "삭제", [600, 120, 900, 200]);
    del.clickable = false;
    let screen = ui("com.chat", vec![named.clone(), del]);
    assert!(is_free(&gate(&tap(10, 10), &screen, Some(&named))));
    // 글 칸 안의 글은 이름에 들지 않는다.
    let mut typed = field("", [20, 120, 500, 200]);
    typed.text = "삭제해 줘".into();
    let screen = ui("com.chat", vec![row.clone(), typed]);
    assert!(
        matches!(gate(&tap(10, 10), &screen, Some(&row)), Gate::Approval(_)),
        "빈 이름으로 본다"
    );
}

#[test]
fn the_focus_point_avoids_buttons_covering_the_field() {
    let input = field("com.chat:id/input", [0, 2000, 900, 2100]);
    let screen = ui("com.chat", vec![input.clone()]);
    assert_eq!(
        focus_point(&screen, &input),
        Some((450, 2050)),
        "덮은 것이 없으면 가운데"
    );
    // 가운데를 단추가 덮으면 다른 점.
    let cover = node("com.chat:id/emoji", "이모지", [400, 2000, 500, 2100]);
    let screen = ui("com.chat", vec![input.clone(), cover]);
    let (x, y) = focus_point(&screen, &input).unwrap();
    assert_eq!((x, y), (225, 2050));
    assert!(resolve_point(&screen, x, y).is_none());
    // 전부 덮이면 없다.
    let all = node("com.chat:id/overlay", "덮개", [0, 2000, 900, 2100]);
    let screen = ui("com.chat", vec![input.clone(), all]);
    assert_eq!(focus_point(&screen, &input), None);
    // 칸 자신이 누를 수 있는 요소여도(가장 안쪽이 자기면) 가운데를 쓴다.
    let mut clickable = input.clone();
    clickable.clickable = true;
    let screen = ui("com.chat", vec![clickable.clone()]);
    assert_eq!(focus_point(&screen, &clickable), Some((450, 2050)));
}

#[test]
fn gates_are_ranked_from_free_to_forbidden_and_nodes_compare_by_snapshot_identity() {
    let order = [
        Gate::Free,
        Gate::Approval("a".into()),
        Gate::Publish("p".into()),
        Gate::HumanOnly("h".into()),
        Gate::Critical("c".into()),
        Gate::Forbidden("f".into()),
    ];
    let ranks: Vec<u8> = order.iter().map(rank).collect();
    assert!(ranks.windows(2).all(|w| w[0] < w[1]), "{ranks:?}");
    let a = node("x", "a", [0, 0, 10, 10]);
    let mut b = a.clone();
    assert!(same_node(&a, &b));
    b.bounds = [0, 0, 11, 10];
    assert!(!same_node(&a, &b));
}
