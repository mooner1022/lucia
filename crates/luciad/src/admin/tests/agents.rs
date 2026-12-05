//! 관리 화면 "에이전트"(결정 0077 단계 2): 화면 자료, 만들기, 구역별 고치기, 캐릭터, 그림, 켜기·끄기·점검·인사, 지우기.

use super::*;
use crate::agents::registry::Registry;
use crate::agents::sandbox::tests::FakeSbx;

/// 가짜 sbx를 쓰는 등록부를 붙인다(실제 sbx를 부르지 않는다).
fn with_fake_sbx(f: &Fixture) -> FakeSbx {
    let fake = FakeSbx::new();
    let data = f.state.config.data_dir.clone();
    f.state.set_agent_registry(Registry {
        store: f.state.store.clone(),
        env: crate::agents::AgentEnv {
            data_dir: data.clone(),
            resident_sandbox: "lucia".into(),
            antigravity_sandbox: "lucia-agy".into(),
        },
        sandboxes: fake.sandboxes(&data),
        mcp_url: "http://host.docker.internal:47820/mcp".into(),
    });
    fake
}

fn new_form(id: &str, isolation: &str) -> String {
    form(&[
        ("csrf", CSRF),
        ("id", id),
        ("name", &format!("{id} 이름")),
        ("rank", "subordinate"),
        ("one_line", "작은 일을 맡는다."),
        ("harness", "claude-code"),
        ("model", "sonnet"),
        ("effort", ""),
        ("isolation", isolation),
        ("memory_mib", ""),
        ("tool_memory", "on"),
        ("tool_web_search", "on"),
        ("max_grade", "read"),
        ("data_boundary", "allow"),
        ("room_budget_usd", "2"),
        ("run_timeout_secs", ""),
        ("daily_budget_usd", ""),
        ("character", ""),
    ])
}

async fn create(f: &Fixture, id: &str, isolation: &str) -> Response {
    f.send(post("/agents/new", true, &new_form(id, isolation)))
        .await
}

#[tokio::test]
async fn agents_pages_carry_the_list_new_detail_revision_and_missing_views() {
    let f = fixture().await;
    f.log_in();
    let fake = with_fake_sbx(&f);
    let v = page_json(&f, "/agents").await;
    assert_eq!(v["page"], "agents");
    assert_eq!(v["title"], "에이전트");
    assert_eq!(v["extra"]["view"], "list");
    assert_eq!(v["extra"]["count"], 0);
    assert_eq!(v["extra"]["max"], 12);
    assert_eq!(v["extra"]["can_create"], true);
    assert_eq!(v["extra"]["lucia"]["rank_label"], "주");
    assert_eq!(v["extra"]["lucia"]["links"][0]["href"], "/character");

    let v = page_json(&f, "/agents/new").await;
    let x = &v["extra"];
    assert_eq!(x["view"], "new");
    assert_eq!(x["form"]["rank"], "subordinate");
    assert_eq!(x["form"]["data_boundary"], "allow");
    assert_eq!(x["form"]["character"], crate::agents::NEUTRAL_CHARACTER);
    let h = &x["options"]["harnesses"][0];
    assert_eq!(h["value"], "claude-code");
    assert_eq!(h["same_provider"], true);
    let boundaries: Vec<&str> = h["data_boundaries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["value"].as_str().unwrap())
        .collect();
    assert_eq!(
        boundaries,
        ["allow", "block"],
        "같은 제공자에는 묻기가 없다"
    );
    assert_eq!(x["options"]["ranks"].as_array().unwrap().len(), 2);
    assert_eq!(
        x["options"]["tools"].as_array().unwrap().len(),
        crate::agents::AGENT_TOOLS.len()
    );

    let r = create(&f, "helper", "shared").await;
    assert_eq!(location(&r), "/agents/helper");
    let v = page_json(&f, "/agents/helper").await;
    assert!(
        flash_text(&v).contains("‘helper 이름’을(를) 만들었습니다. 점검을 통과해 켰습니다."),
        "{}",
        flash_text(&v)
    );
    let x = &v["extra"];
    assert_eq!(x["view"], "detail");
    let a = &x["agent"];
    assert_eq!(a["status"], "on");
    assert_eq!(a["status_tone"], "ok");
    assert_eq!(a["model_label"], "Sonnet");
    assert_eq!(a["isolation"], "shared");
    assert_eq!(a["room_budget_usd"], 2.0);
    assert_eq!(a["avatar_url"], Value::Null);
    let on: Vec<&str> = a["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["on"] == true)
        .map(|t| t["value"].as_str().unwrap())
        .collect();
    assert_eq!(on, ["memory", "web_search"]);
    assert_eq!(x["record"]["empty"], true);
    assert_eq!(x["check"]["ok"], true);
    assert!(x["check"]["lines"].as_array().unwrap().len() >= 5);
    assert_eq!(x["character"]["content"], crate::agents::NEUTRAL_CHARACTER);
    assert_eq!(x["character"]["safety_missing"], false);
    assert_eq!(x["character"]["history"].as_array().unwrap().len(), 1);
    assert_eq!(x["actions"]["can_enable"], false);
    assert_eq!(x["actions"]["can_delete"], true);
    assert_eq!(x["actions"]["delete_confirm"], "helper");
    assert_eq!(x["actions"]["can_greet"], false, "실행기를 붙이지 않았다");
    assert_eq!(x["urls"]["greet"], "/agents/helper/greet");
    assert!(
        fake.calls().iter().all(|c| !c.starts_with("create")),
        "나눠 쓰면 샌드박스를 만들지 않는다"
    );

    let v = page_json(&f, "/agents").await;
    assert_eq!(v["extra"]["count"], 1);
    let card = &v["extra"]["agents"][0];
    assert_eq!(card["id"], "helper");
    assert_eq!(card["href"], "/agents/helper");
    assert_eq!(card["status_label"], "켜짐");
    assert_eq!(card["spend_today_usd"], 0.0);

    // Lucia의 줄은 목록으로 돌려보낸다. 없는 에이전트·개정은 404.
    let r = f.send(get_html("/agents/lucia", true)).await;
    assert_eq!(r.status(), StatusCode::OK, "주소로 들어오면 틀을 내준다");
    let r = f.send(get("/agents/lucia", true)).await;
    assert_eq!(json(r).await["redirect"], "/agents");
    let r = f.send(get("/agents/nobody", true)).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(r).await["extra"]["view"], "missing");
    let rev = v_history_id(&f, "helper").await;
    let v = page_json(&f, &format!("/agents/helper/character/{rev}")).await;
    assert_eq!(v["extra"]["view"], "revision");
    assert_eq!(v["extra"]["is_current"], true);
    assert_eq!(
        v["extra"]["restore_url"],
        format!("/agents/helper/character/{rev}/restore")
    );
    let r = f.send(get("/agents/helper/character/9999", true)).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(r).await["extra"]["view"], "revision_missing");
    // 로그인이 없으면 열리지 않는다.
    let r = f.send(get("/agents", false)).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

async fn v_history_id(f: &Fixture, id: &str) -> i64 {
    page_json(f, &format!("/agents/{id}")).await["extra"]["character"]["history"][0]["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn create_failures_go_back_to_the_form_and_lucia_is_refused() {
    let f = fixture().await;
    f.log_in();
    let fake = with_fake_sbx(&f);
    let r = create(&f, "Bad Id", "shared").await;
    assert_eq!(location(&r), "/agents/new");
    let v = page_json(&f, "/agents/new").await;
    assert!(
        flash_text(&v).starts_with("만들지 않았습니다: id에는"),
        "{}",
        flash_text(&v)
    );
    let r = create(&f, "new", "shared").await;
    assert_eq!(location(&r), "/agents/new");
    assert!(fake.calls().is_empty());

    for (path, fields) in [
        ("/agents/lucia/profile", "&name=x&rank=superior"),
        ("/agents/lucia/delete", "&confirm=lucia"),
        ("/agents/lucia/disable", ""),
        ("/agents/lucia/avatar/remove", ""),
        ("/agents/lucia/character/1/restore", ""),
    ] {
        let r = f
            .send(post(path, true, &format!("csrf={CSRF}{fields}")))
            .await;
        assert_eq!(location(&r), "/agents", "{path}");
        let v = page_json(&f, "/agents").await;
        assert!(
            flash_text(&v).contains("Lucia는 이 화면에서 고치지 않습니다"),
            "{path}: {}",
            flash_text(&v)
        );
    }
    let lucia = f.state.store().agent("lucia").unwrap().unwrap();
    assert_eq!(lucia.status, "on");
    assert!(lucia.deleted_at.is_none());
    // 모르는 동작은 404.
    let r = f
        .send(post(
            "/agents/helper/explode",
            true,
            &format!("csrf={CSRF}"),
        ))
        .await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sections_character_and_state_are_changed_from_the_detail_page() {
    let f = fixture().await;
    f.log_in();
    let fake = with_fake_sbx(&f);
    create(&f, "helper", "shared").await;
    let send = async |path: &str, pairs: &[(&str, &str)]| {
        let mut all = vec![("csrf", CSRF)];
        all.extend_from_slice(pairs);
        let r = f.send(post(path, true, &form(&all))).await;
        let to = location(&r).to_owned();
        let v = page_json(&f, &to).await;
        (to, flash_text(&v).to_owned(), v["extra"].clone())
    };
    let (to, text, x) = send(
        "/agents/helper/profile",
        &[("name", "조수"), ("rank", "superior")],
    )
    .await;
    assert_eq!(to, "/agents/helper");
    assert_eq!(text, "프로필을 저장했습니다.");
    assert_eq!(x["agent"]["name"], "조수");
    assert_eq!(x["agent"]["rank_label"], "상위");
    let (_, text, _) = send(
        "/agents/helper/profile",
        &[("name", "Lucia"), ("rank", "superior")],
    )
    .await;
    assert!(text.contains("Lucia"), "{text}");
    let (_, _, x) = send(
        "/agents/helper/intro",
        &[("one_line", "새 한 줄"), ("specialty", "검색")],
    )
    .await;
    assert_eq!(x["agent"]["intro"]["specialty"], "검색");
    let (_, _, x) = send(
        "/agents/helper/harness",
        &[
            ("harness", "claude-code"),
            ("model", "opus"),
            ("effort", "high"),
        ],
    )
    .await;
    assert_eq!(x["agent"]["model_label"], "Opus");
    assert_eq!(x["agent"]["effort"], "high");
    let (_, text, x) = send(
        "/agents/helper/permissions",
        &[
            ("tool_google", "on"),
            ("max_grade", "local_write"),
            ("data_boundary", "ask"),
        ],
    )
    .await;
    assert!(text.contains("자료 경계는"), "묻기는 고를 수 없다: {text}");
    assert_eq!(x["agent"]["max_grade"], "read", "거절하면 바꾸지 않는다");
    let (_, _, x) = send(
        "/agents/helper/permissions",
        &[
            ("tool_google", "on"),
            ("max_grade", "local_write"),
            ("data_boundary", "block"),
        ],
    )
    .await;
    assert_eq!(x["agent"]["data_boundary_label"], "막기");
    assert_eq!(x["agent"]["max_grade_label"], "로컬 쓰기");
    let (_, _, x) = send(
        "/agents/helper/limits",
        &[
            ("room_budget_usd", "1.5"),
            ("run_timeout_secs", "600"),
            ("daily_budget_usd", ""),
        ],
    )
    .await;
    assert_eq!(x["agent"]["run_timeout_secs"], 600);
    assert_eq!(x["agent"]["daily_budget_usd"], Value::Null);

    // 캐릭터: 지문이 맞아야 저장하고, 비밀은 거절하고, 개정에서 되돌린다.
    let base = x["character"]["fingerprint"].as_str().unwrap().to_owned();
    let (_, text, x) = send(
        "/agents/helper/character",
        &[
            ("content", "# 조수\n\n- 짧게 말한다\n"),
            ("base", &base),
            ("note", "말투"),
        ],
    )
    .await;
    assert!(text.starts_with("캐릭터를 저장했습니다"), "{text}");
    assert!(
        text.contains("캐릭터보다 우선하는 것"),
        "빠진 절을 알린다: {text}"
    );
    assert_eq!(x["character"]["safety_missing"], true);
    let (_, text, _) = send(
        "/agents/helper/character",
        &[("content", "# 다른 글"), ("base", &base), ("note", "")],
    )
    .await;
    assert!(
        text.contains("다른 곳에서") || text.contains("바뀌었"),
        "낡은 화면: {text}"
    );
    let first = x["character"]["history"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let r = f
        .send(post(
            &format!("/agents/helper/character/{first}/restore"),
            true,
            &format!("csrf={CSRF}"),
        ))
        .await;
    assert_eq!(location(&r), "/agents/helper");
    let v = page_json(&f, "/agents/helper").await;
    assert_eq!(
        v["extra"]["character"]["content"],
        crate::agents::NEUTRAL_CHARACTER
    );

    // 끄기·켜기·점검.
    let (_, text, x) = send("/agents/helper/disable", &[]).await;
    assert!(text.starts_with("껐습니다"), "{text}");
    assert_eq!(x["agent"]["status"], "off");
    assert_eq!(x["actions"]["can_enable"], true);
    fake.set("curl", "000");
    let (_, text, x) = send("/agents/helper/check", &[]).await;
    assert!(text.contains("데몬 MCP"), "{text}");
    assert_eq!(
        x["agent"]["status"], "off",
        "꺼 둔 것은 점검으로 켜지지 않는다"
    );
    assert_eq!(x["check"]["ok"], false);
    let (_, text, x) = send("/agents/helper/enable", &[]).await;
    assert!(text.contains("확인 필요"), "{text}");
    assert_eq!(x["agent"]["status"], "attention");
    // 확인 필요는 홈 "확인할 것"에 한 줄로 오른다.
    let v = page_json(&f, "/").await;
    assert_eq!(v["snapshot"]["agents_attention"][0]["id"], "helper");
    let notice = v["notices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["page"] == "/agents/helper")
        .cloned()
        .unwrap();
    assert!(
        notice["text"]
            .as_str()
            .unwrap()
            .starts_with("에이전트 ‘조수’ 확인 필요: 데몬 MCP"),
        "{notice}"
    );
    fake.set("curl", "401");
    let (_, text, x) = send("/agents/helper/enable", &[]).await;
    assert_eq!(text, "점검을 통과해 켰습니다.");
    assert_eq!(x["agent"]["status"], "on");
    assert_eq!(x["agent"]["status_reason"], Value::Null);
    let v = page_json(&f, "/").await;
    assert!(
        v["notices"]
            .as_array()
            .unwrap()
            .iter()
            .all(|n| n["page"] != "/agents")
    );
}

/// `/agents/<id>/avatar`로 보내는 multipart.
fn agent_avatar_upload(id: &str, csrf: &str, file: &[u8]) -> Request<Body> {
    let boundary = "XAGENTAVATAR";
    let mut out: Vec<u8> = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n"
    )
    .into_bytes();
    out.extend_from_slice(file);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Request::post(format!("/agents/{id}/avatar"))
        .header("host", HOST)
        .header("cookie", format!("{COOKIE}={SID}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(out))
        .unwrap()
}

#[tokio::test]
async fn agent_avatars_are_checked_served_and_removed() {
    use crate::profile::tests::jpeg;
    let f = fixture().await;
    f.log_in();
    let _fake = with_fake_sbx(&f);
    create(&f, "helper", "shared").await;
    let r = f
        .send(agent_avatar_upload("helper", "wrong", &jpeg(512, 512)))
        .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = f
        .send(agent_avatar_upload("helper", CSRF, &jpeg(100, 100)))
        .await;
    assert_eq!(location(&r), "/agents/helper");
    let v = page_json(&f, "/agents/helper").await;
    assert!(
        flash_text(&v).starts_with("올리지 않았습니다"),
        "{}",
        flash_text(&v)
    );
    let r = f
        .send(agent_avatar_upload("helper", CSRF, &jpeg(512, 512)))
        .await;
    assert_eq!(location(&r), "/agents/helper");
    let v = page_json(&f, "/agents/helper").await;
    assert!(
        flash_text(&v).starts_with("프로필 그림을 바꿨습니다(512×512"),
        "{}",
        flash_text(&v)
    );
    let url = v["extra"]["agent"]["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(url.starts_with("/agents/helper/avatar/a_"), "{url}");
    assert_eq!(v["extra"]["agent"]["avatar"]["width"], 512);
    // 그림은 `<img>`가 HTML로 묻는다(틀이 아니라 그림이 와야 한다). 로그인이 있어야 한다.
    let r = f.send(get_html(&url, true)).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["content-type"], "image/jpeg");
    let r = f.send(get_html(&url, false)).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = f
        .send(get_html(
            "/agents/helper/avatar/a_000000000000000000000000",
            true,
        ))
        .await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    // 목록 카드에도 같은 주소가 실린다. Lucia의 프로필 그림은 바뀌지 않는다.
    let v = page_json(&f, "/agents").await;
    assert_eq!(v["extra"]["agents"][0]["avatar_url"], url.as_str());
    assert_eq!(v["snapshot"]["profile"]["avatar"], Value::Null);
    let r = f
        .send(post(
            "/agents/helper/avatar/remove",
            true,
            &format!("csrf={CSRF}"),
        ))
        .await;
    assert_eq!(location(&r), "/agents/helper");
    let v = page_json(&f, "/agents/helper").await;
    assert_eq!(flash_text(&v), "프로필 그림을 지웠습니다.");
    assert_eq!(v["extra"]["agent"]["avatar_url"], Value::Null);
    assert_eq!(
        f.send(get_html(&url, true)).await.status(),
        StatusCode::NOT_FOUND
    );
}

struct GreetRuns;

impl crate::agents::check::AgentRuns for GreetRuns {
    fn run_agent_boxed(
        &self,
        _request: crate::agent::AgentRequest,
        _agent: Arc<crate::agents::AgentRun>,
    ) -> crate::browser::BoxFut<'_, crate::agent::AgentRunOutcome> {
        Box::pin(async {
            let mut outcome = crate::agent::AgentRunOutcome::error("");
            outcome.response.error = None;
            outcome.response.reports = vec![crate::mcp::ReportResult {
                status: crate::mcp::ReportStatus::Done,
                summary: "안녕하세요, 조수입니다.".into(),
                details: None,
                attachments: Vec::new(),
                blocked: None,
            }];
            outcome.response.usage.cost_usd = 0.02;
            outcome
        })
    }
}

#[tokio::test]
async fn greet_and_delete_from_the_detail_page() {
    let f = fixture().await;
    f.log_in();
    let fake = with_fake_sbx(&f);
    create(&f, "coder", "own").await;
    let v = page_json(&f, "/agents/coder").await;
    assert_eq!(v["extra"]["agent"]["sandbox"], "lucia-agent-coder");
    assert_eq!(v["extra"]["agent"]["memory_mib"], 2048);
    assert!(
        v["extra"]["actions"]["delete_note"]
            .as_str()
            .unwrap()
            .contains("lucia-agent-coder")
    );
    assert!(
        fake.calls()
            .iter()
            .any(|c| c.starts_with("create --name lucia-agent-coder"))
    );

    // 실행기가 없으면 인사를 돌리지 못한다.
    f.send(post("/agents/coder/greet", true, &format!("csrf={CSRF}")))
        .await;
    let v = page_json(&f, "/agents/coder").await;
    assert!(
        flash_text(&v).contains("실행기가 붙어 있지 않습니다"),
        "{}",
        flash_text(&v)
    );
    f.state.set_agent_runs(Arc::new(GreetRuns));
    f.send(post("/agents/coder/greet", true, &format!("csrf={CSRF}")))
        .await;
    let v = page_json(&f, "/agents/coder").await;
    assert!(
        flash_text(&v).contains("안녕하세요, 조수입니다."),
        "{}",
        flash_text(&v)
    );
    assert_eq!(
        v["extra"]["check"]["live"]["text"],
        "안녕하세요, 조수입니다."
    );
    assert_eq!(v["extra"]["actions"]["can_greet"], true);
    assert_eq!(v["extra"]["agent"]["spend_today_usd"], 0.02);

    // 지우기: 확인 글이 id와 같아야 하고, 작업 공간을 압축한 뒤 이 이름꼴의 샌드박스만 지운다.
    let r = f
        .send(post(
            "/agents/coder/delete",
            true,
            &form(&[("csrf", CSRF), ("confirm", "nope")]),
        ))
        .await;
    assert_eq!(location(&r), "/agents/coder");
    let v = page_json(&f, "/agents/coder").await;
    assert!(flash_text(&v).contains("확인 칸"), "{}", flash_text(&v));
    let r = f
        .send(post(
            "/agents/coder/delete",
            true,
            &form(&[("csrf", CSRF), ("confirm", "coder")]),
        ))
        .await;
    assert_eq!(location(&r), "/agents");
    let v = page_json(&f, "/agents").await;
    assert!(flash_text(&v).contains("지웠습니다"), "{}", flash_text(&v));
    assert_eq!(v["extra"]["count"], 0);
    assert!(
        fake.calls()
            .contains(&"rm --force lucia-agent-coder".to_owned())
    );
    let r = f.send(get("/agents/coder", true)).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    let acts: Vec<String> = f
        .state
        .store()
        .recent_activity(50)
        .unwrap()
        .into_iter()
        .map(|a| a.kind)
        .collect();
    for kind in ["agent_create", "agent_check", "agent_greet", "agent_delete"] {
        assert!(acts.iter().any(|k| k == kind), "{kind}: {acts:?}");
    }
}
