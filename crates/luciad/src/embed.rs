//! 임베딩(결정 0071): 생각 틱의 기억 꺼내기에 쓰는 의미 유사도. 설정 `[embedding]`의 OpenAI 호환 서버
//! (`POST {url}/v1/embeddings`, llama.cpp `llama-server --embeddings` 등)를 부른다.
//!
//! - **없어도 돈다**: 설정이 없거나, 서버가 응답하지 않거나, 답이 틀리면 `None`을 돌려주고 부른 쪽은 낱말 겹침으로
//!   찾는다. 실패하면 5분 동안 부르지 않는다(틱마다 기다리지 않게).
//! - 기억 글이 서버로 가므로 집 안 주소(루프백·사설)만 받는다.
//! - 문서 벡터는 글의 지문으로 메모리에 둔다(기억 항목은 자주 바뀌지 않는다. 다시 뜨면 다시 만든다).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::browser::BoxFut;

/// 벡터를 만드는 곳(시험에서는 가짜).
pub trait Embedder: Send + Sync + 'static {
    fn embed<'a>(&'a self, texts: Vec<String>) -> BoxFut<'a, Result<Vec<Vec<f32>>, String>>;
}

/// OpenAI 호환 HTTP 서버.
pub struct HttpEmbedder {
    client: reqwest::Client,
    url: String,
    model: Option<String>,
}

impl HttpEmbedder {
    /// 설정을 읽는다. 주소가 없거나 집 안 주소가 아니면 `Err`(까닭).
    pub fn from_config(cfg: &crate::config::EmbeddingConfig) -> Result<Option<Self>, String> {
        let Some(url) = cfg.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) else {
            return Ok(None);
        };
        let parsed =
            reqwest::Url::parse(url).map_err(|e| format!("[embedding] url을 읽지 못했다: {e}"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err("[embedding] url은 http(s)다".into());
        }
        let local = match parsed.host() {
            Some(url::Host::Domain(d)) => d == "localhost",
            Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unique_local(),
            None => false,
        };
        if !local {
            return Err(
                "[embedding] url은 집 안 주소(루프백·사설)만 받는다(기억 글이 그 서버로 간다)"
                    .into(),
            );
        }
        let timeout = Duration::from_millis(cfg.timeout_ms.unwrap_or(3000).clamp(200, 30_000));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .no_proxy()
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            client,
            url: format!("{}/v1/embeddings", url.trim_end_matches('/')),
            model: cfg.model.clone().filter(|m| !m.trim().is_empty()),
        }))
    }
}

impl Embedder for HttpEmbedder {
    fn embed<'a>(&'a self, texts: Vec<String>) -> BoxFut<'a, Result<Vec<Vec<f32>>, String>> {
        Box::pin(async move {
            let mut body = serde_json::json!({ "input": texts });
            if let Some(m) = &self.model {
                body["model"] = serde_json::json!(m);
            }
            let resp = self
                .client
                .post(&self.url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("임베딩 서버에 닿지 못했다: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("임베딩 서버가 {}로 답했다", resp.status()));
            }
            let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let mut rows: Vec<(usize, Vec<f32>)> = v["data"]
                .as_array()
                .ok_or("임베딩 답에 data가 없다")?
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let idx = d["index"].as_u64().map_or(i, |x| x as usize);
                    let vec = d["embedding"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_f64())
                                .map(|x| x as f32)
                                .collect()
                        })
                        .unwrap_or_default();
                    (idx, vec)
                })
                .collect();
            rows.sort_by_key(|(i, _)| *i);
            let out: Vec<Vec<f32>> = rows.into_iter().map(|(_, v)| v).collect();
            if out.len() != texts.len() || out.iter().any(Vec::is_empty) {
                return Err("임베딩 답의 개수나 모양이 틀렸다".into());
            }
            Ok(out)
        })
    }
}

/// 문서 벡터 캐시 크기.
const CACHE: usize = 4000;
/// 실패한 뒤 부르지 않는 시간.
const BACKOFF: Duration = Duration::from_secs(5 * 60);
/// 한 번에 보내는 글 수.
const BATCH: usize = 64;
/// 서로 견줄 때([`Embeddings::pairwise`]) 한 번에 보내는 글 수. 긴 글(본문 앞부분)을 한꺼번에 보내면 요청 하나가
/// 시간 한도(기본 3초)를 넘는다(EmbeddingGemma, CPU: 700자 33개에 6초, 8개에 2초. PoC PR3).
const PAIR_BATCH: usize = 4;

/// 문서 지문 → 벡터, 넣은 순서(오래된 것부터 버린다).
type VectorCache = (HashMap<u64, Arc<Vec<f32>>>, VecDeque<u64>);

/// 유사도 서비스: 캐시, 실패 뒤 물러서기, 앞말.
pub struct Embeddings {
    embedder: Arc<dyn Embedder>,
    query_prefix: String,
    document_prefix: String,
    cache: Mutex<VectorCache>,
    down_until: Mutex<Option<Instant>>,
}

fn fingerprint(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= 0.0 || nb <= 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

impl Embeddings {
    pub fn new(embedder: Arc<dyn Embedder>, cfg: &crate::config::EmbeddingConfig) -> Self {
        Self {
            embedder,
            query_prefix: cfg
                .query_prefix
                .clone()
                .unwrap_or_else(|| "task: search result | query: ".into()),
            document_prefix: cfg
                .document_prefix
                .clone()
                .unwrap_or_else(|| "title: none | text: ".into()),
            cache: Mutex::default(),
            down_until: Mutex::new(None),
        }
    }

    /// 설정으로 만든다. 없으면 `None`(낱말 검색만), 설정이 틀리면 경고하고 `None`.
    pub fn from_config(cfg: &crate::config::EmbeddingConfig) -> Option<Arc<Self>> {
        match HttpEmbedder::from_config(cfg) {
            Ok(Some(http)) => Some(Arc::new(Self::new(Arc::new(http), cfg))),
            Ok(None) => None,
            Err(why) => {
                tracing::warn!(%why, "임베딩을 쓰지 않는다(낱말 겹침으로 찾는다)");
                None
            }
        }
    }

    fn down(&self) -> bool {
        self.down_until
            .lock()
            .expect("embed lock")
            .is_some_and(|t| Instant::now() < t)
    }

    fn fail(&self, why: &str) {
        let mut d = self.down_until.lock().expect("embed lock");
        if d.is_none_or(|t| Instant::now() >= t) {
            tracing::warn!(%why, "임베딩 서버를 쓰지 못해 5분 동안 낱말 겹침으로 찾는다");
        }
        *d = Some(Instant::now() + BACKOFF);
    }

    /// 문서 벡터를 캐시에 채우고 문서마다의 캐시 키를 돌려준다. 서버를 쓰지 못하면 `None`(물러선다).
    async fn fill(&self, docs: &[String]) -> Option<Vec<u64>> {
        self.fill_by(docs, BATCH).await
    }

    /// [`Self::fill`]을 요청 하나에 `batch`개씩.
    async fn fill_by(&self, docs: &[String], batch: usize) -> Option<Vec<u64>> {
        let keys: Vec<u64> = docs.iter().map(|d| fingerprint(d)).collect();
        let missing: Vec<(u64, String)> = {
            let cache = self.cache.lock().expect("embed lock");
            let mut seen = std::collections::HashSet::new();
            keys.iter()
                .zip(docs)
                .filter(|(k, _)| !cache.0.contains_key(k) && seen.insert(**k))
                .map(|(k, d)| (*k, format!("{}{d}", self.document_prefix)))
                .collect()
        };
        for chunk in missing.chunks(batch.max(1)) {
            let texts: Vec<String> = chunk.iter().map(|(_, t)| t.clone()).collect();
            match self.embedder.embed(texts).await {
                Ok(vecs) => {
                    let mut cache = self.cache.lock().expect("embed lock");
                    for ((k, _), v) in chunk.iter().zip(vecs) {
                        if cache.0.insert(*k, Arc::new(v)).is_none() {
                            cache.1.push_back(*k);
                        }
                    }
                    while cache.1.len() > CACHE {
                        if let Some(old) = cache.1.pop_front() {
                            cache.0.remove(&old);
                        }
                    }
                }
                Err(why) => {
                    self.fail(&why);
                    return None;
                }
            }
        }
        Some(keys)
    }

    /// 질의와 문서마다의 코사인 유사도. 쓸 수 없으면 `None`(부른 쪽은 낱말 겹침으로).
    pub async fn similarities(&self, query: &str, docs: &[String]) -> Option<Vec<f32>> {
        if docs.is_empty() {
            return Some(Vec::new());
        }
        if self.down() {
            return None;
        }
        let keys = self.fill(docs).await?;
        let q = match self
            .embedder
            .embed(vec![format!("{}{query}", self.query_prefix)])
            .await
        {
            Ok(mut v) if v.len() == 1 => v.remove(0),
            Ok(_) => {
                self.fail("질의 벡터의 모양이 틀렸다");
                return None;
            }
            Err(why) => {
                self.fail(&why);
                return None;
            }
        };
        let cache = self.cache.lock().expect("embed lock");
        Some(
            keys.iter()
                .map(|k| cache.0.get(k).map_or(0.0, |d| cosine(&q, d)))
                .collect(),
        )
    }

    /// 문서끼리의 코사인 유사도(행렬, `m[i][j]`). 꿈의 통합이 중복 후보를 고른다(결정 0079 B2-나). 질의 벡터 없이
    /// 문서 벡터(같은 캐시)만 쓴다. 쓸 수 없으면 `None`(부른 쪽은 낱말 겹침으로).
    pub async fn pairwise(&self, docs: &[String]) -> Option<Vec<Vec<f32>>> {
        if docs.is_empty() {
            return Some(Vec::new());
        }
        if self.down() {
            return None;
        }
        let keys = self.fill_by(docs, PAIR_BATCH).await?;
        let vecs: Vec<Option<Arc<Vec<f32>>>> = {
            let cache = self.cache.lock().expect("embed lock");
            keys.iter().map(|k| cache.0.get(k).cloned()).collect()
        };
        Some(
            vecs.iter()
                .map(|a| {
                    vecs.iter()
                        .map(|b| match (a, b) {
                            (Some(a), Some(b)) => cosine(a, b),
                            _ => 0.0,
                        })
                        .collect()
                })
                .collect(),
        )
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// 가짜: 낱말 두 개("회의", "택배")의 개수를 벡터로. `fail`이면 실패한다.
    pub struct FakeEmbedder {
        pub calls: AtomicUsize,
        pub fail: std::sync::atomic::AtomicBool,
    }

    impl FakeEmbedder {
        pub fn new() -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
                fail: std::sync::atomic::AtomicBool::new(false),
            })
        }
    }

    impl Embedder for FakeEmbedder {
        fn embed<'a>(&'a self, texts: Vec<String>) -> BoxFut<'a, Result<Vec<Vec<f32>>, String>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let fail = self.fail.load(Ordering::SeqCst);
            Box::pin(async move {
                if fail {
                    return Err("꺼짐".into());
                }
                Ok(texts
                    .iter()
                    .map(|t| {
                        vec![
                            t.matches("회의").count() as f32 + 0.01,
                            t.matches("택배").count() as f32 + 0.01,
                        ]
                    })
                    .collect())
            })
        }
    }

    #[tokio::test]
    async fn similarities_cache_documents_and_back_off_on_failure() {
        let fake = FakeEmbedder::new();
        let e = Embeddings::new(fake.clone(), &crate::config::EmbeddingConfig::default());
        let docs = vec!["팀 회의 자료".to_owned(), "택배 도착".to_owned()];
        let s = e.similarities("회의 준비", &docs).await.unwrap();
        assert!(s[0] > 0.9 && s[1] < 0.1, "{s:?}");
        assert_eq!(
            fake.calls.load(Ordering::SeqCst),
            2,
            "문서 한 번, 질의 한 번"
        );
        e.similarities("택배", &docs).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 3, "문서 벡터는 캐시에서");
        fake.fail.store(true, Ordering::SeqCst);
        assert!(e.similarities("새 질의", &docs).await.is_none());
        fake.fail.store(false, Ordering::SeqCst);
        assert!(
            e.similarities("새 질의", &docs).await.is_none(),
            "실패 뒤 5분은 부르지 않는다"
        );
    }

    #[tokio::test]
    async fn pairwise_compares_documents_without_a_query() {
        let fake = FakeEmbedder::new();
        let e = Embeddings::new(fake.clone(), &crate::config::EmbeddingConfig::default());
        let docs = vec![
            "주간 회의 자료".to_owned(),
            "회의 메모".to_owned(),
            "택배 도착".to_owned(),
        ];
        let m = e.pairwise(&docs).await.unwrap();
        assert_eq!(m.len(), 3);
        assert!(m[0][1] > 0.9, "회의끼리 닮았다: {m:?}");
        assert!(m[0][2] < 0.1 && m[1][2] < 0.1, "{m:?}");
        assert!((m[1][0] - m[0][1]).abs() < 1e-6, "대칭");
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "질의 벡터는 없다");
        e.pairwise(&docs).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "문서 벡터는 캐시에서");
        assert_eq!(e.pairwise(&[]).await, Some(Vec::new()));
        // 새 글 9개는 작은 묶음(4개씩) 세 번으로 보낸다(요청 하나가 시간 한도를 넘지 않게).
        let many: Vec<String> = (0..9).map(|i| format!("새 회의 {i}")).collect();
        e.pairwise(&many).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 4, "9개 = 4 + 4 + 1");
        fake.fail.store(true, Ordering::SeqCst);
        assert!(e.pairwise(&["새 글".to_owned()]).await.is_none());
    }

    #[test]
    fn only_home_addresses_are_accepted() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let cfg = |u: &str| crate::config::EmbeddingConfig {
            url: Some(u.into()),
            ..Default::default()
        };
        assert!(
            HttpEmbedder::from_config(&cfg("http://127.0.0.1:8080"))
                .unwrap()
                .is_some()
        );
        assert!(
            HttpEmbedder::from_config(&cfg("http://172.19.0.6:8080"))
                .unwrap()
                .is_some()
        );
        assert!(
            HttpEmbedder::from_config(&cfg("http://localhost:8080"))
                .unwrap()
                .is_some()
        );
        assert!(HttpEmbedder::from_config(&cfg("https://api.example.com")).is_err());
        assert!(HttpEmbedder::from_config(&cfg("http://8.8.8.8")).is_err());
        assert!(
            HttpEmbedder::from_config(&crate::config::EmbeddingConfig::default())
                .unwrap()
                .is_none()
        );
    }
}
